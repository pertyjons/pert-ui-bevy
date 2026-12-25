//! The flight page: the view with its marks, the scanner and the helm.
//!
//! What is seen changes with nearly every frame, so [`Sight`] is one signal that
//! the components paint from, without another layout.

use super::{
    console::{glass, helped, panel},
    flight::{Body, Ship},
    galaxy::Route,
    instruments::{Gauge, Reading, Scale, dot},
    survey::{Seed, Survey, system_name},
};
use bevy::math::{Vec2, Vec3};
use pert_ui::{ColorRole, TextStyle, component::*, parameter::*, prelude::*};
use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    rc::Rc,
};

/// Farthest the scanner reaches, in radii of the planet.
const SCANNED: f32 = 18.0;
/// Pixels from where the button went down to a full turn.
const FULL_TURN: f32 = 130.0;

/// Something to fly to. Its place in a list says nothing about which it is.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum ContactId {
    Planet,
    #[default]
    Station,
    /// Counted from 1.
    Moon(u8),
}

impl ContactId {
    pub(crate) fn name(self, survey: &Survey) -> String {
        match self {
            Self::Planet => survey.name.clone(),
            Self::Station => format!("{} Port", survey.name),
            Self::Moon(number) => {
                const ROMAN: [&str; 8] = ["I", "II", "III", "IV", "V", "VI", "VII", "VIII"];
                match ROMAN.get(usize::from(number).wrapping_sub(1)) {
                    Some(roman) => format!("{} {roman}", survey.name),
                    None => format!("{} {number}", survey.name),
                }
            }
        }
    }
}

/// Something seen from the ship.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Contact {
    pub(crate) id: ContactId,
    pub(crate) name: String,
    /// To the right, up and back from the pilot, in radii of the planet.
    pub(crate) place: Vec3,
    pub(crate) radius: f32,
    /// Whether the planet is in the way.
    pub(crate) hidden: bool,
}

/// How far a jump has come, each part from 0 to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Phase {
    #[default]
    Cruise,
    Spool(f32),
    Tunnel(f32),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Sight {
    pub(crate) contacts: Rc<[Contact]>,
    pub(crate) altitude: f32,
    pub(crate) heat: f32,
    pub(crate) phase: Phase,
}

impl Sight {
    fn contact(&self, id: ContactId) -> Option<&Contact> {
        self.contacts.iter().find(|contact| contact.id == id)
    }
}

/// Something the pilot asks for once.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Order {
    Aim(ContactId),
    NextTarget,
    Autopilot,
    Jump,
}

/// What the page tells the ship.
#[derive(Debug, Default)]
pub(crate) struct Helm {
    stick: Cell<Vec2>,
    /// Change of the throttle since it was last asked for.
    nudge: Cell<f32>,
    orders: RefCell<Vec<Order>>,
}

impl Helm {
    pub(crate) fn stick(&self) -> Vec2 {
        self.stick.get()
    }

    pub(crate) fn nudge(&self) -> f32 {
        self.nudge.take()
    }

    pub(crate) fn orders(&self) -> Vec<Order> {
        self.orders.take()
    }

    fn ask(&self, order: Order) {
        self.orders.borrow_mut().push(order);
    }

    /// Forgets everything, for a page that was left.
    pub(crate) fn release(&self) {
        self.stick.take();
        self.nudge.take();
        self.orders.take();
    }
}

/// What the page shares with the ship.
pub(crate) struct Cockpit {
    pub(crate) helm: Rc<Helm>,
    pub(crate) target: Signal<ContactId>,
    pub(crate) autopilot: Signal<bool>,
    /// Where a jump leads.
    pub(crate) destination: ReadSignal<Seed>,
    pub(crate) sight: Signal<Sight>,
    throttle: Parameter<f32>,
    throttle_host: ParameterHost<f32>,
    speed: Signal<Reading>,
    altitude: Signal<Reading>,
    heat: Signal<Reading>,
    charge: Signal<Reading>,
    distance: Signal<String>,
    name: Signal<String>,
    ready: Signal<bool>,
}

fn set<T: PartialEq + Clone + 'static>(signal: &Signal<T>, value: T) -> Result<(), RuntimeError> {
    if signal.get()? == value {
        return Ok(());
    }
    signal.set(value)
}

