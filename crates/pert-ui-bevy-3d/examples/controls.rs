//! The ordinary controls of `pert-ui` as solid entities, with a live camera view
//! in a rounded frame and a title that glows.
//!
//! ```text
//! cargo run -p pert-ui-bevy-3d --example controls
//! ```
//!
//! Everything works as in a window: type, use shortcuts, copy and paste, open the
//! list and drag. Drag with the right button to turn the interface. Set
//! `PERT_UI_SCREENSHOT` to a PNG path to save a screenshot with an open list and
//! exit.

use bevy::{
    camera::{RenderTarget, visibility::RenderLayers},
    core_pipeline::tonemapping::Tonemapping,
    input::mouse::AccumulatedMouseMotion,
    light::CascadeShadowConfigBuilder,
    prelude::*,
    render::{
        render_resource::TextureFormat,
        view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk},
    },
};
use pert_ui::{
    self as ui, FontData, FontSource, PointerButton, PointerKind,
    component::{DrawError, Painter, RuntimeError, UpdateContext},
    prelude::{Align, IntoElement},
};
use pert_ui_bevy::{PertUiExternalTextures, PertUiHost, TextureUpdate};
use pert_ui_bevy_3d::{
    PertUiSolidPlugin, SolidCamera, SolidCanvas, SolidDiagnostics, SolidPointer, SolidStats,
    SolidUi, SolidWidget,
};
use pert_ui_extras::Knob;
use std::path::PathBuf;

/// Size of the interface in logical pixels.
const SIZE: UVec2 = UVec2::new(760, 480);
/// Physical pixels for each logical one, which keeps text sharp up close.
const SHARPNESS: u32 = 2;
/// Size of a logical pixel in the scene.
const SCALE: f32 = 0.01;

fn main() -> AppExit {
    let mut app = App::new();
    app.add_plugins((
        DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Solid controls".into(),
                resolution: (1200, 800).into(),
                ..default()
            }),
            ..default()
        }),
        PertUiSolidPlugin,
    ))
    .insert_resource(ClearColor(Color::srgb(0.05, 0.06, 0.08)))
    .add_systems(Startup, (spawn, mount))
    .add_systems(Update, (turn_view, spin));
    if let Some(path) = std::env::var_os("PERT_UI_SCREENSHOT") {
        app.insert_resource(ScreenshotPath(path.into()))
            .add_systems(Update, take_screenshot);
    }
    app.run()
}

/// What the camera in the frame looks at.
#[derive(Component)]
struct Model;

/// The camera that shows the interface.
#[derive(Component)]
struct Eye;

fn eye(yaw: f32, pitch: f32) -> Transform {
    let turn = Quat::from_rotation_y(yaw) * Quat::from_rotation_x(-pitch);
    Transform::from_translation(turn * Vec3::Z * 8.4).with_rotation(turn)
}

