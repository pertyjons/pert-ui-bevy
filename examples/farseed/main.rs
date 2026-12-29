//! Farseed: every number is a star system.
//!
//! A `pert-ui` instrument panel around a Bevy scene. The number of a system
//! decides everything about it, so the same number shows the same world to
//! everyone. The dials reshape the world while they are turned, and *1984*
//! switches the panels and the scene to a monochrome vector display.
//!
//! ```text
//! cargo run --example farseed                  # opens system 8795
//! cargo run --example farseed -- 1234          # opens another one
//! cargo run --example farseed -- 1234 --1984   # starts as a vector display
//! cargo run --example farseed -- --bridge      # starts on the bridge, with panels in the scene
//! cargo run --example farseed -- --flight      # starts at the helm of the ship
//! cargo run --example farseed -- --galaxy      # starts at the map of all systems
//! cargo run --example farseed -- --market      # starts among prices and cargo
//! cargo run --example farseed -- --ship        # starts at the drawing of the ship
//! cargo run --example farseed -- --about       # starts with the text about the demo
//! ```
//!
//! Drag the planet to orbit it and scroll to zoom, or focus it and use the arrow
//! and page keys. Set `PERT_UI_SCREENSHOT` to a PNG path to save a screenshot
//! and exit.

mod about;
mod atlas;
mod bridge;
mod cockpit;
mod console;
mod crawl;
mod deck;
mod flight;
mod galaxy;
mod instruments;
mod map;
mod market;
mod outfit;
mod scene;
mod ship;
mod survey;
mod terrain;
#[cfg(test)]
mod tests;
mod theme;
mod trade;
mod typefaces;

use bevy::{
    camera::CameraUpdateSystems,
    prelude::*,
    render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk},
};
use bridge::Bridge;
use console::{Console, Page};
use pert_ui::FontSource;
use pert_ui_bevy::{BackgroundPolicy, PertUiConfig, PertUiHost, PertUiPlugin, PertUiSystems};
use scene::{Displayed, Globes};
use std::{path::PathBuf, time::Duration};
use survey::{Seed, Survey};
use theme::Era;

/// The versions this very build was resolved to.
const LOCK: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.lock"));

/// How the demo starts.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Resource)]
struct Opening {
    seed: Seed,
    era: Era,
    page: Page,
}

fn main() -> Result<AppExit, String> {
    let (mut seed, mut era, mut page) = (Seed::HOME, Era::default(), Page::default());
    for argument in std::env::args().skip(1) {
        if argument == "--1984" {
            era = Era::Retro;
        } else if argument == "--bridge" {
            page = Page::Bridge;
        } else if argument == "--flight" {
            page = Page::Flight;
        } else if argument == "--galaxy" {
            page = Page::Galaxy;
        } else if argument == "--market" {
            page = Page::Market;
        } else if argument == "--ship" {
            page = Page::Ship;
        } else if argument == "--about" {
            page = Page::About;
        } else {
            seed = argument
                .parse::<i64>()
                .map_err(|error| format!("{argument}: {error}"))
                .and_then(|number| Seed::try_from(number).map_err(|error| error.to_string()))?;
        }
    }
    let mut app = app(Some(seed.get()));
    app.insert_resource(Opening { seed, era, page });
    Ok(app.run())
}

/// Builds the example. `apps/web-demos` runs it in a browser with the `seed` in
/// the address. A number that is not a system's opens the
/// usual one.
pub(crate) fn app(seed: Option<u32>) -> App {
    let opening = Opening {
        seed: seed
            .and_then(|number| Seed::try_from(i64::from(number)).ok())
            .unwrap_or(Seed::HOME),
        era: Era::default(),
        page: Page::default(),
    };
    let mut app = App::new();
    app.add_plugins((
        DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Farseed".into(),
                resolution: (1280, 800).into(),
                ..default()
            }),
            ..default()
        }),
        PertUiPlugin::with_config(
            PertUiConfig::new()
                // `typefaces` brings the only ones.
                .with_font_source(FontSource::none())
                .with_background(BackgroundPolicy::Transparent),
        ),
    ))
    .insert_resource(opening)
    .init_resource::<flight::Ship>()
    .add_systems(
        Startup,
        (
            (scene::spawn, flight::build).chain(),
            bridge::build,
            mount_console,
        ),
    )
    .add_systems(
        Update,
        (
            bridge::operate,
            scene::travel,
            scene::announce,
            scene::shape,
            scene::change_era,
            scene::turn,
            flight::fly,
            flight::moor,
            flight::rush,
            scene::look,
            bridge::aim,
            crawl::unroll,
            crawl::roll,
        )
            .chain(),
    )
    // Follows the window in the same frame as the panels do.
    .add_systems(
        PostUpdate,
        crawl::aim
            .after(PertUiSystems::Flush)
            .before(CameraUpdateSystems),
    );
    if let Some(path) = std::env::var_os("PERT_UI_SCREENSHOT") {
        app.insert_resource(ScreenshotPath(path.into()))
            .add_systems(Update, take_screenshot);
    }
    app
}

/// Exclusive, because it adds the non-send [`Console`] to the world.
fn mount_console(world: &mut World) -> Result {
    let Opening { seed, era, page } = *world.resource::<Opening>();
    let survey = Survey::new(seed);
    let console = Console::mount(&mut world.non_send_mut::<PertUiHost>(), &survey, era, page)?;
    let bridge = Bridge::new(console.line.clone(), FontSource::none())?;
    world.insert_non_send(bridge);
    world.insert_non_send(console);
    world.insert_resource(Displayed(survey));
    world.insert_resource(Globes::new()?);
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
