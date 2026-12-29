//! The mouse of a window, through a camera that sees the interface.

use crate::{SolidCanvas, SolidDiagnostics, SolidError, SolidPointer, SolidStats, SolidUi};
use bevy_camera::{Camera, NormalizedRenderTarget, RenderTarget};
use bevy_ecs::{
    change_detection::{DetectChanges, DetectChangesMut},
    component::Component,
    entity::{ContainsEntity, Entity},
    message::{MessageReader, MessageWriter},
    query::With,
    resource::Resource,
    system::{Commands, Local, NonSendMut, Query, Res, ResMut, Single, SystemParam},
    world::{EntityWorldMut, Ref},
};
use bevy_input::{
    ButtonState,
    mouse::{MouseButton, MouseButtonInput, MouseScrollUnit, MouseWheel},
};
use bevy_math::Vec2;
use bevy_shape::Ray3d;
use bevy_transform::components::GlobalTransform;
use bevy_window::{CursorIcon, PrimaryWindow, RequestRedraw, SystemCursorIcon, Window};
use pert_ui::{PointerButton, PointerKind, host::HostIntegration};
use pert_ui_bevy::{PertUiInputState, map_cursor_icon};
use pert_ui_scene::Point;

/// Logical pixels for each line of a wheel.
const LINE: f32 = 32.0;

/// Marks a camera whose window works the interface.
///
/// The mouse, the wheel, the keyboard and the input method of the window then
/// reach the [`SolidUi`], and it decides the mouse cursor. Without such a camera
/// the application passes on a pointer of its own with [`SolidPointer`], for
/// example from a controller. Only the first one that sees the mouse is used.
///
/// The ordinary interface of `PertUiPlugin` lies over the window, so what it wants
/// does not reach this one.
///
/// Read [`SolidInputState`] before the rest of the application uses the input.
#[derive(Clone, Copy, Component, Debug, Default, Eq, PartialEq)]
pub struct SolidCamera;

/// What input belongs to the interface, when a [`SolidCamera`] sees it.
///
/// It is up to date from `Update` on.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Resource)]
pub struct SolidInputState {
    pub(crate) wants_pointer: bool,
    pub(crate) wants_keyboard: bool,
    pub(crate) text_input_active: bool,
}

impl SolidInputState {
    /// Whether the mouse is on the interface or is held by it. A button that was
    /// pressed beside the interface belongs to the application until it is
    /// released.
    #[must_use]
    pub const fn wants_pointer(self) -> bool {
        self.wants_pointer
    }

    /// Whether a component has the keyboard or used a key in this update.
    #[must_use]
    pub const fn wants_keyboard(self) -> bool {
        self.wants_keyboard
    }

    /// Whether a component takes text.
    #[must_use]
    pub const fn text_input_active(self) -> bool {
        self.text_input_active
    }
}

/// What the ordinary interface of `PertUiPlugin` wants, if there is one.
#[derive(Clone, Copy, Debug, Default, Resource)]
pub(crate) struct Hud {
    pub(crate) wants_pointer: bool,
    pub(crate) wants_keyboard: bool,
}

pub(crate) fn ask_hud(state: Option<Res<PertUiInputState>>, mut hud: ResMut<Hud>) {
    if let Some(state) = state {
        *hud = Hud {
            wants_pointer: state.wants_pointer(),
            wants_keyboard: state.wants_keyboard(),
        };
    }
}

/// The windows and the cameras that see the interface through them.
#[derive(SystemParam)]
pub(crate) struct Eyes<'w, 's> {
    windows: Query<'w, 's, (Entity, &'static Window)>,
    primary: Query<'w, 's, Entity, With<PrimaryWindow>>,
    cameras: Query<
        'w,
        's,
        (
            &'static Camera,
            &'static RenderTarget,
            &'static GlobalTransform,
        ),
        With<SolidCamera>,
    >,
}

/// A camera and its window.
pub(crate) type Eye<'a> = (Entity, &'a Window, &'a Camera, &'a GlobalTransform);

impl Eyes<'_, '_> {
    pub(crate) fn all(&self) -> impl Iterator<Item = Eye<'_>> {
        let primary = self.primary.iter().next();
        self.cameras
            .iter()
            .filter_map(move |(camera, target, place)| {
                let NormalizedRenderTarget::Window(window) = target.normalize(primary)? else {
                    return None;
                };
                let (window, seen) = self.windows.get(window.entity()).ok()?;
                camera.is_active.then_some((window, seen, camera, place))
            })
    }

    /// The window with the mouse in the view of a camera, and the ray there.
    fn ray(&self) -> Option<(Entity, Ray3d)> {
        self.all().find_map(|(entity, window, camera, place)| {
            let view = camera.logical_viewport_rect()?;
            let at = window.cursor_position().filter(|at| view.contains(*at))?;
            let ray = camera.viewport_to_world(place, at - view.min).ok()?;
            Some((entity, ray))
        })
    }
}

