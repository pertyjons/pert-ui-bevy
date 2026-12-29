//! Typed errors produced by the Bevy host and presentation bridge.

use thiserror::Error;

/// Error returned by `pert-ui-bevy` host operations.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum PertUiBevyError {
    /// The registry cannot issue another unique texture ID.
    #[error("external texture IDs exhausted")]
    TextureIdsExhausted,
    /// A texture was used after removal or never registered.
    #[error("unknown external texture {0:?}")]
    UnknownTexture(pert_ui::ExternalTextureId),
    /// A texture cannot be invalidated again.
    #[error("content revisions exhausted for {0:?}")]
    TextureRevisionExhausted(pert_ui::ExternalTextureId),
    /// A `pert-ui` runtime operation failed.
    #[error(transparent)]
    Runtime(#[from] pert_ui::RuntimeError),
    /// Composing the retained scene into a [`pert_ui_scene::DisplayList`] failed.
    #[error(transparent)]
    Draw(#[from] pert_ui::DrawError),
    /// Supplying a viewport or pointer coordinate failed validation.
    #[error(transparent)]
    Geometry(#[from] pert_ui_scene::GeometryError),
    /// Font loading or discovery failed during runtime startup.
    #[error(transparent)]
    Font(#[from] pert_ui::FontError),
    /// CPU rasterization of a [`pert_ui_scene::DisplayList`] failed.
    #[cfg(feature = "cpu")]
    #[error(transparent)]
    CpuRender(#[from] pert_ui::cpu::CpuRenderError),
    /// `Runtime::paint` kept returning `PendingUpdates` beyond [`crate::MAX_SETTLE_FLUSHES`].
    #[error("pert-ui scene did not settle after {flushes} bounded flushes")]
    UnsettledScene {
        /// Number of flushes attempted within the same frame.
        flushes: usize,
    },
    /// The thread that waits for deadlines could not start.
    #[error("cannot start the wake thread: {0}")]
    WakeThread(#[from] std::io::Error),
}
