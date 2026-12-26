use super::{
    about, atlas,
    bridge::Bridge,
    cockpit::{ContactId, Phase, Scanner, project},
    console::{Console, Page, Setting},
    deck,
    flight::{Body, Controls, Ship, bodies, pilot, take_seat},
    galaxy::{Galaxy, Route},
    instruments::Orbit,
    market::{Credits, Good, Kind, TradeError, Trader, price},
    outfit::{Equipment, Mark, Rank},
    scene::sub_view,
    survey::{Seed, Survey, system_name},
    terrain::{Globe, Terrain},
    theme::{self, Era},
    trade::heading_key,
    typefaces,
};
use bevy::{camera::CameraProjection, prelude::*};
use pert_ui::{
    ColorRole, FontSource, OpaqueColor, ThemeMode, Viewport,
    prelude::Point,
    testing::{Driver, PointerKind},
};
use pert_ui_bevy::PertUiHost;
use pert_ui_bevy::{
    BackgroundPolicy, PertUiConfig, PertUiCpuPresenter, PertUiDiagnostics, PertUiFrame,
    PertUiGpuPresenter, PertUiPlugin, PertUiTexture,
};
use std::{collections::HashSet, time::Duration};

fn seed(number: i64) -> Seed {
    Seed::try_from(number).unwrap()
}

fn mounted(number: i64) -> (PertUiHost, Console, Survey) {
    let fonts = FontSource::none();
    let mut host = PertUiHost::new(fonts);
    let survey = Survey::new(seed(number));
    let console = Console::mount(&mut host, &survey, Era::Survey, Page::Planet).unwrap();
    let ui = host.runtime_mut();
    ui.set_viewport(Viewport::new(1280.0, 800.0, 1.0).unwrap())
        .unwrap();
    Driver::new(ui).settle().unwrap();
    (host, console, survey)
}

#[test]
fn only_numbers_of_systems_are_seeds() {
    assert!(Seed::try_from(-1).is_err());
    assert!(Seed::try_from(i64::from(Seed::MAX) + 1).is_err());
    assert_eq!(seed(i64::from(Seed::MAX)).next(), seed(0));
    assert_eq!(seed(0).previous(), seed(i64::from(Seed::MAX)));
}

#[test]
fn a_seed_always_gives_the_same_system() {
    for number in [0, 4711, 999_999] {
        assert_eq!(Survey::new(seed(number)), Survey::new(seed(number)));
    }
    let names: HashSet<_> = (0..200).map(|number| system_name(seed(number))).collect();
    assert!(names.len() > 180, "only {} names", names.len());
}

#[test]
fn jumps_do_not_soon_return() {
    let mut visited = HashSet::new();
    let mut at = Seed::HOME;
    for _ in 0..200 {
        assert!(visited.insert(at), "returned to {at}");
        at = at.jump();
    }
}

#[test]
fn a_higher_sea_leaves_less_land() {
    let survey = Survey::new(Seed::HOME);
    let globe = Globe::new(8).unwrap();
    let land = |sea| {
        let mut settings = survey.settings;
        settings.sea = sea;
        Terrain::new(&survey, settings).land_share(&globe)
    };
    assert!(land(0.2) > land(0.5));
    assert!(land(0.5) > land(0.8));
}

#[test]
fn the_picture_is_centered_in_the_view() {
    let window = UVec2::new(1280, 800);
    let [x, y, width, height] = [280.0, 64.0, 776.0, 600.0];
    let mut camera = PerspectiveProjection::default();
    camera.update(width, height);
    let clip = camera.get_clip_from_view_for_sub(&sub_view([x, y, width, height], window).unwrap());
    let ahead = clip.project_point3(Vec3::NEG_Z * 5.0);
    let pixel = Vec2::new(
        (ahead.x + 1.0) / 2.0 * window.x as f32,
        (1.0 - ahead.y) / 2.0 * window.y as f32,
    );
    let center = Vec2::new(x + width / 2.0, y + height / 2.0);
    assert!(pixel.distance(center) < 0.5, "{pixel} is not {center}");
    assert!(sub_view([0.0; 4], window).is_none());
}

#[test]
fn dragging_the_view_orbits_and_scrolling_zooms() {
    let (mut host, console, _) = mounted(i64::from(Seed::HOME));
    let ui = host.runtime_mut();
    let center = ui.bounds(&console.view).unwrap().unwrap().center();
    let mut driver = Driver::new(ui);
    driver
        .drag(center, center.offset(80.0, 30.0).unwrap())
        .unwrap();
    let orbit = console.orbit.get().unwrap();
    assert_ne!(orbit.yaw, Orbit::default().yaw);
    assert!(orbit.pitch > Orbit::default().pitch);
    for _ in 0..100 {
        let scroll = PointerKind::Scroll(Point::new(0.0, -200.0).unwrap());
        driver.pointer(center, scroll).unwrap();
    }
    assert_eq!(console.orbit.get().unwrap().distance, Orbit::NEAREST);
}

#[test]
fn buttons_travel_between_systems() {
    let (mut host, console, _) = mounted(i64::from(Seed::HOME));
    let ui = host.runtime_mut();
    let root = console.root.clone();
    let press = |ui: &mut _, key| {
        let ui: &mut pert_ui::Runtime = ui;
        let button = ui.find_descendant(&root, key).unwrap().unwrap();
        Driver::new(ui).click(&button).unwrap();
    };
    press(ui, "next");
    assert_eq!(console.seed.get().unwrap(), i64::from(Seed::HOME.next()));
    press(ui, "previous");
    press(ui, "jump");
    assert_eq!(console.seed.get().unwrap(), i64::from(Seed::HOME.jump()));
}