impl Cockpit {
    /// Describes the page. Jumps lead along `route`, or anywhere without one.
    pub(crate) fn describe(
        ui: &mut Runtime,
        seed: &Signal<i64>,
        route: ReadSignal<Route>,
    ) -> Result<(Self, Column), RuntimeError> {
        let destination = ReadSignal::combine((seed.read_only(), route), |(seed, route)| {
            route
                .first_stop()
                .unwrap_or_else(|| Seed::try_from(*seed).unwrap_or(Seed::HOME).jump())
        })?;
        let (throttle, throttle_host) = ui.parameter(
            ParameterId::new(1, 200, "throttle")?,
            ParameterSpec::new("Throttle", 0.0, 100.0, 35.0)?,
        )?;
        let cockpit = Self {
            helm: Rc::default(),
            target: ui.signal(ContactId::default()),
            autopilot: ui.signal(false),
            destination,
            sight: ui.signal(Sight {
                contacts: [].into(),
                altitude: 0.0,
                heat: 0.0,
                phase: Phase::Cruise,
            }),
            throttle,
            throttle_host,
            speed: ui.signal(Reading::default()),
            altitude: ui.signal(Reading::default()),
            heat: ui.signal(Reading::default()),
            charge: ui.signal(Reading::default()),
            distance: ui.signal(String::new()),
            name: ui.signal(String::new()),
            ready: ui.signal(false),
        };
        let page = cockpit.page()?;
        Ok((cockpit, page))
    }

    fn page(&self) -> Result<Column, RuntimeError> {
        let gauge = |label, reading: &Signal<Reading>| {
            Gauge::new(label, Scale::Sweep, reading.read_only()).key(label)
        };
        let gauges = Row::new([
            gauge("Speed", &self.speed),
            gauge("Altitude", &self.altitude),
            gauge("Hull heat", &self.heat),
            gauge("Drive", &self.charge),
        ])
        .align(Align::Stretch)
        .gap(6);
        let scanner = Row::new([
            Scanner {
                helm: self.helm.clone(),
                source: self.sight.read_only(),
                target: self.target.read_only(),
                shown: None,
            }
            .key("scanner")
            .with_grow(1),
            Compass {
                source: self.sight.read_only(),
                target: self.target.read_only(),
                place: None,
            }
            .key("compass"),
        ])
        .align(Align::Stretch)
        .gap(8);
        let instruments = Row::new([
            glass(gauges.key("gauges")).key("gauges-panel"),
            panel("Scanner", scanner.key("content").with_grow(1))
                .key("scanner-panel")
                .with_grow(1),
            panel("Helm", self.controls()?.key("controls"))
                .preferred_size(Size::new(300.0, 0.0)?)
                .key("helm"),
        ])
        .align(Align::Stretch)
        .gap(8);
        let view = FlightView {
            helm: self.helm.clone(),
            source: self.sight.read_only(),
            target: self.target.read_only(),
            destination: self.destination.clone(),
            shown: None,
            grab: None,
            keys: HashSet::new(),
        };
        Ok(Column::new([
            view.key("cockpit-view").with_grow(1),
            Container::new(instruments.key("row"))
                .limits(Size::new(0.0, 182.0)?, Some(Size::new(10_000.0, 182.0)?))?
                .key("instruments"),
        ])
        .align(Align::Stretch)
        .gap(8))
    }

