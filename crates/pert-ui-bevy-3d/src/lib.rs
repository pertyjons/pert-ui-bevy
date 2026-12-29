//! Experimental: a [`pert_ui`] interface as solid entities in a 3D Bevy scene.
//!
//! No picture of the interface is drawn. Each component becomes an entity below
//! its parent, and each drawing command becomes a mesh below its component. A
//! command lies on top of what it covers, so the drawing order becomes height.
//! The lights and cameras of the application do the rest.
//!
//! `pert-ui` still lays out the interface and decides what the pointer hits, in
//! two dimensions. A ray into the scene is taken back to that plane, through the
//! transform of the component it hits.
//!
//! ```no_run
//! use bevy::prelude::*;
//! use pert_ui::{FontSource, prelude::{Button, IntoElement}};
//! use pert_ui_bevy::PertUiHost;
//! use pert_ui_bevy_3d::{PertUiSolidPlugin, SolidCanvas, SolidUi};
//!
//! fn mount(world: &mut World) -> Result {
//!     let mut host = PertUiHost::new(FontSource::none());
//!     host.sync_viewport(640, 400, 2.0)?;
//!     host.mount_tree(Button::new("Launch", |_| Ok(())).key("launch"))?;
//!     world.insert_non_send(SolidUi::new(host));
//!     // One logical pixel is one unit, so shrink it to fit the scene.
//!     world.spawn((SolidCanvas, Transform::from_scale(Vec3::splat(0.01))));
//!     Ok(())
//! }
//!
//! App::new()
//!     .add_plugins((DefaultPlugins, PertUiSolidPlugin))
//!     .add_systems(Startup, mount)
//!     .run();
//! ```
//!
//! # Limits
//!
//! - Text, icons and vector paths are flat pictures, sharp up to the scale of the
//!   host's viewport.
//! - A rounded clip around several components is not applied, and external
//!   textures are not shown. [`SolidStats::unsupported`] counts both.
//! - Translucent surfaces need order-independent transparency on the camera, or
//!   Bevy can draw them in the wrong order. That excludes MSAA.
//! - The keyboard does not reach the interface.
//! - Animations and timers advance when Bevy updates. Nothing wakes a reactive app.
//!
//! See `plans/solid-3d-plan.md` for what is planned.

mod error;
mod form;
mod ink;
mod material;
mod plugin;
mod pointer;
mod stack;
mod sync;
#[cfg(test)]
mod tests;
mod tree;
mod ui;

pub use error::SolidError;
pub use plugin::{PertUiSolidPlugin, SolidSystems};
pub use pointer::SolidPointer;
pub use ui::{SolidCanvas, SolidDiagnostics, SolidLayout, SolidStats, SolidUi, SolidWidget};
