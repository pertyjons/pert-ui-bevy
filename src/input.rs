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
    /// Whether the pointer belongs to `pert-ui`.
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
    /// Whether the pointer belongs to `pert-ui`, so that a game should ignore
    /// its buttons, motion and wheel in this update.
    ///
    /// It does over every visible panel, whether or not that handles clicks,
    /// and everywhere while a dialog blocks the window. An element that fills
    /// the window without being a panel, such as the root of a HUD, must
    /// therefore be marked with [`pert_ui::Element::with_pass_through`].
    ///
    /// A held button stays with the side it was pressed on until it is released,
    /// wherever the pointer goes. When both sides get a button or the wheel in
    /// the same update, the answer is `true`.
    ///
    /// Only the `winit` feature supplies pointer input.
    #[must_use]
    pub const fn wants_pointer(&self) -> bool {
        self.wants_pointer
    }

    /// Whether `pert-ui` currently claims keyboard input (focused control or
    /// handled key dispatch).
    ///
    /// Pressing a button outside the UI takes focus from its controls.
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

    use crate::{PertUiBevyError, PertUiHost};
    use bevy_ecs::entity::Entity;
    use pert_ui::{
        CommandKey, CommandKeyInput, KeyAction, KeyCode, ModalScope, Modifiers, Point,
        PointerButton, PointerEvent, PointerKind, Runtime, RuntimeError, host::HostIntegration,
    };
    #[cfg(not(target_arch = "wasm32"))]
    use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
    use winit::{
        dpi::PhysicalPosition,
        event::{ElementState, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent},
        keyboard::{
            Key, KeyCode as NativeKey, ModifiersState, NamedKey, NativeKeyCode, PhysicalKey,
        },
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

    /// Best guess at what a key types without modifiers, which browsers do not
    /// report.
    ///
    /// The digit row is taken to carry its digit, as on every layout that needs
    /// Shift for another character there. Other keys only lose their case, so a
    /// shortcut on shifted punctuation is not recognized.
    #[cfg(any(test, target_arch = "wasm32"))]
    #[must_use]
    pub(crate) fn unshifted_key(physical: KeyCode, logical: CommandKey) -> CommandKey {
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

    /// Raw input state of the primary window, kept across Bevy updates.
    #[derive(Clone, Debug, Default)]
    pub(crate) struct RawInputState {
        window: Option<Entity>,
        /// Physical, because the scale can change while the pointer rests.
        pointer: PhysicalPosition<f64>,
        /// Whether the pointer is in the window.
        inside: bool,
        /// Held buttons that were pressed outside the UI.
        game_buttons: Vec<PointerButton>,
        /// Last native report. Without one, the runtime derives the modifiers
        /// from the held keys.
        modifiers: Option<Modifiers>,
    }

    /// Outcome of forwarding one raw winit window event to `pert-ui`.
    #[derive(Clone, Copy, Debug, Default)]
    pub(crate) struct DispatchSummary {
        /// The UI got a button or the wheel.
        pub(crate) ui_pointer: bool,
        /// The game got a button.
        pub(crate) game_button: bool,
        pub(crate) key_handled: bool,
    }

    impl DispatchSummary {
        /// Adds a later event of the same update.
        pub(crate) fn add(&mut self, later: Self) {
            self.ui_pointer |= later.ui_pointer;
            self.game_button |= later.game_button;
            self.key_handled |= later.key_handled;
        }
    }

    impl RawInputState {
        /// Forgets the pointer and modifiers of any window other than `window`.
        pub(crate) fn select_window(&mut self, window: Entity) {
            if self.window != Some(window) {
                *self = Self {
                    window: Some(window),
                    ..Self::default()
                };
            }
        }

        /// Forwards one winit [`WindowEvent`] to `host` in arrival order.
        pub(crate) fn forward(
            &mut self,
            host: &mut PertUiHost,
            event: &WindowEvent,
        ) -> Result<DispatchSummary, PertUiBevyError> {
            let mut summary = DispatchSummary::default();
            if matches!(
                event,
                WindowEvent::MouseInput { .. }
                    | WindowEvent::MouseWheel { .. }
                    | WindowEvent::KeyboardInput { .. }
            ) {
                host.flush_now()?;
            }
            if let WindowEvent::Focused(focused) = event {
                if !focused {
                    // Their releases may never arrive.
                    self.game_buttons.clear();
                }
                host.set_focused(*focused);
                return Ok(summary);
            }
            let runtime = host.runtime_mut();
            // The runtime forgets held modifiers when it cancels input or the
            // window is hidden, but winit reports only changes.
            if let Some(modifiers) = self.modifiers {
                runtime.native_modifiers(modifiers)?;
            }
            match event {
                WindowEvent::ModifiersChanged(mods) => {
                    let modifiers = modifiers(mods.state());
                    self.modifiers = Some(modifiers);
                    runtime.native_modifiers(modifiers)?;
                }
                WindowEvent::CursorMoved { position, .. } => {
                    self.pointer = *position;
                    self.inside = true;
                    self.point(runtime, PointerKind::Move)?;
                }
                WindowEvent::CursorLeft { .. } => {
                    self.inside = false;
                    self.point(runtime, PointerKind::Leave)?;
                }
                WindowEvent::MouseInput { state, button, .. } => {
                    let btn = mouse_button(*button);
                    let kind = match state {
                        ElementState::Pressed => PointerKind::Press(btn),
                        ElementState::Released => PointerKind::Release(btn),
                    };
                    self.game_buttons.retain(|held| *held != btn);
                    summary.ui_pointer = self.point(runtime, kind)?;
                    summary.game_button = !summary.ui_pointer;
                    if summary.game_button && *state == ElementState::Pressed {
                        self.game_buttons.push(btn);
                        host.release_focus();
                    }
                }
                WindowEvent::MouseWheel { delta, .. } => {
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
                        summary.ui_pointer = self.point(runtime, PointerKind::Scroll(scroll))?;
                    }
                }
                WindowEvent::KeyboardInput {
                    event: key_event,
                    is_synthetic: false,
                    ..
                } => {
                    summary.key_handled = self.forward_key(runtime, key_event)?;
                }
                _ => {}
            }
            Ok(summary)
        }

        /// Whether the pointer belongs to the UI in the update that `summary` is of.
        pub(crate) fn wants_pointer(&self, host: &PertUiHost, summary: DispatchSummary) -> bool {
            if summary.ui_pointer {
                return true;
            }
            let runtime = host.runtime();
            let state = runtime.interaction_state();
            if state.pointer_captured || state.pointer_buttons_claimed || state.dragging {
                return true;
            }
            // Also in the update that ends a drag of the game over a panel.
            if summary.game_button || !self.game_buttons.is_empty() {
                return false;
            }
            self.inside
                && (matches!(
                    state.modal_scope,
                    ModalScope::Window | ModalScope::Application
                ) || runtime
                    .viewport()
                    .to_logical(self.pointer.x, self.pointer.y)
                    .is_ok_and(|point| runtime.pointer_hits_ui(point)))
        }

        /// Forgets the held buttons, after an error that cancelled all input.
        pub(crate) fn cancel(&mut self) {
            self.game_buttons.clear();
        }

        /// Sends `kind` at the pointer and returns whether the UI owns it. A
        /// position outside the coordinate range is ignored.
        fn point(&self, runtime: &mut Runtime, kind: PointerKind) -> Result<bool, RuntimeError> {
            let viewport = runtime.viewport();
            let Ok(point) = viewport.to_logical(self.pointer.x, self.pointer.y) else {
                return Ok(false);
            };
            let dispatch = runtime.dispatch_pointer(PointerEvent::new(point, kind))?;
            Ok(dispatch.claimed_by_ui)
        }

        fn forward_key(
            &self,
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
            let text = event.text.as_deref();
            let has_text = text.is_some_and(|s| s.chars().any(|c| !c.is_control()));
            let held = self.modifiers.unwrap_or_default();
            let logical = logical_key(&event.logical_key);
            #[cfg(not(target_arch = "wasm32"))]
            let base = logical_key(&event.key_without_modifiers());
            #[cfg(target_arch = "wasm32")]
            let base = logical.map(|key| unshifted_key(physical, key));
            let input = CommandKeyInput {
                physical,
                action,
                base,
                logical,
                has_text,
                composing: matches!(event.logical_key, Key::Dead(_))
                    || (held.control && held.alt && has_text),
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
