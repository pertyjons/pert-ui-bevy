//! The panels of Farseed as solid entities, lit by the lights of the scene.
//!
//! ```text
//! cargo run -p pert-ui-bevy-3d --example farseed_3d               # the planet's page
//! cargo run -p pert-ui-bevy-3d --example farseed_3d -- --market   # another page
//! ```
//!
//! The other pages are `--bridge`, `--flight`, `--galaxy`, `--ship` and `--about`.
//! The planet is a mesh of the example on a component of the interface. The other
//! views into the scene of `farseed` are empty here.
//!
//! Use the panels as usual. Drag with the right button to turn them, hold W or S
//! to come closer or go away, and hold E or Q to pull the layers apart or push
//! them together. R goes back to the start. Set `PERT_UI_SCREENSHOT` to a PNG
//! path to save a screenshot and exit; it also prints how long frames take.

#[expect(dead_code, reason = "most scenes of the example are not shown")]
mod farseed;
mod planet;

use bevy::{
    core_pipeline::tonemapping::Tonemapping,
    input::mouse::AccumulatedMouseMotion,
    light::CascadeShadowConfigBuilder,
    prelude::*,
    render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk},
    time::Real,
    window::PresentMode,
};
use farseed::{
    console::{Console, Page},
    survey::{Seed, Survey, WorldSettings},
    terrain::{Globe, Terrain},
    theme::Era,
};
use pert_ui::FontSource;
use pert_ui_bevy::PertUiHost;
use pert_ui_bevy_3d::{
    PertUiSolidPlugin, SolidCamera, SolidCanvas, SolidDiagnostics, SolidInputState, SolidLayout,
    SolidStats, SolidUi,
};
use std::path::PathBuf;

/// Size of the interface in logical pixels.
const SIZE: UVec2 = UVec2::new(1280, 800);
/// Physical pixels for each logical one in text, which keeps it sharp up close.
const SHARPNESS: u32 = 2;
/// Size of a logical pixel in the scene.
const SCALE: f32 = 0.01;
/// The most that layers are pulled apart, in logical pixels.
const MOST_SPREAD: f32 = 30.0;

/// The page the demo starts on.
#[derive(Clone, Copy, Resource)]
struct Opening(Page);

/// Where the camera is, around the middle of the interface.
#[derive(Component)]
struct Orbit {
    yaw: f32,
    pitch: f32,
    distance: f32,
}

impl Default for Orbit {
    fn default() -> Self {
        Self {
            yaw: -0.38,
            pitch: 0.28,
            distance: 13.2,
        }
    }
}

impl Orbit {
    fn place(&self) -> Transform {
        let turn = Quat::from_rotation_y(self.yaw) * Quat::from_rotation_x(-self.pitch);
        Transform::from_translation(turn * Vec3::Z * self.distance).with_rotation(turn)
    }
}

fn main() -> Result<AppExit, String> {
    let mut page = Page::Planet;
    for argument in std::env::args().skip(1) {
        page = match argument.as_str() {
            "--bridge" => Page::Bridge,
            "--flight" => Page::Flight,
            "--galaxy" => Page::Galaxy,
            "--market" => Page::Market,
            "--ship" => Page::Ship,
            "--about" => Page::About,
            _ => return Err(format!("{argument}: there is no such page")),
        };
    }
    let screenshot = std::env::var_os("PERT_UI_SCREENSHOT");
    let mut app = App::new();
    app.add_plugins((
        DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Farseed in 3D".into(),
                resolution: (1600, 1000).into(),
                // Waiting for the screen would hide how long frames take.
                present_mode: if screenshot.is_some() {
                    PresentMode::AutoNoVsync
                } else {
                    PresentMode::AutoVsync
                },
                ..default()
            }),
            ..default()
        }),
        PertUiSolidPlugin,
    ))
    .insert_resource(ClearColor(Color::srgb(0.02, 0.025, 0.04)))
    .insert_resource(Opening(page))
    .init_resource::<planet::PlanetShown>()
    .add_systems(Startup, (spawn, mount))
    .add_systems(Update, (look, travel, planet::place, planet::turn).chain());
    if let Some(path) = screenshot {
        app.insert_resource(ScreenshotPath(path.into()))
            .add_systems(Update, take_screenshot);
    }
    Ok(app.run())
}

