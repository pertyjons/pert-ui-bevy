//! The control panels and the state they share with the scene.

use super::{
    about,
    atlas::Atlas,
    bridge::{Line, Windscreen},
    cockpit::Cockpit,
    galaxy::Galaxy,
    instruments::{ElevationPlot, Lamps, Orbit, Pages, Profile, SceneView, StarChart},
    market::Trader,
    outfit::Rank,
    ship,
    survey::{Seed, Survey, WorldSettings},
    terrain::Terrain,
    theme::{self, Era, PANEL_SHAPE},
    trade::Market,
    typefaces,
};
use pert_ui::{
    ColorRole, IntegerInput, PaintRole, SegmentedControl, TextStyle, component::Component,
    parameter::*, prelude::*,
};
use pert_ui_bevy::{PertUiBevyError, PertUiHost};
use pert_ui_extras::{Knob, KnobVariant};
use std::{cell::Cell, rc::Rc};

/// The part of the demo on show.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum Page {
    #[default]
    Planet,
    Bridge,
    Flight,
    Galaxy,
    Market,
    Ship,
    About,
}

/// A property of the world the user can turn a dial for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Setting {
    Relief,
    Sea,
    Detail,
    Ice,
    Clouds,
    Air,
}

impl Setting {
    pub(crate) const ALL: [Self; 6] = [
        Self::Relief,
        Self::Sea,
        Self::Detail,
        Self::Ice,
        Self::Clouds,
        Self::Air,
    ];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Relief => "Relief",
            Self::Sea => "Sea level",
            Self::Detail => "Erosion",
            Self::Ice => "Ice caps",
            Self::Clouds => "Clouds",
            Self::Air => "Atmosphere",
        }
    }

    const fn help(self) -> &'static str {
        match self {
            Self::Relief => "Height of the mountains and depth of the basins",
            Self::Sea => "How high the water stands",
            Self::Detail => "How rough the ground is",
            Self::Ice => "How far the ice reaches from the poles",
            Self::Clouds => "Share of the sky that is covered",
            Self::Air => "Strength of the glow around the world",
        }
    }

    const fn of(self, settings: &mut WorldSettings) -> &mut f32 {
        match self {
            Self::Relief => &mut settings.relief,
            Self::Sea => &mut settings.sea,
            Self::Detail => &mut settings.detail,
            Self::Ice => &mut settings.ice,
            Self::Clouds => &mut settings.clouds,
            Self::Air => &mut settings.air,
        }
    }
}

/// A setting as the user edits it, in percent.
pub(crate) struct Dial {
    setting: Setting,
    parameter: Parameter<f32>,
    host: ParameterHost<f32>,
}

impl Dial {
    /// Its value, also while it is being turned.
    pub(crate) fn percent(&self) -> Result<f32, RuntimeError> {
        Ok(self.parameter.snapshot().get()?.effective)
    }

    pub(crate) fn set_percent(&self, percent: f32) -> Result<(), RuntimeError> {
        self.host.write_base(percent)
    }
}

/// Creates dials for `settings` that belong to `ui`.
pub(crate) fn make_dials(
    ui: &mut Runtime,
    settings: &[Setting],
) -> Result<Rc<[Dial]>, RuntimeError> {
    let mut dials = Vec::new();
    for (setting, object) in settings.iter().zip(1..) {
        let id = ParameterId::new(1, object, "setting")?;
        let spec = ParameterSpec::new(setting.label(), 0.0, 100.0, 50.0)?;
        let (parameter, host) = ui.parameter(id, spec)?;
        dials.push(Dial {
            setting: *setting,
            parameter,
            host,
        });
    }
    Ok(dials.into())
}

/// A dial as a knob below its name.
pub(crate) fn dial_cell(dial: &Dial, diameter: u16) -> Result<Element, RuntimeError> {
    let knob = Knob::new(dial.parameter.clone())
        .variant(KnobVariant::Orbit)
        .diameter(Length::from(diameter))
        .show_value(true)
        .unit("%")
        .decimal_places(0)
        .map_err(ApplicationError::new)?;
    Ok(Column::new([
        Label::new(dial.setting.label()).key("label"),
        Tooltip::new(knob.key("knob"), dial.setting.help()).key("help"),
    ])
    .align(Align::Center)
    .gap(4)
    .key(dial.setting.label())
    .with_grow(1))
}

