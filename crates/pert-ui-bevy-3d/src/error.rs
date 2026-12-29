//! Typed errors of the solid interface.

use thiserror::Error;

/// Why the interface could not be shown or used.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum SolidError {
    /// The host could not update or paint.
    #[error(transparent)]
    Host(#[from] pert_ui_bevy::PertUiBevyError),
    /// The runtime refused an event.
    #[error(transparent)]
    Runtime(#[from] pert_ui::RuntimeError),
    /// A vector path or a glow could not be covered.
    #[error(transparent)]
    Scene(#[from] pert_ui_scene::SceneError),
    /// An input method sent text that does not fit together.
    #[error(transparent)]
    Text(#[from] pert_ui::TextEditError),
    /// A glow could not be blurred.
    #[error(transparent)]
    Glow(#[from] pert_ui_scene::ShapePrepareError),
    /// A gradient could not be mixed.
    #[error(transparent)]
    Gradient(#[from] pert_ui_scene::GradientError),
    /// A ray gave a place that is not finite.
    #[error(transparent)]
    Geometry(#[from] pert_ui_scene::GeometryError),
}
