//! 2D Bevy 0.20 host and rendering plugin for [`pert_ui`].
//!
//! This crate drives the full `pert-ui` engine (`pert-ui-core`,
//! `pert-ui-runtime`, `pert-ui-widgets`, `pert-ui-scene`) through
//! [`pert_ui::host::HostIntegration`] while Bevy owns the application loop,
//! windows, and presentation.
//!
//! See `plans/bevy-0.20-plugin-plan.md` for the phased architecture and roadmap.

#[cfg(all(feature = "clipboard", not(target_arch = "wasm32")))]
mod clipboard;
mod config;
mod error;
mod external;
#[cfg(feature = "gpu")]
mod gpu;
mod host;
mod input;
mod plugin;
#[cfg(feature = "present")]
mod present;
mod render;
#[cfg(test)]
mod tests;
#[cfg(all(feature = "winit", not(target_arch = "wasm32")))]
mod wake;

pub use config::{BackgroundPolicy, PertUiConfig, UiRenderer};
pub use error::PertUiBevyError;
pub use external::{PertUiExternalTextures, TextureUpdate};
#[cfg(feature = "gpu")]
pub use gpu::PertUiGpuPresenter;
pub use host::{MAX_SETTLE_FLUSHES, PertUiHost};
pub use input::{PertUiInputState, map_cursor_icon};
pub use plugin::{PertUiDiagnostics, PertUiPlugin, PertUiSystems};
#[cfg(feature = "cpu")]
pub use render::PertUiCpuPresenter;
pub use render::{FrameRevision, PertUiFrame, PertUiLatestFrame, PertUiTexture};
#[cfg(all(feature = "winit", not(target_arch = "wasm32")))]
pub use wake::PertUiWaker;

#[cfg(any(
    feature = "present",
    all(
        feature = "gpu",
        any(
            target_os = "linux",
            target_os = "windows",
            target_os = "macos",
            target_arch = "wasm32"
        )
    )
))]
#[derive(bevy_ecs::schedule::SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct DrawExternalScenes;

// Compile-time guarantee that `DisplayList` and `PertUiFrame` can cross from
// Bevy's `MainWorld` into `RenderApp` during `ExtractSchedule`.
const _: fn() = || {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<pert_ui_scene::DisplayList>();
    assert_send_sync::<PertUiFrame>();
};
