//! A finger on the screen, as the pointer of the interface.

use crate::{
    SolidDiagnostics, SolidError, SolidPointer,
    input::{Eyes, Hud, claims},
};
use bevy_ecs::{
    entity::Entity,
    message::MessageReader,
    resource::Resource,
    system::{Res, ResMut},
};
use bevy_input::touch::{TouchInput, TouchPhase};
use bevy_shape::Ray3d;
use bevy_window::WindowFocused;
use pert_ui::{PointerButton, PointerKind};

/// The finger that points, which is the first on the screen. The interface has one
/// pointer, so the others are left to the application.
#[derive(Debug, Default, Resource)]
pub(crate) struct Finger {
    down: Option<Down>,
    /// Whose the finger was in this update, if there was one.
    pub(crate) owner: Option<Owner>,
}

impl Finger {
    /// Forgets it without a click.
    fn lift(&mut self, pointer: &mut SolidPointer) -> Result<(), SolidError> {
        self.owner = None;
        match self.down.take().map(|down| down.owner) {
            Some(Owner::Interface(_)) => pointer.leave(),
            Some(Owner::Application) | None => Ok(()),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Down {
    window: Entity,
    id: u64,
    owner: Owner,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Owner {
    /// The interface, with the last ray that hit its view.
    Interface(Ray3d),
    Application,
}

pub(crate) fn touch(
    eyes: Eyes,
    mut touches: MessageReader<TouchInput>,
    mut focus: MessageReader<WindowFocused>,
    mut pointer: SolidPointer,
    mut finger: ResMut<Finger>,
    hud: Res<Hud>,
    mut diagnostics: ResMut<SolidDiagnostics>,
) {
    finger.owner = finger.down.map(|down| down.owner);
    let result = follow(
        &eyes,
        (&mut touches, &mut focus),
        &mut pointer,
        &mut finger,
        *hud,
    );
    if let Err(error) = result {
        diagnostics.record(&error);
        touches.clear();
        focus.clear();
        finger.down = None;
    }
}

fn follow(
    eyes: &Eyes,
    (touches, focus): (
        &mut MessageReader<TouchInput>,
        &mut MessageReader<WindowFocused>,
    ),
    pointer: &mut SolidPointer,
    finger: &mut Finger,
    hud: Hud,
) -> Result<(), SolidError> {
    let ours = |window: Entity| eyes.all().any(|(eye, ..)| eye == window);
    // Its window or camera can go away while it is down, and a window without focus
    // may never report the end.
    let lost: Vec<Entity> = focus
        .read()
        .filter(|event| !event.focused)
        .map(|event| event.window)
        .collect();
    let gone = |down: &Down| !ours(down.window) || lost.contains(&down.window);
    if finger.down.as_ref().is_some_and(gone) {
        finger.lift(pointer)?;
    }
    for event in touches.read().filter(|event| ours(event.window)) {
        let same = |down: &Down| (down.window, down.id) == (event.window, event.id);
        if finger.down.is_some_and(|down| !same(&down)) {
            continue;
        }
        let ray = eyes.ray_at(event.window, event.position);
        let owner = match (event.phase, finger.down.map(|down| down.owner)) {
            (TouchPhase::Started, _) => {
                let covered = hud.wants_pointer && eyes.is_primary(event.window);
                let owner = match ray.filter(|_| !covered) {
                    Some(ray) if land(pointer, ray)? => Owner::Interface(ray),
                    _ => Owner::Application,
                };
                if owner == Owner::Application {
                    pointer.release_focus();
                }
                owner
            }
            // It was already down when the interface was shown.
            (_, None) => continue,
            (_, Some(Owner::Application)) => Owner::Application,
            (phase, Some(Owner::Interface(last))) => {
                // Beside the view, a drag stays where it was seen last.
                let ray = ray.unwrap_or(last);
                match phase {
                    TouchPhase::Started | TouchPhase::Moved => {
                        claims(pointer, ray, PointerKind::Move)?;
                    }
                    TouchPhase::Ended => {
                        claims(pointer, ray, PointerKind::Move)?;
                        claims(pointer, ray, PointerKind::Release(PointerButton::Primary))?;
                        pointer.leave()?;
                    }
                    TouchPhase::Canceled => pointer.leave()?,
                }
                Owner::Interface(ray)
            }
        };
        finger.owner = Some(owner);
        finger.down = match event.phase {
            TouchPhase::Started | TouchPhase::Moved => Some(Down {
                window: event.window,
                id: event.id,
                owner,
            }),
            TouchPhase::Ended | TouchPhase::Canceled => None,
        };
    }
    // The same for one that came just before.
    let late = |down: &Down| lost.contains(&down.window) && !eyes.is_focused(down.window);
    if finger.down.as_ref().is_some_and(late) {
        finger.lift(pointer)?;
    }
    Ok(())
}

/// Returns whether the interface took it. A finger that it did not take is gone
/// again, since it hovers over nothing.
fn land(pointer: &mut SolidPointer, ray: Ray3d) -> Result<bool, SolidError> {
    // The mouse lets go of what it holds.
    pointer.leave()?;
    claims(pointer, ray, PointerKind::Move)?;
    let taken = claims(pointer, ray, PointerKind::Press(PointerButton::Primary))?;
    if !taken {
        pointer.leave()?;
    }
    Ok(taken)
}
