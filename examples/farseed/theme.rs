//! The two looks of Farseed, as complete `pert-ui` themes.
//!
//! *Survey* is a ship's instrument: translucent night-blue glass over the scene,
//! amber for what the pilot sets and cyan for what the instruments measure.
//! *1984* is a monochrome vector display: black, white, and nothing else.

use pert_ui::{
    Color, ColorRole, GradientError, Length, MetricRole, OpaqueColor, PaintGroup, PaintRole,
    Palette, RuntimeError, Theme, ThemeCoord, ThemeManager, ThemeMode, ThemePaint, ThemePoint,
    ThemeSource, component::Shape,
};

/// The look of the whole demo, the 3D scene included.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum Era {
    #[default]
    Survey,
    Retro,
}

/// Size of the cut corner that marks a panel.
const PANEL_CUT: u16 = 14;

/// Outline shared by all panels.
pub(crate) const PANEL_SHAPE: Shape = Shape::cut_top_right(Length::from_u16(PANEL_CUT));

/// Selects `era` for every mounted component.
pub(crate) fn apply(themes: &ThemeManager, era: Era) -> Result<(), RuntimeError> {
    themes.set_theme(theme(era)?)?;
    themes.set_mode(ThemeMode::Dark)?;
    Ok(())
}

/// The theme of `era` for panels of thin glass, with the scene behind them.
pub(crate) fn thin(era: Era) -> Result<Theme, RuntimeError> {
    let glass = match era {
        Era::Survey => Color::from_srgb8(9, 17, 31, 176),
        Era::Retro => Color::from_srgb8(0, 0, 0, 176),
    };
    Ok(theme(era)?.with_color(ThemeMode::Dark, ColorRole::Surface, glass))
}

/// The theme of `era`. Only its dark mode is designed.
pub(crate) fn theme(era: Era) -> Result<Theme, RuntimeError> {
    let mut theme = Theme::default().with_palette(ThemeMode::Dark, palette(era)?);
    let square = era == Era::Retro;
    for (role, value) in [
        (MetricRole::CornerRadius, if square { 0 } else { 3 }),
        (MetricRole::BorderWidth, 1),
        (MetricRole::BodySize, 13),
        (MetricRole::CaptionSize, 11),
        (MetricRole::MonospaceSize, 13),
        (MetricRole::HeadingSize, 20),
        (MetricRole::ItemGap, 8),
    ] {
        theme = theme.with_metric_in_all_densities(role, Length::from(value))?;
    }
    if era == Era::Retro {
        return Ok(theme);
    }

    // Lit from above: keys with a bright lip, and glass whose highlight has a
    // fixed height, so that tall and low panels match.
    let keys = fade(
        ThemeCoord::new(1.0, 0.0),
        &[(0.0, tone(0.07)?), (0.5, tone(0.0)?), (1.0, tone(-0.04)?)],
    )?;
    let glass = fade(
        ThemeCoord::new(0.0, 120.0),
        &[(0.0, tone(0.05)?), (1.0, tone(0.0)?)],
    )?;
    Ok(theme
        .with_group_paint(ThemeMode::Dark, PaintGroup::ControlSurface, keys)
        .with_group_paint(ThemeMode::Dark, PaintGroup::PanelSurface, glass)
        // Help must stay readable over anything, so it is a plain fill.
        .with_paint(
            ThemeMode::Dark,
            PaintRole::TooltipBackground,
            ThemePaint::solid(ThemeSource::BASE),
        ))
}

/// A lightness step from the surface's own color.
fn tone(amount: f32) -> Result<ThemeSource, RuntimeError> {
    ThemeSource::base_tone(amount).map_err(theme_error)
}

/// A vertical gradient from the top of a surface to `end`.
fn fade(
    end: Result<ThemeCoord, GradientError>,
    stops: &[(f32, ThemeSource)],
) -> Result<ThemePaint, RuntimeError> {
    let gradient = |end| {
        let top = ThemePoint::fraction(0.0, 0.0)?;
        let bottom = ThemePoint::new(ThemeCoord::new(0.0, 0.0)?, end);
        ThemePaint::linear(top, bottom, stops)
    };
    end.and_then(gradient).map_err(theme_error)
}

