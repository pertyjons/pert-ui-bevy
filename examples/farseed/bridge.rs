//! The bridge: panels on a curved deck in the 3D scene, which can be used.
//!
//! The deck is a second `pert-ui` runtime, painted into a texture. The page of
//! the ordinary panels is only a clear [`Windscreen`]. It turns what the pointer
//! does above the deck into places on the deck, and [`operate`] passes them on.
//! Signals belong to one runtime, so the two also exchange what both show.

use super::{
    console::{Console, Dial, Page, Setting, dial_cell, glass, helped, make_dials, panel},
    deck,
    galaxy::Galaxy,
    instruments::{Gauge, Orbit, Reading, Scale, SceneView, StarChart},
    scene::picture,
    survey::{Seed, Survey},
    theme::{self, Era},
    typefaces,
};
use bevy::{
    camera::visibility::{NoFrustumCulling, RenderLayers},
    core_pipeline::tonemapping::{DebandDither, Tonemapping},
    prelude::{
        AlphaMode, Assets, Camera, Camera3d, ClearColorConfig, Color, Commands, Component as Part,
        Handle, Image, Mesh, Mesh3d, MeshMaterial3d, NonSend, NonSendMut, PerspectiveProjection,
        Projection, Query, Res, ResMut, Result, Single, StandardMaterial, Time, Transform, Vec2,
        Window, With, default,
    },
};
use pert_ui::{
    ColorRole, FontSource, KeyAction, TextStyle, ThemeMode, component::*, host::HostIntegration,
    prelude::*,
};
use pert_ui_bevy::{
    BackgroundPolicy, PertUiBevyError, PertUiCpuPresenter, PertUiGpuPresenter, PertUiHost,
    PertUiTexture,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

/// What only the camera of the deck sees.
const LAYER: usize = 2;
/// Radians a second the ship drifts around the planet.
const DRIFT: f32 = 0.12;
/// The dials on the deck.
const DIALS: [Setting; 4] = [Setting::Sea, Setting::Clouds, Setting::Ice, Setting::Air];

/// Something done to the deck.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Touch {
    /// At a place on the deck in logical pixels.
    Pointer(Point, PointerKind),
    Key(KeyCode, KeyAction),
}

/// What the windscreen and the deck tell each other.
#[derive(Default)]
pub(crate) struct Line {
    touches: RefCell<Vec<Touch>>,
    /// The pointer the deck asks for.
    cursor: Cell<CursorIcon>,
}

/// Who gets what the pointer does.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Below {
    #[default]
    Space,
    Deck,
}

/// The view of the planet, with the deck in front of it.
pub(crate) struct Windscreen {
    space: SceneView,
    line: Rc<Line>,
    below: Below,
    /// Where the button went down that is still held.
    held: Option<Below>,
    /// Who gets the keys: where the pointer last pressed.
    keys: Below,
}

impl Windscreen {
    pub(crate) fn new(space: SceneView, line: Rc<Line>) -> Self {
        Self {
            space,
            line,
            below: Below::default(),
            held: None,
            keys: Below::default(),
        }
    }

    fn send(&self, touch: Touch) {
        self.line.touches.borrow_mut().push(touch);
    }

    fn leave_deck(&mut self) -> Result<(), RuntimeError> {
        if self.below == Below::Deck {
            self.below = Below::Space;
            self.send(Touch::Pointer(Point::new(0.0, 0.0)?, PointerKind::Leave));
        }
        Ok(())
    }
}