#[test]
fn restoring_undoes_what_the_dials_changed() {
    let (mut host, console, survey) = mounted(i64::from(Seed::HOME));
    let surveyed = console.settings().unwrap();
    assert!((surveyed.sea - survey.settings.sea).abs() <= 0.005);

    let ui = host.runtime_mut();
    let root = console.root.clone();
    let sea = ui.find_descendant(&root, "Sea level").unwrap().unwrap();
    let knob = ui.find_descendant(&sea, "knob").unwrap().unwrap();
    ui.focus(&knob).unwrap();
    let mut driver = Driver::new(ui);
    driver.key(pert_ui::KeyCode::End).unwrap();
    assert_eq!(console.settings().unwrap().sea, 1.0);

    let restore = driver
        .runtime()
        .find_descendant(&root, "restore")
        .unwrap()
        .unwrap();
    driver.click(&restore).unwrap();
    assert_eq!(console.settings().unwrap(), surveyed);
}

/// The scene can put anything from black to white behind the glass.
#[test]
fn text_on_panels_is_readable_over_any_scene() {
    for era in [Era::Survey, Era::Retro] {
        let palette = theme::theme(era).unwrap().palette(ThemeMode::Dark);
        for scene in [0, 255] {
            let scene = pert_ui::Color::from_srgb8(scene, scene, scene, 255);
            let panel = palette
                .color(ColorRole::Surface)
                .over(OpaqueColor::try_from(scene).unwrap());
            for role in [
                ColorRole::OnSurface,
                ColorRole::Muted,
                ColorRole::Primary,
                ColorRole::Secondary,
            ] {
                let text = OpaqueColor::try_from(palette.color(role)).unwrap();
                let contrast = text.contrast_ratio(panel);
                assert!(contrast >= 4.5, "{era:?} {role:?}: {contrast}");
            }
        }
    }
}

#[test]
fn every_jump_of_a_route_is_within_reach() {
    let galaxy = Galaxy::new();
    let reach = 600.0 / super::galaxy::RADIUS_LY;
    let mut found = 0;
    let mut from = Seed::HOME;
    for _ in 0..12 {
        let to = from.jump();
        if let Route::Jumps(stops) = galaxy.route(from, to, reach) {
            found += 1;
            assert_eq!((stops.first(), stops.last()), (Some(&from), Some(&to)));
            for leg in stops.windows(2) {
                let jump = galaxy.place(leg[0]).distance(galaxy.place(leg[1]));
                assert!(jump <= reach, "{} to {} is {jump}", leg[0], leg[1]);
            }
        }
        from = to;
    }
    assert!(found >= 9, "only {found} of 12 routes were found");
    let near = galaxy.nearest(galaxy.place(from), 60);
    assert_eq!((near.len(), near[0].0), (60, from));
    assert_eq!(galaxy.route(from, from, reach), Route::Nowhere);
    assert_eq!(galaxy.route(from, from.jump(), 0.0), Route::OutOfReach);
}

#[test]
fn a_search_finds_the_nearest_systems_by_name() {
    let galaxy = Galaxy::new();
    let name = system_name(Seed::HOME);
    let found = atlas::search(
        &galaxy,
        Some(Seed::HOME),
        &format!(" {} ", name.to_uppercase()),
    );
    assert_eq!(found.first(), Some(&Seed::HOME));
    assert!(
        found
            .iter()
            .all(|seed| system_name(*seed).starts_with(&name))
    );
    let far: Vec<_> = found
        .iter()
        .map(|seed| galaxy.place(*seed).distance(galaxy.place(Seed::HOME)))
        .collect();
    assert!(far.is_sorted());
    assert_eq!(atlas::search(&galaxy, None, "1234"), [seed(1234)]);
    assert!(atlas::search(&galaxy, None, "1000000").is_empty());
    assert!(atlas::search(&galaxy, None, "qq").is_empty());
}

#[test]
fn a_system_chosen_on_the_map_can_be_travelled_to() {
    let (mut host, console, _) = mounted(i64::from(Seed::HOME));
    let ui = host.runtime_mut();
    console.page.set(Page::Galaxy).unwrap();
    let find = |driver: &Driver<'_>, key: &str| {
        let ui = driver.runtime();
        ui.find_descendant(&console.root, key).unwrap().unwrap()
    };
    let mut driver = Driver::new(ui);
    driver.settle().unwrap();

    // A neighbor, found by its number, is one or a few jumps away.
    let target = Seed::HOME.next();
    let query = find(&driver, "query");
    driver
        .replace_text(&query, &i64::from(target).to_string())
        .unwrap();
    driver.advance(std::time::Duration::from_secs(1)).unwrap();
    let result = find(&driver, &target.to_string());
    driver.click(&result).unwrap();
    assert_eq!(console.atlas.chosen.get().unwrap(), Some(target));
    let route = console.atlas.route.get().unwrap();
    let first = route.first_stop().unwrap();

    let jump = find(&driver, "jump-once");
    driver.click(&jump).unwrap();
    assert_eq!(console.seed.get().unwrap(), i64::from(first));
    if first != target {
        let travel = find(&driver, "travel");
        driver.click(&travel).unwrap();
        assert_eq!(console.seed.get().unwrap(), i64::from(target));
        assert_eq!(console.page.get().unwrap(), Page::Planet);
    }
}

#[test]
fn clouds_cover_the_share_of_the_sky_the_dial_says() {
    let globe = Globe::new(12).unwrap();
    for number in [8795, 1234, 500] {
        let survey = Survey::new(seed(number));
        for cover in [0.0, 0.1, 0.3, 0.6, 1.0] {
            let mut settings = survey.settings;
            settings.clouds = cover;
            let sky = Terrain::new(&survey, settings).cloud_opacities(&globe);
            let clouded = sky.iter().filter(|opacity| **opacity > 0.0).count();
            let share = clouded as f32 / sky.len() as f32;
            assert!((share - cover).abs() < 0.01, "{share} instead of {cover}");
        }
    }
}

#[test]
fn a_system_sells_what_it_makes_for_less() {
    // The same in every system with an economy, whatever day it is.
    let mut dearer = 0;
    let mut day = Trader::new(Seed::HOME);
    for number in 0..200 {
        let survey = Survey::new(seed(number));
        let ice = price(survey.seed, survey.economy, Good::WaterIce, day.day());
        assert!(ice.get() > 0);
        assert_eq!(
            ice,
            price(survey.seed, survey.economy, Good::WaterIce, day.day())
        );
        let miner = survey.economy.label() == "Ice mining";
        if miner {
            assert!(ice.get() <= 12, "{} asks {ice}", survey.name);
        } else {
            dearer += u32::from(ice.get() > 12);
        }
        day.wait();
    }
    assert!(dearer > 100, "only {dearer}");
}

