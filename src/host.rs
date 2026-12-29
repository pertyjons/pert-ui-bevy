//! Main-thread (`!Send`) host owning [`pert_ui::Runtime`].

use crate::{BackgroundPolicy, FrameRevision, PertUiBevyError, PertUiFrame};
use bevy_platform::time::Instant;
use pert_ui::{
    Color, ColorRole, DrawError, Element, PhysicalExtent, Runtime, RuntimeError, ThemeMode,
    Viewport, WidgetId,
    host::{HostIntegration, PresentationStatus, WindowError},
};
use std::{sync::Arc, time::Duration};

/// Maximum number of bounded flushes attempted within a single frame when
/// `Runtime::paint` reports [`DrawError::PendingUpdates`].
///
/// Matches the bound used by `pert-ui`'s native and web hosts so chained
/// commands and derived bindings settle within one frame without risking an
/// infinite loop.
pub const MAX_SETTLE_FLUSHES: usize = 8;

/// Transparent black, validated at compile time.
const TRANSPARENT: Color = match Color::from_linear(0.0, 0.0, 0.0, 0.0) {
    Ok(color) => color,
    Err(_) => panic!("zero is a valid value for every color channel"),
};

/// Main-thread Bevy `NonSend` host around a [`pert_ui::Runtime`].
///
/// `Runtime` is deliberately `!Send` (`Rc`/`RefCell`). Insert or access
/// `PertUiHost` only through `NonSend<PertUiHost>` / `NonSendMut<PertUiHost>`
/// systems on Bevy's main thread.
pub struct PertUiHost {
    runtime: Runtime,
    background: BackgroundPolicy,
    started_at: Instant,
    last_elapsed: Duration,
    last_viewport: Option<Viewport>,
    occluded: bool,
    empty: bool,
    visible: bool,
    focused: bool,
    restore_focus: Option<WidgetId>,
    revision: FrameRevision,
    latest_frame: Option<PertUiFrame>,
    shutdown_errors: Vec<pert_ui::RuntimeError>,
    shut_down: bool,
}

impl std::fmt::Debug for PertUiHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PertUiHost")
            .field("background", &self.background)
            .field("last_elapsed", &self.last_elapsed)
            .field("revision", &self.revision)
            .field("has_frame", &self.latest_frame.is_some())
            .field("shut_down", &self.shut_down)
            .finish_non_exhaustive()
    }
}

impl PertUiHost {
    /// Creates a host owning a new [`Runtime`] configured with `font_source`
    /// and the opaque theme background ([`BackgroundPolicy::Theme`]).
    ///
    /// Call [`Self::apply_background`] to make the background transparent.
    #[must_use]
    pub fn new(font_source: pert_ui::FontSource) -> Self {
        Self {
            runtime: Runtime::with_fonts(font_source),
            background: BackgroundPolicy::Theme,
            started_at: Instant::now(),
            last_elapsed: Duration::ZERO,
            last_viewport: None,
            occluded: false,
            empty: false,
            visible: true,
            focused: true,
            restore_focus: None,
            revision: FrameRevision::default(),
            latest_frame: None,
            shutdown_errors: Vec::new(),
            shut_down: false,
        }
    }

    /// Applies `background` to the active theme.
    ///
    /// [`BackgroundPolicy::Transparent`] replaces the background color of both
    /// theme modes. [`BackgroundPolicy::Theme`] leaves the active theme as it
    /// is and does not restore a background replaced earlier.
    ///
    /// # Errors
    /// Returns [`PertUiBevyError::Runtime`] if the theme cannot be read or
    /// replaced, for example after shutdown. The background is then unchanged.
    pub fn apply_background(
        &mut self,
        background: BackgroundPolicy,
    ) -> Result<(), PertUiBevyError> {
        if background == BackgroundPolicy::Transparent {
            let themes = self.runtime.theme();
            let theme = themes
                .theme()?
                .with_color(ThemeMode::Dark, ColorRole::Background, TRANSPARENT)
                .with_color(ThemeMode::Light, ColorRole::Background, TRANSPARENT);
            themes.set_theme(theme)?;
        }
        self.background = background;
        Ok(())
    }

    /// Borrows the underlying `pert-ui` runtime.
    #[must_use]
    pub fn runtime(&self) -> &Runtime {
        &self.runtime
    }

    /// Mutably borrows the underlying `pert-ui` runtime for mounting trees,
    /// creating signals, or configuring themes on the main thread.
    #[must_use]
    pub fn runtime_mut(&mut self) -> &mut Runtime {
        &mut self.runtime
    }

    /// Lets text controls copy and paste through the desktop's clipboard.
    /// [`crate::PertUiPlugin`] does this for its own host.
    ///
    /// # Errors
    /// Fails after shutdown.
    #[cfg(all(feature = "clipboard", not(target_arch = "wasm32")))]
    pub fn use_desktop_clipboard(&mut self) -> Result<(), PertUiBevyError> {
        let clipboard = crate::clipboard::DesktopClipboard::default();
        Ok(self.runtime.set_clipboard(clipboard)?)
    }

