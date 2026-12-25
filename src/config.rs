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
    Transparent,
}

/// Configuration for [`crate::PertUiPlugin`].
#[must_use = "pass `PertUiConfig` to `PertUiPlugin::with_config`"]
pub struct PertUiConfig {
    font_source: FontSource,
    background: BackgroundPolicy,
    sync_cursor_icon: bool,
    enable_cpu_texture: bool,
}

impl std::fmt::Debug for PertUiConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PertUiConfig")
            .field("background", &self.background)
            .field("sync_cursor_icon", &self.sync_cursor_icon)
            .field("enable_cpu_texture", &self.enable_cpu_texture)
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
            enable_cpu_texture: cfg!(feature = "cpu"),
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
    /// with `pert-ui-noto`, or `FontSource::none()` for deterministic headless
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

    /// Enables or disables Phase 1 CPU rasterization into a Bevy `Image` asset.
    pub const fn with_cpu_texture(mut self, enabled: bool) -> Self {
        self.enable_cpu_texture = enabled;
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

    /// Whether Phase 1 CPU texture rasterization is enabled.
    #[must_use]
    pub const fn cpu_texture_enabled(&self) -> bool {
        self.enable_cpu_texture
    }

    pub(crate) fn into_parts(self) -> (FontSource, BackgroundPolicy, bool, bool) {
        (
            self.font_source,
            self.background,
            self.sync_cursor_icon,
            self.enable_cpu_texture,
        )
    }
}