#[test]
fn a_refused_trade_changes_nothing() {
    let system = Survey::new(Seed::HOME);
    let mut trader = Trader::new(Seed::HOME);
    let at = |good| {
        price(
            system.seed,
            system.economy,
            good,
            Trader::new(Seed::HOME).day(),
        )
    };
    let relics = at(Good::Relics);
    let ice = at(Good::WaterIce);
    let before = trader.clone();
    assert_eq!(
        trader.buy(Good::WaterIce, trader.capacity() + 1, ice),
        Err(TradeError::NoRoom)
    );
    assert_eq!(
        trader.buy(Good::Relics, trader.capacity(), relics),
        Err(TradeError::TooExpensive)
    );
    assert_eq!(trader.sell(Good::Grain, 1, ice), Err(TradeError::NotAboard));
    assert_eq!(trader, before);

    trader.buy(Good::WaterIce, 10, ice).unwrap();
    let cost = trader.lot(Good::WaterIce).cost;
    trader.sell(Good::WaterIce, 4, ice).unwrap();
    assert_eq!(trader.tonnes(), 6);
    assert!(trader.lot(Good::WaterIce).cost < cost);
    trader.sell(Good::WaterIce, 6, ice).unwrap();
    assert_eq!(trader.tonnes(), 0);
    assert!(trader.credits() < before.credits(), "trading is not free");
}

#[test]
fn goods_are_bought_and_sold_on_the_market_page() {
    let (mut host, console, survey) = mounted(i64::from(Seed::HOME));
    let ui = host.runtime_mut();
    console.page.set(Page::Market).unwrap();
    let find = |driver: &Driver<'_>, key: &str| {
        let ui = driver.runtime();
        ui.find_descendant(&console.root, key).unwrap().unwrap()
    };
    let mut driver = Driver::new(ui);
    driver.settle().unwrap();
    let grain = find(&driver, Good::Grain.label());
    driver.click(&grain).unwrap();
    assert_eq!(
        console.market.selection.active().get().unwrap().as_deref(),
        Some(Good::Grain.label())
    );
    let before = console.trader.get().unwrap();
    // The price history reaches the right edge, including the latest day.
    let plot = find(
        &driver,
        &format!("{} {}", Good::Grain.label(), before.day().get()),
    );
    let bounds = driver.runtime().bounds(&plot).unwrap().unwrap();
    let right = bounds.x() + bounds.width() - 1.0;
    let middle = bounds.y() + bounds.height() / 2.0;
    driver.click_at(Point::new(right, middle).unwrap()).unwrap();
    assert_eq!(driver.runtime().focused(), Some(plot));

    let asked = price(survey.seed, survey.economy, Good::Grain, before.day());
    let buy = find(&driver, "buy");
    driver.click(&buy).unwrap();
    let after = console.trader.get().unwrap();
    assert_eq!(after.lot(Good::Grain).tonnes, 5);
    assert_eq!(
        after.credits().get(),
        before.credits().get() - asked.times(5).get()
    );
    let sell = find(&driver, "sell");
    driver.click(&sell).unwrap();
    assert_eq!(console.trader.get().unwrap().tonnes(), 0);
    let wait = find(&driver, "wait");
    driver.click(&wait).unwrap();
    assert!(console.trader.get().unwrap().day() > before.day());
}

#[test]
fn new_systems_and_profit_lead_to_a_rank() {
    let mut trader = Trader::new(Seed::HOME);
    trader.arrive(Seed::HOME);
    assert_eq!(trader.points(), 0, "home is not a discovery");
    let mut at = Seed::HOME;
    while trader.rank() == Rank::Lost {
        at = at.next();
        trader.arrive(at);
        let points = trader.points();
        trader.arrive(at);
        assert_eq!(trader.points(), points, "a system counts once");
    }
    assert_eq!(trader.rank(), Rank::Drifter);

    let before = trader.points();
    let (low, high) = (Credits::new(10), Credits::new(100));
    trader.buy(Good::Ore, 40, low).unwrap();
    trader.sell(Good::Ore, 40, high).unwrap();
    assert_eq!(trader.profit().get(), 40 * 95 - 40 * 10);
    assert!(trader.points() > before);
    trader.buy(Good::Ore, 10, high).unwrap();
    let points = trader.points();
    trader.sell(Good::Ore, 10, low).unwrap();
    assert_eq!(trader.points(), points, "a loss costs no points");
}

#[test]
fn better_equipment_takes_money_and_rank() {
    let mut trader = Trader::new(Seed::HOME);
    trader.fit(Equipment::Racks).unwrap();
    assert_eq!(trader.mark(Equipment::Racks), Mark::Two);
    assert_eq!(trader.capacity(), 60);
    let before = trader.clone();
    assert_eq!(
        trader.fit(Equipment::Racks),
        Err(TradeError::RankTooLow(Rank::Drifter))
    );
    assert_eq!(trader.fit(Equipment::Drive), Err(TradeError::TooExpensive));
    assert_eq!(trader, before);
    for equipment in Equipment::ALL {
        let mut mark = Mark::One;
        while let Some(next) = mark.next() {
            assert!(equipment.strength(next) > equipment.strength(mark));
            assert!(equipment.cost(next) > equipment.cost(mark));
            mark = next;
        }
    }
}

#[test]
fn equipment_is_fitted_on_the_ship_page() {
    let (mut host, console, _) = mounted(i64::from(Seed::HOME));
    let ui = host.runtime_mut();
    console.page.set(Page::Ship).unwrap();
    let mut driver = Driver::new(ui);
    driver.settle().unwrap();
    let card = driver
        .runtime()
        .find_descendant(&console.root, Equipment::Racks.label())
        .unwrap()
        .unwrap();
    let fit = driver
        .runtime()
        .find_descendant(&card, "fit")
        .unwrap()
        .unwrap();
    driver.click(&fit).unwrap();
    assert_eq!(console.trader.get().unwrap().capacity(), 60);
    driver.click(&fit).unwrap();
    assert_eq!(console.trader.get().unwrap().capacity(), 60, "refused");
}

