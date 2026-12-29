//! What an application sees of the solid interface.

use crate::{
    keyboard::Composition,
    pointer::Pointing,
    stack::{Area, Stack},
    tree::{ComponentId, Tree},
};
use bevy_camera::visibility::Visibility;
use bevy_ecs::{component::Component, entity::Entity, resource::Resource};
use bevy_math::Vec3;
use bevy_platform::collections::HashMap;
use bevy_transform::components::Transform;
use pert_ui::{SemanticRole, WidgetId};
use pert_ui_bevy::{PertUiBevyError, PertUiHost};
use std::sync::Arc;

/// The interface to show, as non-send data on Bevy's main thread.
///
/// It owns its host, so the window can have an ordinary interface from
/// `PertUiPlugin` at the same time. The viewport of the host decides the size of
/// the interface and how sharp its text is; set it with
/// [`PertUiHost::sync_viewport`].
///
/// [`crate::PertUiSolidPlugin`] updates the host. Do not call
/// [`PertUiHost::tick_at`] on it, since its clock is not the real one. It counts as
/// occluded while the canvas is hidden or missing.
#[derive(Debug)]
pub struct SolidUi {
    host: PertUiHost,
    pub(crate) tree: Tree,
    pub(crate) pointing: Pointing,
    /// Heights of what is shown.
    pub(crate) stack: Stack,
    pub(crate) entities: HashMap<ComponentId, Entity>,
    pub(crate) composing: Composition,
    /// Whether the host was last told that a window has the keyboard.
    pub(crate) focused: bool,
    /// Whether a window had a camera that works it.
    pub(crate) watched: bool,
    /// Whether the host was last told that nobody sees it.
    unseen: bool,
    /// Tells it from the others that an application may replace it with.
    identity: Arc<()>,
}

impl SolidUi {
    /// Shows what is mounted in `host`.
    #[must_use]
    pub fn new(host: PertUiHost) -> Self {
        Self {
            host,
            tree: Tree::default(),
            pointing: Pointing::default(),
            stack: Stack::default(),
            entities: HashMap::default(),
            composing: Composition::Idle,
            focused: true,
            watched: false,
            unseen: false,
            identity: Arc::new(()),
        }
    }

    /// The host of the interface.
    #[must_use]
    pub const fn host(&self) -> &PertUiHost {
        &self.host
    }

    /// The entity of a component, to put things of your own on it as children.
    /// `None` until it is shown, and while it has no size or is hidden.
    ///
    /// The upper left corner of the component is at the origin of the entity, and a
    /// logical pixel is one unit. [`Self::area`] says how large it is and how high
    /// its front is. The children are despawned with the component.
    #[must_use]
    pub fn entity(&self, component: &WidgetId) -> Option<Entity> {
        let id = self.host.runtime().inspection_id(component).ok()?;
        self.entities.get(&ComponentId::new(id)).copied()
    }

    /// How large a component is, and how high the highest thing in it is, in
    /// logical pixels. `None` when [`Self::entity`] is.
    #[must_use]
    pub fn area(&self, component: &WidgetId) -> Option<Vec3> {
        let id = self.host.runtime().inspection_id(component).ok()?;
        let area = self.tree.get(ComponentId::new(id))?.area;
        Some(Vec3::new(area[2], area[3], self.front(area)))
    }

    /// An interface that nobody sees neither animates nor has focus.
    pub(crate) fn set_unseen(&mut self, unseen: bool) -> Result<(), PertUiBevyError> {
        if self.unseen == unseen {
            return Ok(());
        }
        self.unseen = unseen;
        self.host.set_occluded(unseen)
    }

    pub(crate) const fn is_unseen(&self) -> bool {
        self.unseen
    }

    /// Forgets the entities, which are gone.
    pub(crate) fn forget(&mut self) {
        self.tree = Tree::default();
        self.stack = Stack::default();
        self.entities.clear();
    }

    pub(crate) const fn identity(&self) -> &Arc<()> {
        &self.identity
    }

    pub(crate) fn front(&self, area: Area) -> f32 {
        self.stack.below(&[area], 0.0).height
    }

    /// The host, to mount components and to change its viewport.
    #[must_use]
    pub const fn host_mut(&mut self) -> &mut PertUiHost {
        &mut self.host
    }
}