impl Component for Windscreen {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.space.update(cx)
    }

    fn measure(&self, cx: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        self.space.measure(cx, space)
    }

    fn focusable(&self) -> bool {
        true
    }

    fn cursor(&self, at: Point) -> Option<CursorIcon> {
        match self.held.unwrap_or(self.below) {
            Below::Space => self.space.cursor(at),
            Below::Deck => Some(self.line.cursor.get()),
        }
    }

    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        if event.kind() == PointerKind::Leave {
            if self.held.is_none() {
                self.leave_deck()?;
            }
            return self.space.pointer_input(cx, event);
        }
        let place = cx.to_local(event.position()).and_then(|at| {
            let size = cx.size()?;
            let size = Vec2::new(size.width(), size.height());
            deck::strike(Vec2::new(at.x(), at.y()), size)
        });
        let below = match place {
            Some(place) if deck::contains(place) => Below::Deck,
            _ => Below::Space,
        };
        // A drag stays with what it began on.
        let recipient = self.held.unwrap_or(below);
        if let PointerKind::Press(_) = event.kind() {
            self.held.get_or_insert(below);
            self.keys = recipient;
        }
        let outcome = match (recipient, place) {
            (Below::Deck, Some(place)) => {
                if let PointerKind::Press(_) = event.kind() {
                    cx.request_focus();
                    cx.capture_pointer()?;
                }
                self.below = Below::Deck;
                self.send(Touch::Pointer(Point::new(place.x, place.y)?, event.kind()));
                InputOutcome::Handled
            }
            // Too far away to say where. The next event will tell.
            (Below::Deck, None) => InputOutcome::Handled,
            (Below::Space, _) => {
                self.leave_deck()?;
                self.space.pointer_input(cx, event)?
            }
        };
        if let PointerKind::Release(_) = event.kind()
            && self.held.take() == Some(Below::Deck)
        {
            cx.release_pointer();
            if below == Below::Space {
                self.leave_deck()?;
            }
        }
        Ok(outcome)
    }

    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        event: KeyEvent,
        keys: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        if self.keys == Below::Space {
            return self.space.keyboard_event(cx, event, keys);
        }
        let action = match event.transition {
            KeyTransition::Pressed => KeyAction::Press,
            KeyTransition::Repeated => KeyAction::Repeat,
            KeyTransition::Released => KeyAction::Release,
            KeyTransition::UnmatchedRelease => return Ok(InputOutcome::Ignored),
        };
        self.send(Touch::Key(keys.control_key(event), action));
        Ok(InputOutcome::Handled)
    }

    fn input_reset(&mut self) {
        self.space.input_reset();
        if self.held.take() == Some(Below::Deck) {
            // Nobody will tell the deck that the button went up.
            self.line.touches.borrow_mut().clear();
            self.send(Touch::Key(KeyCode::Escape, KeyAction::Press));
            self.send(Touch::Key(KeyCode::Escape, KeyAction::Release));
        }
    }

    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        self.space.paint_title(p)
    }

    fn inspect(&self) -> ComponentDetails {
        self.space.inspect()
    }
}

/// The panels on the deck.
pub(crate) struct Bridge {
    pub(crate) host: PertUiHost,
    presenter: PertUiCpuPresenter,
    texture: PertUiTexture,
    line: Rc<Line>,
    pub(crate) seed: Signal<i64>,
    pub(crate) drift: Signal<bool>,
    dials: Rc<[Dial]>,
    pub(crate) meters: Meters,
    /// The system the meters are read in.
    survey: Survey,
    /// What both sides showed when they last agreed.
    agreed: Option<(i64, [f32; DIALS.len()])>,
    era: Option<Era>,
    #[cfg(test)]
    pub(crate) root: WidgetId,
}

impl Bridge {
    pub(crate) fn new(line: Rc<Line>, fonts: FontSource) -> Result<Self, PertUiBevyError> {
        let mut host = PertUiHost::new(fonts);
        host.apply_background(BackgroundPolicy::Transparent)?;
        host.sync_viewport(deck::SIZE.x as u32, deck::SIZE.y as u32, 1.0)?;
        let ui = host.runtime_mut();
        typefaces::apply(ui)?;
        let seed = ui.signal(i64::from(Seed::HOME));
        let drift = ui.signal(false);
        let dials = make_dials(ui, &DIALS)?;
        let meters = Meters {
            heading: ui.signal(Reading::default()),
            altitude: ui.signal(Reading::default()),
            temperature: ui.signal(Reading::default()),
            hold: ui.signal(Reading::default()),
        };
        let root = ui.mount_tree(panels(&seed, &drift, &dials, &meters)?.key("deck"))?;
        #[cfg(not(test))]
        drop(root);
        Ok(Self {
            host,
            presenter: PertUiCpuPresenter::new(),
            texture: PertUiTexture::default(),
            line,
            seed,
            drift,
            dials,
            meters,
            survey: Survey::new(Seed::HOME),
            agreed: None,
            era: None,
            #[cfg(test)]
            root,
        })
    }

