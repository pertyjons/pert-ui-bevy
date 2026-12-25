//! Components drawn for Farseed: the window onto the scene and the instruments
//! no general widget covers.

use super::{
    galaxy::{Galaxy, RADIUS_LY},
    survey::{Seed, system_name},
    terrain::Bands,
    theme::Era,
};
use pert_ui::{GeometryError, Gradient, component::*};
use std::rc::Rc;

/// Where the camera is, as set by dragging the [`SceneView`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Orbit {
    /// Radians around the planet's axis.
    pub(crate) yaw: f32,
    /// Radians above the equator.
    pub(crate) pitch: f32,
    /// Planet radii from the center.
    pub(crate) distance: f32,
}

impl Default for Orbit {
    fn default() -> Self {
        Self {
            yaw: -0.3,
            pitch: 0.35,
            distance: 4.2,
        }
    }
}

impl Orbit {
    pub(crate) const NEAREST: f32 = 1.9;
    pub(crate) const FARTHEST: f32 = 8.0;
    const STEEPEST: f32 = 1.35;

    pub(crate) fn turned(self, yaw: f32, pitch: f32) -> Self {
        Self {
            yaw: (self.yaw + yaw).rem_euclid(std::f32::consts::TAU),
            pitch: (self.pitch + pitch).clamp(-Self::STEEPEST, Self::STEEPEST),
            ..self
        }
    }

    fn zoomed(self, factor: f32) -> Self {
        Self {
            distance: (self.distance * factor).clamp(Self::NEAREST, Self::FARTHEST),
            ..self
        }
    }
}

/// The part of the window left to the 3D scene.
///
/// It is transparent and takes the drags and scrolling the camera needs. The
/// camera is therefore driven by ordinary `pert-ui` input, which already knows
/// what is a panel and what is not.
pub(crate) struct SceneView {
    orbit: Signal<Orbit>,
    title: ReadSignal<String>,
    subtitle: ReadSignal<String>,
    shown: [String; 2],
    grab: Option<Point>,
}

impl SceneView {
    const INSET: f32 = 10.0;

    pub(crate) fn new(
        orbit: Signal<Orbit>,
        title: ReadSignal<String>,
        subtitle: ReadSignal<String>,
    ) -> Self {
        Self {
            orbit,
            title,
            subtitle,
            shown: Default::default(),
            grab: None,
        }
    }

    /// Paints the name of the system in the upper left corner.
    pub(crate) fn paint_title(&self, p: &mut Painter) -> Result<(), DrawError> {
        let room = Some(p.size().width() - 4.0 * Self::INSET);
        let [title, subtitle] = &self.shown;
        let title = p.text(&title.to_uppercase(), room, TextStyle::Heading)?;
        let below = title.size().height();
        let corner = 2.0 * Self::INSET;
        title.paint(
            p,
            Point::new(corner, corner)?,
            p.color(ColorRole::OnSurface),
        )?;
        p.text(subtitle, room, TextStyle::MonospaceCaption)?.paint(
            p,
            Point::new(corner, corner + below + 2.0)?,
            p.color(ColorRole::Secondary),
        )
    }
}

