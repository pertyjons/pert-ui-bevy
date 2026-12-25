//! The galaxy as a chart to pan, zoom and choose a system on.

use super::{
    galaxy::{Galaxy, Place, Route},
    survey::{Seed, system_name},
};
use pert_ui::{GeometryError, component::*};
use std::rc::Rc;

/// The part of the galaxy on show.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct MapView {
    center: Place,
    zoom: f32,
}

impl Default for MapView {
    fn default() -> Self {
        Self {
            center: Place::default(),
            zoom: 1.0,
        }
    }
}

impl MapView {
    const CLOSEST: f32 = 500.0;

    /// A view of a system and those a few jumps away.
    pub(crate) fn around(center: Place) -> Self {
        Self { center, zoom: 45.0 }
    }

    /// Pixels per galaxy radius.
    fn scale(self, size: Size) -> f32 {
        size.width().min(size.height()).max(1.0) * 0.48 * self.zoom
    }

    fn to_screen(self, size: Size, place: Place) -> Result<Point, GeometryError> {
        let scale = self.scale(size);
        Point::new(
            size.width() / 2.0 + (place.x - self.center.x) * scale,
            size.height() / 2.0 + (place.y - self.center.y) * scale,
        )
    }

    fn to_galaxy(self, size: Size, at: Point) -> Place {
        let scale = self.scale(size);
        Place {
            x: self.center.x + (at.x() - size.width() / 2.0) / scale,
            y: self.center.y + (at.y() - size.height() / 2.0) / scale,
        }
    }

    /// Moves what is on show by a distance in pixels.
    fn panned(self, size: Size, x: f32, y: f32) -> Self {
        let scale = self.scale(size);
        Self {
            center: Place {
                x: (self.center.x - x / scale).clamp(-1.0, 1.0),
                y: (self.center.y - y / scale).clamp(-1.0, 1.0),
            },
            ..self
        }
    }

    /// Zooms while keeping what is at `at` in its place.
    fn zoomed(self, size: Size, at: Point, factor: f32) -> Self {
        let held = self.to_galaxy(size, at);
        let next = Self {
            zoom: (self.zoom * factor).clamp(1.0, Self::CLOSEST),
            ..self
        };
        let moved = next.to_galaxy(size, at);
        Self {
            center: Place {
                x: (next.center.x + held.x - moved.x).clamp(-1.0, 1.0),
                y: (next.center.y + held.y - moved.y).clamp(-1.0, 1.0),
            },
            ..next
        }
    }
}

/// What the map shows on top of the stars.
#[derive(Clone)]
pub(crate) struct Course {
    pub(crate) seed: ReadSignal<i64>,
    pub(crate) chosen: Signal<Option<Seed>>,
    pub(crate) route: ReadSignal<Route>,
    /// Longest jump, in galaxy radii.
    pub(crate) reach: ReadSignal<f32>,
}

struct Shown {
    view: MapView,
    here: Option<Seed>,
    chosen: Option<Seed>,
    route: Route,
    reach: f32,
}

struct Press {
    from: Point,
    last: Point,
    dragging: bool,
}

pub(crate) struct GalaxyMap {
    galaxy: Rc<Galaxy>,
    glow: RasterImage,
    view: Signal<MapView>,
    course: Course,
    shown: Option<Shown>,
    press: Option<Press>,
    hovered: Option<Seed>,
}

/// Most stars drawn one by one. A wider view shows an even selection of them.
const MOST_STARS: f32 = 1_400.0;
/// Below this zoom the picture of the galaxy is sharp enough on its own.
const STAR_ZOOM: f32 = 5.0;

impl GalaxyMap {
    /// # Errors
    /// Fails if the picture of the galaxy cannot be made.
    pub(crate) fn new(
        galaxy: Rc<Galaxy>,
        view: Signal<MapView>,
        course: Course,
    ) -> Result<Self, SceneError> {
        Ok(Self {
            glow: glow(&galaxy)?,
            galaxy,
            view,
            course,
            shown: None,
            press: None,
            hovered: None,
        })
    }

