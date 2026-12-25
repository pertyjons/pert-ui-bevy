//! Input translation, cursor mapping, and HUD arbitration state.

use bevy_ecs::resource::Resource;
use bevy_window::SystemCursorIcon;
use pert_ui::CursorIcon;

/// Published UI input-ownership state for game systems to check before acting
/// on pointer or keyboard input.
///
/// Updated after `PertUiSystems::Input` and `PertUiSystems::Flush` so gameplay
/// systems running in `Update` can ignore events already claimed by `pert-ui`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Resource)]
pub struct PertUiInputState {
    /// Whether `pert-ui` handled pointer input on the latest frame.
    pub(crate) wants_pointer: bool,
    /// Whether `pert-ui` currently claims keyboard input (focused control or
    /// handled key dispatch).
    pub(crate) wants_keyboard: bool,
    /// Whether a `pert-ui` text editor currently has an active text-input
    /// session (IME / text entry).
    pub(crate) text_input_active: bool,
    /// Latest cursor icon resolved by `pert-ui`.
    pub(crate) cursor_icon: CursorIcon,
}

impl PertUiInputState {
    /// Whether `pert-ui` handled pointer input during the latest
    /// [`crate::PertUiSystems::Input`] run.
    ///
    /// A visible panel without a click handler does not count as handling
    /// input, so `false` does not prove that the pointer is outside the UI.
    #[must_use]
    pub const fn wants_pointer(&self) -> bool {
        self.wants_pointer
    }

    /// Whether `pert-ui` currently claims keyboard input (focused control or
    /// handled key dispatch).
    #[must_use]
    pub const fn wants_keyboard(&self) -> bool {
        self.wants_keyboard
    }

    /// Whether a `pert-ui` text editor has an active text-input session.
    #[must_use]
    pub const fn text_input_active(&self) -> bool {
        self.text_input_active
    }

    /// Latest cursor icon resolved by `pert-ui`.
    #[must_use]
    pub const fn cursor_icon(&self) -> CursorIcon {
        self.cursor_icon
    }
}

/// Maps a [`pert_ui::CursorIcon`] to Bevy's [`SystemCursorIcon`].
#[must_use]
pub const fn map_cursor_icon(icon: CursorIcon) -> SystemCursorIcon {
    match icon {
        CursorIcon::Default => SystemCursorIcon::Default,
        CursorIcon::Text => SystemCursorIcon::Text,
        CursorIcon::Pointer => SystemCursorIcon::Pointer,
        CursorIcon::ResizeHorizontal => SystemCursorIcon::EwResize,
        CursorIcon::ResizeVertical => SystemCursorIcon::NsResize,
        CursorIcon::ResizeDiagonal => SystemCursorIcon::NwseResize,
        CursorIcon::ResizeAntiDiagonal => SystemCursorIcon::NeswResize,
        CursorIcon::Move => SystemCursorIcon::Move,
        CursorIcon::Grabbing => SystemCursorIcon::Grabbing,
        CursorIcon::Copy => SystemCursorIcon::Copy,
        CursorIcon::Alias => SystemCursorIcon::Alias,
        CursorIcon::NoDrop => SystemCursorIcon::NoDrop,
        _ => SystemCursorIcon::Default,
    }
}

#[cfg(feature = "winit")]
pub(crate) mod winit_bridge {
    //! Translation helpers from `winit` 0.30 events (`RawWinitWindowEvent`) to
    //! `pert-ui` runtime input types.

    use pert_ui::{
        CommandKey, CommandKeyInput, InputOutcome, KeyAction, KeyCode, Modifiers, Point,
        PointerButton, PointerEvent, PointerKind, Runtime, RuntimeError, host::HostIntegration,
    };
    use winit::{
        event::{ElementState, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent},
        keyboard::{
            Key, KeyCode as NativeKey, ModifiersState, NamedKey, NativeKeyCode, PhysicalKey,
        },
        platform::modifier_supplement::KeyEventExtModifierSupplement,
    };

    /// Converts winit modifier flags to `pert-ui`'s [`Modifiers`].
    #[must_use]
    pub(crate) fn modifiers(state: ModifiersState) -> Modifiers {
        Modifiers {
            shift: state.shift_key(),
            control: state.control_key(),
            alt: state.alt_key(),
            super_key: state.super_key(),
        }
    }

    /// Converts a winit [`MouseButton`] to [`PointerButton`].
    #[must_use]
    pub(crate) fn mouse_button(button: MouseButton) -> PointerButton {
        match button {
            MouseButton::Left => PointerButton::Primary,
            MouseButton::Right => PointerButton::Secondary,
            MouseButton::Middle => PointerButton::Middle,
            MouseButton::Back => PointerButton::Back,
            MouseButton::Forward => PointerButton::Forward,
            MouseButton::Other(code) => PointerButton::Other(code),
        }
    }

