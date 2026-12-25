//! A cube that is edited with `pert-ui` panels on its own sides.
//!
//! Run it with `cargo run --example cube`. The panels change the shape, color,
//! motion and surface of the cube, and bend with it. The cube slows down and
//! waits while the pointer is over a panel. Drag beside it to turn it, scroll to
//! come closer, and press Space to stop the spinning.
//!
//! All four panels are one [`PertUiHost`] that is drawn into one texture. A ray
//! from the pointer finds the place on the bent surface, and so in the texture.
//! The window has an ordinary, pass-through HUD with the frame rate, versions and
//! a line of help. Only the pointer reaches the panels, not the keyboard.
//!
//! Set `PERT_UI_SCREENSHOT` to a PNG path to save a screenshot and exit.

mod panels;
mod rate;
mod shape;
#[cfg(test)]
mod tests;
mod theme;
mod versions;

use bevy::{
    camera::Hdr,
    core_pipeline::tonemapping::{DebandDither, Tonemapping},
    input::mouse::AccumulatedMouseScroll,
    light::NotShadowCaster,
    post_process::bloom::Bloom,
    prelude::*,
    render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk},
    window::{CursorIcon, PrimaryWindow},
};
use panels::{PANEL, Panels, Setting, Settings};
use pert_ui::{
    ColorRole, Element, FontSource, PaintRole, PointerButton, PointerKind, Runtime, RuntimeError,
    host::HostIntegration,
    prelude::{Align, Column, Container, IntoElement, Label, Row},
};
use pert_ui_bevy::{
    BackgroundPolicy, PertUiConfig, PertUiCpuPresenter, PertUiGpuPresenter, PertUiHost,
    PertUiInputState, PertUiPlugin, PertUiTexture, map_cursor_icon,
};
use rate::Rate;
use shape::{Face, Grip, Hit, Shape, Side, into_cube};
use std::{path::PathBuf, time::Duration};
use theme::{BOX_SHAPE, Light};

/// Vertical field of view, in radians.
const FIELD_OF_VIEW: f32 = 0.7;
/// Radians that the cube turns for each logical pixel of a drag.
const DRAG: f32 = 0.008;

// A browser has no system fonts, and the page starts the example itself.
#[cfg(not(target_arch = "wasm32"))]
fn main() -> AppExit {
    app(PertUiConfig::new(), pert_ui::system_fonts()).run()
}

/// Builds the example, with `fonts` for the panels on the cube.
/// `apps/web-demos` runs it in a browser with its own fonts.
pub(crate) fn app(config: PertUiConfig, fonts: FontSource) -> App {
    let mut app = App::new();
    app.add_plugins((
        DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "A cube that edits itself".into(),
                ..default()
            }),
            ..default()
        }),
        PertUiPlugin::with_config(
            config
                .with_background(BackgroundPolicy::Transparent)
                // The icon can also come from the panels.
                .with_cursor_sync(false),
        ),
    ))
    .insert_resource(ClearColor(Color::srgb(0.02, 0.025, 0.04)))
    .init_resource::<Cube>()
    .init_resource::<Hold>()
    .add_systems(
        Startup,
        (spawn_scene, mount_overlay, move |world: &mut World| {
            mount_panels(world, fonts.clone())
        }),
    )
    .add_systems(
        Update,
        (
            touch,
            show_cursor,
            zoom,
            stop,
            turn,
            reshape,
            light,
            count_frames,
            draw_panels,
        )
            .chain(),
    );
    if let Some(path) = std::env::var_os("PERT_UI_SCREENSHOT") {
        app.insert_resource(ScreenshotPath(path.into()))
            .add_systems(Update, take_screenshot);
    }
    app
}

/// The panels and their texture. They belong to the main thread.
struct Screens {
    panels: Panels,
    presenter: PertUiCpuPresenter,
    texture: PertUiTexture,
}

/// The cube as it was last shown, which is what the user points at.
#[derive(Debug, Resource)]
struct Cube {
    shape: Shape,
    place: Transform,
    /// Turned around its own axis, and toward the viewer.
    turned: Vec2,
    /// Seconds of motion, which stand still with the cube.
    clock: f32,
    /// From 0 at rest to 1 in motion.
    pace: f32,
}