fn spawn(mut commands: Commands) {
    let corner = Vec2::new(-1.0, 1.0) * SIZE.as_vec2() / 2.0 * SCALE;
    commands.spawn((
        SolidCanvas,
        Transform::from_translation(corner.extend(0.0)).with_scale(Vec3::splat(SCALE)),
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: 9_000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        // One map over the interface is sharper than Bevy's four for a landscape,
        // and takes half as long.
        CascadeShadowConfigBuilder {
            num_cascades: 1,
            maximum_distance: 32.0,
            ..default()
        }
        .build(),
        Transform::from_xyz(-4.0, 6.0, 9.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    let orbit = Orbit::default();
    commands.spawn((
        Camera3d::default(),
        SolidCamera,
        orbit.place(),
        orbit,
        AmbientLight {
            brightness: 700.0,
            ..default()
        },
        // Keeps the colors of the theme.
        Tonemapping::None,
    ));
}

/// Exclusive, because it adds non-send data to the world.
fn mount(world: &mut World) -> Result {
    let Opening(page) = *world.resource::<Opening>();
    // The console brings the only fonts.
    let mut host = PertUiHost::new(FontSource::none());
    let physical = SIZE * SHARPNESS;
    #[cfg(all(feature = "clipboard", not(target_arch = "wasm32")))]
    host.use_desktop_clipboard()?;
    host.sync_viewport(physical.x, physical.y, f64::from(SHARPNESS))?;
    let console = Console::mount(&mut host, &Survey::new(Seed::HOME), Era::Survey, page)?;
    world.insert_non_send(SolidUi::new(host));
    world.insert_non_send(console);
    Ok(())
}

/// Fills in the panels for the system that was chosen and the dials.
fn travel(
    console: NonSend<Console>,
    mut globe: Local<Option<Globe>>,
    mut shown: Local<Option<(Seed, WorldSettings)>>,
) -> Result {
    let seed = Seed::try_from(console.seed.get()?)?;
    let survey = Survey::new(seed);
    if shown.is_some_and(|(before, _)| before != seed) {
        console.show(&survey)?;
        console.trader.update(|trader| trader.arrive(seed))?;
    }
    let settings = console.settings()?;
    if shown.replace((seed, settings)) != Some((seed, settings)) {
        let globe = match &mut *globe {
            Some(globe) => globe,
            none => none.insert(Globe::new(11)?),
        };
        let terrain = Terrain::new(&survey, settings);
        console.measure(&survey, &terrain, terrain.land_share(globe))?;
    }
    console.remember_page()?;
    Ok(())
}

fn look(
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    motion: Res<AccumulatedMouseMotion>,
    input: Res<SolidInputState>,
    time: Res<Time>,
    eye: Single<(&mut Orbit, &mut Transform)>,
    mut layout: ResMut<SolidLayout>,
) {
    let (mut orbit, mut transform) = eye.into_inner();
    // Letters that are typed into a field do not move the camera.
    let pressed = |key| f32::from(!input.text_input_active() && keys.pressed(key));
    let pull = pressed(KeyCode::KeyE) - pressed(KeyCode::KeyQ);
    let mut spread = layout.spread() + pull * time.delta_secs() * MOST_SPREAD / 2.0;
    if buttons.pressed(MouseButton::Right) {
        orbit.yaw -= motion.delta.x * 0.005;
        orbit.pitch = (orbit.pitch + motion.delta.y * 0.005).clamp(-1.4, 1.4);
    }
    let step = pressed(KeyCode::KeyS) - pressed(KeyCode::KeyW);
    if step != 0.0 {
        let closer = (step * time.delta_secs()).exp();
        orbit.distance = (orbit.distance * closer).clamp(2.0, 30.0);
    }
    if keys.just_pressed(KeyCode::KeyR) && !input.text_input_active() {
        *orbit = Orbit::default();
        spread = 0.0;
    }
    layout.set_if_neq(SolidLayout::default().with_spread(spread.min(MOST_SPREAD)));
    transform.set_if_neq(orbit.place());
}

#[derive(Resource)]
struct ScreenshotPath(PathBuf);

/// Frames that pipelines get to be ready in, and those that are timed after them.
const WARM_UP: u32 = 120;
const TIMED: u32 = 120;

fn take_screenshot(
    mut commands: Commands,
    path: Res<ScreenshotPath>,
    time: Res<Time<Real>>,
    stats: Res<SolidStats>,
    diagnostics: Res<SolidDiagnostics>,
    mut frame: Local<u32>,
    mut started: Local<f32>,
) {
    *frame += 1;
    if *frame == WARM_UP {
        *started = time.elapsed_secs();
    }
    if *frame != WARM_UP + TIMED {
        return;
    }
    let each = (time.elapsed_secs() - *started) * 1_000.0 / TIMED as f32;
    info!(
        "{each:.1} ms for each frame, {:?}, {:?}",
        *stats, *diagnostics
    );
    commands
        .spawn(Screenshot::primary_window())
        .observe(save_to_disk(path.0.clone()))
        .observe(
            |_: On<ScreenshotCaptured>, mut exit: MessageWriter<AppExit>| {
                exit.write(AppExit::Success);
            },
        );
}