    /// Stars drawn in `view`, with their places on the screen.
    fn stars(&self, view: MapView, size: Size) -> Result<Vec<(Seed, Point)>, GeometryError> {
        if view.zoom < STAR_ZOOM {
            return Ok(Vec::new());
        }
        let corner = Point::new(size.width(), size.height())?;
        let visible: Vec<_> = self
            .galaxy
            .between(
                view.to_galaxy(size, Point::ZERO),
                view.to_galaxy(size, corner),
            )
            .collect();
        let share = MOST_STARS / visible.len().max(1) as f32;
        visible
            .into_iter()
            // A fixed order: a star that shows keeps showing closer up.
            .filter(|(seed, _)| rank(*seed) < share)
            .map(|(seed, place)| Ok((seed, view.to_screen(size, place)?)))
            .collect()
    }

    /// The system at a point: a drawn star, or in a wide view any system there.
    fn system_at(&self, size: Size, at: Point) -> Result<Option<Seed>, RuntimeError> {
        const REACH: f32 = 14.0;
        let view = self.view.get()?;
        if view.zoom < STAR_ZOOM {
            let reach = REACH / view.scale(size);
            return Ok(self
                .galaxy
                .within(view.to_galaxy(size, at), reach)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(seed, _)| seed));
        }
        Ok(self
            .stars(view, size)?
            .into_iter()
            .map(|(seed, star)| (seed, star.distance(at)))
            .filter(|(_, distance)| *distance <= REACH)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(seed, _)| seed))
    }

    fn hover(&mut self, cx: &EventContext, seed: Option<Seed>) {
        if self.hovered != seed {
            self.hovered = seed;
            cx.invalidate(Invalidation::Paint);
        }
    }

    fn cancel(&mut self, cx: &EventContext) {
        if self.press.take().is_some() {
            cx.release_pointer();
        }
    }
}

/// From 0 through 1, unrelated to the place of the system.
fn rank(seed: Seed) -> f32 {
    seed.get().wrapping_mul(0x9E37_79B1) as f32 / u32::MAX as f32
}

impl Component for GalaxyMap {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.shown = Some(Shown {
            view: cx.read_paint(&self.view.read_only())?,
            here: Seed::try_from(cx.read_paint(&self.course.seed)?).ok(),
            chosen: cx.read_paint(&self.course.chosen.read_only())?,
            route: cx.read_paint(&self.course.route)?,
            reach: cx.read_paint(&self.course.reach)?,
        });
        Ok(())
    }

    fn measure(&self, _: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(
            space.width().unwrap_or(480.0),
            space.height().unwrap_or(360.0),
        )?)
    }

    fn focusable(&self) -> bool {
        true
    }

    fn cursor(&self, _: Point) -> Option<CursorIcon> {
        Some(match &self.press {
            Some(press) if press.dragging => CursorIcon::Grabbing,
            _ if self.hovered.is_some() => CursorIcon::Pointer,
            _ => CursorIcon::Move,
        })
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
            PointerKind::Press(PointerButton::Primary) => {
                cx.request_focus();
                cx.capture_pointer()?;
                self.press = Some(Press {
                    from: at,
                    last: at,
                    dragging: false,
                });
            }
            PointerKind::Move => {
                if let Some(press) = &mut self.press {
                    press.dragging |= press.from.distance(at) > 4.0;
                    if press.dragging {
                        let (x, y) = (at.x() - press.last.x(), at.y() - press.last.y());
                        press.last = at;
                        self.view.set(self.view.get()?.panned(size, x, y))?;
                    }
                } else {
                    let seed = self.system_at(size, at)?;
                    self.hover(cx, seed);
                }
            }
            PointerKind::Leave => self.hover(cx, None),
            PointerKind::Release(PointerButton::Primary) => {
                let Some(press) = self.press.take() else {
                    return Ok(InputOutcome::Ignored);
                };
                cx.release_pointer();
                if !press.dragging
                    && let Some(seed) = self.system_at(size, at)?
                {
                    self.course.chosen.set(Some(seed))?;
                }
            }
            PointerKind::Scroll(by) => {
                let factor = (-by.y() * 0.004).exp();
                self.view.set(self.view.get()?.zoomed(size, at, factor))?;
                self.hover(cx, None);
            }
            _ => return Ok(InputOutcome::Ignored),
        }
        Ok(InputOutcome::Handled)
    }

    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        event: KeyEvent,
        keys: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        const STEP: f32 = 60.0;
        let Some(size) = cx.size() else {
            return Ok(InputOutcome::Ignored);
        };
        if !matches!(
            event.transition,
            KeyTransition::Pressed | KeyTransition::Repeated
        ) {
            return Ok(InputOutcome::Ignored);
        }
        let view = self.view.get()?;
        let center = Rect::from_size(size).center();
        self.view.set(match keys.control_key(event) {
            KeyCode::ArrowLeft => view.panned(size, STEP, 0.0),
            KeyCode::ArrowRight => view.panned(size, -STEP, 0.0),
            KeyCode::ArrowUp => view.panned(size, 0.0, STEP),
            KeyCode::ArrowDown => view.panned(size, 0.0, -STEP),
            KeyCode::PageUp => view.zoomed(size, center, 1.5),
            KeyCode::PageDown => view.zoomed(size, center, 1.0 / 1.5),
            KeyCode::Home => MapView::default(),
            _ => return Ok(InputOutcome::Ignored),
        })?;
        Ok(InputOutcome::Handled)
    }

    fn hover_changed(&mut self, cx: &mut EventContext, hovered: bool) {
        if !hovered {
            self.hover(cx, None);
        }
    }

    fn cancel_input(&mut self, cx: &mut EventContext) {
        self.cancel(cx);
    }

    fn input_reset(&mut self) {
        self.press = None;
    }

    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let Some(shown) = &self.shown else {
            return Ok(());
        };
        let size = p.size();
        p.with_clip(Rect::from_size(size), |p| self.paint_map(p, shown, size))
    }

    fn inspect(&self) -> ComponentDetails {
        ComponentDetails {
            semantics: Some(Semantics::new(SemanticRole::Image).name("Galaxy")),
            ..ComponentDetails::default()
        }
    }
}