impl Default for Cube {
    fn default() -> Self {
        Self {
            shape: Shape::default(),
            place: Transform::default(),
            turned: Vec2::new(-0.5, 0.25),
            clock: 0.0,
            pace: 1.0,
        }
    }
}

/// What the pointer does with the cube.
#[derive(Clone, Copy, Debug, Default, Resource)]
enum Hold {
    #[default]
    Nothing,
    /// It rests over a panel.
    Over(Side),
    /// A button was pressed on a panel.
    Panel(Grip),
    /// The cube is turned, last from here.
    Turning(Vec2),
}

#[derive(Component)]
struct Eye;

/// A mesh of the cube, and which.
#[derive(Clone, Copy, Component, Debug)]
enum Part {
    Body,
    Screens,
}

fn spawn_scene(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        Camera3d::default(),
        Hdr,
        // The panels keep their own colors.
        Tonemapping::None,
        DebandDither::Disabled,
        Bloom::NATURAL,
        Projection::from(PerspectiveProjection {
            fov: FIELD_OF_VIEW,
            ..default()
        }),
        Transform::from_xyz(0.0, 0.7, 5.4).looking_at(Vec3::ZERO, Vec3::Y),
        // Something for metal to mirror.
        EnvironmentMapLight {
            intensity: 900.0,
            ..EnvironmentMapLight::hemispherical_gradient(
                &mut images,
                Color::srgb(0.65, 0.75, 0.95),
                Color::srgb(0.25, 0.25, 0.32),
                Color::srgb(0.05, 0.05, 0.08),
            )
        },
        Eye,
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: 5_000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(3.0, 6.0, 5.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        Mesh3d(meshes.add(Circle::new(3.2).mesh().resolution(96))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.07, 0.08, 0.11),
            perceptual_roughness: 0.6,
            ..default()
        })),
        Transform::from_xyz(0.0, -1.9, 0.0)
            .with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)),
    ));
    let shape = Shape::default();
    commands.spawn((
        Mesh3d(meshes.add(shape.body())),
        MeshMaterial3d(materials.add(StandardMaterial::default())),
        Part::Body,
    ));
    commands.spawn((
        Mesh3d(meshes.add(shape.screens())),
        MeshMaterial3d(materials.add(StandardMaterial {
            unlit: true,
            alpha_mode: AlphaMode::Premultiplied,
            // Drawn after the body, also when that is glass.
            depth_bias: 10.0,
            ..default()
        })),
        NotShadowCaster,
        Part::Screens,
    ));
}

/// Exclusive, because it adds the non-send [`Rate`] to the world.
fn mount_overlay(world: &mut World) -> Result {
    let mut host = world.non_send_mut::<PertUiHost>();
    theme::write(host.runtime())?;
    let (rate, overlay) = overlay(host.runtime_mut())?;
    host.mount_tree(overlay)?;
    world.insert_non_send(rate);
    Ok(())
}

/// In real time, which a slow frame does not shorten.
fn count_frames(time: Res<Time<Real>>, mut rate: NonSendMut<Rate>) -> Result {
    rate.count(time.delta())?;
    Ok(())
}

/// The frame rate at the upper left, the versions at the upper right and a line of help at the bottom.
///
/// Nothing here is for clicking, so all of it lets the pointer through.
fn overlay(ui: &mut Runtime) -> Result<(Rate, Element), RuntimeError> {
    let (rate, reading) = Rate::new(ui)?;
    let through = |element: Element| element.with_pass_through(true);
    let space = |key: &str| through(Element::spacer(key));
    let versions = versions::PACKAGES.map(|package| {
        let version = versions::version(package).unwrap_or("of unknown version");
        through(Label::new(format!("{package} {version}")).key(package))
    });
    let versions = Column::new(versions).gap(4).key("lines");
    let panel = |content: Element, key: &str| {
        let panel = Container::new(through(content))
            .background_paint_role(PaintRole::PanelBackground)
            .clip_shape(BOX_SHAPE)
            .border_role(ColorRole::PanelBorder)
            .padding(12);
        through(panel.key(key))
    };
    let help = Label::new("Drag beside the cube to turn it, scroll to come closer, Space to stop");
    let lines = Column::new([
        through(
            Row::new([
                panel(reading, "frames"),
                space("between"),
                panel(versions, "versions"),
            ])
            .align(Align::Start)
            .key("top"),
        ),
        space("space"),
        through(Row::new([space("left"), through(help.key("help")), space("right")]).key("bottom")),
    ])
    .align(Align::Stretch);
    let page = Container::page(through(lines.key("rows"))).padding(16);
    Ok((rate, through(page.key("root"))))
}