    fn controls(&self) -> Result<Column, RuntimeError> {
        let order = |label: ReadSignal<String>, help: &str, order: Order| {
            let helm = self.helm.clone();
            let button = Button::new(label, move |_| {
                helm.ask(order);
                Ok(())
            });
            (button, help.to_owned())
        };
        let pilot = self
            .autopilot
            .map(|on| if *on { "Take the helm" } else { "Autopilot" }.to_owned())?;
        let (pilot, pilot_help) = order(
            pilot,
            "Let the ship fly to the target (P)",
            Order::Autopilot,
        );
        let next = self.target.map(|_| "Next target".to_owned())?;
        let (next, next_help) = order(next, "Aim at something else (T)", Order::NextTarget);
        let jump = self
            .destination
            .map(|seed| format!("Jump to {}", system_name(*seed)))?;
        let (jump, jump_help) = order(
            jump,
            "The next stop of the course from the galaxy page, or a system far from here (J)",
            Order::Jump,
        );
        let throttle = Slider::new(self.throttle.clone())
            .show_value(true)
            .unit("%")
            .decimal_places(0)
            .map_err(ApplicationError::new)?;
        Ok(Column::new([
            Row::new([
                Label::new(self.name.read_only())
                    .color_role(ColorRole::Primary)
                    .key("target")
                    .with_grow(1),
                Label::new(self.distance.read_only()).key("distance"),
            ])
            .gap(8)
            .key("aim"),
            throttle.key("throttle"),
            Row::new([
                helped(next, next_help).key("next-target").with_grow(1),
                helped(pilot, pilot_help).key("autopilot").with_grow(1),
            ])
            .gap(8)
            .key("steering"),
            helped(jump.enabled(self.ready.read_only()), jump_help).key("hyperspace"),
        ])
        .align(Align::Stretch)
        .gap(6))
    }

    /// From 0 through 1.
    pub(crate) fn throttle(&self) -> Result<f32, RuntimeError> {
        Ok(self.throttle.snapshot().get()?.effective / 100.0)
    }

    pub(crate) fn set_throttle(&self, share: f32) -> Result<(), RuntimeError> {
        let percent = (share.clamp(0.0, 1.0) * 100.0).round();
        if self.throttle.snapshot().get()?.effective == percent {
            return Ok(());
        }
        self.throttle_host.write_base(percent)
    }

    /// Shows what the ship sees and does.
    pub(crate) fn show(
        &self,
        ship: &Ship,
        survey: &Survey,
        bodies: &[Body],
    ) -> Result<(), RuntimeError> {
        let sight = ship.sight(survey, bodies);
        let radius = survey.radius_km as f32;
        for (signal, share, text) in [
            (
                &self.speed,
                ship.speed,
                format!("{:.1} Mm/s", ship.speed * radius / 1_000.0),
            ),
            (
                &self.altitude,
                (sight.altitude / 8.0).sqrt(),
                format!("{:.1} Mm", sight.altitude * radius / 1_000.0),
            ),
            (
                &self.heat,
                ship.heat,
                format!("{:.0} °C", 20.0 + ship.heat * 1_400.0),
            ),
            (
                &self.charge,
                ship.charge,
                format!("{:.0} %", (ship.charge * 100.0).floor()),
            ),
        ] {
            // A needle is not seen to move by less.
            let share = (share * 200.0).round() / 200.0;
            set(signal, Reading { share, text })?;
        }
        if let Some(contact) = sight.contact(self.target.get()?) {
            set(&self.name, contact.name.clone())?;
            set(&self.distance, distance(contact, radius))?;
        }
        set(&self.ready, ship.ready())?;
        set(&self.sight, sight)
    }
}

/// From the ship to the surface of `contact`, for a planet of `radius` km.
fn distance(contact: &Contact, radius: f32) -> String {
    let km = (contact.place.length() - contact.radius).max(0.0) * radius;
    format!("{:.1} Mm", km / 1_000.0)
}

/// Where a place before the pilot is seen in a view of `size`, or `None` for one
/// behind.
pub(crate) fn project(place: Vec3, size: Vec2) -> Option<Vec2> {
    let ahead = -place.z;
    if ahead <= 1e-3 {
        return None;
    }
    let scale = size.y / 2.0 / (super::deck::FIELD_OF_VIEW / 2.0).tan() / ahead;
    Some(size / 2.0 + Vec2::new(place.x, -place.y) * scale)
}

/// Half the width a contact is seen with.
fn seen_radius(contact: &Contact, size: Vec2) -> f32 {
    let distance = contact.place.length().max(contact.radius * 1.01);
    let outline = contact.radius / (distance.powi(2) - contact.radius.powi(2)).sqrt();
    outline * size.y / 2.0 / (super::deck::FIELD_OF_VIEW / 2.0).tan()
}

fn at(place: Vec2) -> Result<Point, pert_ui::GeometryError> {
    Point::new(place.x, place.y)
}

fn thin() -> StrokeStyle {
    StrokeStyle::new(Length::from(1))
}