impl Component for SceneView {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.shown = [cx.read_paint(&self.title)?, cx.read_paint(&self.subtitle)?];
        Ok(())
    }

    fn measure(&self, _: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(
            space.width().unwrap_or(320.0),
            space.height().unwrap_or(240.0),
        )?)
    }

    fn focusable(&self) -> bool {
        true
    }

    fn cursor(&self, _: Point) -> Option<CursorIcon> {
        Some(if self.grab.is_some() {
            CursorIcon::Grabbing
        } else {
            CursorIcon::Move
        })
    }

    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        let at = event.position();
        match event.kind() {
            PointerKind::Press(PointerButton::Primary) => {
                cx.request_focus();
                cx.capture_pointer()?;
                self.grab = Some(at);
            }
            PointerKind::Move => {
                let Some(from) = self.grab else {
                    return Ok(InputOutcome::Ignored);
                };
                self.grab = Some(at);
                let orbit = self.orbit.get()?;
                // Slower close to the ground, so that the surface follows.
                let pace = 0.0022 * (orbit.distance - 0.6);
                self.orbit
                    .set(orbit.turned((from.x() - at.x()) * pace, (at.y() - from.y()) * pace))?;
            }
            PointerKind::Release(PointerButton::Primary) if self.grab.is_some() => {
                self.grab = None;
                cx.release_pointer();
            }
            PointerKind::Scroll(by) => {
                self.orbit
                    .set(self.orbit.get()?.zoomed((by.y() * 0.002).exp()))?;
            }
            _ => return Ok(InputOutcome::Ignored),
        }
        Ok(InputOutcome::Handled)
    }

    fn keyboard_event(
        &mut self,
        _: &mut EventContext,
        event: KeyEvent,
        keys: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        if !matches!(
            event.transition,
            KeyTransition::Pressed | KeyTransition::Repeated
        ) {
            return Ok(InputOutcome::Ignored);
        }
        let orbit = self.orbit.get()?;
        self.orbit.set(match keys.control_key(event) {
            KeyCode::ArrowLeft => orbit.turned(-0.1, 0.0),
            KeyCode::ArrowRight => orbit.turned(0.1, 0.0),
            KeyCode::ArrowUp => orbit.turned(0.0, 0.1),
            KeyCode::ArrowDown => orbit.turned(0.0, -0.1),
            KeyCode::PageUp => orbit.zoomed(0.9),
            KeyCode::PageDown => orbit.zoomed(1.1),
            _ => return Ok(InputOutcome::Ignored),
        })?;
        Ok(InputOutcome::Handled)
    }

    fn input_reset(&mut self) {
        self.grab = None;
    }

    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        const INSET: f32 = SceneView::INSET;
        const ARM: f32 = 22.0;
        let (width, height) = (p.size().width(), p.size().height());
        if width < 160.0 || height < 120.0 {
            return Ok(());
        }
        let line = p.color(ColorRole::Outline);
        let thin = StrokeStyle::new(Length::from(1));
        for (x, inward) in [(INSET, 1.0), (width - INSET, -1.0)] {
            for (y, down) in [(INSET, 1.0), (height - INSET, -1.0)] {
                p.stroke_polyline(
                    &[
                        Point::new(x + ARM * inward, y)?,
                        Point::new(x, y)?,
                        Point::new(x, y + ARM * down)?,
                    ],
                    thin,
                    line,
                )?;
            }
        }
        self.paint_title(p)?;
        let room = Some(width - 4.0 * INSET);
        let hint = p.text("drag to orbit   scroll to zoom", room, TextStyle::Caption)?;
        hint.paint(
            p,
            Point::new(
                (width - hint.size().width()) / 2.0,
                height - 2.0 * INSET - hint.size().height(),
            )?,
            p.color(ColorRole::OnSurface),
        )
    }

    fn inspect(&self) -> ComponentDetails {
        ComponentDetails {
            semantics: Some(Semantics::new(SemanticRole::Image).name("Planet")),
            ..ComponentDetails::default()
        }
    }
}

/// The systems around the current one. A click travels there.
pub(crate) struct StarChart {
    galaxy: Rc<Galaxy>,
    seed: Signal<i64>,
    /// The nearest systems with their places on the chart, from -1 through 1.
    /// The first is the current one.
    stars: Vec<(Seed, [f32; 2])>,
    /// Light years from the center to the edge.
    range: f32,
    hovered: Option<Seed>,
}

impl StarChart {
    const STARS: usize = 60;

    pub(crate) fn new(galaxy: Rc<Galaxy>, seed: Signal<i64>) -> Self {
        Self {
            galaxy,
            seed,
            stars: Vec::new(),
            range: 0.0,
            hovered: None,
        }
    }

    fn place(size: Size, [x, y]: [f32; 2]) -> Result<Point, GeometryError> {
        let half = size.width().min(size.height()) / 2.0 - 6.0;
        Point::new(
            size.width() / 2.0 + x * half,
            size.height() / 2.0 + y * half,
        )
    }