/// Exclusive, because it adds the non-send [`Screens`] to the world.
fn mount_panels(world: &mut World, fonts: FontSource) -> Result {
    world.insert_non_send(Screens {
        panels: Panels::new(fonts)?,
        presenter: PertUiCpuPresenter::new(),
        texture: PertUiTexture::default(),
    });
    Ok(())
}

/// Gives the pointer to the panel under it, or lets it turn the cube.
fn touch(
    buttons: Res<ButtonInput<MouseButton>>,
    hud: Res<PertUiInputState>,
    window: Single<&Window, With<PrimaryWindow>>,
    eye: Single<(&Camera, &GlobalTransform), With<Eye>>,
    mut cube: ResMut<Cube>,
    mut hold: ResMut<Hold>,
    mut screens: NonSendMut<Screens>,
) -> Result {
    let (camera, eye) = *eye;
    let at = window.cursor_position();
    let ray = at.and_then(|at| camera.viewport_to_world(eye, at).ok());
    let panels = &mut screens.panels;
    let left = MouseButton::Left;

    match *hold {
        Hold::Panel(grip) => {
            if let Some(place) = ray.and_then(|ray| grip.follow(&ray)) {
                panels.point(grip.side, place, PointerKind::Move)?;
            }
        }
        Hold::Turning(from) => {
            if let Some(at) = at {
                cube.turned += (at - from) * DRAG;
                cube.turned.y = cube.turned.y.clamp(-1.0, 1.0);
                *hold = Hold::Turning(at);
            }
        }
        Hold::Nothing | Hold::Over(_) => {
            let ray = ray.filter(|_| !hud.wants_pointer());
            let hit = ray
                .and_then(|ray| into_cube(&ray, &cube.place))
                .and_then(|ray| cube.shape.strike(&ray));
            let pressed = buttons.just_pressed(left);
            if let Some(Hit {
                face: Face::Side(side),
                place,
            }) = hit
            {
                panels.point(side, place, PointerKind::Move)?;
                *hold = Hold::Over(side);
                if pressed {
                    panels.point(side, place, PointerKind::Press(PointerButton::Primary))?;
                    *hold = Hold::Panel(Grip::new(cube.shape, cube.place, side, place));
                }
            } else {
                if let Hold::Over(side) = *hold {
                    panels.point(side, Vec2::ZERO, PointerKind::Leave)?;
                }
                *hold = match at.filter(|_| pressed && !hud.wants_pointer()) {
                    Some(at) => Hold::Turning(at),
                    None => Hold::Nothing,
                };
            }
        }
    }
    if !buttons.pressed(left) {
        if let Hold::Panel(grip) = *hold {
            // At the last place the panels know of, if the pointer is gone.
            let place = ray.and_then(|ray| grip.follow(&ray));
            let place = place.unwrap_or(Vec2::splat(-1.0));
            let release = PointerKind::Release(PointerButton::Primary);
            panels.point(grip.side, place, release)?;
        }
        if matches!(*hold, Hold::Panel(_) | Hold::Turning(_)) {
            *hold = Hold::Nothing;
        }
    }
    Ok(())
}

