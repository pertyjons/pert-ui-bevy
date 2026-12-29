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
//! use pert_ui_bevy_3d::{PertUiSolidPlugin, SolidCamera, SolidCanvas, SolidUi};
//!
//! fn mount(world: &mut World) -> Result {
//!     let mut host = PertUiHost::new(FontSource::none());
//!     host.sync_viewport(640, 400, 2.0)?;
//!     host.mount_tree(Button::new("Launch", |_| Ok(())).key("launch"))?;
//!     world.insert_non_send(SolidUi::new(host));
//!     // One logical pixel is one unit, so shrink it to fit the scene.
//!     world.spawn((SolidCanvas, Transform::from_scale(Vec3::splat(0.01))));
//!     // Its window gets a mouse and a keyboard that work the interface.
//!     let eye = Transform::from_xyz(3.2, -2.0, 6.0);
//!     world.spawn((SolidCamera, Camera3d::default(), eye));
//!     world.spawn((DirectionalLight::default(), eye));
//!     Ok(())
//! }
//!
//! App::new()
//!     .add_plugins((DefaultPlugins, PertUiSolidPlugin))
//!     .add_systems(Startup, mount)
//!     .run();
//! ```
//!
//! [`SolidUi::entity`] finds the entity of a component, to put meshes of the
//! application on it. Views into another scene work as in two dimensions, with
//! [`pert_ui_bevy::PertUiExternalTextures`]. For the desktop's clipboard, call
//! `pert_ui_bevy::PertUiHost::use_desktop_clipboard`.
//!
//! # Limits
//!
//! - Text, icons and vector paths are flat pictures, sharp up to the scale of the
//!   host's viewport. They are not lit.
//! - Translucent parts are drawn in the right order among themselves, from the
//!   front, but always after other translucent things in the scene. From behind,
//!   the order is wrong.
//! - A layer that is faded fades each thing in it, so what overlaps shows through.
//! - Dark shadows are left to the lights of the scene. Light ones glow.
//! - At most two rounded clips around a mesh. [`SolidStats::unsupported`] counts
//!   the others, and what else could not be shown.
//! - Bevy does not say what a key types without modifiers, so a shortcut on shifted
//!   punctuation is not recognized.
//! - Only the first finger on a touchscreen reaches the interface, as the pointer.
//!
//! See `plans/solid-3d-plan.md` for what is planned.

mod content;
mod error;
mod form;
mod glow;
mod ink;
mod input;
mod keyboard;
mod material;
mod plugin;
mod pointer;
mod stack;
mod sync;
#[cfg(test)]
mod tests;
mod touch;
mod tree;
mod ui;

pub use error::SolidError;
pub use input::{SolidCamera, SolidInputState};
pub use plugin::{PertUiSolidPlugin, SolidSystems};
pub use pointer::SolidPointer;
pub use ui::{SolidCanvas, SolidDiagnostics, SolidLayout, SolidStats, SolidUi, SolidWidget};