/// What the mouse has done since the last update.
#[derive(SystemParam)]
pub(crate) struct Mouse<'w, 's> {
    buttons: MessageReader<'w, 's, MouseButtonInput>,
    wheel: MessageReader<'w, 's, MouseWheel>,
    canvas: Option<Single<'w, 's, Ref<'static, GlobalTransform>, With<SolidCanvas>>>,
    stats: Res<'w, SolidStats>,
    /// The ordinary interface over the window, which comes first.
    hud: Res<'w, Hud>,
}

/// What the mouse did in earlier updates.
#[derive(Default)]
pub(crate) struct MouseMemory {
    ray: Option<Ray3d>,
    updates: u64,
    /// Updates left until new meshes can be hit.
    fresh: u8,
    /// Buttons that were pressed beside the interface.
    outside: Vec<PointerButton>,
    /// Whether the last event was for the interface.
    inside: bool,
}

pub(crate) fn point(
    eyes: Eyes,
    mut mouse: Mouse,
    mut pointer: SolidPointer,
    mut memory: Local<MouseMemory>,
    mut state: ResMut<SolidInputState>,
    mut diagnostics: ResMut<SolidDiagnostics>,
) {
    if eyes.cameras.is_empty() {
        mouse.buttons.clear();
        mouse.wheel.clear();
        return;
    }
    if let Err(error) = follow(&eyes, &mut mouse, &mut pointer, &mut memory) {
        diagnostics.record(&error);
        mouse.buttons.clear();
        mouse.wheel.clear();
        memory.outside.clear();
    }
    let wants_pointer = pointer.is_held() || (memory.inside && memory.outside.is_empty());
    let next = SolidInputState {
        wants_pointer,
        ..*state
    };
    state.set_if_neq(next);
}

fn follow(
    eyes: &Eyes,
    mouse: &mut Mouse,
    pointer: &mut SolidPointer,
    memory: &mut MouseMemory,
) -> Result<(), SolidError> {
    let covered = mouse.hud.wants_pointer;
    let seen = eyes.ray().filter(|_| !covered || pointer.is_held());
    let ray = seen.map(|(_, ray)| ray);
    let updates = mouse.stats.updates();
    if memory.updates != updates {
        memory.updates = updates;
        memory.fresh = 2;
    }
    let turned = mouse
        .canvas
        .as_ref()
        .is_some_and(|canvas| canvas.is_changed());
    let moved = memory.ray != ray || turned || memory.fresh > 0;
    memory.fresh = memory.fresh.saturating_sub(1);
    // Beside the view, a drag goes on from where it was seen last.
    let last = memory.ray.filter(|_| pointer.is_held());
    let was_here = std::mem::replace(&mut memory.ray, ray.or(last)).is_some();
    let Some(ray) = memory.ray else {
        mouse.wheel.clear();
        let ours = |window: Entity| eyes.all().any(|(eye, ..)| eye == window);
        for event in mouse.buttons.read().filter(|event| ours(event.window)) {
            let button = pointer_button(event.button);
            memory.outside.retain(|held| *held != button);
            if event.state == ButtonState::Pressed {
                memory.outside.push(button);
                pointer.release_focus();
            }
        }
        memory.inside = false;
        // Once, since the application can have a pointer of its own.
        return if was_here { pointer.leave() } else { Ok(()) };
    };
    if moved || !mouse.buttons.is_empty() || !mouse.wheel.is_empty() {
        memory.inside = claims(pointer, ray, PointerKind::Move)?;
    }
    let here = |window: Entity| seen.is_none_or(|(seen, _)| seen == window);
    for event in mouse.buttons.read().filter(|event| here(event.window)) {
        let button = pointer_button(event.button);
        memory.outside.retain(|held| *held != button);
        match event.state {
            ButtonState::Pressed => {
                if !claims(pointer, ray, PointerKind::Press(button))? {
                    memory.outside.push(button);
                    pointer.release_focus();
                }
            }
            ButtonState::Released => {
                claims(pointer, ray, PointerKind::Release(button))?;
            }
        }
    }
    for event in mouse.wheel.read().filter(|event| here(event.window)) {
        let step = match event.unit {
            MouseScrollUnit::Line => LINE,
            MouseScrollUnit::Pixel => 1.0,
        };
        let down = Point::new(-event.x * step, -event.y * step)?;
        claims(pointer, ray, PointerKind::Scroll(down))?;
    }
    Ok(())
}

