//! The market page: prices here and at the chosen destination, and the hold.

use super::{
    console::{helped, panel, record_row, side},
    market::{Credits, Day, Good, Kind, Lot, Trader, price},
    outfit::{Equipment, Mark},
    survey::{Seed, Survey},
};
use pert_ui::{
    ColorRole, DataSource, Dynamic, Icon, ListSelection, ProgressBar, ProgressStatus,
    SelectionMode, Table, TableColumn, TableController, TableSort, TableSource, TextStyle,
    component::*, parameter::*, prelude::*,
};
use pert_ui_extras::plot::{Plot, PlotAxis, PlotAxisStyle, PlotSeries, PlotSeriesId, PlotStyle};
use std::{
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

/// Days of prices on show, today included.
const DAYS: u32 = 40;

/// What the market page shares with the rest of the demo.
pub(crate) struct Market {
    /// Keeps the amount editable.
    _amount: ParameterHost<f32>,
    #[cfg(test)]
    pub(crate) selection: ListSelection,
}

impl Market {
    /// Describes the page of the system `seed`, compared with `destination`.
    pub(crate) fn describe(
        ui: &mut Runtime,
        seed: &Signal<i64>,
        trader: &Signal<Trader>,
        destination: ReadSignal<Option<Seed>>,
    ) -> Result<(Self, Row), RuntimeError> {
        // Not the whole trader, so that a trade does not price everything again.
        let day = trader.map(|trader| (trader.day(), trader.strength(Equipment::Wire)))?;
        let board = ReadSignal::combine(
            (seed.read_only(), destination, day),
            |(from, to, (day, foreseen))| {
                let here = Seed::try_from(*from).ok();
                Board::new(here, to.filter(|to| Some(*to) != here), *day, *foreseen)
            },
        )?;
        let selection = ListSelection::new(ui, SelectionMode::Single);
        let first = Kind::ALL[0].goods().next();
        selection.set_active(first.map(|good| good.label().to_owned()))?;
        // Not simply the active row, which can be the heading of a kind.
        let picked = ui.signal(first);
        let chosen = picked.read_only();
        let (amount, host) = ui.parameter(
            ParameterId::new(1, 101, "amount")?,
            ParameterSpec::new(
                "Tonnes",
                1.0,
                Equipment::Racks.strength(Mark::Four) as f32,
                5.0,
            )?,
        )?;

        let table = price_table(ui, &board, trader, &selection, &picked)?;
        let title = board.map(|board| match &board.there {
            Some(there) => format!("{}, compared with {}", board.here.name, there.name),
            None => format!(
                "{}. Choose a destination on the galaxy map to compare",
                board.here.name
            ),
        })?;
        let prices = Column::new([
            Label::new(title).color_role(ColorRole::Muted).key("about"),
            table.key("table").with_grow(1),
        ])
        .align(Align::Stretch)
        .gap(8);
        let history = ReadSignal::combine((board.clone(), chosen.clone()), |(board, good)| {
            (board.clone(), *good)
        })?;
        let chart = Dynamic::new(history, |_, (board, good)| match good {
            Some(good) => match price_chart(board, *good) {
                Ok(plot) => plot.key(format!("{} {}", good.label(), board.day.get())),
                Err(error) => Label::new(error.to_string()).key("error"),
            },
            None => Label::new("Choose a good in the table.").key("none"),
        });
        let center = Column::new([
            panel("Prices per tonne", prices.key("prices").with_grow(1))
                .key("prices")
                .with_grow(1),
            panel(
                "Price history",
                Container::new(chart.key("chart"))
                    .limits(Size::from([0, 190]), Some(Size::from([10_000, 190])))?
                    .key("frame"),
            )
            .key("history"),
        ])
        .align(Align::Stretch)
        .gap(8);
        let row = Row::new([
            side(ledger_panels(&board, trader)?, 264)?.key("ledger"),
            center.key("center").with_grow(1),
            side(trade_panel(&board, trader, &chosen, amount)?, 216)?.key("trade"),
        ])
        .align(Align::Stretch)
        .gap(8);
        Ok((
            Self {
                _amount: host,
                #[cfg(test)]
                selection,
            },
            row,
        ))
    }
}

/// Price of one good.
#[derive(Clone, Debug, PartialEq)]
struct Quote {
    here: Credits,
    there: Option<Credits>,
    /// From the oldest day to today.
    past: Rc<[f32]>,
}

impl Quote {
    /// Credits won or lost per tonne bought here and sold there.
    fn margin(&self) -> Option<i64> {
        let sold = self.there?.paid_by_market();
        Some(i64::from(sold.get()) - i64::from(self.here.get()))
    }
}

/// The prices of a day.
#[derive(Clone, Debug, PartialEq)]
struct Board {
    here: Rc<Survey>,
    there: Option<Rc<Survey>>,
    day: Day,
    /// Days ahead whose prices are known.
    foreseen: u32,
    quotes: Rc<BTreeMap<Good, Quote>>,
}

impl Board {
    fn new(here: Option<Seed>, there: Option<Seed>, day: Day, foreseen: u32) -> Self {
        let here = Rc::new(Survey::new(here.unwrap_or(Seed::HOME)));
        let there = there.map(|there| Rc::new(Survey::new(there)));
        let quotes = Good::ALL
            .into_iter()
            .map(|good| {
                let at = |system: &Survey, day| price(system.seed, system.economy, good, day);
                let quote = Quote {
                    here: at(&here, day),
                    there: there.as_deref().map(|there| at(there, day)),
                    past: (0..DAYS)
                        .rev()
                        .map(|days| at(&here, day.back(days)).get() as f32)
                        .collect(),
                };
                (good, quote)
            })
            .collect();
        Self {
            here,
            there,
            day,
            foreseen,
            quotes: Rc::new(quotes),
        }
    }

    fn read<T>(&self, good: Good, read: impl FnOnce(&Quote) -> T) -> Option<T> {
        self.quotes.get(&good).map(read)
    }

    /// The good that earns most per tonne when taken to the destination.
    fn best(&self) -> Option<(Good, i64)> {
        self.quotes
            .iter()
            .filter_map(|(good, quote)| Some((*good, quote.margin()?)))
            .max_by_key(|(_, margin)| *margin)
            .filter(|(_, margin)| *margin > 0)
    }
}

/// A row of the price table.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Line {
    Heading(Kind, Fold),
    Good(Good),
}

