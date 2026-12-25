//! Configuration types for [`crate::PertUiPlugin`].

use pert_ui::FontSource;

/// How the root UI background is treated during presentation.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub enum BackgroundPolicy {
    /// Keep the active `pert-ui` theme background (typical for standalone apps).
    #[default]
    Theme,
    /// Clear the UI target to transparent black so Bevy 2D/3D cameras remain
    /// visible behind non-opaque UI regions (typical for game HUD overlays).
    ///
    /// Transparent elements still claim the pointer: see
    /// [`crate::PertUiInputState::wants_pointer`].
    Transparent,
}

/// What draws the UI into [`crate::PertUiTexture`].
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub enum UiRenderer {
    /// The GPU, if the `gpu` feature is enabled and both the platform and Bevy's
    /// render device support it. Otherwise the CPU, if the `cpu` feature is
    /// enabled.
    ///
    /// In a browser the GPU requires WebGPU, and Bevy's `webgpu` feature. WebGL 2 is
    /// not supported, and is reported in [`crate::PertUiDiagnostics`].
    #[default]
    Automatic,
    /// The CPU. Without the `cpu` feature nothing is drawn.
    Cpu,
    /// Nothing. The scenes are still painted into [`crate::PertUiLatestFrame`].
    Disabled,
}

/// Configuration for [`crate::PertUiPlugin`].
#[must_use = "pass `PertUiConfig` to `PertUiPlugin::with_config`"]
pub struct PertUiConfig {
    pub(crate) font_source: FontSource,
    pub(crate) background: BackgroundPolicy,
    pub(crate) sync_cursor_icon: bool,
    pub(crate) renderer: UiRenderer,
    pub(crate) present_to_window: bool,
}

impl std::fmt::Debug for PertUiConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PertUiConfig")
            .field("background", &self.background)
            .field("sync_cursor_icon", &self.sync_cursor_icon)
            .field("renderer", &self.renderer)
            .field("present_to_window", &self.present_to_window)
            .finish_non_exhaustive()
    }
}

impl Default for PertUiConfig {
    fn default() -> Self {
        #[cfg(feature = "system-fonts")]
        let font_source = pert_ui::system_fonts();
        #[cfg(not(feature = "system-fonts"))]
        let font_source = FontSource::none();
        Self {
            font_source,
            background: BackgroundPolicy::Theme,
            sync_cursor_icon: true,
            renderer: UiRenderer::Automatic,
            present_to_window: cfg!(feature = "present"),
        }
    }
}

impl PertUiConfig {
    /// Creates default configuration (system fonts when the `system-fonts`
    /// feature is enabled, opaque theme background, cursor sync enabled).
    pub fn new() -> Self {
        Self::default()
    }

    /// Supplies an explicit [`FontSource`] (for example `FontSource::fixed`
    /// with fonts of the application, or `FontSource::none()` for deterministic headless
    /// tests).
    pub fn with_font_source(mut self, font_source: FontSource) -> Self {
        self.font_source = font_source;
        self
    }

    /// Selects how the root UI background is handled during presentation.
    pub const fn with_background(mut self, background: BackgroundPolicy) -> Self {
        self.background = background;
        self
    }

    /// Enables or disables syncing `pert-ui`'s resolved cursor icon to Bevy's
    /// primary window entity.
    pub const fn with_cursor_sync(mut self, enabled: bool) -> Self {
        self.sync_cursor_icon = enabled;
        self
    }

    /// Selects what draws the UI into [`crate::PertUiTexture`].
    pub const fn with_renderer(mut self, renderer: UiRenderer) -> Self {
        self.renderer = renderer;
        self
    }

    /// Enables or disables drawing the UI texture over the primary window.
    ///
    /// Disable it to draw [`crate::PertUiTexture`] yourself, for example on a
    /// mesh. Without the `present` feature the setting has no effect.
    pub const fn with_window_presentation(mut self, enabled: bool) -> Self {
        self.present_to_window = enabled;
        self
    }

    /// Configured root background policy.
    #[must_use]
    pub const fn background(&self) -> BackgroundPolicy {
        self.background
    }

    /// Whether cursor icon synchronization is enabled.
    #[must_use]
    pub const fn sync_cursor_icon(&self) -> bool {
        self.sync_cursor_icon
    }

    /// Whether the UI texture is drawn over the primary window.
    #[must_use]
    pub const fn window_presentation_enabled(&self) -> bool {
        self.present_to_window
    }

    /// What is configured to draw the UI.
    #[must_use]
    pub const fn renderer(&self) -> UiRenderer {
        self.renderer
    }
}
