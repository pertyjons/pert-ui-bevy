//! From Bevy's keyboard and input method to the focused component.

use crate::{
    SolidDiagnostics, SolidError, SolidUi,
    input::{Eyes, Hud, SolidInputState},
};
use bevy_ecs::{
    change_detection::DetectChangesMut,
    entity::Entity,
    message::MessageReader,
    resource::Resource,
    system::{NonSendMut, Res, ResMut, SystemParam},
};
use bevy_input::{
    ButtonState,
    keyboard::{Key, KeyCode as BevyKey, KeyboardInput, NativeKeyCode},
};
use bevy_platform::hash::FixedHasher;
use bevy_window::{Ime, WindowFocused};
use pert_ui::{
    CommandKey, CommandKeyInput, KeyAction, KeyCode, Modifiers, Runtime, TextPreedit, WidgetId,
    host::HostIntegration,
};
use std::hash::BuildHasher;

/// What the keyboard and the input method have said since the last update.
#[derive(SystemParam)]
pub(crate) struct Typed<'w, 's> {
    keys: MessageReader<'w, 's, KeyboardInput>,
    ime: MessageReader<'w, 's, Ime>,
    /// The ordinary interface over the window, which comes first.
    hud: Res<'w, Hud>,
}

/// The modifiers that are down, as of the last update.
#[derive(Clone, Debug, Default, Resource)]
pub(crate) struct HeldKeys {
    down: Vec<BevyKey>,
    /// Whether a window lost focus in this update. Releases are not reported to it.
    lost: bool,
}

impl HeldKeys {
    pub(crate) fn follow(&mut self, event: &KeyboardInput) {
        if is_modifier(event.key_code) {
            self.down.retain(|key| *key != event.key_code);
            if event.state == ButtonState::Pressed {
                self.down.push(event.key_code);
            }
        }
    }

    pub(crate) fn modifiers(&self) -> Modifiers {
        let any = |keys: [BevyKey; 2]| keys.iter().any(|key| self.down.contains(key));
        Modifiers {
            shift: any([BevyKey::ShiftLeft, BevyKey::ShiftRight]),
            control: any([BevyKey::ControlLeft, BevyKey::ControlRight]),
            alt: any([BevyKey::AltLeft, BevyKey::AltRight]),
            super_key: any([BevyKey::SuperLeft, BevyKey::SuperRight]),
        }
    }
}

/// What an input method is doing.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) enum Composition {
    #[default]
    Idle,
    /// It composes in this control, in this session of it.
    Active(WidgetId, u64),
    /// The control or its session is gone. What comes of it is thrown away.
    Abandoned,
    /// The same, and the input method has been told to start over. Only something
    /// new that it composes counts.
    Resetting,
}

impl Typed<'_, '_> {
    fn clear(&mut self) {
        self.keys.clear();
        self.ime.clear();
    }
}

/// Tells the interface when it gets the keyboard, before anything is sent to it.
/// That it lost it comes after the keys, in [`type_keys`].
pub(crate) fn focus(
    ui: Option<NonSendMut<SolidUi>>,
    eyes: Eyes,
    mut changes: MessageReader<WindowFocused>,
    mut held: ResMut<HeldKeys>,
    mut diagnostics: ResMut<SolidDiagnostics>,
) {
    let ours = |window: Entity| eyes.all().any(|(eye, ..)| eye == window);
    let lost = changes.read();
    let lost = lost.filter(|change| ours(change.window) && !change.focused);
    held.lost = lost.count() > 0;
    let Some(mut ui) = ui else { return };
    if !eyes.has_focus() || (ui.focused && !held.lost) {
        return;
    }
    if ui.focused {
        // Another window of the interface has it now, or the same one again.
        if matches!(ui.composing, Composition::Active(..)) {
            ui.composing = Composition::Abandoned;
        }
        ui.host_mut().set_focused(false);
    }
    if held.lost {
        held.down.clear();
    }
    ui.focused = true;
    ui.host_mut().set_focused(true);
    // Gives focus back to its control, for the keys that follow.
    if let Err(error) = ui.host_mut().flush_now() {
        diagnostics.record(&error);
    }
}