/// The view ahead. A drag or the arrow keys steer.
pub(crate) struct FlightView {
    helm: Rc<Helm>,
    source: ReadSignal<Sight>,
    target: ReadSignal<ContactId>,
    destination: ReadSignal<Seed>,
    shown: Option<(Sight, ContactId, Seed)>,
    /// Where the button went down, where it is now, and if that was ever apart.
    grab: Option<(Vec2, Vec2, Moved)>,
    /// The arrow keys that are held.
    keys: HashSet<KeyCode>,
}

/// Tells a click from a drag.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Moved {
    Not,
    Away,
}

impl FlightView {
    fn steer(&self) {
        let dragged = match self.grab {
            Some((from, to, Moved::Away)) => {
                let offset = (to - from) / FULL_TURN;
                Vec2::new(offset.x, -offset.y)
            }
            _ => Vec2::ZERO,
        };
        let held = |key| f32::from(u8::from(self.keys.contains(&key)));
        let keys = Vec2::new(
            held(KeyCode::ArrowRight) - held(KeyCode::ArrowLeft),
            held(KeyCode::ArrowUp) - held(KeyCode::ArrowDown),
        );
        self.helm
            .stick
            .set((dragged + keys).clamp(Vec2::NEG_ONE, Vec2::ONE));
    }

    /// What is seen at a place, a small thing before a large one.
    fn contact_at(&self, place: Vec2, size: Vec2) -> Option<ContactId> {
        let (sight, ..) = self.shown.as_ref()?;
        sight
            .contacts
            .iter()
            .filter(|contact| !contact.hidden)
            .filter_map(|contact| {
                let reach = seen_radius(contact, size).max(16.0);
                let seen = project(contact.place, size)?;
                (seen.distance(place) <= reach).then_some((reach, contact.id))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, id)| id)
    }

    fn paint_contact(
        &self,
        p: &mut Painter,
        contact: &Contact,
        target: bool,
        size: Vec2,
    ) -> Result<(), DrawError> {
        let color = p.color(if target {
            ColorRole::Primary
        } else {
            ColorRole::Secondary
        });
        let seen = project(contact.place, size);
        let inside = seen.is_some_and(|seen| {
            seen.cmpge(Vec2::splat(12.0)).all() && seen.cmple(size - 12.0).all()
        });
        let Some(seen) = seen.filter(|_| inside) else {
            return if target {
                paint_way(p, contact.place, size, color)
            } else {
                Ok(())
            };
        };
        if contact.hidden && !target {
            return Ok(());
        }
        let reach = (seen_radius(contact, size) * 1.08).max(9.0);
        if target {
            let arm = (reach * 0.3).clamp(5.0, 26.0);
            for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                let corner = seen + Vec2::new(x, y) * reach;
                p.stroke_polyline(
                    &[
                        at(corner - Vec2::X * x * arm)?,
                        at(corner)?,
                        at(corner - Vec2::Y * y * arm)?,
                    ],
                    StrokeStyle::new(Length::from(2)),
                    color,
                )?;
            }
        }
        let name = p.text(&contact.name, None, TextStyle::Caption)?;
        // Beside something small, and within something large.
        let beside = Vec2::new(reach + 6.0, -reach);
        let place = (seen + beside).clamp(
            Vec2::splat(8.0),
            (size - Vec2::new(name.size().width() + 8.0, 40.0)).max(Vec2::splat(8.0)),
        );
        name.paint(p, at(place)?, color)
    }
}

/// An arrow at the edge toward something out of sight.
fn paint_way(p: &mut Painter, place: Vec3, size: Vec2, color: Color) -> Result<(), DrawError> {
    let way = Vec2::new(place.x, -place.y)
        .try_normalize()
        .unwrap_or(Vec2::Y);
    let middle = size / 2.0 + way * (size.min_element() / 2.0 - 34.0);
    let side = way.perp() * 8.0;
    p.stroke_polyline(
        &[
            at(middle - way * 8.0 + side)?,
            at(middle + way * 8.0)?,
            at(middle - way * 8.0 - side)?,
        ],
        StrokeStyle::new(Length::from(2)),
        color,
    )
}