/// Shows the cursor that belongs to what is below the pointer.
fn show_cursor(
    hold: Res<Hold>,
    hud: Res<PertUiInputState>,
    screens: NonSend<Screens>,
    window: Single<(Entity, Option<&CursorIcon>), With<PrimaryWindow>>,
    mut commands: Commands,
) {
    let (entity, shown_icon) = *window;
    let icon = match *hold {
        Hold::Panel(_) | Hold::Over(_) => {
            map_cursor_icon(screens.panels.host.runtime().cursor_icon())
        }
        Hold::Turning(_) => map_cursor_icon(pert_ui::CursorIcon::Grabbing),
        Hold::Nothing => map_cursor_icon(hud.cursor_icon()),
    };
    if shown_icon != Some(&CursorIcon::System(icon)) {
        commands.entity(entity).insert(CursorIcon::System(icon));
    }
}

fn zoom(
    wheel: Res<AccumulatedMouseScroll>,
    hud: Res<PertUiInputState>,
    mut eye: Single<&mut Transform, With<Eye>>,
) {
    if wheel.delta.y == 0.0 || hud.wants_pointer() {
        return;
    }
    let lines = match wheel.unit {
        bevy::input::mouse::MouseScrollUnit::Line => wheel.delta.y,
        bevy::input::mouse::MouseScrollUnit::Pixel => wheel.delta.y / 60.0,
    };
    let distance = eye.translation.length();
    let next = (distance * (-lines * 0.08).exp()).clamp(3.6, 9.0);
    eye.translation *= next / distance;
}

fn stop(
    keys: Res<ButtonInput<KeyCode>>,
    hud: Res<PertUiInputState>,
    screens: NonSend<Screens>,
) -> Result {
    if keys.just_pressed(KeyCode::Space) && !hud.wants_keyboard() {
        let spinning = &screens.panels.settings.spinning;
        spinning.set(!spinning.get()?)?;
    }
    Ok(())
}

impl Cube {
    /// Moves on by `seconds`. The cube waits for a pointer that is over a panel.
    fn advance(
        &mut self,
        settings: &Settings,
        hold: &Hold,
        seconds: f32,
    ) -> Result<(), RuntimeError> {
        let wanted = if matches!(hold, Hold::Nothing) {
            1.0
        } else {
            0.0
        };
        self.pace += (wanted - self.pace) * (1.0 - (-seconds * 9.0).exp());
        if (wanted - self.pace).abs() < 0.01 {
            self.pace = wanted;
        }
        let passed = seconds * self.pace;
        self.clock += passed;
        if settings.spinning.get()? {
            let way = if settings.reversed.get()? { -1.0 } else { 1.0 };
            self.turned.x += way * passed * settings.share(Setting::Speed)? * 1.6;
        }
        self.shape = settings.shape(self.clock * 3.0)?;
        let bounce = settings.share(Setting::Bounce)? * 0.7 * (self.clock * 3.2).sin().abs();
        let tilt = settings.get(Setting::Tilt)?.to_radians();
        self.place = Transform::from_xyz(0.0, bounce, 0.0).with_rotation(
            Quat::from_rotation_x(self.turned.y)
                * Quat::from_rotation_z(tilt)
                * Quat::from_rotation_y(self.turned.x),
        );
        Ok(())
    }
}

/// The color and surface of the body.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Look {
    hue: f32,
    strength: f32,
    glow: f32,
    metal: f32,
    shine: f32,
    glass: f32,
}

impl Look {
    fn new(settings: &Settings) -> Result<Self, RuntimeError> {
        Ok(Self {
            hue: settings.get(Setting::Hue)?,
            strength: settings.share(Setting::Strength)?,
            glow: settings.share(Setting::Glow)?,
            metal: settings.share(Setting::Metal)?,
            shine: settings.share(Setting::Shine)?,
            glass: settings.share(Setting::Glass)?,
        })
    }

    fn apply(self, material: &mut StandardMaterial) {
        let color = Color::hsl(self.hue, self.strength, 0.55);
        material.base_color = color.with_alpha(1.0 - self.glass * 0.85);
        material.emissive = color.to_linear() * (self.glow * 4.0);
        material.metallic = self.metal;
        material.perceptual_roughness = 1.0 - self.shine * 0.92;
        material.alpha_mode = if self.glass > 0.0 {
            AlphaMode::Blend
        } else {
            AlphaMode::Opaque
        };
    }
}

