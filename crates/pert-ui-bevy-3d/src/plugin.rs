//! The plugin and the order of its systems.

use crate::{SolidDiagnostics, SolidLayout, SolidStats, material, pointer, sync};
use bevy_app::{App, Plugin, PostUpdate};
use bevy_asset::AssetEventSystems;
use bevy_camera::visibility::VisibilitySystems;
use bevy_ecs::schedule::{IntoScheduleConfigs, SystemSet};
use bevy_transform::TransformSystems;
use bevy_window::RequestRedraw;

/// Ordered sets of [`PertUiSolidPlugin`], in `PostUpdate`.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, SystemSet)]
#[non_exhaustive]
pub enum SolidSystems {
    /// Updates the host and brings the entities in step with its scene.
    Sync,
    /// Moves buttons under the pointer.
    Move,
}

/// Shows the [`crate::SolidUi`] of the world under its [`crate::SolidCanvas`].
///
/// It adds no other plugins, and needs those that `DefaultPlugins` has for
/// meshes, `StandardMaterial`, images, transforms and visibility. The application
/// passes on the pointer with [`crate::SolidPointer`], and has its own camera and
/// lights.
#[derive(Clone, Copy, Debug, Default)]
pub struct PertUiSolidPlugin;

impl Plugin for PertUiSolidPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(material::plugin)
            .init_resource::<SolidLayout>()
            .init_resource::<SolidStats>()
            .init_resource::<SolidDiagnostics>()
            .init_resource::<sync::Shown>()
            // Headless apps lack the plugin that registers it.
            .add_message::<RequestRedraw>()
            .configure_sets(
                PostUpdate,
                (SolidSystems::Sync, SolidSystems::Move)
                    .chain()
                    .before(TransformSystems::Propagate)
                    .before(VisibilitySystems::CalculateBounds)
                    .before(VisibilitySystems::VisibilityPropagate)
                    .before(AssetEventSystems),
            )
            .add_systems(
                PostUpdate,
                (
                    sync::sync.in_set(SolidSystems::Sync),
                    pointer::lift.in_set(SolidSystems::Move),
                ),
            );
    }
}