/// Sends keys to the interface from the windows of a [`crate::SolidCamera`].
pub(crate) fn type_keys(
    mut ui: Option<NonSendMut<SolidUi>>,
    eyes: Eyes,
    mut typed: Typed,
    mut held: ResMut<HeldKeys>,
    mut state: ResMut<SolidInputState>,
    mut diagnostics: ResMut<SolidDiagnostics>,
) {
    let watched = eyes.all().next().is_some();
    let was_watched = ui
        .as_mut()
        .is_some_and(|ui| std::mem::replace(&mut ui.watched, watched));
    if let Some(ui) = &mut ui
        && was_watched
        && !watched
    {
        // Nothing reports the end of what is held without a camera.
        if let Err(error) = ui.host_mut().runtime_mut().cancel_input() {
            diagnostics.record(&error);
        }
        ui.host_mut().release_focus();
    }
    let (Some(mut ui), true) = (ui, watched) else {
        // What was composed is given up in `sync_window`, which has the window.
        typed.clear();
        *held = HeldKeys::default();
        state.set_if_neq(SolidInputState::default());
        return;
    };
    let mut handled = false;
    if let Err(error) = forward(&mut ui, &eyes, &mut typed, &mut held, &mut handled) {
        diagnostics.record(&error);
        typed.clear();
        *held = HeldKeys::default();
        ui.composing = Composition::Idle;
        if let Err(error) = ui.host_mut().runtime_mut().cancel_input() {
            diagnostics.record(&error);
        }
    }
    let runtime = ui.host().runtime();
    let next = SolidInputState {
        wants_keyboard: handled || runtime.focused().is_some(),
        // Also while the caret is scrolled out of sight.
        text_input_active: runtime.interaction_state().text_input_active,
        ..*state
    };
    state.set_if_neq(next);
}

fn forward(
    ui: &mut SolidUi,
    eyes: &Eyes,
    typed: &mut Typed,
    held: &mut HeldKeys,
    handled: &mut bool,
) -> Result<(), SolidError> {
    let unseen = ui.is_unseen();
    // Nobody can see what a hidden interface would do with a key.
    let covered = |window: Entity| {
        // What a window got before another one took over is not for that one.
        let late = eyes.has_focus() && !eyes.is_focused(window);
        unseen || late || (typed.hud.wants_keyboard && eyes.is_primary(window))
    };
    let ours = |window: Entity| eyes.all().any(|(eye, ..)| eye == window);
    if !typed.keys.is_empty() || !typed.ime.is_empty() {
        // Keeps the clock right for keys that are held or pressed twice.
        ui.host_mut().flush_now()?;
    }
    for event in typed.keys.read().filter(|event| ours(event.window)) {
        held.follow(event);
        // It still gets releases, or a key could stay down.
        if covered(event.window) && event.state == ButtonState::Pressed {
            continue;
        }
        let composing = matches!(ui.composing, Composition::Active(..));
        let runtime = ui.host_mut().runtime_mut();
        *handled |= press(runtime, event, held.modifiers(), composing)?;
    }
    for event in typed.ime.read() {
        let (Ime::Preedit { window, .. }
        | Ime::Commit { window, .. }
        | Ime::Enabled { window }
        | Ime::Disabled { window }) = event;
        // What it is up to still counts.
        let news = matches!(event, Ime::Enabled { .. } | Ime::Disabled { .. });
        if ours(*window) && (news || !covered(*window)) {
            compose(ui, event)?;
        }
    }
    // Last, so that what was typed before the window lost focus still arrives.
    let focused = eyes.has_focus();
    if held.lost || !focused {
        *held = HeldKeys::default();
    }
    if !focused && ui.focused {
        ui.focused = false;
        ui.composing = Composition::Idle;
        ui.host_mut().set_focused(false);
    }
    Ok(())
}