    fn system_at(&self, size: Size, at: Point) -> Result<Option<Seed>, GeometryError> {
        let mut nearest = None;
        let mut reach = 16.0;
        for (seed, place) in &self.stars {
            let distance = at.distance(Self::place(size, *place)?);
            if distance < reach {
                reach = distance;
                nearest = Some(*seed);
            }
        }
        Ok(nearest)
    }

    fn hover(&mut self, cx: &EventContext, seed: Option<Seed>) {
        if self.hovered != seed {
            self.hovered = seed;
            cx.invalidate(Invalidation::Paint);
        }
    }
}

impl Component for StarChart {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let seed = cx.read_paint(&self.seed.read_only())?;
        self.hovered = None;
        self.stars.clear();
        let Ok(seed) = Seed::try_from(seed) else {
            return Ok(());
        };
        let here = self.galaxy.place(seed);
        let near = self.galaxy.nearest(here, Self::STARS);
        let range = near.last().map_or(1.0, |(_, distance)| distance.max(1e-6));
        self.range = range * RADIUS_LY;
        self.stars.push((seed, [0.0, 0.0]));
        for (star, _) in near.into_iter().filter(|(star, _)| *star != seed) {
            let place = self.galaxy.place(star);
            let offset = [place.x - here.x, place.y - here.y].map(|side| side / range);
            self.stars.push((star, offset));
        }
        Ok(())
    }

    fn measure(&self, _: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(space.width().unwrap_or(240.0), 200.0)?)
    }

    fn cursor(&self, _: Point) -> Option<CursorIcon> {
        self.hovered.map(|_| CursorIcon::Pointer)
    }

    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        let (Some(at), Some(size)) = (cx.to_local(event.position()), cx.size()) else {
            return Ok(InputOutcome::Ignored);
        };
        match event.kind() {
            PointerKind::Move => {
                let seed = self.system_at(size, at)?;
                self.hover(cx, seed);
            }
            PointerKind::Leave => self.hover(cx, None),
            PointerKind::Press(PointerButton::Primary) => {
                if let Some(seed) = self.system_at(size, at)? {
                    self.seed.set(seed.into())?;
                }
            }
            _ => return Ok(InputOutcome::Ignored),
        }
        Ok(InputOutcome::Handled)
    }

    fn hover_changed(&mut self, cx: &mut EventContext, hovered: bool) {
        if !hovered {
            self.hover(cx, None);
        }
    }

    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let size = p.size();
        let Some((current, center)) = self.stars.first() else {
            return Ok(());
        };
        let here = Self::place(size, *center)?;
        let accent = p.color(ColorRole::Primary);
        let star = p.color(ColorRole::OnSurface);
        let near = p.color(ColorRole::Secondary);
        let thin = StrokeStyle::new(Length::from(1));

        // Distance rings around a soft glow.
        let radius = Self::place(size, [1.0, 0.0])?.x() - here.x();
        let disc = |radius: f32| {
            Rect::new(
                here.x() - radius,
                here.y() - radius,
                2.0 * radius,
                2.0 * radius,
            )
        };
        let glow = Gradient::radial(
            here,
            Size::new(radius, radius)?,
            0.0,
            [
                (0.0, accent.scale_alpha(0.22)?),
                (1.0, accent.scale_alpha(0.02)?),
            ],
        )
        .map_err(|error| RuntimeError::from(ApplicationError::new(error)))?;
        p.fill_ellipse(disc(radius)?, glow)?;
        p.stroke_ellipse(disc(radius)?, thin, accent.scale_alpha(0.5)?)?;
        let grid = p.color(ColorRole::Outline).scale_alpha(0.5)?;
        p.stroke_ellipse(disc(radius / 2.0)?, thin, grid)?;
        let label = p.text(
            &format!("{:.0} ly", self.range),
            None,
            TextStyle::MonospaceMicro,
        )?;
        let corner = Point::new(0.0, size.height() - label.size().height())?;
        label.paint(p, corner, p.color(ColorRole::Muted))?;

        for (seed, place) in self.stars.iter().skip(1) {
            let at = Self::place(size, *place)?;
            // Differs between systems so that the field does not look printed.
            let radius = 1.1 + (seed.get() * 7 % 5) as f32 * 0.25;
            let [x, y] = *place;
            let color = if x.hypot(y) <= 0.5 {
                near
            } else {
                star.scale_alpha(0.65)?
            };
            dot(p, at, radius, color)?;
        }
        for (from, to) in [(-15.0, -6.0), (6.0, 15.0)] {
            p.stroke_polyline(
                &[here.offset(from, 0.0)?, here.offset(to, 0.0)?],
                thin,
                accent,
            )?;
            p.stroke_polyline(
                &[here.offset(0.0, from)?, here.offset(0.0, to)?],
                thin,
                accent,
            )?;
        }
        dot(p, here, 3.0, accent)?;

        let named = self
            .hovered
            .and_then(|hovered| self.stars.iter().find(|(seed, _)| *seed == hovered))
            .copied()
            .unwrap_or((*current, *center));
        let at = Self::place(size, named.1)?;
        if named.0 != *current {
            let ring = Rect::new(at.x() - 5.0, at.y() - 5.0, 10.0, 10.0)?;
            p.stroke_ellipse(ring, thin, near)?;
        }
        let name = p.text(&system_name(named.0), None, TextStyle::Caption)?;
        let (width, height) = (name.size().width(), name.size().height());
        let x = (at.x() + 9.0).min(size.width() - width - 2.0).max(0.0);
        let y = if at.y() > height + 10.0 {
            at.y() - height - 6.0
        } else {
            at.y() + 8.0
        };
        p.fill_rect(
            Rect::new(x - 2.0, y, width + 4.0, height)?,
            p.color(ColorRole::Surface),
        );
        name.paint(p, Point::new(x, y)?, star)
    }

    fn inspect(&self) -> ComponentDetails {
        ComponentDetails {
            semantics: Some(Semantics::new(SemanticRole::Image).name("Star chart")),
            ..ComponentDetails::default()
        }
    }
}