/// Whether the goods below a heading are listed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Fold {
    Open,
    Closed,
}

impl Line {
    fn key(self) -> String {
        match self {
            Self::Heading(kind, _) => heading_key(kind),
            Self::Good(good) => good.label().to_owned(),
        }
    }
}

/// Key of the row above the goods of a kind.
pub(crate) fn heading_key(kind: Kind) -> String {
    format!("kind {}", kind.label())
}

/// Every kind with its goods, in the given order, unless it is folded.
fn lines(folded: &BTreeSet<Kind>, order: impl Fn(Good, Good) -> Ordering) -> Vec<Line> {
    let mut lines = Vec::new();
    for kind in Kind::ALL {
        if folded.contains(&kind) {
            lines.push(Line::Heading(kind, Fold::Closed));
            continue;
        }
        lines.push(Line::Heading(kind, Fold::Open));
        let mut goods: Vec<_> = kind.goods().collect();
        goods.sort_by(|a, b| order(*a, *b));
        lines.extend(goods.into_iter().map(Line::Good));
    }
    lines
}

/// A cell of a heading: what kind it is, and how much of it is aboard.
fn heading(
    kind: Kind,
    fold: Fold,
    column: &str,
    aboard: &BTreeMap<Kind, ReadSignal<String>>,
) -> Option<Element> {
    match column {
        "good" => {
            let mark = match fold {
                Fold::Open => Icon::ChevronDown,
                Fold::Closed => Icon::ChevronRight,
            };
            Some(
                Label::new(kind.label().to_uppercase())
                    .leading_icon(mark)
                    .format(TextStyle::MonospaceCaption)
                    .color_role(ColorRole::Primary)
                    .key("name"),
            )
        }
        "aboard" => Some(number(aboard.get(&kind)?, ColorRole::Primary)),
        _ => None,
    }
}