    /// Convenience wrapper around [`Runtime::mount_tree`].
    ///
    /// # Errors
    /// Forwards any [`pert_ui::RuntimeError`] from [`Runtime::mount_tree`].
    pub fn mount_tree(&mut self, root: Element) -> Result<WidgetId, PertUiBevyError> {
        Ok(self.runtime.mount_tree(root)?)
    }

    /// Updates the runtime's primary viewport from physical pixel dimensions
    /// and display scale factor when changed.
    ///
    /// Returns `Ok(true)` if the viewport changed, or `Ok(false)` if unchanged
    /// or empty (zero width or height marks the window hidden until nonzero).
    ///
    /// # Errors
    /// Returns [`PertUiBevyError::Geometry`] or [`PertUiBevyError::Runtime`]
    /// if the extent or scale is rejected by `pert-ui`.
    pub fn sync_viewport(
        &mut self,
        physical_width: u32,
        physical_height: u32,
        scale_factor: f64,
    ) -> Result<bool, PertUiBevyError> {
        if self.shut_down || self.runtime.is_closed() {
            return Ok(false);
        }
        if physical_width == 0 || physical_height == 0 {
            let changed = self.last_viewport.take().is_some();
            self.empty = true;
            self.sync_visibility()?;
            return Ok(changed);
        }
        let extent = PhysicalExtent::new(physical_width, physical_height);
        let viewport = Viewport::from_physical(extent, scale_factor)?;
        let changed = self.last_viewport != Some(viewport);
        if changed {
            self.runtime.set_viewport(viewport)?;
            self.last_viewport = Some(viewport);
        }
        self.empty = false;
        self.sync_visibility()?;
        Ok(changed)
    }

    /// Records whether the window is completely hidden from view.
    ///
    /// While it is, the UI neither animates nor paints, but application timers
    /// and commands still run.
    ///
    /// # Errors
    /// Returns [`PertUiBevyError::Runtime`] if the runtime rejects the change.
    pub fn set_occluded(&mut self, occluded: bool) -> Result<(), PertUiBevyError> {
        if self.shut_down || self.runtime.is_closed() {
            return Ok(());
        }
        self.occluded = occluded;
        self.sync_visibility()
    }