fn paint_centered(
    p: &mut Painter,
    text: &str,
    style: TextStyle,
    y: f32,
    color: Color,
) -> Result<(), DrawError> {
    let width = p.size().width();
    let text = p.text(text, Some(width), style)?;
    text.paint(
        p,
        Point::new((width - text.size().width()) / 2.0, y)?,
        color,
    )
}

impl Component for FlightView {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.shown = Some((
            cx.read_paint(&self.source)?,
            cx.read_paint(&self.target)?,
            cx.read_paint(&self.destination)?,
        ));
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
        Some(CursorIcon::Move)
    }

    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        let (Some(here), Some(size)) = (cx.to_local(event.position()), cx.size()) else {
            return Ok(InputOutcome::Ignored);
        };
        let here = Vec2::new(here.x(), here.y());
        match event.kind() {
            PointerKind::Press(PointerButton::Primary) => {
                cx.request_focus();
                cx.capture_pointer()?;
                self.grab = Some((here, here, Moved::Not));
            }
            PointerKind::Move => {
                let Some((from, to, moved)) = &mut self.grab else {
                    return Ok(InputOutcome::Ignored);
                };
                *to = here;
                if from.distance(here) > 5.0 {
                    *moved = Moved::Away;
                }
                cx.invalidate(Invalidation::Paint);
            }
            PointerKind::Release(PointerButton::Primary) if self.grab.is_some() => {
                cx.release_pointer();
                cx.invalidate(Invalidation::Paint);
                if let Some((.., Moved::Not)) = self.grab.take()
                    && let Some(id) = self.contact_at(here, Vec2::new(size.width(), size.height()))
                {
                    self.helm.ask(Order::Aim(id));
                }
            }
            PointerKind::Scroll(by) => {
                self.helm.nudge.set(self.helm.nudge.get() - by.y() * 0.001);
            }
            _ => return Ok(InputOutcome::Ignored),
        }
        self.steer();
        Ok(InputOutcome::Handled)
    }

    fn keyboard_event(
        &mut self,
        _: &mut EventContext,
        event: KeyEvent,
        keys: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        let key = keys.control_key(event);
        let steers = matches!(
            key,
            KeyCode::ArrowLeft | KeyCode::ArrowRight | KeyCode::ArrowUp | KeyCode::ArrowDown
        );
        match (event.transition, key) {
            (KeyTransition::Released | KeyTransition::UnmatchedRelease, _) if steers => {
                self.keys.remove(&key);
            }
            (KeyTransition::Pressed | KeyTransition::Repeated, _) if steers => {
                self.keys.insert(key);
            }
            (KeyTransition::Pressed | KeyTransition::Repeated, KeyCode::KeyW | KeyCode::PageUp) => {
                self.helm.nudge.set(self.helm.nudge.get() + 0.05);
            }
            (
                KeyTransition::Pressed | KeyTransition::Repeated,
                KeyCode::KeyS | KeyCode::PageDown,
            ) => {
                self.helm.nudge.set(self.helm.nudge.get() - 0.05);
            }
            (KeyTransition::Pressed, KeyCode::KeyT) => self.helm.ask(Order::NextTarget),
            (KeyTransition::Pressed, KeyCode::KeyP) => self.helm.ask(Order::Autopilot),
            (KeyTransition::Pressed, KeyCode::KeyJ) => self.helm.ask(Order::Jump),
            _ => return Ok(InputOutcome::Ignored),
        }
        self.steer();
        Ok(InputOutcome::Handled)
    }

    fn input_reset(&mut self) {
        self.grab = None;
        self.keys.clear();
        self.steer();
    }

    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let size = Vec2::new(p.size().width(), p.size().height());
        let Some((sight, target, destination)) = &self.shown else {
            return Ok(());
        };
        if size.x < 160.0 || size.y < 120.0 {
            return Ok(());
        }
        let bright = p.color(ColorRole::OnSurface);
        let line = p.color(ColorRole::Primary);
        let middle = size / 2.0;
        match sight.phase {
            Phase::Tunnel(_) => {
                return paint_centered(p, "HYPERSPACE", TextStyle::Heading, size.y * 0.72, line);
            }
            Phase::Spool(share) => {
                let words = format!("JUMPING TO {}", system_name(*destination).to_uppercase());
                paint_centered(p, &words, TextStyle::Heading, size.y * 0.72, line)?;
                let bar = 260.0;
                let left = middle.x - bar / 2.0;
                let top = size.y * 0.72 + 34.0;
                p.fill_rect(Rect::new(left, top, bar, 4.0)?, p.color(ColorRole::Outline));
                p.fill_rect(Rect::new(left, top, bar * share, 4.0)?, line);
            }
            Phase::Cruise => {}
        }
        for contact in sight.contacts.iter() {
            self.paint_contact(p, contact, contact.id == *target, size)?;
        }
        for way in [Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y] {
            p.stroke_polyline(
                &[at(middle + way * 7.0)?, at(middle + way * 17.0)?],
                thin(),
                bright,
            )?;
        }
        if let Some((from, to, Moved::Away)) = self.grab {
            let to = from + (to - from).clamp_length_max(FULL_TURN);
            p.stroke_polyline(&[at(from)?, at(to)?], thin(), line)?;
            dot(p, at(to)?, 4.0, line)?;
        }
        let warning = if sight.heat > 0.6 {
            Some("HULL HEAT")
        } else if sight.altitude < 0.3 {
            Some("PULL UP")
        } else {
            None
        };
        if let Some(warning) = warning {
            let color = p.color(ColorRole::Error);
            paint_centered(p, warning, TextStyle::Heading, size.y * 0.2, color)?;
        }
        let hint = "drag or arrow keys to steer   scroll or W S for speed   click to aim";
        paint_centered(p, hint, TextStyle::Caption, size.y - 26.0, bright)
    }

    fn inspect(&self) -> ComponentDetails {
        ComponentDetails {
            semantics: Some(Semantics::new(SemanticRole::Image).name("View ahead")),
            ..ComponentDetails::default()
        }
    }
}