const fn is_modifier(key: BevyKey) -> bool {
    matches!(
        key,
        BevyKey::ShiftLeft
            | BevyKey::ShiftRight
            | BevyKey::ControlLeft
            | BevyKey::ControlRight
            | BevyKey::AltLeft
            | BevyKey::AltRight
            | BevyKey::SuperLeft
            | BevyKey::SuperRight
    )
}

/// Returns whether the interface used the key. While an input method is
/// `composing`, the text comes from that.
fn press(
    runtime: &mut Runtime,
    event: &KeyboardInput,
    modifiers: Modifiers,
    composing: bool,
) -> Result<bool, SolidError> {
    // The runtime forgets what is held when it cancels input.
    runtime.native_modifiers(modifiers)?;
    let alternate = modifiers.control && modifiers.alt;
    let physical = physical_key(event.key_code);
    let logical = logical_key(&event.logical_key);
    let text = event.text.as_deref().unwrap_or_default();
    let text: String = text.chars().filter(|c| !c.is_control()).collect();
    let input = CommandKeyInput {
        physical,
        action: match event.state {
            ButtonState::Pressed if event.repeat => KeyAction::Repeat,
            ButtonState::Pressed => KeyAction::Press,
            ButtonState::Released => KeyAction::Release,
        },
        base: logical.map(|key| unshifted_key(physical, key)),
        logical,
        has_text: !text.is_empty(),
        // Such as `@` with AltGr, which is no shortcut.
        composing: composing
            || matches!(event.logical_key, Key::Dead(_))
            || (alternate && !text.is_empty()),
    };
    let dispatch = runtime.command_key_input(input)?;
    if dispatch.deliver_text
        && !composing
        && event.state == ButtonState::Pressed
        && !text.is_empty()
    {
        runtime.text_input(&text)?;
    }
    Ok(dispatch.handled)
}

/// Text from an input method goes to the control where it was begun.
fn compose(ui: &mut SolidUi, event: &Ime) -> Result<(), SolidError> {
    let recipient = ui.host().runtime().text_input_state();
    let recipient = recipient.map(|(control, state)| (control, state.session));
    match event {
        Ime::Preedit { value, cursor, .. } => {
            // An input method that was told to start over does not always say so.
            let free = matches!(ui.composing, Composition::Idle | Composition::Resetting);
            if free
                && !value.is_empty()
                && let Some((control, session)) = recipient
            {
                ui.composing = Composition::Active(control, session);
            }
            let Composition::Active(control, session) = ui.composing.clone() else {
                return Ok(());
            };
            let cursor = cursor.map(|(start, end)| start..end);
            let preedit = TextPreedit::new(value.as_str(), cursor)?;
            let runtime = ui.host_mut().runtime_mut();
            if !runtime.text_preedit_to(&control, session, &preedit)? {
                ui.composing = Composition::Abandoned;
            } else if value.is_empty() {
                ui.composing = Composition::Idle;
            }
        }
        Ime::Commit { value, .. } => {
            let recipient = match std::mem::take(&mut ui.composing) {
                Composition::Idle => recipient,
                Composition::Active(control, session) => Some((control, session)),
                Composition::Abandoned | Composition::Resetting => None,
            };
            if let Some((control, session)) = recipient {
                let runtime = ui.host_mut().runtime_mut();
                // `false` means that the control is gone, and the text with it.
                runtime.text_input_to(&control, session, value)?;
            }
        }
        Ime::Enabled { .. } | Ime::Disabled { .. } => {
            let before = std::mem::take(&mut ui.composing);
            if let Composition::Active(control, session) = before {
                let nothing = TextPreedit::new("", None)?;
                let runtime = ui.host_mut().runtime_mut();
                // `false` means that the control is gone, and the text with it.
                runtime.text_preedit_to(&control, session, &nothing)?;
            }
        }
    }
    Ok(())
}

