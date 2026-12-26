//! Runs the examples of `pert-ui-bevy` in a browser.
//!
//! The demos are the desktop examples themselves, compiled from `examples/`.
//! This crate only supplies what a page has to: a canvas and a continuous
//! event loop.

#![cfg(target_arch = "wasm32")]

use bevy::{prelude::Window, winit::WinitSettings};
use wasm_bindgen::prelude::{JsError, wasm_bindgen};

#[path = "../../../examples/cube/main.rs"]
#[expect(dead_code, reason = "`main` is the desktop entry point")]
mod cube;
#[path = "../../../examples/farseed/main.rs"]
#[expect(dead_code, reason = "`main` is the desktop entry point")]
mod farseed;

#[path = "../../../examples/preview/main.rs"]
#[expect(dead_code, reason = "`main` is the desktop entry point")]
mod preview;

/// Starts the example `name` on the canvas matching the CSS selector `canvas`,
/// which is resized with its parent element.
///
/// `seed` is the star system `farseed` opens; the other examples ignore it.
///
/// Returns once the event loop has been handed to the browser. A page can start
/// one demo; load the page again for another.
///
/// # Errors
/// Fails if there is no such example.
#[wasm_bindgen]
pub fn start(name: &str, canvas: String, seed: Option<u32>) -> Result<(), JsError> {
    let mut app = match name {
        "cube" => cube::app(),
        "preview" => preview::app(),
        "farseed" => farseed::app(seed),
        _ => return Err(JsError::new(&format!("there is no example named {name:?}"))),
    };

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