/// The texts and readings of the data sheet.
struct Sheet {
    title: Signal<String>,
    subtitle: Signal<String>,
    economy: Signal<String>,
    government: Signal<String>,
    population: Signal<String>,
    radius: Signal<String>,
    temperature: Signal<String>,
    day: Signal<String>,
    moons: Signal<String>,
    land: Signal<String>,
    story: Signal<String>,
    tech_level: Signal<u32>,
}

/// Components of the about page whose places the scene follows.
pub(crate) struct AboutPlaces {
    pub(crate) layer: WidgetId,
    pub(crate) frame: WidgetId,
    pub(crate) opening: WidgetId,
}

/// Everything the panels and the scene share. Signals belong to the main thread,
/// so this is non-send data and not a resource.
pub(crate) struct Console {
    pub(crate) seed: Signal<i64>,
    pub(crate) era: Signal<Era>,
    pub(crate) orbit: Signal<Orbit>,
    #[cfg_attr(not(test), expect(dead_code, reason = "keeps the page's state alive"))]
    pub(crate) atlas: Atlas,
    pub(crate) trader: Signal<Trader>,
    /// The rank last announced.
    announced: Cell<Rank>,
    toasts: ToastController,
    #[cfg_attr(not(test), expect(dead_code, reason = "keeps the page's state alive"))]
    pub(crate) market: Market,
    pub(crate) page: Signal<Page>,
    /// The page to return to from [`Page::About`].
    before: Signal<Page>,
    profile: Signal<Profile>,
    dials: Rc<[Dial]>,
    sheet: Sheet,
    /// The component whose place the scene is centered in.
    pub(crate) view: WidgetId,
    /// The same on the bridge.
    pub(crate) windscreen: WidgetId,
    pub(crate) cockpit: Cockpit,
    /// The view ahead on the flight page.
    pub(crate) cockpit_view: WidgetId,
    /// Leads to the deck on the bridge.
    pub(crate) line: Rc<Line>,
    pub(crate) about: AboutPlaces,
    #[cfg(test)]
    pub(crate) root: WidgetId,
}

