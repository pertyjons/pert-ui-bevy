//! The mouse of a window, through a camera that sees the interface.

use crate::{
    SolidCanvas, SolidDiagnostics, SolidError, SolidPointer, SolidStats, SolidUi,
    keyboard::{Composition, HeldKeys},
    touch::{Finger, Owner},
};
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
    gestures::PinchGesture,
    keyboard::KeyboardInput,
    mouse::{MouseButton, MouseButtonInput, MouseScrollUnit, MouseWheel},
};
use bevy_math::Vec2;
use bevy_shape::Ray3d;
use bevy_transform::components::GlobalTransform;
use bevy_window::{
    CursorIcon, PrimaryWindow, RequestRedraw, SystemCursorIcon, Window, WindowFocused,
};
use pert_ui::{Magnification, PointerButton, PointerKind, host::HostIntegration};
use pert_ui_bevy::{PertUiInputState, map_cursor_icon};
use pert_ui_scene::{Point, Rect};

/// Logical pixels for each line of a wheel.
const LINE: f32 = 32.0;

/// Marks a camera whose window works the interface.
///
/// The mouse, the wheel, a finger on the screen, the keyboard and the input method
/// of the window then reach the [`SolidUi`], and it decides the mouse cursor. The
/// first finger is the pointer, and others belong to the application. Without such a camera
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
    /// Whether the mouse or a finger is on the interface or is held by it. A button that was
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
    cursors: Query<'w, 's, &'static CursorIcon>,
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

    /// The ordinary interface is only in this one.
    pub(crate) fn is_primary(&self, window: Entity) -> bool {
        self.primary.contains(window)
    }

    /// The window with the mouse in the view of a camera, and the ray there.
    fn ray(&self) -> Option<(Entity, Ray3d)> {
        self.front(|_, window| window.cursor_position())
    }

    /// The ray at a place in a window, in logical pixels.
    pub(crate) fn ray_at(&self, window: Entity, at: Vec2) -> Option<Ray3d> {
        let seen = self.front(|entity, _| (entity == window).then_some(at));
        seen.map(|(_, ray)| ray)
    }

    /// The ray at `place` of a window. The camera that draws last is the one in
    /// front.
    fn front(&self, place: impl Fn(Entity, &Window) -> Option<Vec2>) -> Option<(Entity, Ray3d)> {
        let rays = self.all().filter_map(|(entity, window, camera, eye)| {
            let view = camera.logical_viewport_rect()?;
            let at = place(entity, window).filter(|at| view.contains(*at))?;
            let ray = camera.viewport_to_world(eye, at).ok()?;
            Some((camera.order, (entity, ray)))
        });
        rays.max_by_key(|(order, _)| *order).map(|(_, seen)| seen)
    }

    /// Whether a camera sees the interface through `window`.
    pub(crate) fn watches(&self, window: Entity) -> bool {
        self.all().any(|(eye, ..)| eye == window)
    }

    /// Whether one of the windows has lost focus. Reads all of `changes`.
    pub(crate) fn lost_focus(&self, changes: &mut MessageReader<WindowFocused>) -> bool {
        let lost = changes.read();
        let lost = lost.filter(|change| self.watches(change.window) && !change.focused);
        lost.count() > 0
    }

    pub(crate) fn is_focused(&self, window: Entity) -> bool {
        let window = self.windows.get(window);
        window.is_ok_and(|(_, window)| window.focused)
    }

    /// Whether one of the windows has the keyboard.
    pub(crate) fn has_focus(&self) -> bool {
        self.all().any(|(_, window, ..)| window.focused)
    }

    /// The camera of the window with the keyboard.
    fn reader(&self) -> Option<Eye<'_>> {
        let focused = self.all().filter(|(_, window, ..)| window.focused);
        focused.max_by_key(|(_, _, camera, _)| camera.order)
    }
}

/// What the mouse has done since the last update.
#[derive(SystemParam)]
pub(crate) struct Mouse<'w, 's> {
    buttons: MessageReader<'w, 's, MouseButtonInput>,
    wheel: MessageReader<'w, 's, MouseWheel>,
    pinch: MessageReader<'w, 's, PinchGesture>,
    keys: MessageReader<'w, 's, KeyboardInput>,
    focus: MessageReader<'w, 's, WindowFocused>,
    held: Res<'w, HeldKeys>,
    canvas: Option<Single<'w, 's, Ref<'static, GlobalTransform>, With<SolidCanvas>>>,
    stats: Res<'w, SolidStats>,
    /// The ordinary interface over the window, which comes first.
    hud: Res<'w, Hud>,
    /// While one is on the screen, the mouse rests.
    finger: Res<'w, Finger>,
}

impl Mouse<'_, '_> {
    fn clear(&mut self) {
        self.buttons.clear();
        self.wheel.clear();
        self.pinch.clear();
        self.keys.clear();
        self.focus.clear();
    }
}