/// Best guess at what a key types without modifiers, which Bevy does not say.
///
/// The digit row is taken to carry its digit. Other keys only lose their case, so
/// a shortcut on shifted punctuation is not recognized.
fn unshifted_key(physical: KeyCode, logical: CommandKey) -> CommandKey {
    let CommandKey::Character(ch) = logical else {
        return logical;
    };
    CommandKey::Character(match physical {
        _ if ch.is_alphanumeric() => ch.to_lowercase().next().unwrap_or(ch),
        KeyCode::Digit0 => '0',
        KeyCode::Digit1 => '1',
        KeyCode::Digit2 => '2',
        KeyCode::Digit3 => '3',
        KeyCode::Digit4 => '4',
        KeyCode::Digit5 => '5',
        KeyCode::Digit6 => '6',
        KeyCode::Digit7 => '7',
        KeyCode::Digit8 => '8',
        KeyCode::Digit9 => '9',
        _ => ch,
    })
}

fn logical_key(key: &Key) -> Option<CommandKey> {
    Some(CommandKey::Named(match key {
        Key::Character(text) => {
            let mut chars = text.chars();
            let ch = chars.next()?;
            return chars.next().is_none().then_some(CommandKey::Character(ch));
        }
        Key::Escape => KeyCode::Escape,
        Key::Enter => KeyCode::Enter,
        Key::Tab => KeyCode::Tab,
        Key::Space => KeyCode::Space,
        Key::Backspace => KeyCode::Backspace,
        Key::Delete => KeyCode::Delete,
        Key::Insert => KeyCode::Insert,
        Key::ContextMenu => KeyCode::ContextMenu,
        Key::Home => KeyCode::Home,
        Key::End => KeyCode::End,
        Key::PageUp => KeyCode::PageUp,
        Key::PageDown => KeyCode::PageDown,
        Key::ArrowLeft => KeyCode::ArrowLeft,
        Key::ArrowRight => KeyCode::ArrowRight,
        Key::ArrowUp => KeyCode::ArrowUp,
        Key::ArrowDown => KeyCode::ArrowDown,
        Key::F1 => KeyCode::F1,
        Key::F2 => KeyCode::F2,
        Key::F3 => KeyCode::F3,
        Key::F4 => KeyCode::F4,
        Key::F5 => KeyCode::F5,
        Key::F6 => KeyCode::F6,
        Key::F7 => KeyCode::F7,
        Key::F8 => KeyCode::F8,
        Key::F9 => KeyCode::F9,
        Key::F10 => KeyCode::F10,
        Key::F11 => KeyCode::F11,
        Key::F12 => KeyCode::F12,
        _ => return None,
    }))
}

