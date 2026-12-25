//! A transparent `pert-ui` HUD over a rotating 3D scene.
//!
//! Run it with `cargo run --example hud_3d`. Click the scene to recolor the
//! cube, and press Space to pause it. Both ignore input the HUD has claimed.
//!
//! The whole panel claims clicks, also between its controls. What fills the rest
//! of the window is marked as pass-through, so clicks there reach the scene, as
//! the click counter shows. Such a click also takes focus from the text field.
//!
//! Set `PERT_UI_SCREENSHOT` to a PNG path to save a screenshot and exit.

use bevy::{
    prelude::*,
    render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk},
};
use pert_ui::prelude::{
    Button, ColorRole, Column, Container, IntoElement, Label, Opacity, Row, RuntimeError, Signal,
    TextField, Toggle,
};
use pert_ui_bevy::{
    BackgroundPolicy, PertUiBevyError, PertUiConfig, PertUiHost, PertUiInputState, PertUiPlugin,
};
use std::{path::PathBuf, time::Duration};

const COLORS: [Color; 4] = [
    Color::srgb(0.9, 0.35, 0.2),
    Color::srgb(0.2, 0.6, 0.9),
    Color::srgb(0.3, 0.8, 0.4),
    Color::srgb(0.85, 0.7, 0.2),
];
const SPEED_STEP: f32 = 0.5;
const MAX_SPEED: f32 = 5.0;
const OPACITY: f32 = 0.8;
const OPACITY_STEP: f32 = 0.1;
/// Low enough to see through, high enough to find the buttons again.
const MIN_OPACITY: f32 = 0.3;

fn main() -> AppExit {
    app(PertUiConfig::new()).run()
}

/// Builds the example. `apps/web-demos` runs it in a browser with its own fonts.
pub(crate) fn app(config: PertUiConfig) -> App {
    let mut app = App::new();
    app.add_plugins((
        DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "pert-ui HUD over a 3D scene".into(),
                ..default()
            }),
            ..default()
        }),
        PertUiPlugin::with_config(config.with_background(BackgroundPolicy::Transparent)),
    ))
    .init_resource::<SceneClicks>()
    .add_systems(Startup, (spawn_scene, mount_hud))
    // Input has been offered to the HUD in `PreUpdate`, so its claims are known.
    .add_systems(Update, (click_scene, toggle_rotation, rotate_cube).chain());
    if let Some(path) = std::env::var_os("PERT_UI_SCREENSHOT") {
        app.insert_resource(ScreenshotPath(path.into()))
            .add_systems(Update, take_screenshot);
    }
    app
}

#[derive(Component)]
struct Cube;

#[derive(Default, Resource)]
struct SceneClicks(usize);

/// UI state shared with the game. Signals belong to the main thread, so this is
/// non-send data and not a resource.
struct Hud {
    rotating: Signal<bool>,
    speed: Signal<f32>,
    clicks: Signal<String>,
}

fn spawn_scene(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(-2.0, 2.5, 5.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        DirectionalLight::default(),
        Transform::from_xyz(3.0, 6.0, 4.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        Cube,
        Mesh3d(meshes.add(Cuboid::from_length(1.8))),
        MeshMaterial3d(materials.add(COLORS[0])),
    ));
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(12.0, 12.0))),
        MeshMaterial3d(materials.add(Color::srgb(0.25, 0.3, 0.35))),
        Transform::from_xyz(0.0, -1.4, 0.0),
    ));
}

/// Exclusive, because it adds the non-send [`Hud`] to the world.
fn mount_hud(world: &mut World) -> Result {
    let hud = build_hud(&mut world.non_send_mut::<PertUiHost>())?;
    world.insert_non_send(hud);
    Ok(())
}