/// A number at the right of its cell.
fn number(text: &ReadSignal<String>, role: ColorRole) -> Element {
    let number = Label::new(text)
        .format(TextStyle::Monospace)
        .color_role(role);
    Row::new([
        Label::new("").key("space").with_grow(1),
        number.key("number"),
    ])
    .key("right")
}

fn price_table(
    ui: &Runtime,
    board: &ReadSignal<Board>,
    trader: &Signal<Trader>,
    selection: &ListSelection,
    picked: &Signal<Option<Good>>,
) -> Result<Table, RuntimeError> {
    // Cells follow these, so the rows need no replacing when prices change.
    let mut texts = BTreeMap::new();
    for good in Good::ALL {
        let text = |read: fn(&Quote) -> String| {
            board.map(move |board| board.read(good, read).unwrap_or_default())
        };
        let aboard = trader.map(move |trader| match trader.lot(good).tonnes {
            0 => "-".to_owned(),
            tonnes => format!("{tonnes} t"),
        })?;
        texts.insert((good, "price"), text(|quote| quote.here.to_string())?);
        texts.insert(
            (good, "there"),
            text(|quote| {
                quote
                    .there
                    .map_or_else(|| "-".to_owned(), |there| there.to_string())
            })?,
        );
        texts.insert(
            (good, "margin"),
            text(|quote| {
                quote
                    .margin()
                    .map_or_else(|| "-".to_owned(), |margin| format!("{margin:+}"))
            })?,
        );
        texts.insert((good, "aboard"), aboard);
    }
    let texts = Rc::new(texts);
    let mut stowed = BTreeMap::new();
    for kind in Kind::ALL {
        let tonnes = trader.map(move |trader| {
            match kind
                .goods()
                .map(|good| trader.lot(good).tonnes)
                .sum::<u32>()
            {
                0 => String::new(),
                tonnes => format!("{tonnes} t"),
            }
        })?;
        stowed.insert(kind, tonnes);
    }
    let stowed = Rc::new(stowed);
    let rows = {
        let board = board.clone();
        move |lines: Vec<Line>| -> TableSource {
            let (board, texts, stowed) = (board.clone(), texts.clone(), stowed.clone());
            DataSource::new(lines).table_rows(
                |line| line.key(),
                move |line, column| {
                    let good = match line {
                        Line::Heading(kind, fold) => {
                            return heading(*kind, *fold, column, &stowed);
                        }
                        Line::Good(good) => good,
                    };
                    match column {
                        "good" => Some(Label::new(good.label()).key("name")),
                        "trend" => Some(Trend::new(board.clone(), *good).key("trend")),
                        _ => {
                            let (_, text) = texts
                                .iter()
                                .find(|((of, key), _)| of == good && *key == column)?;
                            Some(number(text, ColorRole::OnSurface))
                        }
                    }
                },
            )
        }
    };
    let state = TableController::new(
        ui,
        selection.clone(),
        [
            TableColumn::new("good", "Good").flex(1.3)?.sortable(true),
            TableColumn::new("price", "Here").sortable(true),
            TableColumn::new("trend", "Trend").flex(1.4)?,
            TableColumn::new("there", "There").sortable(true),
            TableColumn::new("margin", "Margin").sortable(true),
            TableColumn::new("aboard", "Aboard").sortable(true),
        ],
        rows(lines(&BTreeSet::new(), |_, _| Ordering::Equal)),
    )?;
    let table = Table::new(&state, 29.0)?;
    // Otherwise the list opens at the active row, just below its heading.
    drop(state.reveal(heading_key(Kind::ALL[0]))?);
    let folded = ui.signal(BTreeSet::new());
    let arrange = {
        let (board, trader, folded) = (board.clone(), trader.clone(), folded.clone());
        let state = state.clone();
        Rc::new(move |sort: Option<&TableSort>| {
            let (board, trader) = (board.get()?, trader.get()?);
            let value = |column: &str, good: Good| match column {
                "price" => board.read(good, |quote| i64::from(quote.here.get())),
                "there" => board.read(good, |quote| quote.there.map(|at| i64::from(at.get())))?,
                "margin" => board.read(good, Quote::margin)?,
                "aboard" => Some(i64::from(trader.lot(good).tonnes)),
                _ => None,
            };
            let lines = lines(&folded.get()?, |a, b| {
                let Some(sort) = sort else {
                    return Ordering::Equal;
                };
                let values = value(&sort.column, a).cmp(&value(&sort.column, b));
                sort.apply(values.then(a.label().cmp(b.label())))
            });
            state.set_source(rows(lines))
        })
    };
    let fold = {
        let arrange = arrange.clone();
        Rc::new(move |key: &str| -> Result<(), RuntimeError> {
            let Some(kind) = Kind::ALL.into_iter().find(|kind| heading_key(*kind) == key) else {
                return Ok(());
            };
            folded.update(|folded| {
                if !folded.remove(&kind) {
                    folded.insert(kind);
                }
            })?;
            arrange(state.sort().get()?.as_ref())
        })
    };
    let (press, picked, active) = (fold.clone(), picked.clone(), selection.active());
    Ok(table
        .on_sort(move |_, sort| arrange(Some(sort)))
        .on_row_press(move |_, key| press(key))
        .on_activate(move |_, key, _| fold(key))
        .on_selection_change(move |_, _| {
            // A heading leaves the good that was picked.
            match active.get()?.as_deref().and_then(Good::named) {
                Some(good) => picked.set(Some(good)),
                None => Ok(()),
            }
        }))
}

