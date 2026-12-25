//! Runs the examples of `pert-ui-bevy` in a browser.
//!
//! The demos are the desktop examples themselves, compiled from `examples/`.
//! This crate only supplies what a page has to: fonts, a canvas and a
//! continuous event loop.

#![cfg(target_arch = "wasm32")]

use bevy::{
    prelude::{App, Window},
    winit::WinitSettings,
};
use pert_ui::{FontData, FontSource};
use pert_ui_bevy::PertUiConfig;
use wasm_bindgen::prelude::{JsError, wasm_bindgen};

#[path = "../../../examples/cube/main.rs"]
mod cube;
#[path = "../../../examples/farseed/main.rs"]
#[expect(dead_code, reason = "`main` is the desktop entry point")]
mod farseed;
#[path = "../../../examples/hud_3d.rs"]
#[expect(dead_code, reason = "`main` is the desktop entry point")]
mod hud_3d;
#[path = "../../../examples/standalone.rs"]
#[expect(dead_code, reason = "`main` is the desktop entry point")]
mod standalone;

/// Starts the example `name` on the canvas matching the CSS selector `canvas`,
/// which is resized with its parent element.
///
/// `seed` is the star system `farseed` opens; the other examples ignore it.
///
/// Returns once the event loop has been handed to the browser. A page can start
/// one demo; load the page again for another.
///
/// # Errors
/// Fails if there is no such example or if a font cannot be read.
#[wasm_bindgen]
pub fn start(
    name: &str,
    canvas: String,
    sans: Vec<u8>,
    mono: Vec<u8>,
    seed: Option<u32>,
) -> Result<(), JsError> {
    let fonts = FontSource::fixed(FontData::from_owned(sans), FontData::from_owned(mono))?;
    let build: &dyn Fn(PertUiConfig) -> App = match name {
        "cube" => &|config| cube::app(config, fonts.clone()),
        "farseed" => &|config| farseed::app(config, seed),
        "hud_3d" => &hud_3d::app,
        "standalone" => &standalone::app,
        _ => return Err(JsError::new(&format!("there is no example named {name:?}"))),
    };
    let mut app = build(PertUiConfig::new().with_font_source(fonts.clone()));

    // Nothing wakes a reactive app for UI deadlines in a browser.
    app.insert_resource(WinitSettings::game());
    let world = app.world_mut();
    for mut window in world.query::<&mut Window>().iter_mut(world) {
        window.canvas = Some(canvas.clone());
        window.fit_canvas_to_parent = true;
    }
    app.run();
    Ok(())
}