/// Everything around the ship, seen from behind and above it. The stalk of a
/// contact shows how far above or below the ship it is.
pub(crate) struct Scanner {
    helm: Rc<Helm>,
    source: ReadSignal<Sight>,
    target: ReadSignal<ContactId>,
    shown: Option<(Sight, ContactId)>,
}

impl Scanner {
    /// Where a contact stands on the disc, and the top of its stalk.
    pub(crate) fn place(contact: Vec3, size: Vec2) -> (Vec2, Vec2) {
        let distance = contact.length().max(1e-6);
        // Near things are the ones to tell apart.
        let shown = contact / distance * (distance / SCANNED).min(1.0).sqrt();
        let half = Self::half(size);
        let foot = size / 2.0 + Vec2::new(shown.x * half.x, shown.z * half.y);
        (foot, foot - Vec2::Y * shown.y * half.y)
    }

    fn half(size: Vec2) -> Vec2 {
        let height = (size.y / 2.0 - 4.0).max(1.0);
        Vec2::new((size.x / 2.0 - 6.0).clamp(1.0, height * 3.2), height)
    }
}

impl Component for Scanner {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.shown = Some((cx.read_paint(&self.source)?, cx.read_paint(&self.target)?));
        Ok(())
    }

    fn measure(&self, _: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(
            space.width().unwrap_or(300.0),
            space.height().unwrap_or(120.0),
        )?)
    }

    fn cursor(&self, _: Point) -> Option<CursorIcon> {
        Some(CursorIcon::Pointer)
    }

    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        if event.kind() != PointerKind::Press(PointerButton::Primary) {
            return Ok(InputOutcome::Ignored);
        }
        if let (Some(here), Some(size), Some((sight, _))) =
            (cx.to_local(event.position()), cx.size(), &self.shown)
        {
            let here = Vec2::new(here.x(), here.y());
            let size = Vec2::new(size.width(), size.height());
            let nearest = sight
                .contacts
                .iter()
                .map(|contact| {
                    (
                        Self::place(contact.place, size).1.distance(here),
                        contact.id,
                    )
                })
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((_, id)) = nearest.filter(|(distance, _)| *distance < 18.0) {
                self.helm.ask(Order::Aim(id));
            }
        }
        Ok(InputOutcome::Handled)
    }

    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let size = Vec2::new(p.size().width(), p.size().height());
        let half = Self::half(size);
        let outline = p.color(ColorRole::Outline);
        let muted = p.color(ColorRole::Muted);
        for share in [0.5, 1.0] {
            let ring = (0..=48)
                .map(|step| {
                    let (sin, cos) = (step as f32 / 48.0 * std::f32::consts::TAU).sin_cos();
                    at(size / 2.0 + Vec2::new(cos, sin) * half * share)
                })
                .collect::<Result<Vec<_>, _>>()?;
            p.stroke_polyline(&ring, thin(), if share < 1.0 { outline } else { muted })?;
        }
        // The edges of the view ahead.
        for side in [-1.0, 1.0] {
            let edge = size / 2.0 + Vec2::new(side * 0.6, -0.8) * half;
            p.stroke_polyline(&[at(size / 2.0)?, at(edge)?], thin(), outline)?;
        }
        dot(p, at(size / 2.0)?, 2.0, muted)?;
        let Some((sight, target)) = &self.shown else {
            return Ok(());
        };
        if matches!(sight.phase, Phase::Tunnel(_)) {
            return Ok(());
        }
        for contact in sight.contacts.iter() {
            let color = p.color(if contact.id == *target {
                ColorRole::Primary
            } else {
                ColorRole::Secondary
            });
            let (foot, top) = Self::place(contact.place, size);
            p.stroke_polyline(&[at(foot)?, at(top)?], thin(), color)?;
            let radius = match contact.id {
                ContactId::Planet => 6.0,
                ContactId::Moon(_) => 3.5,
                ContactId::Station => 2.5,
            };
            dot(p, at(top)?, radius, color)?;
        }
        Ok(())
    }

    fn inspect(&self) -> ComponentDetails {
        let count = self
            .shown
            .as_ref()
            .map_or(0, |(sight, _)| sight.contacts.len());
        ComponentDetails {
            semantics: Some(
                Semantics::new(SemanticRole::Image).name(format!("Scanner: {count} contacts")),
            ),
            ..ComponentDetails::default()
        }
    }
}