impl From<PertUiHost> for SolidUi {
    fn from(host: PertUiHost) -> Self {
        Self::new(host)
    }
}

/// Marks the entity that the interface is placed under.
///
/// The upper left corner of the interface is at its origin. A logical pixel is
/// one unit, x runs to the right, y up and z toward the viewer, so the interface
/// lies below the x axis. Nothing is shown while several entities are marked, or
/// none.
#[derive(Clone, Copy, Component, Debug, Default, Eq, PartialEq)]
#[require(Transform, Visibility)]
pub struct SolidCanvas;

/// A component of the interface, spawned by [`crate::PertUiSolidPlugin`].
///
/// The plugin owns its [`Transform`].
#[derive(Component, Debug)]
pub struct SolidWidget {
    pub(crate) id: ComponentId,
    pub(crate) role: Option<SemanticRole>,
    pub(crate) lift: f32,
    pub(crate) lift_target: f32,
}

impl SolidWidget {
    /// The [`pert_ui::ComponentInspection::id`] of the component.
    #[must_use]
    pub const fn inspection_id(&self) -> u64 {
        self.id.get()
    }

    /// What the component is to a person, if it says so.
    #[must_use]
    pub const fn role(&self) -> Option<SemanticRole> {
        self.role
    }
}

/// How the interface is built up in depth.
#[derive(Clone, Copy, Debug, Default, PartialEq, Resource)]
pub struct SolidLayout {
    spread: f32,
}

impl SolidLayout {
    /// Extra distance between things that lie on each other, in logical pixels.
    #[must_use]
    pub const fn spread(self) -> f32 {
        self.spread
    }

    /// Pulls the interface apart by `spread` logical pixels for each layer.
    /// A negative or non-finite number counts as 0.
    #[must_use]
    pub const fn with_spread(self, spread: f32) -> Self {
        Self {
            spread: if spread.is_finite() && spread > 0.0 {
                spread
            } else {
                0.0
            },
        }
    }
}

/// What the latest change of the scene took.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Resource)]
pub struct SolidStats {
    pub(crate) updates: u64,
    pub(crate) widgets: usize,
    pub(crate) pieces: usize,
    pub(crate) spawned: usize,
    pub(crate) reshaped: usize,
    pub(crate) moved: usize,
    pub(crate) removed: usize,
    pub(crate) unsupported: usize,
}

impl SolidStats {
    /// Times the entities have been brought in step with a scene. A static
    /// interface keeps the number.
    #[must_use]
    pub const fn updates(self) -> u64 {
        self.updates
    }

    /// Components with an entity.
    #[must_use]
    pub const fn widgets(self) -> usize {
        self.widgets
    }

    /// Meshes in the scene.
    #[must_use]
    pub const fn pieces(self) -> usize {
        self.pieces
    }

    /// Meshes that were new in the latest update.
    #[must_use]
    pub const fn spawned(self) -> usize {
        self.spawned
    }

    /// Meshes that got another shape or color in the latest update.
    #[must_use]
    pub const fn reshaped(self) -> usize {
        self.reshaped
    }

    /// Meshes that were only moved, or moved as well, in the latest update.
    #[must_use]
    pub const fn moved(self) -> usize {
        self.moved
    }

    /// Meshes that were removed in the latest update.
    #[must_use]
    pub const fn removed(self) -> usize {
        self.removed
    }

    /// Commands of the latest scene that are not shown, or not as they should be.
    #[must_use]
    pub const fn unsupported(self) -> usize {
        self.unsupported
    }
}

/// Errors of the systems, which never stop the application.
#[derive(Clone, Debug, Default, Resource)]
pub struct SolidDiagnostics {
    last_error: Option<String>,
    error_count: u64,
}

impl SolidDiagnostics {
    /// The latest error, if any.
    #[must_use]
    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    /// Errors since the start.
    #[must_use]
    pub const fn error_count(&self) -> u64 {
        self.error_count
    }

    pub(crate) fn record(&mut self, error: &dyn std::error::Error) {
        let message = error.to_string();
        bevy_log::error!("pert-ui-bevy-3d: {message}");
        self.last_error = Some(message);
        self.error_count = self.error_count.saturating_add(1);
    }
}
