//! The panels of Farseed as solid entities, lit by the lights of the scene.
//!
//! ```text
//! cargo run -p pert-ui-bevy-3d --example farseed_3d               # the planet's page
//! cargo run -p pert-ui-bevy-3d --example farseed_3d -- --market   # another page
//! ```
//!
//! The other pages are `--bridge`, `--flight`, `--galaxy`, `--ship` and `--about`.
//! Views into the scene of `farseed`, such as the planet, are empty here.
//!
//! Use the panels as usual. Drag with the right button to turn them, hold Ctrl
//! and scroll to come closer, and hold E or Q to pull the layers apart or push
//! them together. R goes back to the start. Set `PERT_UI_SCREENSHOT` to a PNG
//! path to save a screenshot and exit; it also prints how long frames take.

#[expect(dead_code, reason = "the scenes of the example are not shown")]
mod farseed;

use bevy::{
    core_pipeline::{oit::OrderIndependentTransparencySettings, tonemapping::Tonemapping},
    input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit},
    prelude::*,
    render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk},
    time::Real,
    window::PrimaryWindow,
};
use farseed::{
    console::{Console, Page},
    survey::{Seed, Survey, WorldSettings},
    terrain::{Globe, Terrain},
    theme::Era,
};
use pert_ui::{FontSource, PointerButton, PointerKind, prelude::Point};
use pert_ui_bevy::PertUiHost;
use pert_ui_bevy_3d::{
    PertUiSolidPlugin, SolidCanvas, SolidDiagnostics, SolidLayout, SolidPointer, SolidStats,
    SolidUi,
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
    let mut app = App::new();
    app.add_plugins((
        DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Farseed in 3D".into(),
                resolution: (1600, 1000).into(),
                ..default()
            }),
            ..default()
        }),
        PertUiSolidPlugin,
    ))
    .insert_resource(ClearColor(Color::srgb(0.02, 0.025, 0.04)))
    .insert_resource(Opening(page))
    .add_systems(Startup, (spawn, mount))
    .add_systems(Update, (look, point, travel).chain());
    if let Some(path) = std::env::var_os("PERT_UI_SCREENSHOT") {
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
        Transform::from_xyz(-4.0, 6.0, 9.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    let orbit = Orbit::default();
    commands.spawn((
        Camera3d::default(),
        orbit.place(),
        orbit,
        AmbientLight {
            brightness: 700.0,
            ..default()
        },
        // Keeps the colors of the theme.
        Tonemapping::None,
        // Glass on glass comes in the right order, but it excludes MSAA.
        OrderIndependentTransparencySettings::default(),
        Msaa::Off,
    ));
}

/// Exclusive, because it adds non-send data to the world.
fn mount(world: &mut World) -> Result {
    let Opening(page) = *world.resource::<Opening>();
    // The console brings the only fonts.
    let mut host = PertUiHost::new(FontSource::none());
    let physical = SIZE * SHARPNESS;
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
    wheel: Res<AccumulatedMouseScroll>,
    time: Res<Time>,
    eye: Single<(&mut Orbit, &mut Transform)>,
    mut layout: ResMut<SolidLayout>,
) {
    let (mut orbit, mut transform) = eye.into_inner();
    let pull = f32::from(keys.pressed(KeyCode::KeyE)) - f32::from(keys.pressed(KeyCode::KeyQ));
    let mut spread = layout.spread() + pull * time.delta_secs() * MOST_SPREAD / 2.0;
    if buttons.pressed(MouseButton::Right) {
        orbit.yaw -= motion.delta.x * 0.005;
        orbit.pitch = (orbit.pitch + motion.delta.y * 0.005).clamp(-1.4, 1.4);
    }
    if keys.pressed(KeyCode::ControlLeft) {
        let step = wheel.delta.y.clamp(-3.0, 3.0) * 0.08;
        orbit.distance = (orbit.distance * (-step).exp()).clamp(2.0, 30.0);
    }
    if keys.just_pressed(KeyCode::KeyR) {
        *orbit = Orbit::default();
        spread = 0.0;
    }
    layout.set_if_neq(SolidLayout::default().with_spread(spread.min(MOST_SPREAD)));
    transform.set_if_neq(orbit.place());
}

fn point(
    window: Single<&Window, With<PrimaryWindow>>,
    eye: Single<(&Camera, &GlobalTransform), With<Orbit>>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    wheel: Res<AccumulatedMouseScroll>,
    mut pointer: SolidPointer,
) -> Result {
    let (camera, place) = *eye;
    let at = window.cursor_position();
    let Some(ray) = at.and_then(|at| camera.viewport_to_world(place, at).ok()) else {
        return Ok(pointer.leave()?);
    };
    pointer.dispatch(ray, PointerKind::Move)?;
    if buttons.just_pressed(MouseButton::Left) {
        pointer.dispatch(ray, PointerKind::Press(PointerButton::Primary))?;
    }
    if buttons.just_released(MouseButton::Left) {
        pointer.dispatch(ray, PointerKind::Release(PointerButton::Primary))?;
    }
    if wheel.delta.y != 0.0 && !keys.pressed(KeyCode::ControlLeft) {
        let step = match wheel.unit {
            MouseScrollUnit::Line => 40.0,
            MouseScrollUnit::Pixel => 1.0,
        };
        let down = Point::new(0.0, -wheel.delta.y * step)?;
        pointer.dispatch(ray, PointerKind::Scroll(down))?;
    }
    Ok(())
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