fn price_chart(board: &Board, good: Good) -> Result<Plot, Box<dyn std::error::Error>> {
    let first = board.day.back(DAYS - 1);
    let past = |system: &Survey| -> Vec<(f64, f64)> {
        (0..DAYS + board.foreseen)
            .map(|days| {
                let day = first.after(days);
                let price = price(system.seed, system.economy, good, day);
                (f64::from(day.get()), f64::from(price.get()))
            })
            .collect()
    };
    let here = past(&board.here);
    let there = board.there.as_deref().map(past);
    let prices = || here.iter().chain(there.iter().flatten()).map(|(_, y)| *y);
    let (low, high) = (
        prices().fold(f64::INFINITY, f64::min),
        prices().fold(0.0, f64::max),
    );
    let room = ((high - low) * 0.15).max(1.0);
    let floor = (low - room).max(0.0);

    let line = |role| PlotStyle::default().role(role).width(Length::from(2));
    let mut series = vec![
        PlotSeries::line(PlotSeriesId::new(), here)?
            .style(line(ColorRole::Primary))
            .label(board.here.name.as_str()),
    ];
    if let (Some(system), Some(there)) = (&board.there, there) {
        series.push(
            // Dots, since the colors are the same in the monochrome look.
            PlotSeries::points(PlotSeriesId::new(), there)?
                .style(line(ColorRole::Secondary))
                .label(system.name.as_str()),
        );
    }
    if board.foreseen > 0 {
        series.push(
            PlotSeries::vertical(PlotSeriesId::new(), f64::from(board.day.get()))?
                .style(PlotStyle::default().role(ColorRole::OnSurface))
                .label("Today"),
        );
    }
    let last = board.day.after(board.foreseen);
    Ok(Plot::new(
        PlotAxis::linear(f64::from(first.get()), f64::from(last.get()))?,
        PlotAxis::linear(floor, high + room)?,
        series,
    )?
    .fit_gutters(true)
    .x_style(PlotAxisStyle::default().grid(false))
    .y_style(PlotAxisStyle::default().title(format!("{}, cr", good.label()))))
}