fn turn(
    time: Res<Time>,
    hold: Res<Hold>,
    screens: NonSend<Screens>,
    mut cube: ResMut<Cube>,
    mut parts: Query<&mut Transform, With<Part>>,
) -> Result {
    cube.advance(&screens.panels.settings, &hold, time.delta_secs())?;
    for mut place in &mut parts {
        *place = cube.place;
    }
    Ok(())
}

/// Builds the meshes and the material again when they have changed.
fn reshape(
    cube: Res<Cube>,
    screens: NonSend<Screens>,
    parts: Query<(&Part, &Mesh3d, &MeshMaterial3d<StandardMaterial>)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut shown: Local<Option<(Shape, Look)>>,
) -> Result {
    let look = Look::new(&screens.panels.settings)?;
    let mut shape = cube.shape;
    if shape.pulse == 0.0 {
        // Without waves the mesh does not depend on them.
        shape.phase = 0.0;
    }
    let before = shown.replace((shape, look));
    for (part, mesh, material) in &parts {
        if before.is_none_or(|(before, _)| before != shape)
            && let Some(mut mesh) = meshes.get_mut(&mesh.0)
        {
            *mesh = match part {
                Part::Body => shape.body(),
                Part::Screens => shape.screens(),
            };
        }
        if matches!(part, Part::Body)
            && before.is_none_or(|(_, before)| before != look)
            && let Some(mut material) = materials.get_mut(&material.0)
        {
            look.apply(&mut material);
        }
    }
    Ok(())
}

/// Lights the panels and the HUD in the color of the cube.
fn light(
    screens: NonSend<Screens>,
    hud: NonSend<PertUiHost>,
    mut shown: Local<Option<Light>>,
) -> Result {
    let light = screens.panels.settings.light()?;
    if shown.replace(light) != Some(light) {
        light.shine(screens.panels.host.runtime())?;
        light.shine(hud.runtime())?;
    }
    Ok(())
}

/// Draws the panels in their texture when they have changed.
fn draw_panels(
    mut screens: NonSendMut<Screens>,
    gpu: Option<ResMut<PertUiGpuPresenter>>,
    window: Single<&Window, With<PrimaryWindow>>,
    eye: Single<&Transform, With<Eye>>,
    parts: Query<(&Part, &MeshMaterial3d<StandardMaterial>)>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) -> Result {
    let Screens {
        panels,
        presenter,
        texture,
    } = &mut *screens;
    // About a pixel of the texture for each of the window, when a side is
    // nearest. The front of the cube is one closer than its middle.
    let height = window.physical_height() as f32;
    let seen = height / ((eye.translation.length() - 1.0) * (FIELD_OF_VIEW / 2.0).tan());
    let scale = (seen / PANEL * 2.0).round().clamp(2.0, 6.0) / 2.0;
    let side = (PANEL * scale) as u32;
    let host = &mut panels.host;
    host.sync_viewport(side * 4, side, f64::from(scale))?;
    host.tick_now()?;
    let Some(frame) = host.latest_frame() else {
        return Ok(());
    };
    let drawn = match gpu {
        Some(mut gpu) => gpu.sync_frame(frame, texture, &mut images),
        None => presenter.sync_frame(frame, texture, &mut images)?,
    };
    if !drawn {
        return Ok(());
    }
    for (part, material) in &parts {
        // Also when the image is the same, for its new pixels to be bound.
        if matches!(part, Part::Screens)
            && let Some(mut material) = materials.get_mut(&material.0)
        {
            material.base_color_texture = texture.image().cloned();
        }
    }
    Ok(())
}

#[derive(Resource)]
struct ScreenshotPath(PathBuf);

fn take_screenshot(
    mut commands: Commands,
    path: Res<ScreenshotPath>,
    time: Res<Time>,
    mut taken: Local<bool>,
) {
    if *taken || time.elapsed() < Duration::from_secs(3) {
        return;
    }
    *taken = true;
    commands
        .spawn(Screenshot::primary_window())
        .observe(save_to_disk(path.0.clone()))
        .observe(
            |_: On<ScreenshotCaptured>, mut exit: MessageWriter<AppExit>| {
                exit.write(AppExit::Success);
            },
        );
}