fn physical_key(key: BevyKey) -> KeyCode {
    match key {
        BevyKey::KeyA => KeyCode::KeyA,
        BevyKey::KeyB => KeyCode::KeyB,
        BevyKey::KeyC => KeyCode::KeyC,
        BevyKey::KeyD => KeyCode::KeyD,
        BevyKey::KeyE => KeyCode::KeyE,
        BevyKey::KeyF => KeyCode::KeyF,
        BevyKey::KeyG => KeyCode::KeyG,
        BevyKey::KeyH => KeyCode::KeyH,
        BevyKey::KeyI => KeyCode::KeyI,
        BevyKey::KeyJ => KeyCode::KeyJ,
        BevyKey::KeyK => KeyCode::KeyK,
        BevyKey::KeyL => KeyCode::KeyL,
        BevyKey::KeyM => KeyCode::KeyM,
        BevyKey::KeyN => KeyCode::KeyN,
        BevyKey::KeyO => KeyCode::KeyO,
        BevyKey::KeyP => KeyCode::KeyP,
        BevyKey::KeyQ => KeyCode::KeyQ,
        BevyKey::KeyR => KeyCode::KeyR,
        BevyKey::KeyS => KeyCode::KeyS,
        BevyKey::KeyT => KeyCode::KeyT,
        BevyKey::KeyU => KeyCode::KeyU,
        BevyKey::KeyV => KeyCode::KeyV,
        BevyKey::KeyW => KeyCode::KeyW,
        BevyKey::KeyX => KeyCode::KeyX,
        BevyKey::KeyY => KeyCode::KeyY,
        BevyKey::KeyZ => KeyCode::KeyZ,
        BevyKey::Digit0 => KeyCode::Digit0,
        BevyKey::Digit1 => KeyCode::Digit1,
        BevyKey::Digit2 => KeyCode::Digit2,
        BevyKey::Digit3 => KeyCode::Digit3,
        BevyKey::Digit4 => KeyCode::Digit4,
        BevyKey::Digit5 => KeyCode::Digit5,
        BevyKey::Digit6 => KeyCode::Digit6,
        BevyKey::Digit7 => KeyCode::Digit7,
        BevyKey::Digit8 => KeyCode::Digit8,
        BevyKey::Digit9 => KeyCode::Digit9,
        BevyKey::F1 => KeyCode::F1,
        BevyKey::F2 => KeyCode::F2,
        BevyKey::F3 => KeyCode::F3,
        BevyKey::F4 => KeyCode::F4,
        BevyKey::F5 => KeyCode::F5,
        BevyKey::F6 => KeyCode::F6,
        BevyKey::F7 => KeyCode::F7,
        BevyKey::F8 => KeyCode::F8,
        BevyKey::F9 => KeyCode::F9,
        BevyKey::F10 => KeyCode::F10,
        BevyKey::F11 => KeyCode::F11,
        BevyKey::F12 => KeyCode::F12,
        BevyKey::Escape => KeyCode::Escape,
        BevyKey::Enter => KeyCode::Enter,
        BevyKey::Tab => KeyCode::Tab,
        BevyKey::Space => KeyCode::Space,
        BevyKey::Backspace => KeyCode::Backspace,
        BevyKey::Delete => KeyCode::Delete,
        BevyKey::Insert => KeyCode::Insert,
        BevyKey::Home => KeyCode::Home,
        BevyKey::End => KeyCode::End,
        BevyKey::PageUp => KeyCode::PageUp,
        BevyKey::PageDown => KeyCode::PageDown,
        BevyKey::ArrowLeft => KeyCode::ArrowLeft,
        BevyKey::ArrowRight => KeyCode::ArrowRight,
        BevyKey::ArrowUp => KeyCode::ArrowUp,
        BevyKey::ArrowDown => KeyCode::ArrowDown,
        BevyKey::ShiftLeft => KeyCode::ShiftLeft,
        BevyKey::ShiftRight => KeyCode::ShiftRight,
        BevyKey::ControlLeft => KeyCode::ControlLeft,
        BevyKey::ControlRight => KeyCode::ControlRight,
        BevyKey::AltLeft => KeyCode::AltLeft,
        BevyKey::AltRight => KeyCode::AltRight,
        BevyKey::SuperLeft => KeyCode::SuperLeft,
        BevyKey::SuperRight => KeyCode::SuperRight,
        BevyKey::CapsLock => KeyCode::CapsLock,
        BevyKey::Minus => KeyCode::Minus,
        BevyKey::Equal => KeyCode::Equal,
        BevyKey::BracketLeft => KeyCode::BracketLeft,
        BevyKey::BracketRight => KeyCode::BracketRight,
        BevyKey::Backslash => KeyCode::Backslash,
        BevyKey::IntlBackslash => KeyCode::IntlBackslash,
        BevyKey::ContextMenu => KeyCode::ContextMenu,
        BevyKey::Semicolon => KeyCode::Semicolon,
        BevyKey::Quote => KeyCode::Quote,
        BevyKey::Backquote => KeyCode::Backquote,
        BevyKey::Comma => KeyCode::Comma,
        BevyKey::Period => KeyCode::Period,
        BevyKey::Slash => KeyCode::Slash,
        BevyKey::Unidentified(code) => KeyCode::Native(match code {
            NativeKeyCode::Android(code) | NativeKeyCode::Xkb(code) => code,
            NativeKeyCode::MacOS(code) | NativeKeyCode::Windows(code) => u32::from(code),
            NativeKeyCode::Unidentified => 0,
        }),
        // Only has to be the same when the key is released.
        other => KeyCode::Native(0x8000_0000 | FixedHasher.hash_one(other) as u32),
    }
}
