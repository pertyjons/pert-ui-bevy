//! The galaxy page: search, the chosen system, and the map.

use super::{
    console::{Page, helped, panel, record_row, side},
    galaxy::{Galaxy, RADIUS_LY, Route},
    map::{Course, GalaxyMap, MapView},
    market::Trader,
    outfit::Equipment,
    survey::{Seed, Survey, name_starts_with, system_name},
};
use pert_ui::{ColorRole, SearchField, parameter::*, prelude::*};
use std::{rc::Rc, time::Duration};

/// Systems a search lists.
const MOST_RESULTS: usize = 5;

/// What the galaxy page shares with the rest of the demo.
pub(crate) struct Atlas {
    /// Keeps the jump range editable.
    _reach: ParameterHost<f32>,
    /// The destination.
    pub(crate) chosen: Signal<Option<Seed>>,
    #[cfg(test)]
    pub(crate) route: ReadSignal<Route>,
}

impl Atlas {
    /// Describes the page. Travelling writes `seed` and returns to the planet.
    pub(crate) fn describe(
        ui: &mut Runtime,
        galaxy: Rc<Galaxy>,
        seed: &Signal<i64>,
        trader: &Signal<Trader>,
        page: &Signal<Page>,
    ) -> Result<(Self, Row), RuntimeError> {
        let chosen = ui.signal(None::<Seed>);
        let view = ui.signal(MapView::default());
        let query = ui.signal(String::new());
        let (range, host) = ui.parameter(
            ParameterId::new(1, 100, "range")?,
            ParameterSpec::new("Jump length", 25.0, 100.0, 100.0)?,
        )?;
        let longest = trader.map(|trader| trader.strength(Equipment::Drive))?;
        let jump_ly = ReadSignal::combine((range.snapshot(), longest), |(range, longest)| {
            range.effective / 100.0 * *longest as f32
        })?;
        let reach = jump_ly.map(|ly| ly / RADIUS_LY)?;
        let route = {
            let galaxy = galaxy.clone();
            ReadSignal::combine(
                (seed.read_only(), chosen.read_only(), reach.clone()),
                move |(from, to, reach)| match (Seed::try_from(*from), to) {
                    (Ok(from), Some(to)) => galaxy.route(from, *to, *reach),
                    _ => Route::Nowhere,
                },
            )?
        };

        let map = GalaxyMap::new(
            galaxy.clone(),
            view.clone(),
            Course {
                seed: seed.read_only(),
                chosen: chosen.clone(),
                route: route.clone(),
                reach,
            },
        )
        .map_err(ApplicationError::new)?;
        let find = search_panel(&galaxy, seed, &query, &chosen, &view)?;
        let course = course_panel(&galaxy, seed, page, &chosen, &route, range, &jump_ly)?;
        let panels = Column::new([find.key("find"), course.key("course")])
            .align(Align::Stretch)
            .gap(8);
        let row = Row::new([
            side(panels, 264)?.key("navigation"),
            panel("Galaxy", map.key("map").with_grow(1))
                .key("galaxy")
                .with_grow(1),
        ])
        .align(Align::Stretch)
        .gap(8);
        Ok((
            Self {
                _reach: host,
                chosen,
                #[cfg(test)]
                route,
            },
            row,
        ))
    }
}