    /// Translates a winit [`PhysicalKey`] into `pert-ui`'s physical [`KeyCode`].
    #[must_use]
    pub(crate) fn physical_key(key: PhysicalKey) -> KeyCode {
        match key {
            PhysicalKey::Code(code) => match code {
                NativeKey::KeyA => KeyCode::KeyA,
                NativeKey::KeyB => KeyCode::KeyB,
                NativeKey::KeyC => KeyCode::KeyC,
                NativeKey::KeyD => KeyCode::KeyD,
                NativeKey::KeyE => KeyCode::KeyE,
                NativeKey::KeyF => KeyCode::KeyF,
                NativeKey::KeyG => KeyCode::KeyG,
                NativeKey::KeyH => KeyCode::KeyH,
                NativeKey::KeyI => KeyCode::KeyI,
                NativeKey::KeyJ => KeyCode::KeyJ,
                NativeKey::KeyK => KeyCode::KeyK,
                NativeKey::KeyL => KeyCode::KeyL,
                NativeKey::KeyM => KeyCode::KeyM,
                NativeKey::KeyN => KeyCode::KeyN,
                NativeKey::KeyO => KeyCode::KeyO,
                NativeKey::KeyP => KeyCode::KeyP,
                NativeKey::KeyQ => KeyCode::KeyQ,
                NativeKey::KeyR => KeyCode::KeyR,
                NativeKey::KeyS => KeyCode::KeyS,
                NativeKey::KeyT => KeyCode::KeyT,
                NativeKey::KeyU => KeyCode::KeyU,
                NativeKey::KeyV => KeyCode::KeyV,
                NativeKey::KeyW => KeyCode::KeyW,
                NativeKey::KeyX => KeyCode::KeyX,
                NativeKey::KeyY => KeyCode::KeyY,
                NativeKey::KeyZ => KeyCode::KeyZ,
                NativeKey::Digit0 => KeyCode::Digit0,
                NativeKey::Digit1 => KeyCode::Digit1,
                NativeKey::Digit2 => KeyCode::Digit2,
                NativeKey::Digit3 => KeyCode::Digit3,
                NativeKey::Digit4 => KeyCode::Digit4,
                NativeKey::Digit5 => KeyCode::Digit5,
                NativeKey::Digit6 => KeyCode::Digit6,
                NativeKey::Digit7 => KeyCode::Digit7,
                NativeKey::Digit8 => KeyCode::Digit8,
                NativeKey::Digit9 => KeyCode::Digit9,
                NativeKey::F1 => KeyCode::F1,
                NativeKey::F2 => KeyCode::F2,
                NativeKey::F3 => KeyCode::F3,
                NativeKey::F4 => KeyCode::F4,
                NativeKey::F5 => KeyCode::F5,
                NativeKey::F6 => KeyCode::F6,
                NativeKey::F7 => KeyCode::F7,
                NativeKey::F8 => KeyCode::F8,
                NativeKey::F9 => KeyCode::F9,
                NativeKey::F10 => KeyCode::F10,
                NativeKey::F11 => KeyCode::F11,
                NativeKey::F12 => KeyCode::F12,
                NativeKey::Escape => KeyCode::Escape,
                NativeKey::Enter => KeyCode::Enter,
                NativeKey::Tab => KeyCode::Tab,
                NativeKey::Space => KeyCode::Space,
                NativeKey::Backspace => KeyCode::Backspace,
                NativeKey::Delete => KeyCode::Delete,
                NativeKey::Insert => KeyCode::Insert,
                NativeKey::Home => KeyCode::Home,
                NativeKey::End => KeyCode::End,
                NativeKey::PageUp => KeyCode::PageUp,
                NativeKey::PageDown => KeyCode::PageDown,
                NativeKey::ArrowLeft => KeyCode::ArrowLeft,
                NativeKey::ArrowRight => KeyCode::ArrowRight,
                NativeKey::ArrowUp => KeyCode::ArrowUp,
                NativeKey::ArrowDown => KeyCode::ArrowDown,
                NativeKey::ShiftLeft => KeyCode::ShiftLeft,
                NativeKey::ShiftRight => KeyCode::ShiftRight,
                NativeKey::ControlLeft => KeyCode::ControlLeft,
                NativeKey::ControlRight => KeyCode::ControlRight,
                NativeKey::AltLeft => KeyCode::AltLeft,
                NativeKey::AltRight => KeyCode::AltRight,
                NativeKey::SuperLeft => KeyCode::SuperLeft,
                NativeKey::SuperRight => KeyCode::SuperRight,
                NativeKey::CapsLock => KeyCode::CapsLock,
                NativeKey::Minus => KeyCode::Minus,
                NativeKey::Equal => KeyCode::Equal,
                NativeKey::BracketLeft => KeyCode::BracketLeft,
                NativeKey::BracketRight => KeyCode::BracketRight,
                NativeKey::Backslash => KeyCode::Backslash,
                NativeKey::IntlBackslash => KeyCode::IntlBackslash,
                NativeKey::ContextMenu => KeyCode::ContextMenu,
                NativeKey::Semicolon => KeyCode::Semicolon,
                NativeKey::Quote => KeyCode::Quote,
                NativeKey::Backquote => KeyCode::Backquote,
                NativeKey::Comma => KeyCode::Comma,
                NativeKey::Period => KeyCode::Period,
                NativeKey::Slash => KeyCode::Slash,
                other => KeyCode::Native(0x8000_0000 | other as u32),
            },
            PhysicalKey::Unidentified(code) => KeyCode::Native(match code {
                NativeKeyCode::Android(code) | NativeKeyCode::Xkb(code) => code,
                NativeKeyCode::MacOS(code) | NativeKeyCode::Windows(code) => u32::from(code),
                NativeKeyCode::Unidentified => 0,
            }),
        }
    }