fn spawn(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let corner = Vec2::new(-1.0, 1.0) * SIZE.as_vec2() / 2.0 * SCALE;
    commands.spawn((
        SolidCanvas,
        Transform::from_translation(corner.extend(0.0)).with_scale(Vec3::splat(SCALE)),
    ));
    commands.spawn((
        Camera3d::default(),
        SolidCamera,
        Eye,
        eye(0.45, 0.3),
        AmbientLight {
            brightness: 700.0,
            ..default()
        },
        Tonemapping::None,
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: 5_000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        CascadeShadowConfigBuilder {
            num_cascades: 1,
            maximum_distance: 20.0,
            ..default()
        }
        .build(),
        Transform::from_xyz(-3.0, 5.0, 7.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    // The things in the frame have a light of their own, or they would cast
    // shadows on the interface.
    commands.spawn((
        DirectionalLight {
            illuminance: 8_000.0,
            ..default()
        },
        Transform::from_xyz(-2.0, 5.0, 3.0).looking_at(Vec3::ZERO, Vec3::Y),
        RenderLayers::layer(1),
    ));
    commands.spawn((
        Mesh3d(meshes.add(Torus::new(0.55, 1.1))),
        MeshMaterial3d(materials.add(Color::srgb(0.95, 0.5, 0.2))),
        Transform::default(),
        Model,
        RenderLayers::layer(1),
    ));
}

/// A picture from a camera, with round corners.
struct Monitor(ui::ExternalTextureId);

impl ui::Component for Monitor {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }

    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let size = p.size();
        let area = ui::Rect::new(0.0, 0.0, size.width(), size.height())?;
        let shape = ui::Shape::rounded(ui::Length::from(24));
        let opaque = ui::ExternalTextureOptions::new().with_alpha(ui::ExternalTextureAlpha::Opaque);
        p.with_shape_clip(area, shape, |p| {
            p.draw_external_texture(self.0, area, opaque);
        });
        Ok(())
    }
}

/// Exclusive, because it adds non-send data to the world.
fn mount(world: &mut World) -> Result {
    let picture = Image::new_target_texture(512, 512, TextureFormat::Rgba8UnormSrgb, None);
    let picture = world.resource_mut::<Assets<Image>>().add(picture);
    world.spawn((
        Camera3d::default(),
        Camera {
            order: -1,
            clear_color: Color::srgb(0.1, 0.2, 0.3).into(),
            ..default()
        },
        RenderTarget::Image(picture.clone().into()),
        Transform::from_xyz(0.0, 2.4, 3.4).looking_at(Vec3::ZERO, Vec3::Y),
        RenderLayers::layer(1),
    ));
    let monitor = world
        .resource_mut::<PertUiExternalTextures>()
        .register(picture, TextureUpdate::EveryFrame)?;

    let fonts = FontSource::fixed(
        FontData::from_static(include_bytes!(
            "../../../examples/assets/fonts/ChakraPetch-Medium.ttf"
        )),
        FontData::from_static(include_bytes!(
            "../../../examples/assets/fonts/ShareTechMono-Regular.ttf"
        )),
    )?;
    let mut host = PertUiHost::new(fonts);
    #[cfg(all(feature = "clipboard", not(target_arch = "wasm32")))]
    host.use_desktop_clipboard()?;
    let physical = SIZE * SHARPNESS;
    host.sync_viewport(physical.x, physical.y, f64::from(SHARPNESS))?;
    let tree = describe(host.runtime_mut(), monitor)?;
    host.mount_tree(tree)?;
    world.insert_non_send(SolidUi::new(host));
    Ok(())
}

fn describe(runtime: &mut ui::Runtime, monitor: ui::ExternalTextureId) -> Result<ui::Element> {
    let name = runtime.signal(String::from("Type here"));
    let notes = runtime.signal(String::from("Several lines\nof text to edit"));
    let live = runtime.signal(true);
    let voice = runtime.signal(1_u8);
    let mode = runtime.signal(0_u8);
    let id = ui::ParameterId::new(1, 1, "level")?;
    let (level, level_host) =
        runtime.parameter(id, ui::ParameterSpec::new("Level", 0.0, 100.0, 35.0)?)?;
    let voices = ["Warm", "Bright", "Tape", "Glass"];
    let voices = (0..)
        .zip(voices)
        .map(|(value, name)| ui::Choice::new(value, name));
    let modes = [(0, "Mono"), (1, "Stereo"), (2, "Wide")];
    let modes = modes.map(|(value, name)| ui::Choice::new(value, name));
    let glow = ui::Shadow::new(ui::Length::from(14));
    let title = ui::Label::new("Solid controls")
        .style(ui::TextStyle::Heading)
        .shadow_role(glow, ui::ColorRole::Primary);
    let reset = name.clone();
    let left = ui::prelude::Column::new([
        title.key("title"),
        ui::TextField::new(name.clone()).key("name"),
        ui::TextArea::new(notes).key("notes"),
        ui::Select::new(runtime, voice, voices)?.key("voice"),
        ui::SegmentedControl::new(mode, modes)?.key("mode"),
        ui::Slider::new(level.clone()).key("level"),
    ])
    .align(Align::Stretch)
    .gap(14);
    let right = ui::prelude::Column::new([
        Monitor(monitor).key("monitor").with_grow(1),
        ui::prelude::Row::new([
            Knob::new(level).key("knob"),
            ui::Toggle::new(live, "Live").key("live"),
            ui::Button::new("Reset", move |_| reset.set("Type here".into())).key("reset"),
        ])
        .gap(16)
        .key("row"),
    ])
    .align(Align::Stretch)
    .gap(14);
    let halves = ui::prelude::Row::new([
        left.key("left").with_grow(1),
        // Keeps the parameter going for as long as the interface is there.
        Owner(level_host).key("owner"),
        right.key("right").with_grow(1),
    ])
    .align(Align::Stretch)
    .gap(20);
    Ok(ui::prelude::Container::new(halves.key("halves"))
        .background_paint_role(ui::PaintRole::PanelBackground)
        .border_role(ui::ColorRole::PanelBorder)
        .padding(24)
        .key("panel"))
}

/// Shows nothing.
struct Owner(
    #[expect(dead_code, reason = "dropping it disables the slider")] ui::ParameterHost<f32>,
);

impl ui::Component for Owner {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
}

fn turn_view(
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    mut place: Local<Option<Vec2>>,
    mut view: Single<&mut Transform, With<Eye>>,
) {
    if buttons.pressed(MouseButton::Right) {
        let place = place.get_or_insert(Vec2::new(0.45, 0.3));
        place.x -= motion.delta.x * 0.005;
        place.y = (place.y + motion.delta.y * 0.005).clamp(-1.3, 1.3);
        **view = eye(place.x, place.y);
    }
}

fn spin(time: Res<Time>, mut model: Single<&mut Transform, With<Model>>) {
    model.rotate_x(time.delta_secs() * 0.8);
    model.rotate_y(time.delta_secs() * 0.5);
}

#[derive(Resource)]
struct ScreenshotPath(PathBuf);

/// Opens the list with rays of its own, and saves a picture.
fn take_screenshot(
    mut commands: Commands,
    path: Res<ScreenshotPath>,
    places: Query<(&Name, &GlobalTransform), With<SolidWidget>>,
    mut pointer: SolidPointer,
    stats: Res<SolidStats>,
    diagnostics: Res<SolidDiagnostics>,
    mut frame: Local<u32>,
) -> Result {
    *frame += 1;
    let button = PointerButton::Primary;
    let kind = match *frame {
        90 => PointerKind::Move,
        91 => PointerKind::Press(button),
        92 => PointerKind::Release(button),
        150 => {
            info!("{:?}, {:?}", *stats, *diagnostics);
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(path.0.clone()))
                .observe(
                    |_: On<ScreenshotCaptured>, mut exit: MessageWriter<AppExit>| {
                        exit.write(AppExit::Success);
                    },
                );
            return Ok(());
        }
        _ => return Ok(()),
    };
    let voice = places.iter().find(|(name, _)| name.as_str() == "voice");
    if let Some((_, place)) = voice {
        let target = place.transform_point(Vec3::new(60.0, -14.0, 7.0));
        let ray = Ray3d::new(target + place.rotation() * Vec3::Z, -place.back());
        pointer.dispatch(ray, kind)?;
    }
    Ok(())
}