    /// Passes on what was done to the deck since the last time.
    pub(crate) fn receive(&mut self) -> Result<(), PertUiBevyError> {
        for touch in self.line.touches.take() {
            // Keeps the clock right, or two slow clicks would look like one
            // double-click.
            if !matches!(touch, Touch::Pointer(_, PointerKind::Move)) {
                self.host.tick_now()?;
            }
            let ui = self.host.runtime_mut();
            match touch {
                Touch::Pointer(at, kind) => {
                    ui.pointer_input(PointerEvent::new(at, kind))?;
                }
                Touch::Key(code, action) => {
                    ui.key_input(code, action)?;
                }
            }
        }
        self.host.tick_now()?;
        self.line.cursor.set(self.host.runtime().cursor_icon());
        Ok(())
    }

    /// Makes both sides show the same. Whichever changed since they last agreed
    /// is right, and the deck if both did.
    pub(crate) fn agree(&mut self, console: &Console) -> Result<(), PertUiBevyError> {
        let era = console.era.get()?;
        if self.era.replace(era) != Some(era) {
            let themes = self.host.runtime().theme();
            themes.set_theme(theme::thin(era)?)?;
            themes.set_mode(ThemeMode::Dark)?;
        }
        let mut dials = [0.0; DIALS.len()];
        for (value, dial) in dials.iter_mut().zip(self.dials.iter()) {
            *value = dial.percent()?;
        }
        let deck = (self.seed.get()?, dials);
        let mut agreed = (console.seed.get()?, dials);
        for (value, setting) in agreed.1.iter_mut().zip(DIALS) {
            *value = console.percent(setting)?;
        }
        if let Some((seed, dials)) = self.agreed {
            if deck.0 != seed {
                console.seed.set(deck.0)?;
                agreed.0 = deck.0;
            }
            for (index, setting) in DIALS.into_iter().enumerate() {
                if deck.1[index] != dials[index] {
                    console.set_percent(setting, deck.1[index])?;
                    agreed.1[index] = deck.1[index];
                }
            }
        }
        if deck.0 != agreed.0 {
            self.seed.set(agreed.0)?;
        }
        for (dial, (before, after)) in self.dials.iter().zip(deck.1.iter().zip(agreed.1)) {
            if *before != after {
                dial.set_percent(after)?;
            }
        }
        self.agreed = Some(agreed);
        self.read_meters(console)?;
        self.host.tick_now()?;
        Ok(())
    }

    fn read_meters(&mut self, console: &Console) -> Result<(), PertUiBevyError> {
        let seed = Seed::try_from(console.seed.get()?).map_err(ApplicationError::new);
        let seed = seed.map_err(RuntimeError::from)?;
        if self.survey.seed != seed {
            self.survey = Survey::new(seed);
        }
        let orbit = console.orbit.get()?;
        // In steps, so that a slow drift does not paint the deck every frame.
        let heading = ((orbit.yaw.to_degrees() / 3.0).round() * 3.0).rem_euclid(360.0);
        let altitude = (orbit.distance - 1.0) * self.survey.radius_km as f32;
        let (tonnes, capacity) = {
            let trader = console.trader.get()?;
            (trader.tonnes(), trader.capacity())
        };
        let temperature = self.survey.temperature;
        for (meter, share, text) in [
            (
                &self.meters.heading,
                heading / 360.0,
                format!("{heading:03.0}°"),
            ),
            (
                &self.meters.altitude,
                (orbit.distance - Orbit::NEAREST) / (Orbit::FARTHEST - Orbit::NEAREST),
                format!("{:.1} Mm", altitude / 1_000.0),
            ),
            (
                &self.meters.temperature,
                (temperature as f32 + 150.0) / 600.0,
                format!("{temperature} °C"),
            ),
            (
                &self.meters.hold,
                tonnes as f32 / capacity.max(1) as f32,
                format!("{tonnes} / {capacity} t"),
            ),
        ] {
            let reading = Reading { share, text };
            if meter.get()? != reading {
                meter.set(reading)?;
            }
        }
        Ok(())
    }
}

/// What the gauges at the ends of the deck show.
pub(crate) struct Meters {
    pub(crate) heading: Signal<Reading>,
    altitude: Signal<Reading>,
    temperature: Signal<Reading>,
    pub(crate) hold: Signal<Reading>,
}