    /// Extracts a portable logical [`CommandKey`] from a winit logical [`Key`].
    #[must_use]
    pub(crate) fn logical_key(key: &Key) -> Option<CommandKey> {
        match key {
            Key::Character(text) => {
                let mut chars = text.chars();
                let ch = chars.next()?;
                chars.next().is_none().then_some(CommandKey::Character(ch))
            }
            Key::Named(named) => Some(CommandKey::Named(match named {
                NamedKey::Escape => KeyCode::Escape,
                NamedKey::Enter => KeyCode::Enter,
                NamedKey::Tab => KeyCode::Tab,
                NamedKey::Space => KeyCode::Space,
                NamedKey::Backspace => KeyCode::Backspace,
                NamedKey::Delete => KeyCode::Delete,
                NamedKey::Insert => KeyCode::Insert,
                NamedKey::ContextMenu => KeyCode::ContextMenu,
                NamedKey::Home => KeyCode::Home,
                NamedKey::End => KeyCode::End,
                NamedKey::PageUp => KeyCode::PageUp,
                NamedKey::PageDown => KeyCode::PageDown,
                NamedKey::ArrowLeft => KeyCode::ArrowLeft,
                NamedKey::ArrowRight => KeyCode::ArrowRight,
                NamedKey::ArrowUp => KeyCode::ArrowUp,
                NamedKey::ArrowDown => KeyCode::ArrowDown,
                NamedKey::F1 => KeyCode::F1,
                NamedKey::F2 => KeyCode::F2,
                NamedKey::F3 => KeyCode::F3,
                NamedKey::F4 => KeyCode::F4,
                NamedKey::F5 => KeyCode::F5,
                NamedKey::F6 => KeyCode::F6,
                NamedKey::F7 => KeyCode::F7,
                NamedKey::F8 => KeyCode::F8,
                NamedKey::F9 => KeyCode::F9,
                NamedKey::F10 => KeyCode::F10,
                NamedKey::F11 => KeyCode::F11,
                NamedKey::F12 => KeyCode::F12,
                _ => return None,
            })),
            _ => None,
        }
    }

    /// Per-window raw input tracker retaining last pointer position and
    /// modifier state across Bevy updates.
    #[derive(Clone, Copy, Debug, Default)]
    pub(crate) struct RawInputState {
        last_pointer: Point,
        modifiers: Modifiers,
        modifiers_dirty: bool,
    }

    /// Outcome of forwarding one raw winit window event to `pert-ui`.
    #[derive(Clone, Copy, Debug, Default)]
    pub(crate) struct DispatchSummary {
        pub(crate) pointer_handled: bool,
        pub(crate) key_handled: bool,
    }