#[test]
fn a_new_rank_is_announced_once() {
    let (mut host, console, _) = mounted(i64::from(Seed::HOME));
    let mut driver = Driver::new(host.runtime_mut());
    let toasts = |driver: &mut Driver<'_>| {
        console.announce().unwrap();
        driver.settle().unwrap();
        let stack = driver
            .runtime()
            .find_descendant(&console.root, "toasts")
            .unwrap()
            .unwrap();
        let items = driver.semantics(&stack).unwrap().items;
        assert!(items.iter().all(|item| item.bounds.is_some()));
        items.len()
    };
    assert_eq!(toasts(&mut driver), 0);
    console
        .trader
        .update(|trader| {
            for number in 0..Rank::Drifter.points() {
                trader.arrive(seed(i64::from(number)));
            }
        })
        .unwrap();
    assert_eq!(toasts(&mut driver), 1);
    assert_eq!(toasts(&mut driver), 1);
}

#[test]
fn the_text_about_the_demo_fits_its_texture() {
    let image = super::crawl::picture().unwrap();
    let size = image.texture_descriptor.size;
    assert!(size.height > size.width && size.height < 4096, "{size:?}");
    let row = size.width as usize * 4;
    let pixels = &image.data.as_ref().unwrap()[..row * size.height as usize];
    assert!(pixels.contains(&255));
    // The edges repeat along the plane before and after the text.
    let clear = |row: &[u8]| row.iter().all(|value| *value == 0);
    assert!(clear(&pixels[..row]) && clear(&pixels[pixels.len() - row..]));
}

#[test]
fn the_about_window_can_be_moved_and_resized() {
    let (mut host, console, _) = mounted(i64::from(Seed::HOME));
    console.page.set(Page::About).unwrap();
    let mut driver = Driver::new(host.runtime_mut());
    driver.settle().unwrap();
    let places = |driver: &Driver<'_>| {
        let bounds = |id| driver.runtime().bounds(id).unwrap().unwrap();
        (bounds(&console.about.frame), bounds(&console.about.opening))
    };
    let (frame, opening) = places(&driver);
    let title = Point::new(frame.x() + 300.0, frame.y() + 10.0).unwrap();
    driver
        .drag(title, title.offset(30.0, 20.0).unwrap())
        .unwrap();
    let (moved, _) = places(&driver);
    assert_eq!((moved.x(), moved.y()), (frame.x() + 30.0, frame.y() + 20.0));

    let (right, bottom) = (moved.x() + moved.width(), moved.y() + moved.height());
    let corner = Point::new(right - 4.0, bottom - 4.0).unwrap();
    driver
        .drag(corner, corner.offset(-100.0, -50.0).unwrap())
        .unwrap();
    let (_, resized) = places(&driver);
    assert_eq!(resized.width(), opening.width() - 100.0);
    assert_eq!(resized.height(), opening.height() - 50.0);
}

#[test]
fn versions_are_read_from_the_lock_file() {
    assert_eq!(
        about::version("pert-ui-bevy"),
        Some(env!("CARGO_PKG_VERSION"))
    );
    assert!(about::version("bevy").is_some_and(|version| version.starts_with("0.20.")));
    assert!(about::version("pert-ui").is_some());
    assert_eq!(about::version("no-such-package"), None);
}

#[test]
fn closing_the_about_window_leads_back() {
    let (mut host, console, _) = mounted(i64::from(Seed::HOME));
    let mut driver = Driver::new(host.runtime_mut());
    for from in [Page::Market, Page::Galaxy] {
        console.page.set(from).unwrap();
        console.remember_page().unwrap();
        console.page.set(Page::About).unwrap();
        console.remember_page().unwrap();
        driver.settle().unwrap();
        if from == Page::Market {
            let close = driver
                .runtime()
                .find_descendant(&console.about.frame, "close")
                .unwrap()
                .unwrap();
            driver.click(&close).unwrap();
        } else {
            driver.key(pert_ui::KeyCode::Escape).unwrap();
        }
        assert_eq!(console.page.get().unwrap(), from);
        // Escape means nothing on the other pages.
        driver.key(pert_ui::KeyCode::Escape).unwrap();
        assert_eq!(console.page.get().unwrap(), from);
    }
}

#[test]
fn escape_while_dragging_the_about_window_only_ends_the_drag() {
    let (mut host, console, _) = mounted(i64::from(Seed::HOME));
    console.page.set(Page::About).unwrap();
    let ui = host.runtime_mut();
    Driver::new(ui).settle().unwrap();
    let frame = ui.bounds(&console.about.frame).unwrap().unwrap();
    let title = Point::new(frame.x() + 300.0, frame.y() + 10.0).unwrap();
    let mut driver = Driver::new(ui);
    for (at, kind) in [
        (title, PointerKind::Move),
        (title, PointerKind::Press(pert_ui::PointerButton::Primary)),
        (title.offset(40.0, 40.0).unwrap(), PointerKind::Move),
    ] {
        driver.pointer(at, kind).unwrap();
    }
    let ui = driver.runtime_mut();
    let key = pert_ui::CommandKey::Named(pert_ui::KeyCode::Escape);
    ui.command_key_input(pert_ui::CommandKeyInput {
        physical: pert_ui::KeyCode::Escape,
        action: pert_ui::KeyAction::Press,
        base: Some(key),
        logical: Some(key),
        has_text: false,
        composing: false,
    })
    .unwrap();
    assert_eq!(console.page.get().unwrap(), Page::About);
}

