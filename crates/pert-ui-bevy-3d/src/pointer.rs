//! From a ray in the scene to a place in the interface.

use crate::{SolidError, SolidUi, SolidWidget, sync::SolidPiece};
use bevy_ecs::{
    entity::Entity,
    hierarchy::ChildOf,
    message::MessageWriter,
    system::{NonSendMut, Query, Res, SystemParam},
};
use bevy_math::{StableInterpolate, Vec3};
use bevy_picking::mesh_picking::ray_cast::{MeshRayCast, MeshRayCastSettings, RayCastVisibility};
use bevy_shape::{InfinitePlane3d, Ray3d};
use bevy_time::{Real, Time};
use bevy_transform::components::{GlobalTransform, Transform};
use bevy_window::RequestRedraw;
use pert_ui::{
    PointerButton, PointerDispatch, PointerEvent, PointerKind, SemanticRole, host::HostIntegration,
};
use pert_ui_scene::Point;

/// How far a button rises toward the pointer, in logical pixels.
const RISE: f32 = 6.0;
/// How far it sinks when it is pressed.
const SINK: f32 = -4.0;
/// How fast it gets there. Higher is faster.
const HASTE: f32 = 18.0;
/// Closer than this it has arrived.
const NEAR: f32 = 0.01;

/// What the pointer does between events.
#[derive(Debug, Default)]
pub(crate) struct Pointing {
    /// The last place, while the pointer is on the interface.
    at: Option<Point>,
    held: Option<Held>,
}

/// A drag goes on in the plane that it began in, also beside the interface.
#[derive(Clone, Copy, Debug)]
struct Held {
    button: PointerButton,
    parent: Entity,
    height: f32,
}

/// Passes the pointer on to the interface, from any system of the application.
///
/// Get the ray from `Camera::viewport_to_world`. Send a move every frame that the
/// pointer, the camera or the interface has moved, and a button or the wheel
/// after a move to the same place.
#[derive(SystemParam)]
pub struct SolidPointer<'w, 's> {
    ui: Option<NonSendMut<'w, SolidUi>>,
    caster: MeshRayCast<'w, 's>,
    pieces: Query<'w, 's, &'static SolidPiece>,
    widgets: Query<'w, 's, (&'static mut SolidWidget, &'static ChildOf)>,
    places: Query<'w, 's, &'static GlobalTransform>,
}

impl std::fmt::Debug for SolidPointer<'_, '_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SolidPointer").finish_non_exhaustive()
    }
}

impl SolidPointer<'_, '_> {
    /// Sends `kind` to what `ray` hits first in the interface.
    ///
    /// Returns `None` if it hits nothing there, and then the event is for the
    /// rest of the scene. The interface does not know what else is in the way of
    /// the ray. While the interface holds a button it gets every event.
    ///
    /// Meshes can be hit from the first frame after they are shown.
    ///
    /// # Errors
    /// Returns what the runtime reports, and [`SolidError::Geometry`] for a ray
    /// that is not finite. After an error no button is held.
    pub fn dispatch(
        &mut self,
        ray: Ray3d,
        kind: PointerKind,
    ) -> Result<Option<PointerDispatch>, SolidError> {
        let result = self.try_dispatch(ray, kind);
        if result.is_err()
            && let Some(ui) = &mut self.ui
        {
            ui.pointing.held = None;
        }
        result
    }

    fn try_dispatch(
        &mut self,
        ray: Ray3d,
        kind: PointerKind,
    ) -> Result<Option<PointerDispatch>, SolidError> {
        let Some(held) = self.ui.as_ref().map(|ui| ui.pointing.held) else {
            return Ok(None);
        };
        let hit = match held {
            // Without a plane to follow it on, the pointer stays where it was.
            Some(held) => Some((held.parent, self.follow(held, ray))),
            None => self.strike(ray).map(|(parent, hit)| (parent, Some(hit))),
        };
        let Some((parent, local)) = hit else {
            self.leave()?;
            return Ok(None);
        };
        self.lift(Some(parent), kind);

        let widget = self.widgets.get(parent).ok().map(|(widget, _)| widget.id);
        let Some(ui) = &mut self.ui else {
            return Ok(None);
        };
        let corner = widget.and_then(|id| ui.tree.get(id));
        let [x, y, ..] = corner.map_or([0.0; 4], |node| node.area);
        let at = match (local, ui.pointing.at) {
            (Some(local), _) => Point::new(x + local.x, y - local.y)?,
            (None, Some(last)) => last,
            (None, None) => return Ok(None),
        };
        if !matches!(kind, PointerKind::Move) {
            // Keeps the clock right, or two slow clicks look like a double-click.
            ui.host_mut().tick_now()?;
        }
        let event = PointerEvent::new(at, kind);
        let outcome = ui.host_mut().runtime_mut().dispatch_pointer(event)?;
        ui.pointing.at = Some(at);
        match (kind, held, local) {
            (PointerKind::Press(button), None, Some(local)) if outcome.claimed_by_ui => {
                ui.pointing.held = Some(Held {
                    button,
                    parent,
                    height: local.z,
                });
            }
            (PointerKind::Release(button), Some(held), _) if held.button == button => {
                ui.pointing.held = None;
            }
            _ => {}
        }
        Ok(Some(outcome))
    }

