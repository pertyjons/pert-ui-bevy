//! A camera image in a rounded panel. Resize the window to resize the source.
//! Press Space to pause the camera and stop refreshing the static UI texture.

use bevy::{
    camera::{RenderTarget, visibility::RenderLayers},
    prelude::*,
    render::{
        render_resource::TextureFormat,
        view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk},
    },
};
use pert_ui::{self as ui, ExternalTextureAlpha, ExternalTextureId, ExternalTextureOptions};
use pert_ui_bevy::{PertUiConfig, PertUiExternalTextures, PertUiHost, PertUiPlugin, TextureUpdate};
use std::{path::PathBuf, time::Duration};

fn main() -> AppExit {
    app().run()
}

pub(crate) fn app() -> App {
    let mut app = App::new();
    app.add_plugins((
        DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Camera preview · Space to pause".into(),
                ..default()
            }),
            ..default()
        }),
        PertUiPlugin::with_config(PertUiConfig::new().with_font_source(ui::FontSource::none())),
    ))
    .add_systems(Startup, setup)
    .add_systems(Update, (animate, turn).chain());
    if let Some(path) = std::env::var_os("PERT_UI_SCREENSHOT") {
        app.insert_resource(ScreenshotPath(path.into()))
            .add_systems(Update, take_screenshot);
    }
    app
}

/// Fraction of the shorter window edge occupied by the panel.
const SHARE: f32 = 0.78;

struct Panel(ExternalTextureId);

impl ui::Component for Panel {
    fn update(&mut self, _: &mut ui::UpdateContext) -> Result<(), ui::RuntimeError> {
        Ok(())
    }

    fn paint(&self, p: &mut ui::Painter) -> Result<(), ui::DrawError> {
        let size = p.size();
        p.fill_rect(
            ui::Rect::from_size(size),
            ui::Color::from_srgb8(12, 18, 30, 255),
        );
        let side = size.width().min(size.height()) * SHARE;
        let x = (size.width() - side) * 0.5;
        let y = (size.height() - side) * 0.5;
        let rect = ui::Rect::new(x, y, side, side)?;
        p.with_shape_clip(rect, ui::Shape::rounded(ui::Length::from(32)), |p| {
            p.draw_external_texture(
                self.0,
                rect,
                ExternalTextureOptions::new().with_alpha(ExternalTextureAlpha::Opaque),
            );
        });
        // A foreground reticle demonstrates ordinary UI stacking over the camera.
        let ink = ui::Color::from_srgb8(148, 235, 233, 255);
        if side > 140.0 {
            for (dx, vertical) in [(26.0, 26.0), (side - 46.0, side - 28.0)] {
                for (dy, horizontal) in [(26.0, 26.0), (side - 46.0, side - 28.0)] {
                    p.fill_rect(ui::Rect::new(x + dx, y + horizontal, 20.0, 2.0)?, ink);
                    p.fill_rect(ui::Rect::new(x + vertical, y + dy, 2.0, 20.0)?, ink);
                }
            }
        }
        Ok(())
    }
}

#[derive(Resource)]
struct Preview {
    paused: bool,
    id: ExternalTextureId,
    target: Handle<Image>,
}

#[derive(Component)]
struct Model;

fn side(window: &Window) -> u32 {
    // Limit the preview to 2048 physical pixels per side on large displays.
    ((window.physical_size().min_element() as f32 * SHARE).round() as u32).clamp(1, 2048)
}

fn target(side: u32) -> Image {
    Image::new_target_texture(side, side, TextureFormat::Rgba8UnormSrgb, None)
}

fn setup(
    mut commands: Commands,
    window: Single<&Window>,
    mut images: ResMut<Assets<Image>>,
    mut registry: ResMut<PertUiExternalTextures>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut host: NonSendMut<PertUiHost>,
) -> Result {
    let target = images.add(target(side(&window)));
    let id = registry.register(target.clone(), TextureUpdate::EveryFrame)?;
    host.mount_tree(ui::Element::new("camera", Panel(id)))?;
    commands.insert_resource(Preview {
        paused: false,
        id,
        target: target.clone(),
    });
    commands.spawn(Camera2d);
    let layer = RenderLayers::layer(1);
    commands.spawn((
        Camera3d::default(),
        Camera {
            order: -1,
            clear_color: Color::srgb_u8(33, 52, 78).into(),
            ..default()
        },
        RenderTarget::Image(target.into()),
        Transform::from_xyz(3.1, 2.5, 4.6).looking_at(Vec3::ZERO, Vec3::Y),
        layer.clone(),
    ));
    commands.spawn((
        PointLight {
            intensity: 1_800_000.0,
            ..default()
        },
        Transform::from_xyz(3.0, 5.0, 4.0),
        layer.clone(),
    ));
    let tile = meshes.add(Cuboid::from_length(0.68));
    let glass = materials.add(StandardMaterial {
        base_color: Color::srgb_u8(49, 184, 179),
        metallic: 0.35,
        perceptual_roughness: 0.28,
        ..default()
    });
    let accent = materials.add(Color::srgb_u8(255, 131, 57));
    commands
        .spawn((Transform::default(), Visibility::default(), Model))
        .with_children(|parent| {
            for x in -1..=1 {
                for y in -1..=1 {
                    for z in -1..=1 {
                        let material = if x == 1 && y == 1 && z == 1 {
                            &accent
                        } else {
                            &glass
                        };
                        parent.spawn((
                            Mesh3d(tile.clone()),
                            MeshMaterial3d(material.clone()),
                            Transform::from_translation(IVec3::new(x, y, z).as_vec3() * 0.74),
                            layer.clone(),
                        ));
                    }
                }
            }
        });
    Ok(())
}

fn animate(
    mut preview: ResMut<Preview>,
    window: Single<&Window>,
    keys: Res<ButtonInput<KeyCode>>,

    mut camera: Single<&mut Camera, With<Camera3d>>,
    mut images: ResMut<Assets<Image>>,
    mut registry: ResMut<PertUiExternalTextures>,
) -> Result {
    let size = side(&window);
    let resize = images
        .get(&preview.target)
        .is_some_and(|image| image.width() != size);
    if resize && let Some(mut image) = images.get_mut(&preview.target) {
        *image = target(size);
    }
    if keys.just_pressed(KeyCode::Space) {
        preview.paused = !preview.paused;
        registry.set_update(
            preview.id,
            if !preview.paused {
                TextureUpdate::EveryFrame
            } else {
                TextureUpdate::OnRequest
            },
        )?;
    }
    // A replacement target needs its first frame even while paused.
    camera.is_active = resize || !preview.paused;
    Ok(())
}

fn turn(preview: Res<Preview>, time: Res<Time>, mut model: Single<&mut Transform, With<Model>>) {
    if !preview.paused {
        model.rotate_y(time.delta_secs() * 0.65);
    }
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