#[test]
fn a_heading_folds_its_goods_and_keeps_the_picked_one() {
    let (mut host, console, _) = mounted(i64::from(Seed::HOME));
    console.page.set(Page::Market).unwrap();
    let mut driver = Driver::new(host.runtime_mut());
    driver.settle().unwrap();
    let find = |driver: &Driver<'_>, key: &str| {
        let ui = driver.runtime();
        ui.find_descendant(&console.root, key).unwrap()
    };
    // The list opens at the top, with the first heading in view.
    let heading = find(&driver, &heading_key(Kind::Provisions)).unwrap();
    let first = find(&driver, Good::WaterIce.label()).unwrap();
    let y = |id| driver.runtime().bounds(id).unwrap().unwrap().y();
    let table = find(&driver, "table").unwrap();
    assert!(y(&table) <= y(&heading) && y(&heading) < y(&first));
    let grain = find(&driver, Good::Grain.label()).unwrap();
    driver.click(&grain).unwrap();
    for shown in [false, true] {
        let heading = find(&driver, &heading_key(Kind::Provisions)).unwrap();
        driver.click(&heading).unwrap();
        assert_eq!(find(&driver, Good::Grain.label()).is_some(), shown);
    }
    // Still the grain, although the heading is the active row.
    let buy = find(&driver, "buy").unwrap();
    driver.click(&buy).unwrap();
    assert_eq!(console.trader.get().unwrap().lot(Good::Grain).tonnes, 5);
}

#[test]
fn every_good_is_cheap_somewhere_and_wanted_elsewhere() {
    let systems: Vec<_> = (0..400).map(|number| Survey::new(seed(number))).collect();
    let day = Trader::new(Seed::HOME).day();
    for good in Good::ALL {
        let prices = systems
            .iter()
            .map(|system| price(system.seed, system.economy, good, day).get());
        let (low, high) = (prices.clone().min().unwrap(), prices.max().unwrap());
        // More than twice what local differences alone can give.
        assert!(high > 2 * low, "{}: {low} to {high}", good.label());
    }
}

#[test]
fn a_place_in_the_picture_is_found_on_the_deck() {
    for size in [
        Vec2::new(1264.0, 730.0),
        Vec2::new(500.0, 900.0),
        Vec2::new(3000.0, 700.0),
    ] {
        for share in [
            Vec2::ZERO,
            Vec2::new(0.5, 0.5),
            Vec2::new(0.9, 0.2),
            Vec2::ONE,
        ] {
            let place = share * deck::SIZE;
            let seen = deck::seen_at(place, size);
            let whole = seen.cmpge(Vec2::ZERO).all() && seen.cmple(size).all();
            assert!(whole, "{share} of the deck is at {seen} in {size}");
            let found = deck::strike(seen, size).unwrap();
            assert!(found.distance(place) < 0.5, "{place} was found at {found}");
        }
        let above = deck::strike(size * Vec2::new(0.5, 0.2), size).unwrap();
        assert!(!deck::contains(above));
    }
}

/// The bridge page and its deck, and where things on the deck are seen.
fn on_the_bridge() -> (PertUiHost, Console, Bridge) {
    let (mut host, console, _) = mounted(i64::from(Seed::HOME));
    console.page.set(Page::Bridge).unwrap();
    Driver::new(host.runtime_mut()).settle().unwrap();
    let fonts = FontSource::none();
    let mut bridge = Bridge::new(console.line.clone(), fonts).unwrap();
    bridge.agree(&console).unwrap();
    (host, console, bridge)
}

fn seen_on_deck(host: &PertUiHost, console: &Console, bridge: &Bridge, key: &str) -> Point {
    let deck_ui = bridge.host.runtime();
    let id = deck_ui.find_descendant(&bridge.root, key).unwrap().unwrap();
    let center = deck_ui.bounds(&id).unwrap().unwrap().center();
    let view = host.runtime().bounds(&console.windscreen).unwrap().unwrap();
    let size = Vec2::new(view.width(), view.height());
    let seen = deck::seen_at(Vec2::new(center.x(), center.y()), size);
    Point::new(view.x() + seen.x, view.y() + seen.y).unwrap()
}

fn click_at(host: &mut PertUiHost, at: Point) {
    let mut driver = Driver::new(host.runtime_mut());
    for kind in [
        PointerKind::Move,
        PointerKind::Press(pert_ui::PointerButton::Primary),
        PointerKind::Release(pert_ui::PointerButton::Primary),
    ] {
        driver.pointer(at, kind).unwrap();
    }
}

#[test]
fn a_button_on_the_deck_is_pressed_through_the_windscreen() {
    let (mut host, console, mut bridge) = on_the_bridge();
    let at = seen_on_deck(&host, &console, &bridge, "next");
    click_at(&mut host, at);
    bridge.receive().unwrap();
    bridge.agree(&console).unwrap();
    assert_eq!(console.seed.get().unwrap(), i64::from(Seed::HOME.next()));

    // The other way, from the ordinary panels to the deck.
    console.seed.set(1234).unwrap();
    bridge.agree(&console).unwrap();
    assert_eq!(bridge.seed.get().unwrap(), 1234);
}

#[test]
fn a_dial_on_the_deck_turns_the_one_it_stands_for() {
    let (mut host, console, mut bridge) = on_the_bridge();
    let before = console.percent(Setting::Sea).unwrap();
    let deck_ui = bridge.host.runtime();
    let cell = deck_ui
        .find_descendant(&bridge.root, "Sea level")
        .unwrap()
        .unwrap();
    let knob = deck_ui.find_descendant(&cell, "knob").unwrap().unwrap();
    let center = deck_ui.bounds(&knob).unwrap().unwrap().center();
    let view = host.runtime().bounds(&console.windscreen).unwrap().unwrap();
    let size = Vec2::new(view.width(), view.height());
    let seen = deck::seen_at(Vec2::new(center.x(), center.y()), size);
    let at = Point::new(view.x() + seen.x, view.y() + seen.y).unwrap();

    // Far enough up to leave the deck, which must not turn the ship.
    let orbit = console.orbit.get().unwrap();
    let mut driver = Driver::new(host.runtime_mut());
    let to = at.offset(0.0, -350.0).unwrap();
    driver.drag(at, to).unwrap();
    bridge.receive().unwrap();
    bridge.agree(&console).unwrap();
    driver.settle().unwrap();
    assert!(console.percent(Setting::Sea).unwrap() > before);
    assert_eq!(console.orbit.get().unwrap(), orbit);
    // Both agree afterwards.
    bridge.agree(&console).unwrap();
    let turned = console.percent(Setting::Sea).unwrap();
    bridge.agree(&console).unwrap();
    assert_eq!(console.percent(Setting::Sea).unwrap(), turned);
}