fn build_hud(host: &mut PertUiHost) -> Result<Hud, PertUiBevyError> {
    let ui = host.runtime_mut();
    let rotating = ui.signal(true);
    let speed = ui.signal(1.0_f32);
    let shown_speed = ui.signal(speed_text(1.0));
    let clicks = ui.signal(clicks_text(0));
    let note = ui.signal("Type here; Space stays in the field".to_owned());

    let speed_button = |label: &str, change: f32| {
        let (speed, shown) = (speed.clone(), shown_speed.clone());
        Button::new(label, move |_| {
            let next = (speed.get()? + change).clamp(0.0, MAX_SPEED);
            speed.set(next)?;
            shown.set(speed_text(next))
        })
    };
    let speed_row = Row::new([
        speed_button("Slower", -SPEED_STEP).key("slower"),
        speed_button("Faster", SPEED_STEP).key("faster"),
        Label::new(shown_speed.clone()).key("speed"),
    ])
    .gap(8);
    let opacity = ui.signal(Opacity::new(OPACITY).map_err(RuntimeError::from)?);
    let opacity_button = |label: &str, change: f32| {
        let opacity = opacity.clone();
        Button::new(label, move |_| {
            let next = (opacity.get()?.get() + change).clamp(MIN_OPACITY, 1.0);
            opacity.set(Opacity::new(next)?)
        })
    };
    let opacity_row = Row::new([
        opacity_button("Fainter", -OPACITY_STEP).key("fainter"),
        opacity_button("Clearer", OPACITY_STEP).key("clearer"),
    ])
    .gap(8);
    let panel = Container::new(
        Column::new([
            Label::new("HUD drawn by pert-ui").key("heading"),
            Toggle::new(rotating.clone(), "Rotate (Space)").key("rotating"),
            speed_row.key("speed-row"),
            opacity_row.key("opacity-row"),
            TextField::new(&note).key("note"),
            Label::new(clicks.clone()).key("clicks"),
        ])
        .gap(8)
        .key("content"),
    )
    .background_role(ColorRole::Surface)
    .border_role(ColorRole::PanelBorder)
    .padding(12)
    // Fades the panel and everything in it as one image.
    .opacity_signal(opacity.read_only());

    // The column leaves the rest of the window empty. It is there all the same, so
    // it and the page must let the pointer through to the scene.
    let hud = Column::new([panel.key("panel")]).key("hud");
    let page = Container::page(hud.with_pass_through(true)).key("root");
    host.mount_tree(page.with_pass_through(true))?;
    Ok(Hud {
        rotating,
        speed,
        clicks,
    })
}

fn speed_text(speed: f32) -> String {
    format!("Speed {speed:.1}")
}

fn clicks_text(clicks: usize) -> String {
    format!("Scene clicks: {clicks}")
}

fn click_scene(
    buttons: Res<ButtonInput<MouseButton>>,
    ui_input: Res<PertUiInputState>,
    hud: NonSend<Hud>,
    mut clicks: ResMut<SceneClicks>,
    cube: Single<&MeshMaterial3d<StandardMaterial>, With<Cube>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) -> Result {
    if !buttons.just_pressed(MouseButton::Left) || ui_input.wants_pointer() {
        return Ok(());
    }
    clicks.0 += 1;
    hud.clicks.set(clicks_text(clicks.0))?;
    if let Some(mut material) = materials.get_mut(&cube.0) {
        material.base_color = COLORS[clicks.0 % COLORS.len()];
    }
    Ok(())
}

fn toggle_rotation(
    keys: Res<ButtonInput<KeyCode>>,
    ui_input: Res<PertUiInputState>,
    hud: NonSend<Hud>,
) -> Result {
    if keys.just_pressed(KeyCode::Space) && !ui_input.wants_keyboard() {
        hud.rotating.set(!hud.rotating.get()?)?;
    }
    Ok(())
}

fn rotate_cube(
    time: Res<Time>,
    hud: NonSend<Hud>,
    mut cube: Single<&mut Transform, With<Cube>>,
) -> Result {
    if hud.rotating.get()? {
        cube.rotate_y(hud.speed.get()? * time.delta_secs());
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