/// Sends an event and returns whether it was for the interface.
fn claims(pointer: &mut SolidPointer, ray: Ray3d, kind: PointerKind) -> Result<bool, SolidError> {
    let dispatch = pointer.dispatch(ray, kind)?;
    Ok(dispatch.is_some_and(|dispatch| dispatch.claimed_by_ui))
}

const fn pointer_button(button: MouseButton) -> PointerButton {
    match button {
        MouseButton::Left => PointerButton::Primary,
        MouseButton::Right => PointerButton::Secondary,
        MouseButton::Middle => PointerButton::Middle,
        MouseButton::Back => PointerButton::Back,
        MouseButton::Forward => PointerButton::Forward,
        MouseButton::Other(code) => PointerButton::Other(code),
    }
}

/// What the interface last asked of a window.
#[derive(Default)]
pub(crate) struct Asked {
    cursor: Option<(Entity, SystemCursorIcon)>,
    /// The window whose input method is on for the interface.
    typing: Option<Entity>,
}

/// Shows the cursor that the interface asks for, and where text is entered.
pub(crate) fn sync_window(
    ui: Option<NonSendMut<SolidUi>>,
    eyes: Eyes,
    canvas: Option<Single<&GlobalTransform, With<SolidCanvas>>>,
    state: Res<SolidInputState>,
    mut asked: Local<Asked>,
    mut commands: Commands,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let (Some(mut ui), Some(canvas)) = (ui, canvas) else {
        return;
    };
    if let Some((window, _)) = eyes.ray() {
        let runtime = ui.host().runtime();
        let wanted = state.wants_pointer();
        let icon = wanted.then(|| map_cursor_icon(runtime.cursor_icon()));
        // Beside the interface the cursor belongs to the application, which gets
        // it back as it was in the beginning.
        let icon = icon.or(asked.cursor.map(|_| SystemCursorIcon::Default));
        if let Some(icon) = icon
            && asked.cursor != Some((window, icon))
        {
            commands.entity(window).insert(CursorIcon::System(icon));
        }
        asked.cursor = icon.filter(|_| wanted).map(|icon| (window, icon));
    }

    let recipient = ui.host().runtime().text_input_state();
    let session = recipient.as_ref().map(|(id, state)| (id, state.session));
    let begun = ui.composing.as_ref();
    let abandoned = begun.is_some_and(|(id, begun)| session != Some((id, *begun)));
    let caret = recipient.map(|(_, state)| state.caret);
    if abandoned {
        // Turning the input method off for an update makes it forget its text.
        ui.composing = None;
        redraw.write(RequestRedraw);
    }
    let caret = caret.filter(|_| !abandoned).and_then(|caret| {
        let (window, seen, camera, place) = eyes.all().next()?;
        let front = ui.front([caret.x(), caret.y(), caret.width(), caret.height()]);
        let under = Vec2::new(caret.x(), -caret.y() - caret.height());
        let under = canvas.transform_point(under.extend(front));
        let view = camera.logical_viewport_rect()?;
        let at = camera.world_to_viewport(place, under).ok();
        Some((window, at.map_or(seen.ime_position, |at| view.min + at)))
    });
    // Otherwise the input method belongs to the application.
    let typing = caret.map(|(window, _)| window);
    if let Some(old) = asked.typing.filter(|old| typing != Some(*old)) {
        set_ime(&mut commands, old, None);
    }
    if let Some((window, at)) = caret
        && let Ok((_, seen)) = eyes.windows.get(window)
        && (!seen.ime_enabled || seen.ime_position != at)
    {
        set_ime(&mut commands, window, Some(at));
    }
    asked.typing = typing;
}

/// Turns the input method on at a place, or off.
fn set_ime(commands: &mut Commands, window: Entity, at: Option<Vec2>) {
    // The window can be gone by then.
    let Ok(mut window) = commands.get_entity(window) else {
        return;
    };
    window.queue_silenced(move |mut window: EntityWorldMut| {
        if let Some(mut window) = window.get_mut::<Window>() {
            window.ime_enabled = at.is_some();
            window.ime_position = at.unwrap_or(window.ime_position);
        }
    });
}