/// What the mouse did in earlier updates.
#[derive(Default)]
pub(crate) struct MouseMemory {
    /// Where it was, and in which window.
    ray: Option<(Entity, Ray3d)>,
    updates: u64,
    /// Updates left until new meshes can be hit.
    fresh: u8,
    /// Buttons that were pressed beside the interface, and in which window.
    outside: Vec<(PointerButton, Entity)>,
    /// Whether there were any in this update, so that the release of the last one
    /// also belongs to the application.
    was_outside: bool,
    /// Whether the last event was for the interface.
    inside: bool,
}

impl MouseMemory {
    /// Leaves a button to the application.
    fn give_away(&mut self, button: PointerButton, window: Entity, pointer: &mut SolidPointer) {
        self.outside.push((button, window));
        self.was_outside = true;
        pointer.release_focus();
    }

    /// Whether `button` was the application's until now.
    fn take_back(&mut self, button: PointerButton) -> bool {
        let before = self.outside.len();
        self.outside.retain(|(held, _)| *held != button);
        self.outside.len() < before
    }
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
        mouse.clear();
        *memory = MouseMemory::default();
        return;
    }
    if let Some(owner) = mouse.finger.owner {
        mouse.clear();
        // The mouse has to point anew afterwards.
        *memory = MouseMemory::default();
        let next = SolidInputState {
            wants_pointer: matches!(owner, Owner::Interface(_)),
            ..*state
        };
        state.set_if_neq(next);
        return;
    }
    let lost = eyes.lost_focus(&mut mouse.focus);
    if lost {
        // Their releases may never arrive.
        memory.outside.clear();
    }
    if let Err(error) = follow(&eyes, &mut mouse, &mut pointer, &mut memory) {
        diagnostics.record(&error);
        mouse.clear();
        memory.outside.clear();
    }
    if lost {
        // Also of what was pressed just before.
        let focused = |(_, window): &(PointerButton, Entity)| eyes.is_focused(*window);
        memory.outside.retain(focused);
    }
    let wants_pointer = pointer.is_held() || (memory.inside && !memory.was_outside);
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
    memory.was_outside = !memory.outside.is_empty();
    let mut held = mouse.held.clone();
    for event in mouse.keys.read().filter(|event| eyes.watches(event.window)) {
        held.follow(event);
    }
    let covered = |window: Entity| mouse.hud.wants_pointer && eyes.is_primary(window);
    let ray = eyes.ray();
    let ray = ray.filter(|(window, _)| !covered(*window) || pointer.is_held());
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
    let Some((window, ray)) = memory.ray else {
        mouse.wheel.clear();
        mouse.pinch.clear();
        for event in mouse
            .buttons
            .read()
            .filter(|event| eyes.watches(event.window))
        {
            let button = pointer_button(event.button);
            memory.take_back(button);
            if event.state == ButtonState::Pressed {
                memory.give_away(button, event.window, pointer);
            }
        }
        memory.inside = false;
        // Once, since the application can have a pointer of its own.
        return if was_here { pointer.leave() } else { Ok(()) };
    };
    if moved || !mouse.buttons.is_empty() || !mouse.wheel.is_empty() || !mouse.pinch.is_empty() {
        pointer.hold(held.modifiers())?;
        memory.inside = claims(pointer, ray, PointerKind::Move)?;
    }
    let here = |other: Entity| other == window;
    let was_held = pointer.is_held();
    for event in mouse
        .buttons
        .read()
        .filter(|event| eyes.watches(event.window))
    {
        let button = pointer_button(event.button);
        let was_away = memory.take_back(button);
        match event.state {
            ButtonState::Pressed => {
                // While the application holds a button it gets the others too.
                let away = !memory.outside.is_empty() || !here(event.window);
                if away || !claims(pointer, ray, PointerKind::Press(button))? {
                    memory.give_away(button, event.window, pointer);
                }
            }
            ButtonState::Released if was_away => {}
            ButtonState::Released => {
                claims(pointer, ray, PointerKind::Release(button))?;
            }
        }
    }
    if was_held && !pointer.is_held() {
        // Finds out what is under it now, once the application has seen that this
        // release was not its own.
        memory.fresh = memory.fresh.max(1);
    }
    for event in mouse.wheel.read().filter(|event| here(event.window)) {
        let step = match event.unit {
            MouseScrollUnit::Line => LINE,
            // These are physical.
            MouseScrollUnit::Pixel => {
                let window = eyes.windows.get(event.window);
                window.map_or(1.0, |(_, window)| window.scale_factor().recip())
            }
        };
        let down = Point::new(-event.x * step, -event.y * step)?;
        claims(pointer, ray, PointerKind::Scroll(down))?;
    }
    for PinchGesture(growth) in mouse.pinch.read() {
        // A step that would leave nothing is no error of the application.
        if let Ok(factor) = Magnification::new(1.0 + growth) {
            claims(pointer, ray, PointerKind::Pinch(factor))?;
        }
    }
    Ok(())
}