/// Two gauges above each other, at an end of the deck.
fn gauges(pair: [(&'static str, Scale, &Signal<Reading>); 2]) -> Column {
    Column::new(pair.map(|(label, scale, reading)| {
        let gauge = Gauge::new(label, scale, reading.read_only());
        glass(gauge.key("gauge")).key(label).with_grow(1)
    }))
    .align(Align::Stretch)
    .gap(8)
}

fn panels(
    seed: &Signal<i64>,
    drift: &Signal<bool>,
    dials: &[Dial],
    meters: &Meters,
) -> Result<Container, RuntimeError> {
    let survey = seed.map(|seed| Seed::try_from(*seed).ok().map(Survey::new))?;
    let fact = |read: fn(&Survey) -> String| {
        survey.map(move |survey| survey.as_ref().map_or_else(String::new, read))
    };
    let travel = |label: &str, help: &str, to: fn(Seed) -> Seed| {
        let seed = seed.clone();
        let button = Button::new(label, move |_| {
            let from = Seed::try_from(seed.get()?).map_err(ApplicationError::new)?;
            seed.set(to(from).into())
        });
        helped(button, help)
    };
    let drifting = {
        let label = drift.map(|drift| if *drift { "Hold still" } else { "Drift" }.to_owned())?;
        let drift = drift.clone();
        let button = Button::new(label, move |_| drift.set(!drift.get()?));
        helped(button, "Let the ship circle the planet")
    };
    let helm = Column::new([
        Label::new(fact(|survey| survey.name.to_uppercase())?)
            .format(TextStyle::Heading)
            .key("name"),
        Label::new(fact(|survey| {
            format!("{} world / {}", survey.climate.label(), survey.seed)
        })?)
        .format(TextStyle::MonospaceCaption)
        .color_role(ColorRole::Secondary)
        .key("kind"),
        Label::new(fact(|survey| survey.economy.label().to_owned())?)
            .color_role(ColorRole::Muted)
            .key("economy")
            .with_grow(1),
        Row::new([
            travel(
                "Previous",
                "Travel to the system one number lower",
                Seed::previous,
            )
            .key("previous")
            .with_grow(1),
            travel("Next", "Travel to the system one number higher", Seed::next)
                .key("next")
                .with_grow(1),
        ])
        .gap(8)
        .key("steps"),
        travel("Hyperspace", "Travel to a system far from here", Seed::jump).key("jump"),
        drifting.key("drift"),
    ])
    .align(Align::Stretch)
    .gap(8);
    let mut pairs = Vec::new();
    for (index, pair) in dials.chunks(2).enumerate() {
        let cells: Vec<_> = pair
            .iter()
            .map(|dial| dial_cell(dial, 60))
            .collect::<Result<_, _>>()?;
        pairs.push(Row::new(cells).gap(8).key(format!("pair-{index}")));
    }
    let chart = StarChart::new(Rc::new(Galaxy::new()), seed.clone());
    let row = Row::new([
        gauges([
            ("Heading", Scale::Compass, &meters.heading),
            ("Altitude", Scale::Sweep, &meters.altitude),
        ])
        .key("left"),
        panel("Local chart", chart.key("chart")).key("chart-panel"),
        panel("Helm", helm.key("helm").with_grow(1))
            .key("helm-panel")
            .with_grow(1),
        panel(
            "Shape this world",
            Column::new(pairs)
                .align(Align::Stretch)
                .gap(14)
                .key("dials"),
        )
        .key("shape")
        .with_grow(1),
        gauges([
            ("Surface", Scale::Sweep, &meters.temperature),
            ("Hold", Scale::Sweep, &meters.hold),
        ])
        .key("right"),
    ])
    .align(Align::Stretch)
    .gap(10);
    Ok(Container::new(row.key("panels")).padding(8))
}

/// What the deck is drawn with.
#[derive(bevy::prelude::Resource)]
pub(crate) struct DeckParts {
    face: Handle<StandardMaterial>,
    rim: Handle<StandardMaterial>,
    ledge: Handle<StandardMaterial>,
}

/// The camera that sees only the deck, over everything else in the scene.
#[derive(Part)]
pub(crate) struct DeckEye;

/// The deck and its rim, which keep their places before the viewer.
#[derive(Part)]
pub(crate) struct DeckPart;

pub(crate) fn build(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let unlit = StandardMaterial {
        unlit: true,
        cull_mode: None,
        ..default()
    };
    let parts = DeckParts {
        face: materials.add(StandardMaterial {
            alpha_mode: AlphaMode::Premultiplied,
            ..unlit.clone()
        }),
        rim: materials.add(unlit.clone()),
        ledge: materials.add(unlit),
    };
    let layer = RenderLayers::layer(LAYER);
    commands.spawn((
        Camera3d::default(),
        Camera {
            order: 1,
            clear_color: ClearColorConfig::None,
            is_active: false,
            ..default()
        },
        // The colors are those of the panels.
        Tonemapping::None,
        DebandDither::Disabled,
        Projection::from(PerspectiveProjection {
            fov: deck::FIELD_OF_VIEW,
            ..default()
        }),
        layer.clone(),
        DeckEye,
    ));
    for (mesh, material) in [
        (deck::rim(), &parts.rim),
        (deck::ledge(), &parts.ledge),
        (deck::face(), &parts.face),
    ] {
        commands.spawn((
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(material.clone()),
            NoFrustumCulling,
            layer.clone(),
            DeckPart,
        ));
    }
    commands.insert_resource(parts);
}

/// Runs the deck while its page is open.
pub(crate) fn operate(
    mut bridge: NonSendMut<Bridge>,
    console: NonSend<Console>,
    time: Res<Time>,
    parts: Res<DeckParts>,
    gpu: Option<ResMut<PertUiGpuPresenter>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) -> Result {
    if console.page.get()? != Page::Bridge {
        return Ok(());
    }
    let bridge = &mut *bridge;
    bridge.receive()?;
    bridge.agree(&console)?;
    if bridge.drift.get()? {
        let orbit = console.orbit.get()?;
        console
            .orbit
            .set(orbit.turned(DRIFT * time.delta_secs(), 0.0))?;
    }
    let Some(frame) = bridge.host.latest_frame() else {
        return Ok(());
    };
    let painted = match gpu {
        Some(mut gpu) => gpu.sync_frame(frame, &mut bridge.texture, &mut images),
        None => bridge
            .presenter
            .sync_frame(frame, &mut bridge.texture, &mut images)?,
    };
    if painted {
        // Also when the image is the same, for its new pixels to be bound.
        if let Some(mut face) = materials.get_mut(&parts.face) {
            face.base_color_texture = bridge.texture.image().cloned();
        }
        let (rim, ledge) = match console.era.get()? {
            Era::Survey => (Color::srgb_u8(27, 42, 64), Color::srgb_u8(62, 90, 124)),
            Era::Retro => (Color::srgb_u8(70, 70, 70), Color::srgb_u8(150, 150, 150)),
        };
        for (material, color) in [(&parts.rim, rim), (&parts.ledge, ledge)] {
            if let Some(mut material) = materials.get_mut(material) {
                material.base_color = color;
            }
        }
    }
    Ok(())
}

/// Gives the camera of the deck its picture, and the deck its place and
/// sharpness in it.
pub(crate) fn aim(
    mut bridge: NonSendMut<Bridge>,
    console: NonSend<Console>,
    host: NonSend<PertUiHost>,
    window: Single<&Window>,
    mut eye: Single<&mut Camera, With<DeckEye>>,
    mut parts: Query<&mut Transform, With<DeckPart>>,
) -> Result {
    let view = match console.page.get()? {
        Page::Bridge => picture(&host, &window, &console.windscreen, 1.0)?,
        _ => None,
    };
    if eye.is_active != view.is_some() {
        eye.is_active = view.is_some();
    }
    let Some(view) = view else {
        return Ok(());
    };
    if eye.sub_camera_view != Some(view) {
        eye.sub_camera_view = Some(view);
        let size = view.full_size.as_vec2();
        let place = deck::placement(size.x / size.y);
        for mut part in &mut parts {
            *part = place;
        }
        // About a pixel of the texture for each of the window.
        let pixels = size.x.min(size.y * deck::WIDE) * 0.95 / deck::SIZE.x;
        let scale = ((pixels * 4.0).round() / 4.0).clamp(0.75, 3.0);
        let extent = (deck::SIZE * scale).round().as_uvec2();
        bridge
            .host
            .sync_viewport(extent.x, extent.y, f64::from(scale))?;
    }
    Ok(())
}