    impl RawInputState {
        /// Forwards one winit [`WindowEvent`] to `runtime` in arrival order.
        pub(crate) fn forward(
            &mut self,
            runtime: &mut Runtime,
            event: &WindowEvent,
        ) -> Result<DispatchSummary, RuntimeError> {
            let mut summary = DispatchSummary::default();
            match event {
                WindowEvent::ModifiersChanged(mods) => {
                    self.modifiers = modifiers(mods.state());
                    self.modifiers_dirty = false;
                    runtime.native_modifiers(self.modifiers)?;
                }
                WindowEvent::Focused(false) => {
                    runtime.clear_focus();
                    // Focus loss clears modifiers inside `pert-ui`; re-supply
                    // our last native report before the next discrete input.
                    self.modifiers_dirty = true;
                }
                WindowEvent::CursorMoved { position, .. } => {
                    let viewport = runtime.viewport();
                    if let Ok(pt) = viewport.to_logical(position.x, position.y) {
                        self.last_pointer = pt;
                        let outcome =
                            runtime.pointer_input(PointerEvent::new(pt, PointerKind::Move))?;
                        summary.pointer_handled = outcome == InputOutcome::Handled;
                    }
                }
                WindowEvent::CursorLeft { .. } => {
                    let outcome = runtime
                        .pointer_input(PointerEvent::new(self.last_pointer, PointerKind::Leave))?;
                    summary.pointer_handled = outcome == InputOutcome::Handled;
                }
                WindowEvent::MouseInput { state, button, .. } => {
                    self.resync_modifiers(runtime)?;
                    let btn = mouse_button(*button);
                    let kind = match state {
                        ElementState::Pressed => PointerKind::Press(btn),
                        ElementState::Released => PointerKind::Release(btn),
                    };
                    let outcome =
                        runtime.pointer_input(PointerEvent::new(self.last_pointer, kind))?;
                    summary.pointer_handled = outcome == InputOutcome::Handled;
                }
                WindowEvent::MouseWheel { delta, .. } => {
                    self.resync_modifiers(runtime)?;
                    let (dx, dy) = match delta {
                        MouseScrollDelta::LineDelta(x, y) => {
                            (-f64::from(*x) * 32.0, -f64::from(*y) * 32.0)
                        }
                        MouseScrollDelta::PixelDelta(pos) => {
                            let scale = runtime.viewport().scale();
                            (-pos.x / scale, -pos.y / scale)
                        }
                    };
                    if let Ok(scroll) = Point::new(dx as f32, dy as f32) {
                        let outcome = runtime.pointer_input(PointerEvent::new(
                            self.last_pointer,
                            PointerKind::Scroll(scroll),
                        ))?;
                        summary.pointer_handled = outcome == InputOutcome::Handled;
                    }
                }
                WindowEvent::KeyboardInput {
                    event: key_event,
                    is_synthetic: false,
                    ..
                } => {
                    self.resync_modifiers(runtime)?;
                    summary.key_handled = self.forward_key(runtime, key_event)?;
                }
                _ => {}
            }
            Ok(summary)
        }

        /// Cancels active input after a failed event.
        ///
        /// This clears the runtime's modifiers although the keys may still be
        /// held, and winit reports only changes, so they are supplied again
        /// before the next input.
        pub(crate) fn cancel(&mut self, runtime: &mut Runtime) -> Result<(), RuntimeError> {
            self.modifiers_dirty = true;
            runtime.cancel_input()
        }

        fn resync_modifiers(&mut self, runtime: &mut Runtime) -> Result<(), RuntimeError> {
            if self.modifiers_dirty {
                runtime.native_modifiers(self.modifiers)?;
                self.modifiers_dirty = false;
            }
            Ok(())
        }

        fn forward_key(
            &mut self,
            runtime: &mut Runtime,
            event: &KeyEvent,
        ) -> Result<bool, RuntimeError> {
            let physical = physical_key(event.physical_key);
            let pressed = event.state == ElementState::Pressed;
            let action = match event.state {
                ElementState::Pressed if event.repeat => KeyAction::Repeat,
                ElementState::Pressed => KeyAction::Press,
                ElementState::Released => KeyAction::Release,
            };
            let base = event.key_without_modifiers();
            let text = event.text.as_deref();
            let has_text = text.is_some_and(|s| s.chars().any(|c| !c.is_control()));
            let input = CommandKeyInput {
                physical,
                action,
                base: logical_key(&base),
                logical: logical_key(&event.logical_key),
                has_text,
                composing: matches!(event.logical_key, Key::Dead(_))
                    || (self.modifiers.control && self.modifiers.alt && has_text),
            };
            let dispatch = runtime.command_key_input(input)?;
            if dispatch.deliver_text
                && pressed
                && let Some(text) = text
            {
                let filtered: String = text.chars().filter(|c| !c.is_control()).collect();
                if !filtered.is_empty() {
                    runtime.text_input(&filtered)?;
                }
            }
            Ok(dispatch.handled)
        }
    }
}