/// One of several pages, all with the same place. The others keep their state
/// but take no part in layout, painting or input.
pub(crate) struct Pages<T> {
    current: ReadSignal<T>,
    pages: Vec<Element>,
    /// The page each child is, by its key.
    keys: Vec<(String, T)>,
    shown: Option<T>,
}

impl<T: Copy + PartialEq + 'static> Pages<T> {
    pub(crate) fn new(
        current: ReadSignal<T>,
        pages: impl IntoIterator<Item = (T, Element)>,
    ) -> Self {
        let (keys, pages) = pages
            .into_iter()
            .map(|(page, element)| ((element.key().to_owned(), page), element))
            .unzip();
        Self {
            current,
            pages,
            keys,
            shown: None,
        }
    }
}

impl<T: Copy + PartialEq + 'static> Component for Pages<T> {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.shown = Some(cx.read(&self.current)?);
        Ok(())
    }

    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.pages)
    }

    fn child_visible(&self, key: &str) -> bool {
        self.keys
            .iter()
            .any(|(name, page)| name == key && self.shown == Some(*page))
    }
}

pub(crate) fn dot(p: &mut Painter, at: Point, radius: f32, color: Color) -> Result<(), DrawError> {
    p.fill_ellipse(
        Rect::new(at.x() - radius, at.y() - radius, 2.0 * radius, 2.0 * radius)?,
        color,
    )
}

/// Elevations around the equator, with the colors of the world they are from.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Profile {
    pub(crate) elevations: Rc<[f32]>,
    pub(crate) bands: Option<Bands>,
}

/// Cross-section of the ground and the sea along the equator.
pub(crate) struct ElevationPlot {
    source: ReadSignal<Profile>,
    era: ReadSignal<Era>,
    shown: Option<(Profile, Era)>,
}

impl ElevationPlot {
    pub(crate) fn new(source: ReadSignal<Profile>, era: ReadSignal<Era>) -> Self {
        Self {
            source,
            era,
            shown: None,
        }
    }
}