fn ledger_panels(
    board: &ReadSignal<Board>,
    trader: &Signal<Trader>,
) -> Result<Column, RuntimeError> {
    let row = |key: &str, label: &str, value: ReadSignal<String>| {
        record_row(key, label, Label::new(value).key("value"))
    };
    let credits = trader.map(|trader| trader.credits().to_string())?;
    let day = trader.map(|trader| trader.day().get().to_string())?;
    let room = trader.map(|trader| format!("{} of {} t", trader.tonnes(), trader.capacity()))?;
    let filled = trader.map(|trader| {
        ProgressStatus::of(u64::from(trader.tonnes()), u64::from(trader.capacity()))
    })?;
    let worth = ReadSignal::combine((trader.read_only(), board.clone()), |(trader, board)| {
        let worth = Good::ALL
            .into_iter()
            .filter_map(|good| {
                board.read(good, |quote| {
                    let tonnes = trader.lot(good).tonnes;
                    quote.here.paid_by_market().times(tonnes).get()
                })
            })
            .sum::<u32>();
        let cost: u32 = Good::ALL
            .into_iter()
            .map(|good| trader.lot(good).cost.get())
            .sum();
        format!("{:+} cr", i64::from(worth) - i64::from(cost))
    })?;
    let wait = {
        let trader = trader.clone();
        let button = Button::new("Wait a day", move |_| trader.update(Trader::wait));
        helped(button, "Let a day pass, so that prices change")
    };
    let ledger = Column::new([
        row("credits", "Credits", credits),
        row("day", "Day", day),
        Divider::new().key("divider"),
        row("room", "Hold", room),
        ProgressBar::bound(filled).key("filled"),
        row("worth", "Gain if sold here", worth),
        wait.key("wait"),
    ])
    .align(Align::Stretch)
    .gap(8);

    let destination = board.map(|board| {
        board
            .there
            .as_ref()
            .map_or_else(|| "-".to_owned(), |there| there.name.clone())
    })?;
    let economy = board.map(|board| {
        board
            .there
            .as_ref()
            .map_or("-", |there| there.economy.label())
            .to_owned()
    })?;
    let advice = board.map(|board| match (&board.there, board.best()) {
        (None, _) => "Choose a system on the galaxy map to see what is worth taking there.".into(),
        (Some(_), None) => "Nothing here is worth taking there today.".into(),
        (Some(there), Some((good, margin))) => format!(
            "Take {} to {}: {margin} cr per tonne, if prices hold.",
            good.label().to_lowercase(),
            there.name
        ),
    })?;
    let plan = Column::new([
        row("destination", "Destination", destination),
        row("economy", "Economy", economy),
        Label::new(advice)
            .color_role(ColorRole::Secondary)
            .key("advice"),
    ])
    .align(Align::Stretch)
    .gap(8);
    Ok(Column::new([
        panel("Ledger", ledger.key("ledger")).key("ledger"),
        panel("Best cargo", plan.key("plan")).key("plan"),
    ])
    .align(Align::Stretch)
    .gap(8))
}

fn trade_panel(
    board: &ReadSignal<Board>,
    trader: &Signal<Trader>,
    chosen: &ReadSignal<Option<Good>>,
    amount: Parameter<f32>,
) -> Result<Column, RuntimeError> {
    let tonnes = amount
        .snapshot()
        .map(|amount| amount.effective.round() as u32)?;
    let deal = ReadSignal::combine(
        (
            board.clone(),
            trader.read_only(),
            chosen.clone(),
            tonnes.clone(),
        ),
        |(board, trader, good, tonnes)| {
            let good = (*good)?;
            Some(Deal {
                good,
                tonnes: *tonnes,
                price: board.read(good, |quote| quote.here)?,
                lot: trader.lot(good),
                trader: trader.clone(),
            })
        },
    )?;
    let text = |read: fn(&Deal) -> String| {
        deal.map(move |deal| deal.as_ref().map_or_else(|| "-".to_owned(), read))
    };
    let can =
        |possible: fn(&Deal) -> bool| deal.map(move |deal| deal.as_ref().is_some_and(possible));
    let button = |label: ReadSignal<String>,
                  help: &str,
                  enabled: ReadSignal<bool>,
                  trade: fn(&Deal) -> Option<Trader>| {
        let (deal, trader) = (deal.clone(), trader.clone());
        let button = Button::new(label, move |_| {
            match deal.get()?.as_ref().and_then(trade) {
                Some(after) => trader.set(after),
                // Refused, as the disabled button already says.
                None => Ok(()),
            }
        })
        .enabled(enabled);
        helped(button, help)
    };
    let slider = Slider::new(amount)
        .show_value(true)
        .unit("t")
        .decimal_places(0)
        .map_err(ApplicationError::new)?;
    let row = |key: &str, label: &str, value: ReadSignal<String>| {
        record_row(key, label, Label::new(value).key("value"))
    };
    let trade = Column::new([
        Label::new(text(|deal| deal.good.label().to_owned())?)
            .format(TextStyle::Heading)
            .key("good"),
        row("price", "To buy", text(|deal| deal.price.to_string())?),
        row(
            "sale",
            "To sell",
            text(|deal| deal.price.paid_by_market().to_string())?,
        ),
        row(
            "aboard",
            "Aboard",
            text(|deal| format!("{} t", deal.lot.tonnes))?,
        ),
        row(
            "cost",
            "Paid per tonne",
            text(|deal| match deal.lot.tonnes {
                0 => "-".to_owned(),
                tonnes => format!("{} cr", deal.lot.cost.get() / tonnes),
            })?,
        ),
        Divider::new().key("divider"),
        slider.key("amount"),
        button(
            text(|deal| format!("Buy for {}", deal.price.times(deal.tonnes)))?,
            "Load the chosen tonnes into the hold",
            can(|deal| deal.bought().is_some())?,
            Deal::bought,
        )
        .key("buy"),
        button(
            text(|deal| {
                let income = deal.price.paid_by_market().times(deal.tonnes);
                format!("Sell for {income}")
            })?,
            "Sell the chosen tonnes from the hold",
            can(|deal| deal.sold().is_some())?,
            Deal::sold,
        )
        .key("sell"),
        Label::new(text(Deal::obstacle)?)
            .color_role(ColorRole::Muted)
            .key("obstacle"),
    ])
    .align(Align::Stretch)
    .gap(8);
    Ok(Column::new([panel("Trade", trade.key("deal")).key("deal")]).align(Align::Stretch))
}

