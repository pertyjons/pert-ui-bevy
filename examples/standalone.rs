//! A standalone, reactive `pert-ui` application running inside Bevy.
//!
//! Run it with `cargo run --example standalone`. Set `PERT_UI_SCREENSHOT` to a
//! PNG path to save a screenshot after a few seconds and exit.

use bevy::{
    prelude::*,
    render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk},
    winit::WinitSettings,
};
use pert_ui::prelude::{
    Button, Column, Field, Form, IntoElement, Label, RuntimeError, ScrollArea, ScrollAxes, Spinner,
    TextArea, TextField, ThemeMode,
};
use pert_ui_bevy::{PertUiConfig, PertUiHost, PertUiPlugin};
use std::{path::PathBuf, time::Duration};

fn main() -> AppExit {
    app(PertUiConfig::new()).run()
}

/// Builds the example. `apps/web-demos` runs it in a browser with its own fonts.
pub(crate) fn app(config: PertUiConfig) -> App {
    let mut app = App::new();
    app.add_plugins((
        DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "pert-ui in Bevy".into(),
                resolution: (720, 560).into(),
                ..default()
            }),
            ..default()
        }),
        PertUiPlugin::with_config(config),
    ))
    .insert_resource(WinitSettings::desktop_app())
    .add_systems(Startup, (spawn_camera, mount_ui));
    if let Some(path) = std::env::var_os("PERT_UI_SCREENSHOT") {
        app.insert_resource(ScreenshotPath(path.into()))
            .add_systems(Update, take_screenshot);
    }
    app
}

/// Bevy presents a window only when a camera renders to it.
fn spawn_camera(mut commands: Commands) {
    commands.spawn(Camera2d);
}

fn mount_ui(mut host: NonSendMut<PertUiHost>) -> Result {
    build_ui(&mut host)?;
    Ok(())
}

fn build_ui(host: &mut PertUiHost) -> Result<(), pert_ui_bevy::PertUiBevyError> {
    let ui = host.runtime_mut();
    let theme = ui.theme();
    let name = ui.signal("Ada".to_owned());
    let city = ui.signal("Stockholm".to_owned());
    let notes = ui.signal("Several lines\nof editable text.".to_owned());
    let clicks = ui.signal("Not clicked yet".to_owned());

    let (reset_name, reset_city) = (name.clone(), city.clone());
    let reset = Button::new("Reset", move |_| {
        reset_name.set("Ada".to_owned())?;
        reset_city.set("Stockholm".to_owned())
    });

    let shown_clicks = clicks.clone();
    let count = std::cell::Cell::new(0_u32);
    let click = Button::new("Click me", move |_| {
        count.set(count.get() + 1);
        shown_clicks.set(format!("Clicked {} times", count.get()))
    });

    let switch_theme = Button::new("Switch theme", move |_| -> Result<(), RuntimeError> {
        let next = match theme.mode()? {
            ThemeMode::Dark => ThemeMode::Light,
            _ => ThemeMode::Dark,
        };
        theme.set_mode(next)?;
        Ok(())
    });

    let fields = Form::new([
        Field::new(TextField::new(&name).key("name"))
            .label("Name")
            .key("name-field"),
        Field::new(TextField::new(&city).key("city"))
            .label("City")
            .key("city-field"),
        Field::new(TextArea::new(&notes).key("notes"))
            .label("Notes")
            .key("notes-field"),
    ]);
    let mut rows = vec![
        Label::new("pert-ui hosted by Bevy").key("heading"),
        // Animates on its own, which shows that deadlines wake an idle app.
        Spinner::new(true).key("spinner"),
        fields.key("fields"),
        reset.key("reset"),
        click.key("click"),
        Label::new(clicks).key("clicks"),
        switch_theme.key("theme"),
    ];
    rows.extend(
        (1..=20).map(|row| Label::new(format!("Scrollable row {row}")).key(format!("row-{row}"))),
    );

    host.mount_tree(
        ScrollArea::new(Column::new(rows).key("content"))
            .axes(ScrollAxes::Both)
            .key("viewport"),
    )?;
    Ok(())
}

#[derive(Resource)]
struct ScreenshotPath(PathBuf);

fn take_screenshot(
    mut commands: Commands,
    path: Res<ScreenshotPath>,
    time: Res<Time>,
    mut taken: Local<bool>,
    mut updates: Local<u32>,
) {
    *updates += 1;
    if *taken || time.elapsed() < Duration::from_secs(3) {
        return;
    }
    *taken = true;
    info!("{} updates in {:?}", *updates, time.elapsed());
    commands
        .spawn(Screenshot::primary_window())
        .observe(save_to_disk(path.0.clone()))
        .observe(
            |_: On<ScreenshotCaptured>, mut exit: MessageWriter<AppExit>| {
                exit.write(AppExit::Success);
            },
        );
}