impl Console {
    /// Mounts the panels in `host`, showing `survey`.
    pub(crate) fn mount(
        host: &mut PertUiHost,
        survey: &Survey,
        era: Era,
        page: Page,
    ) -> Result<Self, PertUiBevyError> {
        let ui = host.runtime_mut();
        theme::apply(&ui.theme(), era)?;
        typefaces::apply(ui)?;

        let seed = ui.signal(i64::from(survey.seed));
        let era = ui.signal(era);
        let page = ui.signal(page);
        let before = ui.signal(Page::default());
        let trader = ui.signal(Trader::new(survey.seed));
        let galaxy = Rc::new(Galaxy::new());
        let (atlas, atlas_page) = Atlas::describe(ui, galaxy.clone(), &seed, &trader, &page)?;
        let (market, market_page) = Market::describe(ui, &seed, &trader, atlas.chosen.read_only())?;
        let (cockpit, cockpit_page) = Cockpit::describe(ui, &seed, atlas.route.clone())?;
        let orbit = ui.signal(Orbit::default());
        let profile = ui.signal(Profile {
            elevations: [].into(),
            bands: None,
        });
        let text = || ui.signal(String::new());
        let sheet = Sheet {
            title: text(),
            subtitle: text(),
            economy: text(),
            government: text(),
            population: text(),
            radius: text(),
            temperature: text(),
            day: text(),
            moons: text(),
            land: text(),
            story: text(),
            tech_level: ui.signal(0),
        };
        let dials = make_dials(ui, &Setting::ALL)?;
        let view = SceneView::new(
            orbit.clone(),
            sheet.title.read_only(),
            sheet.subtitle.read_only(),
        );
        let line = Rc::new(Line::default());
        let ahead = SceneView::new(
            orbit.clone(),
            sheet.title.read_only(),
            sheet.subtitle.read_only(),
        );
        let windscreen = Windscreen::new(ahead, line.clone());
        let center = Column::new([
            view.key("view").with_grow(1),
            panel(
                "Elevation at the equator",
                ElevationPlot::new(profile.read_only(), era.read_only()).key("plot"),
            )
            .key("elevation"),
        ])
        .align(Align::Stretch)
        .gap(8);
        let body = Row::new([
            side(data_panels(galaxy, &seed, &sheet), 264)?.key("data"),
            center.key("center").with_grow(1),
            side(world_panel(&dials, &seed)?, 216)?.key("world"),
        ])
        .align(Align::Stretch)
        .gap(8);
        let pages = Pages::new(
            page.read_only(),
            [
                (Page::Planet, body.key("planet")),
                (Page::Bridge, windscreen.key("windscreen")),
                (Page::Flight, cockpit_page.key("flight")),
                (Page::Galaxy, atlas_page.key("galaxy")),
                (Page::Market, market_page.key("market")),
                (Page::Ship, ship::page(&trader)?.key("ship")),
                (
                    Page::About,
                    about::page(ui, &page, &before)?.key("about-page"),
                ),
            ],
        );
        let content = Column::new([
            top_bar(&seed, &era, &page, &trader, ui.theme())?.key("bar"),
            pages.key("pages").with_grow(1),
        ])
        .align(Align::Stretch)
        .gap(8);
        let toasts = ToastController::new(ui);
        let page_host = ToastHost::new(toasts.clone(), content.key("page"));
        let root = ui.mount_tree(Container::new(page_host.key("host")).padding(8).key("root"))?;
        let place = |key: &str| {
            ui.find_descendant(&root, key)?
                .ok_or(RuntimeError::from(ApplicationError::new(ViewMissing)))
        };
        let about = AboutPlaces {
            layer: place("about-page")?,
            frame: place(about::FRAME)?,
            opening: place(about::OPENING)?,
        };

        let console = Self {
            seed,
            era,
            orbit,
            atlas,
            trader,
            announced: Cell::new(Rank::Lost),
            toasts,
            market,
            page,
            before,
            profile,
            dials,
            sheet,
            view: place("view")?,
            windscreen: place("windscreen")?,
            cockpit,
            cockpit_view: place("cockpit-view")?,
            line,
            about,
            #[cfg(test)]
            root,
        };
        console.show(survey)?;
        Ok(console)
    }

    /// Remembers which page the about window was opened from.
    pub(crate) fn remember_page(&self) -> Result<(), RuntimeError> {
        let page = self.page.get()?;
        if page != Page::About && page != self.before.get()? {
            self.before.set(page)?;
        }
        Ok(())
    }

    /// Fills in the data sheet and turns the dials to what `survey` says.
    pub(crate) fn show(&self, survey: &Survey) -> Result<(), RuntimeError> {
        let sheet = &self.sheet;
        sheet.title.set(survey.name.clone())?;
        let ringed = if survey.ringed { ", ringed" } else { "" };
        sheet.subtitle.set(format!(
            "{} world{ringed} / {}",
            survey.climate.label(),
            survey.seed
        ))?;
        sheet.economy.set(survey.economy.label().to_owned())?;
        sheet.government.set(survey.government.to_owned())?;
        sheet
            .population
            .set(population(survey.population_millions))?;
        sheet.radius.set(format!("{} km", survey.radius_km))?;
        sheet
            .temperature
            .set(format!("{} °C", survey.temperature))?;
        sheet.day.set(format!("{:.1} h", survey.day_hours))?;
        sheet.moons.set(match survey.moons.len() {
            0 => "None".to_owned(),
            count => count.to_string(),
        })?;
        sheet.story.set(survey.story.clone())?;
        sheet.tech_level.set(survey.tech_level)?;
        set_dials(&self.dials, survey)
    }

    /// What the dials say, also while one is being turned.
    pub(crate) fn settings(&self) -> Result<WorldSettings, RuntimeError> {
        let mut settings = WorldSettings {
            relief: 0.0,
            sea: 0.0,
            detail: 0.0,
            ice: 0.0,
            clouds: 0.0,
            air: 0.0,
        };
        for dial in self.dials.iter() {
            *dial.setting.of(&mut settings) = dial.parameter.snapshot().get()?.effective / 100.0;
        }
        Ok(settings)
    }