/// The trade the buttons would make.
#[derive(Clone, Debug, PartialEq)]
struct Deal {
    good: Good,
    tonnes: u32,
    price: Credits,
    lot: Lot,
    trader: Trader,
}

impl Deal {
    fn bought(&self) -> Option<Trader> {
        let mut trader = self.trader.clone();
        trader.buy(self.good, self.tonnes, self.price).ok()?;
        Some(trader)
    }

    fn sold(&self) -> Option<Trader> {
        let mut trader = self.trader.clone();
        trader.sell(self.good, self.tonnes, self.price).ok()?;
        Some(trader)
    }

    /// Why nothing can be bought, or empty.
    fn obstacle(&self) -> String {
        let mut trader = self.trader.clone();
        match trader.buy(self.good, self.tonnes, self.price) {
            Ok(()) => String::new(),
            Err(error) => format!("Cannot buy: {error}."),
        }
    }
}

/// A small curve of the prices of a good, without a scale.
struct Trend {
    board: ReadSignal<Board>,
    good: Good,
    past: Rc<[f32]>,
}

impl Trend {
    fn new(board: ReadSignal<Board>, good: Good) -> Self {
        Self {
            board,
            good,
            past: [].into(),
        }
    }
}

impl Component for Trend {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let board = cx.read_paint(&self.board)?;
        self.past = board
            .read(self.good, |quote| quote.past.clone())
            .unwrap_or_default();
        Ok(())
    }

    fn measure(&self, _: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(space.width().unwrap_or(90.0), 20.0)?)
    }

    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let size = p.size();
        let low = self.past.iter().copied().fold(f32::INFINITY, f32::min);
        let high = self.past.iter().copied().fold(0.0, f32::max);
        let last = self.past.len().saturating_sub(1).max(1) as f32;
        let curve = self
            .past
            .iter()
            .enumerate()
            .map(|(index, price)| {
                let height = (price - low) / (high - low).max(1.0);
                Point::new(
                    3.0 + (size.width() - 6.0) * index as f32 / last,
                    3.0 + (size.height() - 6.0) * (1.0 - height),
                )
            })
            .collect::<Result<Vec<_>, _>>()?;
        let color = p.color(ColorRole::Secondary);
        p.stroke_polyline(&curve, StrokeStyle::new(Length::new(1.25)?), color)?;
        if let Some(today) = curve.last() {
            let dot = Rect::new(today.x() - 2.0, today.y() - 2.0, 4.0, 4.0)?;
            p.fill_ellipse(dot, p.color(ColorRole::Primary))?;
        }
        Ok(())
    }

    fn inspect(&self) -> ComponentDetails {
        let name = format!("Trend of {}", self.good.label());
        ComponentDetails {
            semantics: Some(Semantics::new(SemanticRole::Image).name(name)),
            ..ComponentDetails::default()
        }
    }
}