/// Sends an event and returns whether it was for the interface.
pub(crate) fn claims(
    pointer: &mut SolidPointer,
    ray: Ray3d,
    kind: PointerKind,
) -> Result<bool, SolidError> {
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
    // Without a canvas nobody sees where text goes.
    let mut shown = ui.zip(canvas);
    let ui = shown.as_ref().map(|(ui, _)| &**ui);
    sync_cursor(ui, &eyes, *state, &mut asked.cursor, &mut commands);
    let shown = shown.as_mut().map(|(ui, canvas)| (&mut **ui, **canvas));
    sync_ime(shown, &eyes, &mut asked.typing, &mut commands, &mut redraw);
}

fn sync_cursor(
    ui: Option<&SolidUi>,
    eyes: &Eyes,
    state: SolidInputState,
    asked: &mut Option<(Entity, SystemCursorIcon)>,
    commands: &mut Commands,
) {
    let seen = eyes.ray();
    if seen.is_none() && state.wants_pointer() && ui.is_some() {
        // A drag keeps its cursor beside the view.
        return;
    }
    let wanted = seen.filter(|_| state.wants_pointer()).zip(ui);
    let wanted = wanted
        .map(|((window, _), ui)| (window, map_cursor_icon(ui.host().runtime().cursor_icon())));
    // Others can have changed it since.
    let shows = |(window, icon): (Entity, SystemCursorIcon)| {
        let current = eyes.cursors.get(window);
        current.is_ok_and(|current| *current == CursorIcon::System(icon))
    };
    // Beside the interface the cursor belongs to the application, which gets it
    // back as it was in the beginning.
    if let Some((old, icon)) = *asked
        && shows((old, icon))
        && wanted.is_none_or(|(window, _)| window != old)
    {
        set_cursor(commands, old, SystemCursorIcon::Default);
    }
    if let Some((window, icon)) = wanted
        && !shows((window, icon))
    {
        set_cursor(commands, window, icon);
    }
    *asked = wanted;
}

/// Turns the input method on where the interface takes text, and off again.
fn sync_ime(
    shown: Option<(&mut SolidUi, &GlobalTransform)>,
    eyes: &Eyes,
    asked: &mut Option<Entity>,
    commands: &mut Commands,
    redraw: &mut MessageWriter<RequestRedraw>,
) {
    let mut caret = None;
    if let Some((ui, canvas)) = shown {
        let runtime = ui.host().runtime();
        let recipient = runtime.text_input_state();
        let abandoned = match (&ui.composing, &recipient) {
            (Composition::Active(id, begun), Some((now, state))) => {
                now != id || state.session != *begun
            }
            // The caret can be scrolled out of sight.
            (Composition::Active(id, _), None) => {
                if runtime.focused().as_ref() == Some(id) && eyes.reader().is_some() {
                    return;
                }
                true
            }
            (Composition::Abandoned, _) => true,
            (Composition::Idle | Composition::Resetting, _) => false,
        };
        if abandoned {
            // Turning the input method off for an update makes it forget its text.
            ui.composing = Composition::Resetting;
            redraw.write(RequestRedraw);
        } else if let Some((_, state)) = recipient {
            caret = caret_place(eyes, ui, canvas, state.caret);
        }
    }
    // Otherwise the input method belongs to the application.
    let typing = caret.map(|(window, _)| window);
    if let Some(old) = asked.filter(|old| typing != Some(*old)) {
        set_ime(commands, old, None);
    }
    if let Some((window, at)) = caret
        && let Ok((_, seen)) = eyes.windows.get(window)
        && (!seen.ime_enabled || seen.ime_position != at)
    {
        set_ime(commands, window, Some(at));
    }
    *asked = typing;
}

/// Where in which window something of the interface is.
fn caret_place(
    eyes: &Eyes,
    ui: &SolidUi,
    canvas: &GlobalTransform,
    caret: Rect,
) -> Option<(Entity, Vec2)> {
    let (window, seen, camera, place) = eyes.reader()?;
    let front = ui.front([caret.x(), caret.y(), caret.width(), caret.height()]);
    let under = Vec2::new(caret.x(), -caret.y() - caret.height());
    let under = canvas.transform_point(under.extend(front));
    let at = camera.world_to_viewport(place, under).ok();
    Some((window, at.unwrap_or(seen.ime_position)))
}

fn set_cursor(commands: &mut Commands, window: Entity, icon: SystemCursorIcon) {
    // The window can be gone by then.
    if let Ok(mut window) = commands.get_entity(window) {
        window.try_insert(CursorIcon::System(icon));
    }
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