    /// What the dial for `setting` says, in percent.
    pub(crate) fn percent(&self, setting: Setting) -> Result<f32, RuntimeError> {
        let dial = self.dials.iter().find(|dial| dial.setting == setting);
        dial.map_or(Ok(0.0), Dial::percent)
    }

    pub(crate) fn set_percent(&self, setting: Setting, percent: f32) -> Result<(), RuntimeError> {
        let dial = self.dials.iter().find(|dial| dial.setting == setting);
        dial.map_or(Ok(()), |dial| dial.set_percent(percent))
    }

    /// Tells the user about a new rank.
    pub(crate) fn announce(&self) -> Result<(), RuntimeError> {
        let rank = self.trader.get()?.rank();
        if self.announced.replace(rank) < rank {
            let message = format!("You are now known as a {}", rank.label());
            self.toasts.push(Toast::new(message))?;
        }
        Ok(())
    }

    /// Updates the readings that depend on the shape of the ground.
    pub(crate) fn measure(
        &self,
        survey: &Survey,
        terrain: &Terrain,
        land_share: f32,
    ) -> Result<(), RuntimeError> {
        self.sheet
            .land
            .set(format!("{:.0} %", land_share * 100.0))?;
        self.profile.set(Profile {
            elevations: terrain.profile().into(),
            bands: Some(survey.climate.bands()),
        })
    }
}

#[derive(Debug)]
struct ViewMissing;

impl std::fmt::Display for ViewMissing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the scene view was not mounted")
    }
}

impl std::error::Error for ViewMissing {}

/// Turns the dials to what `survey` says.
fn set_dials(dials: &[Dial], survey: &Survey) -> Result<(), RuntimeError> {
    let mut settings = survey.settings;
    for dial in dials {
        let percent = *dial.setting.of(&mut settings) * 100.0;
        dial.host.write_base(percent.round())?;
    }
    Ok(())
}

fn population(millions: u32) -> String {
    if millions < 1_000 {
        format!("{millions} million")
    } else {
        format!("{:.1} billion", f64::from(millions) / 1_000.0)
    }
}

/// A titled piece of glass.
pub(crate) fn panel(title: &str, content: Element) -> Container {
    let title = Label::new(title.to_uppercase())
        .format(TextStyle::MonospaceCaption)
        .color_role(ColorRole::Primary);
    glass(
        Column::new([title.key("title"), content])
            .align(Align::Stretch)
            .gap(10)
            .key("content"),
    )
}

pub(crate) fn glass(content: Element) -> Container {
    Container::new(content)
        .background_paint_role(PaintRole::PanelBackground)
        .clip_shape(PANEL_SHAPE)
        .border_role(ColorRole::PanelBorder)
        .padding(12)
}

/// A column of panels at a fixed width, which scrolls in a low window.
pub(crate) fn side(content: impl Component, width: u16) -> Result<Container, RuntimeError> {
    let width = Size::from([width, 0]);
    Ok(Container::new(
        ScrollArea::new(content.key("panels"))
            .axes(ScrollAxes::Vertical)
            .key("scroll"),
    )
    .limits(width, Some(Size::new(width.width(), 10_000.0)?))?)
}

