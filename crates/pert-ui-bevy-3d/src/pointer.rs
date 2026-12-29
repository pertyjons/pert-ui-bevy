//! From a ray in the scene to a place in the interface.

use crate::{
    SolidCanvas, SolidError, SolidUi, SolidWidget,
    sync::{Rise, SolidPiece},
};
use bevy_camera::visibility::InheritedVisibility;
use bevy_ecs::{
    entity::Entity,
    hierarchy::ChildOf,
    message::MessageWriter,
    query::With,
    system::{NonSendMut, Query, Res, SystemParam},
};
use bevy_math::{StableInterpolate, Vec3};
use bevy_picking::mesh_picking::ray_cast::{MeshRayCast, MeshRayCastSettings, RayCastVisibility};
use bevy_shape::{InfinitePlane3d, Ray3d};
use bevy_time::{Real, Time};
use bevy_transform::components::{GlobalTransform, Transform};
use bevy_window::RequestRedraw;
use pert_ui::{
    Modifiers, PointerDispatch, PointerEvent, PointerKind, SemanticRole, host::HostIntegration,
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
    /// The last place on the interface.
    at: Point,
    /// Whether the pointer is there now.
    inside: bool,
    /// Counts only while the runtime says that it has a button.
    held: Option<Held>,
}

/// A drag goes on in the plane that it began in, also beside the interface.
#[derive(Clone, Copy, Debug)]
struct Held {
    parent: Entity,
    height: f32,
}

/// Passes the pointer on to the interface, from any system of the application.
///
/// A [`crate::SolidCamera`] does it for the mouse. This is for other pointers. Get
/// the ray from `Camera::viewport_to_world` or the pose of a controller. Send a
/// move every frame that the pointer, the camera or the interface has moved, and a
/// button or the wheel after a move to the same place.
#[derive(SystemParam)]
pub struct SolidPointer<'w, 's> {
    ui: Option<NonSendMut<'w, SolidUi>>,
    caster: MeshRayCast<'w, 's>,
    pieces: Query<'w, 's, &'static SolidPiece>,
    widgets: Query<'w, 's, (&'static mut SolidWidget, &'static ChildOf)>,
    places: Query<'w, 's, &'static GlobalTransform>,
    canvas: Query<'w, 's, (Entity, &'static InheritedVisibility), With<SolidCanvas>>,
}

impl std::fmt::Debug for SolidPointer<'_, '_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SolidPointer").finish_non_exhaustive()
    }
}