    /// Records whether the window has keyboard focus. A new host assumes it has.
    ///
    /// Losing it ends held input and remembers the focused control, which gets
    /// focus back once the window has it again. Call this before revealing a
    /// window, so that an open dialog does not take focus in the background.
    pub fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
        if !focused {
            self.remember_focus();
            self.runtime.clear_focus();
        }
    }

    /// Takes focus from the UI when a button is pressed outside it, so that keys
    /// reach the game.
    ///
    /// Clearing focus cancels all held input, so a control that holds another
    /// button keeps focus. [`crate::PertUiPlugin`] does this for its own host.
    pub fn release_focus(&mut self) {
        let runtime = &mut self.runtime;
        if runtime.focused().is_some() && !runtime.interaction_state().pointer_buttons_claimed {
            runtime.clear_focus();
        }
    }

    /// Whether the window is currently neither occluded nor empty.
    pub(crate) const fn is_visible(&self) -> bool {
        self.visible
    }

    fn sync_visibility(&mut self) -> Result<(), PertUiBevyError> {
        let visible = !self.empty && !self.occluded;
        if visible != self.visible {
            if !visible {
                // Hiding clears focus inside the runtime.
                self.remember_focus();
            }
            self.runtime.set_window_visible(visible)?;
            self.visible = visible;
            if visible && !self.focused {
                self.runtime.forget_suspended_focus();
            }
        }
        Ok(())
    }

    fn remember_focus(&mut self) {
        if let Some(focused) = self.runtime.focused() {
            self.restore_focus = Some(focused);
        }
    }

    /// Gives focus back to the control that lost it with the window, unless
    /// something else has taken focus or the control can no longer have it.
    fn restore_focus(&mut self) -> Result<(), PertUiBevyError> {
        if !self.focused || !self.visible {
            return Ok(());
        }
        let Some(control) = self.restore_focus.take() else {
            return Ok(());
        };
        let mounted = self.runtime.window_of(&control).is_ok();
        if self.runtime.focused().is_some() || !mounted || !self.runtime.can_focus(&control)? {
            return Ok(());
        }
        match self.runtime.focus(&control) {
            Ok(())
            | Err(RuntimeError::Hidden | RuntimeError::Unmounted | RuntimeError::ModalBlocked) => {
                Ok(())
            }
            Err(err) => Err(err.into()),
        }
    }

    /// Advances the host using a monotonic real-time clock, flushes pending UI
    /// updates, refuses unsupported multi-window presentation requests (Phase 1
    /// behavior), and paints a new [`PertUiFrame`] only when `needs_paint()` is
    /// true.
    ///
    /// Returns `Ok(Some(frame))` when a new revision was produced, or `Ok(None)`
    /// when the UI scene was unchanged.
    ///
    /// # Errors
    /// Returns runtime, draw, or [`PertUiBevyError::UnsettledScene`] errors;
    /// on error the previous [`Self::latest_frame`] remains intact.
    pub fn tick_now(&mut self) -> Result<Option<PertUiFrame>, PertUiBevyError> {
        self.tick_at(self.started_at.elapsed())
    }

    /// Brings the runtime up to the current time without painting.
    ///
    /// Discrete input needs this first: in a reactive app the runtime's clock
    /// has stood still since the last update, so two slow clicks would look
    /// like a double-click. [`crate::PertUiPlugin`] does this for its own host.
    ///
    /// # Errors
    /// Returns what the runtime reports while it updates.
    pub fn flush_now(&mut self) -> Result<(), PertUiBevyError> {
        if self.shut_down || self.runtime.is_closed() {
            return Ok(());
        }
        self.flush_at(self.started_at.elapsed()).map(drop)
    }

    /// Flushes at `now`, or at the latest earlier time if that is later, and
    /// returns the time used.
    fn flush_at(&mut self, now: Duration) -> Result<Duration, PertUiBevyError> {
        let now = now.max(self.last_elapsed);
        self.last_elapsed = now;
        let _report = self.runtime.flush_windows(now)?;
        self.reject_unsupported_presentation_requests()?;
        self.restore_focus()?;
        Ok(now)
    }

    /// Deterministic version of [`Self::tick_now`] taking an explicit monotonic
    /// elapsed timestamp (useful for headless tests).
    ///
    /// # Errors
    /// Returns runtime, draw, or [`PertUiBevyError::UnsettledScene`] errors.
    pub fn tick_at(&mut self, now: Duration) -> Result<Option<PertUiFrame>, PertUiBevyError> {
        if self.shut_down || self.runtime.is_closed() {
            return Ok(None);
        }
        let now = self.flush_at(now)?;

        // Keep the damage of a hidden window until it is shown again.
        if !self.visible || !self.runtime.needs_paint() {
            return Ok(None);
        }

        // Bounded settle loop: `paint()` may return `PendingUpdates` if
        // derived bindings or queued commands scheduled follow-up work.
        for _ in 0..MAX_SETTLE_FLUSHES {
            match self.runtime.paint() {
                Ok(scene) => {
                    self.revision = self.revision.next();
                    let extent = scene.viewport().frame_extent();
                    let frame = PertUiFrame::new(self.revision, Arc::new(scene), extent);
                    self.latest_frame = Some(frame.clone());
                    return Ok(Some(frame));
                }
                Err(DrawError::PendingUpdates) => {
                    let _ = self.runtime.flush_windows(now)?;
                    self.reject_unsupported_presentation_requests()?;
                    if !self.runtime.needs_paint() {
                        return Ok(None);
                    }
                }
                Err(err) => return Err(PertUiBevyError::Draw(err)),
            }
        }

        Err(PertUiBevyError::UnsettledScene {
            flushes: MAX_SETTLE_FLUSHES,
        })
    }

    /// Earliest upcoming `pert-ui` deadline (timers, animations, live sources),
    /// relative to the runtime's monotonic clock.
    #[must_use]
    pub fn next_deadline(&self) -> Option<Duration> {
        self.runtime.application_deadline()
    }

    /// [`Self::next_deadline`] on the system's monotonic clock, or `None` when
    /// nothing is scheduled or the host has shut down.
    #[cfg(all(feature = "winit", not(target_arch = "wasm32")))]
    pub(crate) fn next_wake(&self) -> Option<Instant> {
        if self.shut_down || self.runtime.is_closed() {
            return None;
        }
        self.started_at.checked_add(self.next_deadline()?)
    }

    /// Revision of the latest painted frame ([`FrameRevision::default`] before
    /// the first one).
    #[must_use]
    pub const fn revision(&self) -> FrameRevision {
        self.revision
    }

    /// Most recently painted frame, if any.
    #[must_use]
    pub fn latest_frame(&self) -> Option<&PertUiFrame> {
        self.latest_frame.as_ref()
    }

    /// Whether [`Self::shutdown`] has already run.
    #[must_use]
    pub const fn is_shut_down(&self) -> bool {
        self.shut_down
    }

    /// Shuts down the `pert-ui` runtime and drains retained shutdown errors.
    ///
    /// Safe to call more than once; later calls return the same errors.
    pub fn shutdown(&mut self) -> &[pert_ui::RuntimeError] {
        if !self.shut_down {
            self.runtime.shutdown();
            self.shutdown_errors = self.runtime.take_shutdown_errors();
            self.shut_down = true;
        }
        &self.shutdown_errors
    }

    fn reject_unsupported_presentation_requests(&mut self) -> Result<(), PertUiBevyError> {
        if !self.runtime.has_presentation_requests() {
            return Ok(());
        }
        for request in self.runtime.take_presentation_requests()? {
            request.complete(PresentationStatus::Failed(WindowError::Cancelled))?;
        }
        Ok(())
    }
}

impl Drop for PertUiHost {
    fn drop(&mut self) {
        if !self.shut_down {
            for error in self.shutdown() {
                bevy_log::error!("pert-ui-bevy shutdown error: {error}");
            }
        }
    }
}