/// Systems whose name or number begins with `query`, the nearest to `from` first.
pub(crate) fn search(galaxy: &Galaxy, from: Option<Seed>, query: &str) -> Vec<Seed> {
    let query = query.trim().to_lowercase();
    if let Ok(number) = query.parse::<i64>() {
        return Seed::try_from(number).into_iter().collect();
    }
    // One letter matches too many systems to be of use.
    if query.len() < 2 {
        return Vec::new();
    }
    let here = from.map(|seed| galaxy.place(seed)).unwrap_or_default();
    let mut found: Vec<_> = Seed::all()
        .filter(|seed| name_starts_with(*seed, &query))
        .map(|seed| (galaxy.place(seed).distance(here), seed))
        .collect();
    if found.len() > MOST_RESULTS {
        found.select_nth_unstable_by(MOST_RESULTS, |a, b| a.0.total_cmp(&b.0));
        found.truncate(MOST_RESULTS);
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found.into_iter().map(|(_, seed)| seed).collect()
}

fn search_panel(
    galaxy: &Rc<Galaxy>,
    seed: &Signal<i64>,
    query: &Signal<String>,
    chosen: &Signal<Option<Seed>>,
    view: &Signal<MapView>,
) -> Result<Container, RuntimeError> {
    let results = {
        let galaxy = galaxy.clone();
        ReadSignal::combine(
            (query.read_only(), seed.read_only()),
            move |(query, from)| search(&galaxy, Seed::try_from(*from).ok(), query),
        )?
    };
    let summary =
        ReadSignal::combine(
            (query.read_only(), results.clone()),
            |(query, results)| match (query.trim().chars().count(), results.len()) {
                (0 | 1, 0) => "Type the start of a name, or a number.".to_owned(),
                (_, 0) => "No such system.".to_owned(),
                (_, 1) => "One system".to_owned(),
                _ => "Nearest first".to_owned(),
            },
        )?;
    let field = SearchField::new(query.clone())
        .placeholder("Find a system")
        .debounce(Duration::from_millis(180));
    let list = {
        let (galaxy, chosen, view) = (galaxy.clone(), chosen.clone(), view.clone());
        Each::new(
            results,
            |seed| seed.to_string(),
            move |_, seed| {
                let seed = *seed;
                let place = galaxy.place(seed);
                let (chosen, view) = (chosen.clone(), view.clone());
                let button = Button::new(format!("{}  {seed}", system_name(seed)), move |_| {
                    chosen.set(Some(seed))?;
                    view.set(MapView::around(place))
                })
                .frameless();
                helped(button, "Show on the map and plan a course")
            },
        )
        .within(|results| {
            Column::new(results)
                .align(Align::Stretch)
                .key("items")
                .structural()
        })
    };
    Ok(panel(
        "Find",
        Column::new([
            field.key("query"),
            Label::new(summary)
                .color_role(ColorRole::Muted)
                .key("summary"),
            list.key("results"),
        ])
        .align(Align::Stretch)
        .gap(6)
        .key("search"),
    ))
}

fn course_panel(
    galaxy: &Rc<Galaxy>,
    seed: &Signal<i64>,
    page: &Signal<Page>,
    chosen: &Signal<Option<Seed>>,
    route: &ReadSignal<Route>,
    range: Parameter<f32>,
    jump_ly: &ReadSignal<f32>,
) -> Result<Container, RuntimeError> {
    let survey = chosen
        .read_only()
        .map(|chosen| chosen.as_ref().map(|seed| Survey::new(*seed)))?;
    let fact = |read: fn(&Survey) -> String| {
        survey.map(move |survey| survey.as_ref().map_or_else(|| "-".to_owned(), read))
    };
    let jumps = route.map(|route| match route {
        Route::Nowhere => "-".to_owned(),
        Route::Jumps(stops) => (stops.len() - 1).to_string(),
        Route::OutOfReach => "Out of reach".to_owned(),
    })?;
    let length = {
        let galaxy = galaxy.clone();
        route.map(move |route| match route {
            Route::Jumps(stops) => format!("{:.0} ly", galaxy.length_ly(stops)),
            Route::Nowhere | Route::OutOfReach => "-".to_owned(),
        })?
    };
    let reachable = route.map(|route| route.first_stop().is_some())?;

    let slider = Slider::new(range)
        .show_value(true)
        .unit("%")
        .decimal_places(0)
        .map_err(ApplicationError::new)?;
    let jump = {
        let (seed, route) = (seed.clone(), route.clone());
        let button = Button::new("Next jump", move |_| match route.get()?.first_stop() {
            Some(stop) => seed.set(stop.into()),
            None => Ok(()),
        })
        .enabled(reachable.clone());
        helped(button, "Travel to the first stop on the course")
    };
    let travel = {
        let (seed, page, chosen) = (seed.clone(), page.clone(), chosen.clone());
        let button = Button::new("Travel there", move |_| {
            if let Some(target) = chosen.get()? {
                seed.set(target.into())?;
                page.set(Page::Planet)?;
            }
            Ok(())
        })
        .enabled(reachable);
        helped(button, "Travel the whole course and look at the planet")
    };
    let row = |key: &str, label: &str, value: ReadSignal<String>| {
        record_row(key, label, Label::new(value).key("value"))
    };
    Ok(panel(
        "Course",
        Column::new([
            row("name", "Destination", fact(|survey| survey.name.clone())?),
            row(
                "climate",
                "Climate",
                fact(|survey| survey.climate.label().to_owned())?,
            ),
            row(
                "economy",
                "Economy",
                fact(|survey| survey.economy.label().to_owned())?,
            ),
            row(
                "tech",
                "Tech level",
                fact(|survey| survey.tech_level.to_string())?,
            ),
            Divider::new().key("divider"),
            row("jumps", "Jumps", jumps),
            row("length", "Distance", length),
            row(
                "longest",
                "Longest jump",
                jump_ly.map(|ly| format!("{ly:.0} ly"))?,
            ),
            slider.key("range"),
            Row::new([
                jump.key("jump-once").with_grow(1),
                travel.key("travel").with_grow(1),
            ])
            .gap(8)
            .key("actions"),
        ])
        .align(Align::Stretch)
        .gap(6)
        .key("plan"),
    ))
}