#[test]
fn space_above_the_deck_still_orbits() {
    let (mut host, console, mut bridge) = on_the_bridge();
    let view = host.runtime().bounds(&console.windscreen).unwrap().unwrap();
    let above = Point::new(view.x() + view.width() / 2.0, view.y() + 80.0).unwrap();
    let before = console.orbit.get().unwrap();
    let mut driver = Driver::new(host.runtime_mut());
    // Down over the deck, which must not notice.
    driver
        .drag(above, above.offset(60.0, 500.0).unwrap())
        .unwrap();
    bridge.receive().unwrap();
    assert_ne!(console.orbit.get().unwrap().yaw, before.yaw);
    assert_eq!(bridge.seed.get().unwrap(), i64::from(Seed::HOME));
}

#[test]
fn a_dial_on_the_deck_follows_a_drag_over_many_frames() {
    let (mut host, console, mut bridge) = on_the_bridge();
    let cell = {
        let ui = bridge.host.runtime();
        let cell = ui
            .find_descendant(&bridge.root, "Sea level")
            .unwrap()
            .unwrap();
        ui.find_descendant(&cell, "knob").unwrap().unwrap()
    };
    let center = bridge
        .host
        .runtime()
        .bounds(&cell)
        .unwrap()
        .unwrap()
        .center();
    let view = host.runtime().bounds(&console.windscreen).unwrap().unwrap();
    let seen = deck::seen_at(
        Vec2::new(center.x(), center.y()),
        Vec2::new(view.width(), view.height()),
    );
    let at = Point::new(view.x() + seen.x, view.y() + seen.y).unwrap();
    let mut frame = |up: f32, kind| {
        let mut driver = Driver::new(host.runtime_mut());
        driver.pointer(at.offset(0.0, -up).unwrap(), kind).unwrap();
        bridge.receive().unwrap();
        bridge.agree(&console).unwrap();
        driver.settle().unwrap();
        console.percent(Setting::Sea).unwrap()
    };
    let before = frame(0.0, PointerKind::Move);
    frame(0.0, PointerKind::Press(pert_ui::PointerButton::Primary));
    let mut last = before;
    for step in 1..=6 {
        let now = frame(step as f32 * 10.0, PointerKind::Move);
        assert!(now > last, "{now} after {last}");
        last = now;
    }
    let released = PointerKind::Release(pert_ui::PointerButton::Primary);
    assert_eq!(frame(60.0, released), last);
    assert_eq!(frame(0.0, PointerKind::Move), last);
}

#[test]
fn the_gauges_follow_the_ship() {
    let (_host, console, mut bridge) = on_the_bridge();
    let before = bridge.meters.heading.get().unwrap();
    let orbit = console.orbit.get().unwrap();
    console.orbit.set(orbit.turned(1.0, 0.0)).unwrap();
    let mut trader = console.trader.get().unwrap();
    trader.buy(Good::Grain, 10, Credits::new(1)).unwrap();
    console.trader.set(trader).unwrap();
    bridge.agree(&console).unwrap();
    assert_ne!(bridge.meters.heading.get().unwrap(), before);
    let hold = bridge.meters.hold.get().unwrap();
    assert_eq!((hold.share, hold.text.as_str()), (0.25, "10 / 40 t"));
}

/// Bevy with a render device but no window.
fn app_with_gpu() -> App {
    use bevy::{render::pipelined_rendering::PipelinedRenderingPlugin, winit::WinitPlugin};
    let mut app = App::new();
    app.add_plugins((
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: None,
                exit_condition: bevy::window::ExitCondition::DontExit,
                ..default()
            })
            .disable::<WinitPlugin>()
            .disable::<PipelinedRenderingPlugin>(),
        PertUiPlugin::with_config(PertUiConfig::new().with_font_source(FontSource::none())),
    ));
    app.finish();
    app.cleanup();
    app.update();
    app
}

fn send(app: &mut App, frame: &PertUiFrame, texture: &mut PertUiTexture) -> bool {
    app.world_mut()
        .resource_scope(|world, mut gpu: Mut<PertUiGpuPresenter>| {
            gpu.sync_frame(frame, texture, &mut world.resource_mut::<Assets<Image>>())
        })
}