impl SolidPointer<'_, '_> {
    /// Sends `kind` to what `ray` hits first in the interface.
    ///
    /// Returns `None` if it goes beside the interface. The event is for the rest of
    /// the scene then, and also when [`PointerDispatch::claimed_by_ui`] is `false`,
    /// as in the gaps between panels whose parents have
    /// [`pert_ui::Element::with_pass_through`]. A press like that needs no release
    /// here. The interface does not know what
    /// else is in the way of the ray. While the interface holds a button it gets every event.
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
        if result.is_err() {
            self.cancel();
        }
        result
    }

    fn try_dispatch(
        &mut self,
        ray: Ray3d,
        kind: PointerKind,
    ) -> Result<Option<PointerDispatch>, SolidError> {
        let before = self.held();
        let hit = match before {
            // Without a plane to follow it on, the pointer stays where it was.
            Some(held) => Some(self.follow(held, ray)),
            None => self
                .strike(ray)
                .or_else(|| self.pass(ray))
                .map(|(parent, hit)| (Some(parent), Some(hit))),
        };
        let Some((parent, local)) = hit else {
            self.leave()?;
            return Ok(None);
        };

        let widget = parent.and_then(|parent| self.widgets.get(parent).ok());
        let widget = widget.map(|(widget, _)| widget.id);
        let Some(ui) = &mut self.ui else {
            return Ok(None);
        };
        let corner = widget.and_then(|id| ui.tree.get(id));
        let [x, y, ..] = corner.map_or([0.0; 4], |node| node.area);
        let at = match local {
            Some(local) => Point::new(x + local.x, y - local.y)?,
            None => ui.pointing.at,
        };
        if !matches!(kind, PointerKind::Move) {
            // Keeps the clock right, or two slow clicks look like a double-click.
            ui.host_mut().flush_now()?;
        }
        let event = PointerEvent::new(at, kind);
        let outcome = ui.host_mut().runtime_mut().dispatch_pointer(event)?;
        (ui.pointing.at, ui.pointing.inside) = (at, true);
        if let PointerKind::Press(button) = kind
            && !outcome.claimed_by_ui
        {
            // The runtime also counts buttons that nothing took, and this release
            // belongs to the rest of the scene.
            let release = PointerEvent::new(at, PointerKind::Release(button));
            ui.host_mut().runtime_mut().dispatch_pointer(release)?;
        }
        if let (PointerKind::Press(_), None, Some(local), Some(parent)) =
            (kind, before, local, parent)
        {
            let height = local.z;
            ui.pointing.held = Some(Held { parent, height });
        }
        // Forgets it if the interface has let go of the last button, or never
        // took one.
        let held = self.held();
        if let Some(ui) = &mut self.ui {
            ui.pointing.held = held;
        }
        let under = match (kind, held) {
            // A drag can end far from where it began.
            (PointerKind::Release(_), None) => self.strike(ray).map(|(parent, _)| parent),
            _ => parent,
        };
        self.lift(under, held.is_some());
        Ok(Some(outcome))
    }

    fn held(&self) -> Option<Held> {
        let ui = self.ui.as_ref()?;
        let state = ui.host().runtime().interaction_state();
        ui.pointing.held.filter(|_| state.pointer_buttons_claimed)
    }

    /// Lets go of every button without clicking.
    fn cancel(&mut self) {
        let Some(ui) = &mut self.ui else { return };
        ui.pointing.held = None;
        if let Err(error) = ui.host_mut().runtime_mut().cancel_input() {
            // The caller already gets the error that led here.
            bevy_log::error!("pert-ui-bevy-3d: cannot cancel the input: {error}");
        }
    }

    /// Whether the interface holds a button.
    pub(crate) fn is_held(&self) -> bool {
        self.held().is_some()
    }

    /// Says which modifiers are held, since the runtime forgets them.
    pub(crate) fn hold(&mut self, modifiers: Modifiers) -> Result<(), SolidError> {
        if let Some(ui) = &mut self.ui {
            ui.host_mut().runtime_mut().native_modifiers(modifiers)?;
        }
        Ok(())
    }

    /// Takes the keyboard from the interface after a press beside it.
    pub(crate) fn release_focus(&mut self) {
        if let Some(ui) = &mut self.ui {
            ui.host_mut().release_focus();
        }
    }

    /// Tells the interface that the pointer is gone, for example from the window.
    /// Does nothing if it was not there. A button that the interface holds is let go
    /// of without a click, so to follow a drag, keep sending rays instead.
    ///
    /// # Errors
    /// Returns what the runtime reports.
    pub fn leave(&mut self) -> Result<(), SolidError> {
        self.lift(None, false);
        if self.is_held() {
            self.cancel();
        }
        if let Some(ui) = &mut self.ui
            && std::mem::take(&mut ui.pointing.inside)
        {
            let event = PointerEvent::new(ui.pointing.at, PointerKind::Leave);
            ui.host_mut().runtime_mut().dispatch_pointer(event)?;
        }
        Ok(())
    }

    /// The nearest mesh, as its component and the place in the space of that.
    fn strike(&mut self, ray: Ray3d) -> Option<(Entity, Vec3)> {
        self.facing(ray)?;
        let pieces = &self.pieces;
        let solid = |piece: &SolidPiece| piece.rise == Rise::Surface;
        let filter = |entity| pieces.get(entity).is_ok_and(solid);
        // The first one can be a part that a clip hides.
        let settings = MeshRayCastSettings::default()
            .with_filter(&filter)
            .with_visibility(RayCastVisibility::Visible)
            .never_early_exit();
        let hits = self.caster.cast_ray(ray, &settings).iter();
        let hits: Vec<(Entity, Vec3)> = hits.map(|(piece, hit)| (*piece, hit.point)).collect();
        hits.into_iter().find_map(|(piece, point)| {
            let piece = self.pieces.get(piece).ok()?;
            let local = self.local_point(piece.parent, point)?;
            piece.shows(local).then_some((piece.parent, local))
        })
    }

    /// The canvas, and which way it faces if `ray` comes from the front. From behind
    /// there is nothing to use.
    fn facing(&self, ray: Ray3d) -> Option<(Entity, Vec3)> {
        let (canvas, visible) = self.canvas.single().ok()?;
        let facing = self.places.get(canvas).ok()?.rotation() * Vec3::Z;
        let front = visible.get() && ray.direction.dot(facing) < 0.0;
        front.then_some((canvas, facing))
    }

    /// The place on the canvas behind everything. A component without anything to
    /// see can be there, such as the frame around a view into the scene.
    fn pass(&self, ray: Ray3d) -> Option<(Entity, Vec3)> {
        let (canvas, facing) = self.facing(ray)?;
        let origin = self.places.get(canvas).ok()?.translation();
        let hit = ray.plane_intersection_point(origin, InfinitePlane3d::new(facing))?;
        let local = self.local_point(canvas, hit)?;
        let size = self.ui.as_ref()?.host().latest_frame()?.scene().viewport();
        let inside =
            (0.0..size.width()).contains(&local.x) && (0.0..size.height()).contains(&-local.y);
        inside.then_some((canvas, local))
    }

    /// Where `ray` meets the plane of a drag, in the space of a component.
    fn follow(&self, held: Held, ray: Ray3d) -> (Option<Entity>, Option<Vec3>) {
        // A component can go away while it is dragged.
        let mounted = self.widgets.contains(held.parent);
        let canvas = || self.canvas.single().ok().map(|(canvas, _)| canvas);
        let parent = if mounted { Some(held.parent) } else { canvas() };
        let meet = |parent: Entity| {
            let place = self.places.get(parent).ok()?;
            let plane = InfinitePlane3d::new(place.rotation() * Vec3::Z);
            let origin = place.transform_point(Vec3::Z * held.height);
            let hit = ray.plane_intersection_point(origin, plane)?;
            self.local_point(parent, hit)
        };
        (parent, parent.and_then(meet))
    }

    fn local_point(&self, parent: Entity, point: Vec3) -> Option<Vec3> {
        let place = self.places.get(parent).ok()?.affine();
        let local = place.inverse().transform_point3(point);
        local.is_finite().then_some(local)
    }

    /// Aims the button around `hit` at the pointer, or away from it while that is
    /// `down`, and all others at rest.
    fn lift(&mut self, hit: Option<Entity>, down: bool) {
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