    /// Tells the interface that the pointer is gone, for example from the window.
    /// Does nothing if it was not there.
    ///
    /// # Errors
    /// Returns what the runtime reports.
    pub fn leave(&mut self) -> Result<(), SolidError> {
        self.lift(None, PointerKind::Leave);
        if let Some(ui) = &mut self.ui
            && let Some(at) = ui.pointing.at.take()
        {
            let event = PointerEvent::new(at, PointerKind::Leave);
            ui.host_mut().runtime_mut().dispatch_pointer(event)?;
        }
        Ok(())
    }

    /// The nearest mesh, as its component and the place in the space of that.
    fn strike(&mut self, ray: Ray3d) -> Option<(Entity, Vec3)> {
        let pieces = &self.pieces;
        let filter = |entity| pieces.contains(entity);
        let settings = MeshRayCastSettings::default()
            .with_filter(&filter)
            .with_visibility(RayCastVisibility::Visible);
        let (piece, hit) = self.caster.cast_ray(ray, &settings).first()?;
        let (parent, point) = (pieces.get(*piece).ok()?.parent, hit.point);
        Some((parent, self.local_point(parent, point)?))
    }

    fn follow(&self, held: Held, ray: Ray3d) -> Option<Vec3> {
        let place = self.places.get(held.parent).ok()?;
        let plane = InfinitePlane3d::new(place.rotation() * Vec3::Z);
        let origin = place.transform_point(Vec3::Z * held.height);
        let hit = ray.plane_intersection_point(origin, plane)?;
        self.local_point(held.parent, hit)
    }

    fn local_point(&self, parent: Entity, point: Vec3) -> Option<Vec3> {
        let place = self.places.get(parent).ok()?.affine();
        let local = place.inverse().transform_point3(point);
        local.is_finite().then_some(local)
    }

    /// Aims the button around `hit` at the pointer, and all others at rest.
    fn lift(&mut self, hit: Option<Entity>, kind: PointerKind) {
        let mut around = hit;
        while let Some(entity) = around {
            let Ok((widget, outer)) = self.widgets.get(entity) else {
                around = None;
                break;
            };
            if widget.role == Some(SemanticRole::Button) {
                break;
            }
            around = Some(outer.parent());
        }
        let held = self.ui.as_ref().and_then(|ui| ui.pointing.held);
        let down = match kind {
            PointerKind::Press(_) => true,
            PointerKind::Release(_) => false,
            _ => held.is_some(),
        };
        for (mut widget, _) in &mut self.widgets {
            if widget.lift_target != 0.0 {
                widget.lift_target = 0.0;
            }
        }
        if let Some((mut widget, _)) = around.and_then(|entity| self.widgets.get_mut(entity).ok()) {
            widget.lift_target = if down { SINK } else { RISE };
        }
    }
}

/// Moves buttons toward where the pointer wants them. Nothing is painted for it.
pub(crate) fn lift(
    time: Option<Res<Time<Real>>>,
    mut widgets: Query<(&mut SolidWidget, &mut Transform)>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let Some(time) = time else { return };
    let mut moving = false;
    for (mut widget, mut transform) in &mut widgets {
        let target = widget.lift_target;
        if widget.lift == target {
            continue;
        }
        let mut lift = widget.lift;
        lift.smooth_nudge(&target, HASTE, time.delta_secs());
        if (lift - target).abs() < NEAR {
            lift = target;
        }
        widget.lift = lift;
        transform.translation.z = lift;
        moving = true;
    }
    if moving {
        redraw.write(RequestRedraw);
    }
}