/// The pixels of an image on the GPU.
fn pixels(app: &mut App, image: Handle<Image>) -> Vec<u8> {
    use bevy::render::gpu_readback::{Readback, ReadbackComplete};
    #[derive(Default, bevy::prelude::Resource)]
    struct Read(Vec<u8>);
    app.insert_resource(Read::default());
    let reader = app
        .world_mut()
        .spawn(Readback::texture(image))
        .observe(|done: On<ReadbackComplete>, mut read: ResMut<Read>| {
            read.0.clone_from(&done.data);
        })
        .id();
    for _ in 0..200 {
        app.update();
        if !app.world().resource::<Read>().0.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    app.world_mut().despawn(reader);
    app.world_mut().remove_resource::<Read>().unwrap().0
}

#[test]
#[ignore = "requires a GPU"]
fn the_gpu_draws_the_same_picture_as_the_cpu() {
    let mut app = app_with_gpu();
    let (mut host, console, mut bridge) = on_the_bridge();
    host.apply_background(BackgroundPolicy::Transparent)
        .unwrap();
    let mut time = Duration::ZERO;
    for page in [
        Page::Planet,
        Page::Galaxy,
        Page::Market,
        Page::Ship,
        Page::Bridge,
    ] {
        console.page.set(page).unwrap();
        let shown = if page == Page::Bridge {
            &mut bridge.host
        } else {
            &mut host
        };
        // Another size each time, so that the texture is replaced.
        let width = 1280 + 64 * page as u32;
        shown.sync_viewport(width, 800, 1.0).unwrap();
        time += Duration::from_secs(1);
        shown.tick_at(time).unwrap();
        let frame = shown.latest_frame().unwrap().clone();

        let (mut on_cpu, mut on_gpu) = (PertUiTexture::default(), PertUiTexture::default());
        let mut images = Assets::<Image>::default();
        PertUiCpuPresenter::new()
            .sync_frame(&frame, &mut on_cpu, &mut images)
            .unwrap();
        let expected = images.get(on_cpu.image().unwrap()).unwrap();
        let expected = expected.data.clone().unwrap();
        assert!(send(&mut app, &frame, &mut on_gpu));
        assert!(!send(&mut app, &frame, &mut on_gpu));
        let drawn = pixels(&mut app, on_gpu.image().unwrap().clone());
        assert_eq!(drawn.len(), expected.len(), "{page:?}");
        let off = drawn
            .iter()
            .zip(&expected)
            .filter(|(a, b)| a.abs_diff(**b) > 24)
            .count();
        let mean = drawn
            .iter()
            .zip(&expected)
            .map(|(a, b)| f64::from(a.abs_diff(*b)))
            .sum::<f64>()
            / drawn.len() as f64;
        println!("{page:?}: {off} of {} off, mean {mean:.4}", drawn.len());
        assert!(expected.iter().any(|value| *value > 100), "{page:?}");
        assert!(
            off < drawn.len() / 200 && mean < 0.5,
            "{page:?}: {off}, {mean}"
        );
    }
    let diagnostics = app.world().resource::<PertUiDiagnostics>();
    assert_eq!(diagnostics.last_error(), None);
}

/// The flight page with a ship in the system of `number`.
fn at_the_helm(number: i64) -> (PertUiHost, Console, Survey, Ship) {
    let (mut host, console, survey) = mounted(number);
    console.page.set(Page::Flight).unwrap();
    let ui = host.runtime_mut();
    Driver::new(ui).settle().unwrap();
    ui.focus(&console.cockpit_view).unwrap();
    let mut ship = Ship::default();
    fly_on(&mut host, &console, &survey, &mut ship, 0.1);
    (host, console, survey, ship)
}

/// Time passes, with the bodies at rest.
fn fly_on(host: &mut PertUiHost, console: &Console, survey: &Survey, ship: &mut Ship, time: f32) {
    let bodies = bodies(survey, 0.0);
    for _ in 0..(time / 0.05).round() as u32 {
        pilot(console, ship, survey, &bodies, 0.05).unwrap();
    }
    Driver::new(host.runtime_mut()).settle().unwrap();
}

fn view_size(host: &PertUiHost, console: &Console) -> (Vec2, Vec2) {
    let view = host
        .runtime()
        .bounds(&console.cockpit_view)
        .unwrap()
        .unwrap();
    (
        Vec2::new(view.x(), view.y()),
        Vec2::new(view.width(), view.height()),
    )
}

#[test]
fn the_autopilot_reaches_everything_and_hits_nothing() {
    for number in [0, 8795, 1234, 999_999, 42] {
        let survey = Survey::new(seed(number));
        for target in bodies(&survey, 0.0) {
            let mut ship = Ship::default();
            let mut arrived = None;
            for frame in 0..4_000_u16 {
                let seconds = f32::from(frame) * 0.02;
                let bodies = bodies(&survey, seconds);
                let body = bodies.iter().find(|body| body.id == target.id).unwrap();
                let controls = ship.autopilot(body);
                ship.fly(controls, &bodies, 0.02);
                assert!(ship.altitude() > 0.25, "{number} {:?} {seconds}", target.id);
                if ship.position.distance(body.place) < body.stop() + 0.5 {
                    arrived.get_or_insert(seconds);
                }
            }
            assert!(arrived.is_some(), "{number} {:?}", target.id);
        }
    }
}

#[test]
fn nothing_can_be_flown_into() {
    let survey = Survey::new(Seed::HOME);
    let bodies = bodies(&survey, 0.0);
    let ahead = Controls {
        stick: Vec2::ZERO,
        throttle: 1.0,
    };
    let mut ship = Ship::default();
    ship.rotation = Transform::from_translation(ship.position)
        .looking_at(Vec3::ZERO, Vec3::Y)
        .rotation;
    for _ in 0..2_000 {
        ship.fly(ahead, &bodies, 0.02);
        for Body { place, radius, .. } in &bodies {
            assert!(ship.position.distance(*place) > *radius);
        }
        assert!(ship.position.is_finite() && ship.rotation.is_normalized());
    }
}

#[test]
fn marks_are_where_the_camera_shows_things() {
    let size = Vec2::new(1264.0, 520.0);
    let mut camera = PerspectiveProjection {
        fov: deck::FIELD_OF_VIEW,
        ..default()
    };
    camera.update(size.x, size.y);
    let clip = camera.get_clip_from_view();
    for place in [Vec3::new(0.4, -0.3, -2.0), Vec3::new(-1.0, 0.5, -6.0)] {
        let seen = clip.project_point3(place);
        let seen = Vec2::new(seen.x + 1.0, 1.0 - seen.y) / 2.0 * size;
        assert!(project(place, size).unwrap().distance(seen) < 0.01);
    }
    assert_eq!(project(Vec3::Z, size), None);
}

#[test]
fn the_scanner_tells_the_sides_apart() {
    let size = Vec2::new(400.0, 120.0);
    let place = |x, y, z| Scanner::place(Vec3::new(x, y, z), size);
    let middle = size / 2.0;
    assert!(place(3.0, 0.0, 0.0).0.x > middle.x);
    // Ahead is up on the disc, and above stands on a stalk.
    assert!(place(0.0, 0.0, -3.0).0.y < middle.y);
    let (foot, top) = place(1.0, 2.0, 0.0);
    assert!(top.y < foot.y);
    for far in [Vec3::X, Vec3::NEG_Z, Vec3::Y, Vec3::ONE] {
        let (_, top) = Scanner::place(far * 1e4, size);
        assert!(top.cmpge(Vec2::ZERO).all() && top.cmple(size).all());
    }
}

#[test]
fn a_drag_or_the_arrow_keys_steer_and_end_the_autopilot() {
    let (mut host, console, survey, mut ship) = at_the_helm(8795);
    let (corner, size) = view_size(&host, &console);
    let from = corner + size * Vec2::new(0.3, 0.3);
    let to = from + Vec2::new(90.0, 0.0);
    let point = |place: Vec2| Point::new(place.x, place.y).unwrap();
    console.cockpit.autopilot.set(true).unwrap();
    let before = ship.rotation * Vec3::NEG_Z;
    let mut driver = Driver::new(host.runtime_mut());
    let press = PointerKind::Press(pert_ui::PointerButton::Primary);
    for (at, kind) in [
        (from, PointerKind::Move),
        (from, press),
        (to, PointerKind::Move),
    ] {
        driver.pointer(point(at), kind).unwrap();
    }
    fly_on(&mut host, &console, &survey, &mut ship, 0.5);
    let ahead = ship.rotation * Vec3::NEG_Z;
    assert!(before.cross(ahead).y < -0.05, "not to the right");
    assert!(!console.cockpit.autopilot.get().unwrap());

    let release = PointerKind::Release(pert_ui::PointerButton::Primary);
    Driver::new(host.runtime_mut())
        .pointer(point(to), release)
        .unwrap();
    assert_eq!(console.cockpit.helm.stick(), Vec2::ZERO);

    let ui = host.runtime_mut();
    let up = pert_ui::KeyCode::ArrowUp;
    ui.key_input(up, pert_ui::KeyAction::Press).unwrap();
    assert_eq!(console.cockpit.helm.stick(), Vec2::Y);
    ui.key_input(up, pert_ui::KeyAction::Release).unwrap();
    assert_eq!(console.cockpit.helm.stick(), Vec2::ZERO);
}

#[test]
fn a_click_on_something_aims_at_it() {
    let (mut host, console, survey, mut ship) = at_the_helm(8795);
    assert_eq!(console.cockpit.target.get().unwrap(), ContactId::Station);
    let (corner, size) = view_size(&host, &console);
    let planet = console.cockpit.sight.get().unwrap().contacts[0].clone();
    let seen = corner + project(planet.place, size).unwrap();
    click_at(&mut host, Point::new(seen.x, seen.y).unwrap());
    fly_on(&mut host, &console, &survey, &mut ship, 0.1);
    assert_eq!(console.cockpit.target.get().unwrap(), ContactId::Planet);
    let button = host
        .runtime()
        .find_descendant(&console.root, "next-target")
        .unwrap()
        .unwrap();
    let at = host.runtime().bounds(&button).unwrap().unwrap().center();
    click_at(&mut host, at);
    fly_on(&mut host, &console, &survey, &mut ship, 0.1);
    assert_eq!(console.cockpit.target.get().unwrap(), ContactId::Station);
}

#[test]
fn a_jump_leads_to_the_shown_system_and_empties_the_drive() {
    let (mut host, console, survey, mut ship) = at_the_helm(8795);
    let destination = console.cockpit.destination.get().unwrap();
    let press = |host: &mut PertUiHost| {
        let ui = host.runtime();
        let key = "hyperspace";
        let button = ui.find_descendant(&console.root, key).unwrap().unwrap();
        let at = ui.bounds(&button).unwrap().unwrap().center();
        click_at(host, at);
    };
    press(&mut host);
    fly_on(&mut host, &console, &survey, &mut ship, 0.5);
    assert!(matches!(ship.phase, Phase::Spool(_)));
    fly_on(&mut host, &console, &survey, &mut ship, 5.0);
    assert_eq!(ship.phase, Phase::Cruise);
    assert_eq!(console.seed.get().unwrap(), i64::from(destination));
    assert!(ship.charge < 0.5);
    // Not again before it is charged.
    press(&mut host);
    fly_on(&mut host, &console, &survey, &mut ship, 0.5);
    assert_eq!(ship.phase, Phase::Cruise);
    fly_on(&mut host, &console, &survey, &mut ship, 9.0);
    assert!(ship.ready());
}

/// A page that was just chosen stays hidden until the next flush.
#[test]
fn the_helm_can_be_left_and_taken_again() {
    let (mut host, console, survey, mut ship) = at_the_helm(8795);
    for _ in 0..2 {
        assert!(take_seat(&console, &mut host, &mut ship).unwrap());
        for page in [Page::Planet, Page::About, Page::Market] {
            console.page.set(page).unwrap();
            Driver::new(host.runtime_mut()).settle().unwrap();
            assert!(!take_seat(&console, &mut host, &mut ship).unwrap());
        }
        console.page.set(Page::Flight).unwrap();
        assert!(take_seat(&console, &mut host, &mut ship).unwrap());
        fly_on(&mut host, &console, &survey, &mut ship, 0.1);
        assert!(take_seat(&console, &mut host, &mut ship).unwrap());
        let ui = host.runtime_mut();
        let key = pert_ui::KeyCode::ArrowLeft;
        ui.key_input(key, pert_ui::KeyAction::Press).unwrap();
        assert_eq!(console.cockpit.helm.stick(), Vec2::NEG_X);
        ui.key_input(key, pert_ui::KeyAction::Release).unwrap();
    }
}

/// There is no other typeface to look in, on any computer.
#[test]
fn characters_without_a_glyph_are_no_error() {
    let mut host = PertUiHost::new(FontSource::none());
    host.sync_viewport(200, 100, 1.0).unwrap();
    typefaces::apply(host.runtime()).unwrap();
    let label = pert_ui::prelude::Label::new("\u{65e5}\u{672c}");
    let label = pert_ui::prelude::IntoElement::key(label, "foreign");
    host.runtime_mut().mount_tree(label).unwrap();
    assert!(host.tick_now().is_ok());
}