fn top_bar(
    seed: &Signal<i64>,
    era: &Signal<Era>,
    page: &Signal<Page>,
    trader: &Signal<Trader>,
    themes: pert_ui::ThemeManager,
) -> Result<Container, RuntimeError> {
    let travel = |label: &str, help: &str, to: fn(Seed) -> Seed| {
        let seed = seed.clone();
        let button = Button::new(label, move |_| {
            let from = Seed::try_from(seed.get()?).map_err(ApplicationError::new)?;
            seed.set(to(from).into())
        });
        helped(button, help)
    };
    let number = IntegerInput::new(seed.clone())
        .range(0, i64::from(Seed::MAX))
        .map_err(ApplicationError::new)?;
    let looks = SegmentedControl::new(
        era.clone(),
        [
            Choice::new(Era::Survey, "Survey"),
            Choice::new(Era::Retro, "1984"),
        ],
    )?
    .on_change(move |_, era| theme::apply(&themes, *era));
    let pages = SegmentedControl::new(
        page.clone(),
        [
            Choice::new(Page::Planet, "Planet"),
            Choice::new(Page::Bridge, "Bridge"),
            Choice::new(Page::Flight, "Flight"),
            Choice::new(Page::Galaxy, "Galaxy"),
            Choice::new(Page::Market, "Market"),
            Choice::new(Page::Ship, "Ship"),
            Choice::new(Page::About, "About"),
        ],
    )?;
    let standing =
        trader.map(|trader| format!("{}   {}", trader.rank().label(), trader.credits()))?;
    let wordmark = Label::new("FARSEED")
        .format(TextStyle::Heading)
        .color_role(ColorRole::Primary);
    Ok(glass(
        Row::new([
            wordmark.key("wordmark"),
            pages.key("pages"),
            Container::new(number.key("seed"))
                .limits(Size::from([104, 0]), Some(Size::from([104, 64])))?
                .key("number"),
            travel(
                "Previous",
                "Travel to the system one number lower",
                Seed::previous,
            )
            .key("previous"),
            travel("Next", "Travel to the system one number higher", Seed::next).key("next"),
            travel("Hyperspace", "Travel to a system far from here", Seed::jump).key("jump"),
            Label::new("").key("space").with_grow(1),
            Label::new(standing)
                .color_role(ColorRole::Muted)
                .key("standing"),
            looks.key("era"),
        ])
        .gap(6)
        .key("content"),
    )
    .padding_y(8))
}

/// A button that says more about itself when pointed at.
pub(crate) fn helped(button: Button, help: impl Into<pert_ui::TextSource>) -> Tooltip {
    Tooltip::new(button.key(BUTTON), help)
}

/// Key of the button in what [`helped`] returns.
pub(crate) const BUTTON: &str = "press";

/// A line of a record: what it is about, and its value.
pub(crate) fn record_row(key: &str, label: &str, value: Element) -> Element {
    Row::new([
        Label::new(label)
            .color_role(ColorRole::Muted)
            .key("label")
            .with_grow(1),
        value,
    ])
    .gap(8)
    .key(key)
}

fn data_panels(galaxy: Rc<Galaxy>, seed: &Signal<i64>, sheet: &Sheet) -> Column {
    let row = record_row;
    let text = |value: &Signal<String>| Label::new(value).key("value");
    let data = Column::new([
        row("economy", "Economy", text(&sheet.economy)),
        row("government", "Rule", text(&sheet.government)),
        row(
            "tech",
            "Tech level",
            Lamps::new(sheet.tech_level.read_only()).key("value"),
        ),
        row("population", "Population", text(&sheet.population)),
        Divider::new().key("divider"),
        row("radius", "Radius", text(&sheet.radius)),
        row("temperature", "Temperature", text(&sheet.temperature)),
        row("day", "Day", text(&sheet.day)),
        row("moons", "Moons", text(&sheet.moons)),
        row("land", "Dry land", text(&sheet.land)),
        Divider::new().key("divider-2"),
        Label::new(&sheet.story)
            .color_role(ColorRole::Muted)
            .key("story"),
    ])
    .align(Align::Stretch)
    .gap(6);
    Column::new([
        panel(
            "Local chart",
            StarChart::new(galaxy, seed.clone()).key("chart"),
        )
        .key("chart-panel"),
        panel("System record", data.key("data")).key("record"),
    ])
    .align(Align::Stretch)
    .gap(8)
}

fn world_panel(dials: &Rc<[Dial]>, seed: &Signal<i64>) -> Result<Column, RuntimeError> {
    let mut rows = Vec::new();
    for (index, pair) in dials.chunks(2).enumerate() {
        let mut cells = Vec::new();
        for dial in pair {
            cells.push(dial_cell(dial, 60)?);
        }
        rows.push(Row::new(cells).key(format!("dials-{index}")));
    }
    let (dials, seed) = (dials.clone(), seed.clone());
    let restore = Button::new("Restore survey", move |_| {
        let seed = Seed::try_from(seed.get()?).map_err(ApplicationError::new)?;
        set_dials(&dials, &Survey::new(seed))
    });
    rows.push(helped(restore, "Turn every dial back to what the survey found").key("restore"));
    Ok(Column::new([panel(
        "Shape this world",
        Column::new(rows).align(Align::Stretch).gap(14).key("dials"),
    )
    .key("shape")])
    .align(Align::Stretch))
}
