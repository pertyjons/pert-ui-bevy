//! The look of the panels: dark glass with cut corners and neon edges, lit in
//! the color of the cube.

use pert_ui::{
    ApplicationError, Color, ColorRole, FontData, FontRole, Length, MetricRole, OpaqueColor,
    PaintGroup, Palette, Runtime, RuntimeError, Shadow, Theme, ThemeCoord, ThemeMode, ThemePaint,
    ThemePoint, ThemeSource, component::Shape,
};

pub(crate) const PANEL_SHAPE: Shape = Shape::cut_top_right(Length::from_u16(26));
/// The same for something smaller.
pub(crate) const BOX_SHAPE: Shape = Shape::cut_top_right(Length::from_u16(12));
/// The light that a panel throws on the cube.
pub(crate) const GLOW: Shadow = Shadow::new(Length::from_u16(16));

/// The color that everything is lit in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Light {
    /// In degrees.
    hue: f32,
    /// From gray at 0 to 1.
    strength: f32,
}

impl Light {
    /// Whole steps, so that a slow change does not dress the panels every frame.
    pub(crate) fn new(hue: f32, strength: f32) -> Self {
        Self {
            hue: hue.round(),
            strength: (strength * 50.0).round() / 50.0,
        }
    }

    fn color(self, strength: f32, lightness: f32, alpha: f32) -> Result<Color, RuntimeError> {
        let color = bevy::color::Color::hsla(self.hue, self.strength * strength, lightness, alpha);
        let color = color.to_srgba();
        Color::from_srgb(color.red, color.green, color.blue, color.alpha).map_err(theme_error)
    }

    fn theme(self) -> Result<Theme, RuntimeError> {
        let solid = |strength, lightness| self.color(strength, lightness, 1.0);
        let opaque = |color| OpaqueColor::try_from(color).map_err(theme_error);
        let neon = solid(1.0, 0.68)?;
        let edge = solid(0.9, 0.5)?;
        let text = solid(0.6, 0.93)?;
        let palette = Palette::from_base(opaque(solid(0.6, 0.05)?)?, opaque(text)?, opaque(neon)?)
            .map_err(theme_error)?
            .with_color(ColorRole::Background, Color::from_srgb8(0, 0, 0, 0))
            .with_color(ColorRole::Primary, neon)
            .with_color(ColorRole::OnPrimary, solid(0.8, 0.06)?)
            .with_color(ColorRole::Surface, self.color(0.7, 0.035, 0.94)?)
            .with_color(ColorRole::SurfaceContainer, solid(0.6, 0.11)?)
            .with_color(ColorRole::SurfaceHover, self.color(0.8, 0.5, 0.22)?)
            .with_color(ColorRole::Muted, solid(0.4, 0.72)?)
            .with_color(ColorRole::Outline, solid(0.5, 0.3)?)
            .with_color(ColorRole::PanelBorder, neon)
            .with_color(ColorRole::Shadow, self.color(1.0, 0.6, 0.75)?)
            .with_color(ColorRole::FocusRing, text)
            .with_color(ColorRole::Button, solid(0.8, 0.26)?)
            .with_color(ColorRole::ButtonHover, solid(0.85, 0.38)?)
            .with_color(ColorRole::ButtonPressed, edge);
        let mut theme = Theme::default().with_palette(ThemeMode::Dark, palette);
        for (role, value) in [
            (MetricRole::CornerRadius, 3),
            // Also half the thickness of a slider's track.
            (MetricRole::BorderWidth, 2),
            (MetricRole::IconSize, 18),
            (MetricRole::BodySize, 15),
            (MetricRole::CaptionSize, 14),
            (MetricRole::HeadingSize, 19),
        ] {
            theme = theme.with_metric_in_all_densities(role, Length::from(value))?;
        }
        // Lit from above.
        let keys = fade(&[(0.0, tone(0.1)?), (0.5, tone(0.0)?), (1.0, tone(-0.06)?)])?;
        let glass = fade(&[(0.0, tone(0.06)?), (0.45, tone(0.0)?), (1.0, tone(0.03)?)])?;
        Ok(theme
            .with_group_paint(ThemeMode::Dark, PaintGroup::ControlSurface, keys)
            .with_group_paint(ThemeMode::Dark, PaintGroup::PanelSurface, glass))
    }

    /// Lights every component of `ui`.
    pub(crate) fn shine(self, ui: &Runtime) -> Result<(), RuntimeError> {
        let themes = ui.theme();
        themes.set_theme(self.theme()?)?;
        themes.set_mode(ThemeMode::Dark)?;
        Ok(())
    }
}

/// Uses the typefaces in `examples/assets`, which are part of the program. There
/// are no others, so characters these do not have are shown as missing.
pub(crate) fn write(ui: &Runtime) -> Result<(), RuntimeError> {
    let fonts = ui.fonts();
    for (role, face) in [
        (
            FontRole::Body,
            FontData::from_static(include_bytes!("../assets/fonts/ChakraPetch-Medium.ttf")),
        ),
        (
            FontRole::Monospace,
            FontData::from_static(include_bytes!("../assets/fonts/ShareTechMono-Regular.ttf")),
        ),
        (
            FontRole::Heading,
            FontData::from_static(include_bytes!("../assets/fonts/Michroma-Regular.ttf")),
        ),
    ] {
        fonts.set_default(role, fonts.register(face)?)?;
    }
    Ok(())
}

/// A lightness step from the surface's own color.
fn tone(amount: f32) -> Result<ThemeSource, RuntimeError> {
    ThemeSource::base_tone(amount).map_err(theme_error)
}

/// A gradient from the top of a surface to its bottom.
fn fade(stops: &[(f32, ThemeSource)]) -> Result<ThemePaint, RuntimeError> {
    let gradient = || {
        let bottom = ThemePoint::new(ThemeCoord::new(0.0, 0.0)?, ThemeCoord::new(1.0, 0.0)?);
        ThemePaint::linear(ThemePoint::fraction(0.0, 0.0)?, bottom, stops)
    };
    gradient().map_err(theme_error)
}

fn theme_error(error: impl std::error::Error + Send + Sync + 'static) -> RuntimeError {
    ApplicationError::new(error).into()
}