fn palette(era: Era) -> Result<Palette, RuntimeError> {
    let black = Color::from_srgb8(0, 0, 0, 255);
    let clear = Color::from_srgb8(0, 0, 0, 0);
    Ok(match era {
        Era::Survey => {
            let amber = Color::from_srgb8(255, 180, 84, 255);
            let cyan = Color::from_srgb8(98, 208, 236, 255);
            let line = Color::from_srgb8(46, 72, 104, 255);
            base([8, 14, 26], [222, 232, 244], [255, 180, 84])?
                .with_color(ColorRole::Primary, amber)
                .with_color(ColorRole::OnPrimary, Color::from_srgb8(24, 14, 2, 255))
                .with_color(ColorRole::Secondary, cyan)
                .with_color(ColorRole::OnSecondary, Color::from_srgb8(2, 18, 26, 255))
                // Clear glass would let a bright planet drown the text.
                .with_color(ColorRole::Surface, Color::from_srgb8(9, 17, 31, 246))
                .with_color(ColorRole::SurfaceHover, Color::from_srgb8(26, 42, 66, 255))
                .with_color(
                    ColorRole::SurfaceContainer,
                    Color::from_srgb8(17, 29, 48, 255),
                )
                .with_color(ColorRole::Muted, Color::from_srgb8(146, 168, 194, 255))
                .with_color(ColorRole::Outline, Color::from_srgb8(62, 90, 124, 255))
                .with_color(ColorRole::Divider, line)
                .with_color(ColorRole::PanelBorder, line)
                .with_color(ColorRole::Button, Color::from_srgb8(30, 48, 74, 255))
                .with_color(ColorRole::ButtonHover, Color::from_srgb8(42, 66, 100, 255))
                .with_color(ColorRole::Tab, Color::from_srgb8(17, 29, 48, 255))
                .with_color(ColorRole::TabSelected, Color::from_srgb8(52, 78, 112, 255))
                .with_color(ColorRole::FocusRing, cyan)
                .with_color(ColorRole::Tooltip, Color::from_srgb8(17, 29, 48, 255))
        }
        Era::Retro => {
            let white = Color::WHITE;
            base([0, 0, 0], [255, 255, 255], [255, 255, 255])?
                .with_color(ColorRole::Primary, white)
                .with_color(ColorRole::OnPrimary, black)
                .with_color(ColorRole::Secondary, white)
                .with_color(ColorRole::OnSecondary, black)
                .with_color(ColorRole::Surface, black)
                .with_color(ColorRole::SurfaceContainer, black)
                .with_color(ColorRole::SurfaceHover, Color::from_srgb8(70, 70, 70, 255))
                .with_color(ColorRole::Muted, Color::from_srgb8(190, 190, 190, 255))
                .with_color(ColorRole::Outline, Color::from_srgb8(150, 150, 150, 255))
                .with_color(ColorRole::Divider, white)
                .with_color(ColorRole::PanelBorder, white)
                .with_color(ColorRole::Button, Color::from_srgb8(48, 48, 48, 255))
                .with_color(ColorRole::ButtonHover, Color::from_srgb8(90, 90, 90, 255))
                .with_color(ColorRole::Tab, black)
                .with_color(ColorRole::TabSelected, Color::from_srgb8(90, 90, 90, 255))
                .with_color(ColorRole::FocusRing, white)
                .with_color(ColorRole::Tooltip, black)
        }
    }
    // The scene shows through wherever no panel is.
    .with_color(ColorRole::Background, clear))
}

/// Derives the roles that are not chosen by hand.
fn base(background: [u8; 3], text: [u8; 3], accent: [u8; 3]) -> Result<Palette, RuntimeError> {
    let color = |[r, g, b]: [u8; 3]| {
        OpaqueColor::try_from(Color::from_srgb8(r, g, b, 255)).map_err(theme_error)
    };
    Palette::from_base(color(background)?, color(text)?, color(accent)?).map_err(theme_error)
}

fn theme_error(error: impl std::error::Error + Send + Sync + 'static) -> RuntimeError {
    pert_ui::ApplicationError::new(error).into()
}