impl GalaxyMap {
    fn paint_map(&self, p: &mut Painter, shown: &Shown, size: Size) -> Result<(), DrawError> {
        let view = shown.view;
        let scale = view.scale(size);
        let accent = p.color(ColorRole::Primary);
        let near = p.color(ColorRole::Secondary);
        let ink = p.color(ColorRole::OnSurface);
        let thin = StrokeStyle::new(Length::from(1));

        // The picture gives way to the stars themselves on the way in.
        let middle = view.to_screen(size, Place::default())?;
        let half = GLOW_EXTENT * scale;
        let fade = (1.2 - view.zoom / 12.0).clamp(0.0, 1.0);
        // Opaque, or the planet behind the panel would show between the stars.
        p.fill_rect(
            Rect::from_size(size),
            p.color(ColorRole::Surface).with_alpha(1.0)?,
        );
        p.draw_image_tinted(
            &self.glow,
            Rect::new(middle.x() - half, middle.y() - half, 2.0 * half, 2.0 * half)?,
            ImageSampling::Linear,
            // The picture is white; the theme colors it.
            ink.with_alpha(fade)?,
        );
        let grid = p.color(ColorRole::Outline).scale_alpha(0.35)?;
        for ring in 1..=4 {
            circle(p, middle, scale * ring as f32 / 4.0, thin, grid)?;
        }

        let here = shown.here.map(|seed| self.galaxy.place(seed));
        if let Some(place) = here {
            let at = view.to_screen(size, place)?;
            let radius = shown.reach * scale;
            if radius > 4.0 {
                circle(p, at, radius, thin, accent.scale_alpha(0.7)?)?;
            }
        }
        let stars = self.stars(view, size)?;
        let named = stars.len() < 45;
        let radius = 1.0 + (view.zoom / 120.0).min(1.8);
        for (seed, at) in &stars {
            let reachable =
                here.is_some_and(|place| self.galaxy.place(*seed).distance(place) <= shown.reach);
            let color = if reachable {
                near
            } else {
                ink.scale_alpha(0.45 + 0.5 * rank(*seed).fract())?
            };
            dot(p, *at, radius, color)?;
            if named {
                let name = p.text(&system_name(*seed), None, TextStyle::Micro)?;
                name.paint(p, at.offset(6.0, 3.0)?, p.color(ColorRole::Muted))?;
            }
        }

        if let Route::Jumps(stops) = &shown.route {
            let way = stops
                .iter()
                .map(|seed| view.to_screen(size, self.galaxy.place(*seed)))
                .collect::<Result<Vec<_>, _>>()?;
            p.stroke_polyline(&way, StrokeStyle::new(Length::new(1.5)?), accent)?;
            // Dots closer than this would only thicken the line.
            if shown.reach * scale > 12.0 {
                for at in &way {
                    dot(p, *at, 2.5, accent)?;
                }
            }
        }
        if let Some(seed) = shown.here {
            self.mark(p, view, size, seed, accent)?;
        }
        if let Some(seed) = shown.chosen.filter(|seed| shown.here != Some(*seed)) {
            self.mark(p, view, size, seed, near)?;
        }
        if let Some(seed) = self.hovered.filter(|_| !named) {
            self.mark(p, view, size, seed, ink)?;
        }

        let hint = p.text(
            "drag to pan   scroll to zoom   click to plot a course",
            None,
            TextStyle::Caption,
        )?;
        let (width, height) = (hint.size().width(), hint.size().height());
        let (x, y) = ((size.width() - width) / 2.0, size.height() - height - 2.0);
        p.fill_rect(
            Rect::new(x - 6.0, y, width + 12.0, height)?,
            p.color(ColorRole::Surface),
        );
        hint.paint(p, Point::new(x, y)?, p.color(ColorRole::Muted))
    }