impl Component for ElevationPlot {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.shown = Some((cx.read_paint(&self.source)?, cx.read_paint(&self.era)?));
        Ok(())
    }

    fn measure(&self, _: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(space.width().unwrap_or(480.0), 92.0)?)
    }

    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        /// Elevation at the top and, negated, at the bottom of the plot.
        const LIMIT: f32 = 1.5;
        let Some((profile, era)) = &self.shown else {
            return Ok(());
        };
        let (width, height) = (p.size().width(), p.size().height());
        let count = profile.elevations.len();
        if count < 2 {
            return Ok(());
        }
        let y = |elevation: f32| height * (0.5 - elevation.clamp(-LIMIT, LIMIT) / LIMIT * 0.5);
        let ridge = profile
            .elevations
            .iter()
            // Repeats the first point, since the equator is closed.
            .chain(profile.elevations.first())
            .enumerate()
            .map(|(index, elevation)| {
                Point::new(index as f32 / count as f32 * width, y(*elevation))
            })
            .collect::<Result<Vec<_>, _>>()?;

        let line = p.color(ColorRole::Secondary);
        let sea = Rect::new(0.0, y(0.0), width, height - y(0.0))?;
        // A vector display has lines but no fills.
        if let (Some(bands), Era::Survey) = (profile.bands, era) {
            p.fill_rect(sea, line.scale_alpha(0.16)?);
            let ground = PathBuilder::new().move_to(Point::new(0.0, height)?);
            let ground = ridge
                .iter()
                .fold(ground, |path, point| path.line_to(*point))
                .line_to(Point::new(width, height)?)
                .close()
                .build()
                .map_err(DrawError::from)?;
            p.fill_path(&ground, FillRule::NonZero, ground_paint(bands, y)?)?;
        }
        p.stroke_polyline(&ridge, StrokeStyle::new(Length::new(1.5)?), line)?;

        let muted = p.color(ColorRole::Muted);
        p.fill_rect(Rect::new(0.0, y(0.0), width, 1.0)?, muted.scale_alpha(0.7)?);
        for quarter in 0..4 {
            let x = quarter as f32 / 4.0 * width;
            p.fill_rect(Rect::new(x, height - 6.0, 1.0, 6.0)?, muted);
            let label = p.text(
                &format!("{}°", quarter * 90),
                None,
                TextStyle::MonospaceMicro,
            )?;
            let top = height - label.size().height();
            label.paint(p, Point::new(x + 4.0, top)?, muted)?;
        }
        Ok(())
    }

    fn inspect(&self) -> ComponentDetails {
        ComponentDetails {
            semantics: Some(Semantics::new(SemanticRole::Image).name("Elevation profile")),
            ..ComponentDetails::default()
        }
    }
}

/// The colors of the terrain at the elevations they occur at.
fn ground_paint(bands: Bands, y: impl Fn(f32) -> f32) -> Result<Gradient, DrawError> {
    let color = |[r, g, b]: [u8; 3]| Color::from_srgb8(r, g, b, 235);
    Gradient::linear(
        Point::new(0.0, y(1.0))?,
        Point::new(0.0, y(-1.0))?,
        [
            (0.1, color(bands.peak)),
            (0.25, color(bands.rock)),
            (0.45, color(bands.land)),
            (0.5, color(bands.shore)),
            (0.54, color(bands.shallow)),
            (0.8, color(bands.deep)),
        ],
    )
    .map_err(|error| RuntimeError::from(ApplicationError::new(error)).into())
}

/// A row of lamps, lit up to a level.
pub(crate) struct Lamps {
    level: ReadSignal<u32>,
    lit: u32,
}

impl Lamps {
    const COUNT: u32 = 15;

    pub(crate) fn new(level: ReadSignal<u32>) -> Self {
        Self { level, lit: 0 }
    }
}