/// Which way the target is: a dot when it is ahead, a ring when it is behind.
pub(crate) struct Compass {
    source: ReadSignal<Sight>,
    target: ReadSignal<ContactId>,
    place: Option<Vec3>,
}

impl Component for Compass {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let target = cx.read_paint(&self.target)?;
        let sight = cx.read_paint(&self.source)?;
        self.place = sight.contact(target).map(|contact| contact.place);
        Ok(())
    }

    fn measure(&self, _: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(72.0, space.height().unwrap_or(72.0))?)
    }

    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let size = Vec2::new(p.size().width(), p.size().height());
        let radius = (size.min_element() / 2.0 - 3.0).max(1.0);
        let middle = size / 2.0;
        let circle = |middle: Vec2, radius: f32| {
            (0..=32)
                .map(|step| {
                    let (sin, cos) = (step as f32 / 32.0 * std::f32::consts::TAU).sin_cos();
                    at(middle + Vec2::new(cos, sin) * radius)
                })
                .collect::<Result<Vec<_>, _>>()
        };
        let muted = p.color(ColorRole::Muted);
        p.stroke_polyline(&circle(middle, radius)?, thin(), muted)?;
        for way in [Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y] {
            p.stroke_polyline(
                &[
                    at(middle + way * radius * 0.86)?,
                    at(middle + way * radius)?,
                ],
                thin(),
                muted,
            )?;
        }
        let Some(way) = self.place.and_then(Vec3::try_normalize) else {
            return Ok(());
        };
        let color = p.color(ColorRole::Primary);
        let place = middle + Vec2::new(way.x, -way.y) * radius * 0.86;
        if way.z < 0.0 {
            dot(p, at(place)?, 5.0, color)
        } else {
            p.stroke_polyline(
                &circle(place, 4.5)?,
                StrokeStyle::new(Length::from(2)),
                color,
            )
        }
    }

    fn inspect(&self) -> ComponentDetails {
        let name = match self.place {
            Some(place) if place.z < 0.0 => "Compass: target ahead",
            Some(_) => "Compass: target behind",
            None => "Compass: no target",
        };
        ComponentDetails {
            semantics: Some(Semantics::new(SemanticRole::Image).name(name)),
            ..ComponentDetails::default()
        }
    }
}