    /// Rings a system and writes its name beside it.
    fn mark(
        &self,
        p: &mut Painter,
        view: MapView,
        size: Size,
        seed: Seed,
        color: Color,
    ) -> Result<(), DrawError> {
        let at = view.to_screen(size, self.galaxy.place(seed))?;
        if !Rect::from_size(size).contains(at) {
            return Ok(());
        }
        circle(p, at, 6.0, StrokeStyle::new(Length::new(1.5)?), color)?;
        dot(p, at, 2.0, color)?;
        let name = p.text(&system_name(seed), None, TextStyle::Body)?;
        let (width, height) = (name.size().width(), name.size().height());
        let x = if at.x() + width + 16.0 > size.width() {
            at.x() - width - 11.0
        } else {
            at.x() + 11.0
        };
        let y = at.y() - height / 2.0;
        p.fill_rect(
            Rect::new(x - 3.0, y, width + 6.0, height)?,
            p.color(ColorRole::Surface),
        );
        name.paint(p, Point::new(x, y)?, color)
    }
}

fn dot(p: &mut Painter, at: Point, radius: f32, color: Color) -> Result<(), DrawError> {
    p.fill_ellipse(around(at, radius)?, color)
}

fn circle(
    p: &mut Painter,
    at: Point,
    radius: f32,
    style: StrokeStyle,
    color: Color,
) -> Result<(), DrawError> {
    p.stroke_ellipse(around(at, radius)?, style, color)
}

fn around(at: Point, radius: f32) -> Result<Rect, GeometryError> {
    Rect::new(at.x() - radius, at.y() - radius, 2.0 * radius, 2.0 * radius)
}

/// Half the width of the picture, in galaxy radii.
const GLOW_EXTENT: f32 = 1.1;

/// A white picture of the galaxy, as opaque as the systems are dense.
fn glow(galaxy: &Galaxy) -> Result<RasterImage, SceneError> {
    const SIDE: usize = 1024;
    let mut counts = vec![0_u16; SIDE * SIDE];
    for place in galaxy.places() {
        let [x, y] = [place.x, place.y]
            .map(|at| ((at / GLOW_EXTENT + 1.0) / 2.0 * SIDE as f32) as usize)
            .map(|at| at.min(SIDE - 1));
        let count = &mut counts[y * SIDE + x];
        *count = count.saturating_add(1);
    }
    let pixels = counts
        .into_iter()
        .flat_map(|count| {
            let light = 1.0 - (-f32::from(count) * 0.16).exp();
            [255, 255, 255, (light * 235.0) as u8]
        })
        .collect();
    RasterImage::from_srgba8(SIDE as u32, SIDE as u32, pixels)
}