impl Component for Lamps {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.lit = cx.read_paint(&self.level)?;
        Ok(())
    }

    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(6.0 * Self::COUNT as f32, 12.0)?)
    }

    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let on = p.color(ColorRole::Primary);
        let off = p.color(ColorRole::Outline).scale_alpha(0.5)?;
        let height = p.size().height();
        for lamp in 0..Self::COUNT {
            p.fill_rect(
                Rect::new(6.0 * lamp as f32, 0.0, 4.0, height)?,
                if lamp < self.lit { on } else { off },
            );
        }
        Ok(())
    }

    fn inspect(&self) -> ComponentDetails {
        ComponentDetails {
            semantics: Some(Semantics::new(SemanticRole::Readout).name(format!(
                "Tech level {} of {}",
                self.lit,
                Self::COUNT
            ))),
            ..ComponentDetails::default()
        }
    }
}

/// What a [`Gauge`] shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Reading {
    /// From 0 at the start of the scale through 1 at its end.
    pub(crate) share: f32,
    pub(crate) text: String,
}

/// How the scale of a [`Gauge`] runs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Scale {
    /// From the lower left over the top to the lower right.
    Sweep,
    /// All the way around, from the top.
    Compass,
}

/// A round instrument with a needle.
pub(crate) struct Gauge {
    label: &'static str,
    scale: Scale,
    source: ReadSignal<Reading>,
    shown: Reading,
}

impl Gauge {
    pub(crate) fn new(label: &'static str, scale: Scale, source: ReadSignal<Reading>) -> Self {
        Self {
            label,
            scale,
            source,
            shown: Reading::default(),
        }
    }

    /// Radians clockwise from the top.
    fn angle(&self, share: f32) -> f32 {
        use std::f32::consts::{FRAC_PI_4, TAU};
        match self.scale {
            Scale::Sweep => (share.clamp(0.0, 1.0) - 0.5) * 6.0 * FRAC_PI_4,
            Scale::Compass => share * TAU,
        }
    }
}

impl Component for Gauge {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.shown = cx.read_paint(&self.source)?;
        Ok(())
    }

    fn measure(&self, _: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(84.0, space.height().unwrap_or(110.0))?)
    }

    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        const TICKS: u8 = 12;
        let (width, height) = (p.size().width(), p.size().height());
        let label = p.text(self.label, None, TextStyle::Caption)?;
        let value = p.text(&self.shown.text, None, TextStyle::MonospaceCaption)?;
        let (above, below) = (label.size().height(), value.size().height());
        let radius = (width.min(height - above - below) / 2.0 - 3.0).max(1.0);
        let (x, y) = (width / 2.0, above + (height - above - below) / 2.0);
        let at = |share: f32, reach: f32| {
            let (sin, cos) = self.angle(share).sin_cos();
            Point::new(x + sin * reach * radius, y - cos * reach * radius)
        };
        label.paint(
            p,
            Point::new((width - label.size().width()) / 2.0, 0.0)?,
            p.color(ColorRole::OnSurface),
        )?;
        value.paint(
            p,
            Point::new((width - value.size().width()) / 2.0, height - below)?,
            p.color(ColorRole::Secondary),
        )?;

        let edge = (0..=48)
            .map(|step| at(f32::from(step as u8) / 48.0, 1.0))
            .collect::<Result<Vec<_>, _>>()?;
        let thin = StrokeStyle::new(Length::from(1));
        p.stroke_polyline(&edge, thin, p.color(ColorRole::Outline))?;
        for tick in 0..=TICKS {
            let share = f32::from(tick) / f32::from(TICKS);
            let inner = if tick % 3 == 0 { 0.76 } else { 0.87 };
            p.stroke_polyline(
                &[at(share, inner)?, at(share, 0.97)?],
                thin,
                p.color(ColorRole::Muted),
            )?;
        }
        p.stroke_polyline(
            &[at(self.shown.share, -0.18)?, at(self.shown.share, 0.8)?],
            StrokeStyle::new(Length::from(2)),
            p.color(ColorRole::Primary),
        )?;
        dot(p, Point::new(x, y)?, 3.5, p.color(ColorRole::Primary))
    }

    fn inspect(&self) -> ComponentDetails {
        let name = format!("{}: {}", self.label, self.shown.text);
        ComponentDetails {
            semantics: Some(Semantics::new(SemanticRole::Image).name(name)),
            ..ComponentDetails::default()
        }
    }
}
