//! The ship page: a drawing that follows the equipment, the yard and the rank.

use super::{
    console::{helped, panel, record_row, side},
    market::{TradeError, Trader},
    outfit::{Equipment, Rank},
};
use pert_ui::{ColorRole, GeometryError, Grid, TextStyle, component::*, prelude::*};
use std::num::NonZeroU16;

/// Columns of the yard, one for each kind of equipment.
const FOUR: NonZeroU16 = NonZeroU16::MIN.saturating_add(3);

/// Describes the page. Fitting equipment changes `trader`.
pub(crate) fn page(trader: &Signal<Trader>) -> Result<Row, RuntimeError> {
    let cards = Equipment::ALL
        .into_iter()
        .map(|equipment| Ok(card(trader, equipment)?.key(equipment.label()).with_grow(1)))
        .collect::<Result<Vec<_>, RuntimeError>>()?;
    let center = Column::new([
        panel(
            "General arrangement",
            Schematic::new(trader.read_only())
                .key("drawing")
                .with_grow(1),
        )
        .key("arrangement")
        .with_grow(1),
        Grid::equal(FOUR, Length::from(160), cards)?
            .align(Align::Stretch)
            .gap(Length::from(8))
            .key("yard"),
    ])
    .align(Align::Stretch)
    .gap(8);
    Ok(Row::new([
        side(record_panels(trader)?, 264)?.key("record"),
        center.key("center").with_grow(1),
    ])
    .align(Align::Stretch)
    .gap(8))
}

fn record_panels(trader: &Signal<Trader>) -> Result<Column, RuntimeError> {
    let row = |key: &str, label: &str, read: fn(&Trader) -> String| -> Result<_, RuntimeError> {
        let value = Label::new(trader.map(read)?);
        Ok(record_row(key, label, value.key("value")))
    };
    let ahead = trader.map(|trader| match trader.rank().next() {
        Some(next) => format!(
            "{} points to {}",
            next.points().saturating_sub(trader.points()),
            next.label()
        ),
        None => "There is nothing left to prove.".to_owned(),
    })?;
    let rank = Column::new([
        Ladder::new(trader.read_only()).key("ladder"),
        Label::new(ahead)
            .color_role(ColorRole::Secondary)
            .key("ahead"),
        Label::new(format!(
            "New systems give points, and so does every {} cr of profit.",
            Trader::PROFIT_PER_POINT
        ))
        .color_role(ColorRole::Muted)
        .key("rules"),
    ])
    .align(Align::Stretch)
    .gap(8);
    let log = Column::new([
        row("points", "Points", |trader| trader.points().to_string())?,
        row("systems", "Systems seen", |trader| {
            trader.systems().to_string()
        })?,
        row("profit", "Trade profit", |trader| {
            trader.profit().to_string()
        })?,
        row("credits", "Credits", |trader| trader.credits().to_string())?,
        row("day", "Day", |trader| trader.day().get().to_string())?,
    ])
    .align(Align::Stretch)
    .gap(6);
    Ok(Column::new([
        panel("Rank", rank.key("rank")).key("rank"),
        panel("Log", log.key("log")).key("log"),
    ])
    .align(Align::Stretch)
    .gap(8))
}

/// What the yard offers for a part of the ship.
fn card(trader: &Signal<Trader>, equipment: Equipment) -> Result<Container, RuntimeError> {
    let fitted = trader.map(move |trader| trader.mark(equipment).to_string())?;
    let now =
        trader.map(move |trader| format!("{} {}", trader.strength(equipment), equipment.unit()))?;
    let next = trader.map(move |trader| {
        trader.mark(equipment).next().map_or_else(
            || "-".to_owned(),
            |mark| format!("{} {}", equipment.strength(mark), equipment.unit()),
        )
    })?;
    let attempt = trader.map(move |trader| trader.clone().fit(equipment).err())?;
    let offer = trader.map(move |trader| {
        trader.mark(equipment).next().map_or_else(
            || "Fully fitted".to_owned(),
            |mark| format!("{mark} for {}", equipment.cost(mark)),
        )
    })?;
    let refusal = attempt.map(|refusal| match refusal {
        // The button says so itself.
        None | Some(TradeError::BestFitted) => " ".to_owned(),
        Some(refusal) => format!("Not yet: {refusal}."),
    })?;
    let fit = {
        let trader = trader.clone();
        let button = Button::new(offer, move |_| {
            let mut after = trader.get()?;
            match after.fit(equipment) {
                Ok(()) => trader.set(after),
                // Refused, as the text under the disabled button says.
                Err(_) => Ok(()),
            }
        })
        .enabled(attempt.map(Option::is_none)?);
        helped(button, equipment.purpose())
    };
    let value = |text: ReadSignal<String>| Label::new(text).key("value");
    Ok(panel(
        equipment.label(),
        Column::new([
            Label::new(equipment.purpose())
                .color_role(ColorRole::Muted)
                .key("purpose")
                .with_grow(1),
            record_row("fitted", "Fitted", value(fitted)),
            record_row("now", "Now", value(now)),
            record_row("better", "Next", value(next)),
            fit.key("fit"),
            Label::new(refusal)
                .format(TextStyle::Caption)
                .color_role(ColorRole::Muted)
                .key("refusal"),
        ])
        .align(Align::Stretch)
        .gap(6)
        .key("offer")
        .with_grow(1),
    ))
}

/// All ranks, with the way travelled so far lit up.
struct Ladder {
    trader: ReadSignal<Trader>,
    points: u32,
}

impl Ladder {
    const STEP: f32 = 34.0;

    fn new(trader: ReadSignal<Trader>) -> Self {
        Self { trader, points: 0 }
    }
}

impl Component for Ladder {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.points = cx.read_paint(&self.trader)?.points();
        Ok(())
    }

    fn measure(&self, _: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        let height = Self::STEP * Rank::ALL.len() as f32;
        Ok(Size::new(space.width().unwrap_or(240.0), height)?)
    }

    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let (lit, dark) = (p.color(ColorRole::Primary), p.color(ColorRole::Outline));
        let (ink, muted) = (p.color(ColorRole::OnSurface), p.color(ColorRole::Muted));
        let right = p.size().width();
        let current = Rank::with(self.points);
        // The highest rank is at the top.
        for (step, rank) in Rank::ALL.into_iter().rev().enumerate() {
            let y = Self::STEP * (step as f32 + 0.5);
            let reached = rank <= current;
            if let Some(next) = rank.next() {
                let whole = (next.points() - rank.points()) as f32;
                let gone = self.points.saturating_sub(rank.points()) as f32;
                let length = Self::STEP - 16.0;
                let done = length * (gone / whole).min(1.0);
                let bottom = y - 8.0;
                p.fill_rect(Rect::new(9.0, bottom - length, 2.0, length)?, dark);
                p.fill_rect(Rect::new(9.0, bottom - done, 2.0, done)?, lit);
            }
            let diamond = polygon(&[(10.0, y - 7.0), (17.0, y), (10.0, y + 7.0), (3.0, y)])?;
            if reached {
                p.fill_path(&diamond, FillRule::NonZero, lit)?;
            }
            let edge = if reached { lit } else { dark };
            p.stroke_path(&diamond, StrokeStyle::new(Length::new(1.5)?), edge)?;

            let color = if rank == current { ink } else { muted };
            let style = if rank == current {
                TextStyle::Heading
            } else {
                TextStyle::Body
            };
            let name = p.text(rank.label(), None, style)?;
            name.paint(p, Point::new(30.0, y - name.size().height() / 2.0)?, color)?;
            let points = p.text(
                &rank.points().to_string(),
                None,
                TextStyle::MonospaceCaption,
            )?;
            let at = Point::new(
                right - points.size().width(),
                y - points.size().height() / 2.0,
            )?;
            points.paint(p, at, muted)?;
        }
        Ok(())
    }

    fn inspect(&self) -> ComponentDetails {
        let name = format!("Rank: {}", Rank::with(self.points).label());
        ComponentDetails {
            semantics: Some(Semantics::new(SemanticRole::Readout).name(name)),
            ..ComponentDetails::default()
        }
    }
}

/// The ship from the side, with everything it is fitted with.
struct Schematic {
    source: ReadSignal<Trader>,
    trader: Option<Trader>,
}

impl Schematic {
    /// Size of the drawing board, which is scaled to the space there is.
    const BOARD: (f32, f32) = (640.0, 300.0);

    fn new(source: ReadSignal<Trader>) -> Self {
        Self {
            source,
            trader: None,
        }
    }
}

impl Component for Schematic {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.trader = Some(cx.read_paint(&self.source)?);
        Ok(())
    }

    fn measure(&self, _: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(
            space.width().unwrap_or(Self::BOARD.0),
            space.height().unwrap_or(Self::BOARD.1),
        )?)
    }

    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let Some(trader) = &self.trader else {
            return Ok(());
        };
        let size = p.size();
        let grid = p.color(ColorRole::Outline).scale_alpha(0.22)?;
        for index in 0..=(size.width() / 24.0) as u32 {
            p.fill_rect(
                Rect::new(index as f32 * 24.0, 0.0, 1.0, size.height())?,
                grid,
            );
        }
        for index in 0..=(size.height() / 24.0) as u32 {
            p.fill_rect(
                Rect::new(0.0, index as f32 * 24.0, size.width(), 1.0)?,
                grid,
            );
        }
        let scale = (size.width() / Self::BOARD.0).min(size.height() / Self::BOARD.1);
        let board = Board {
            left: (size.width() - Self::BOARD.0 * scale) / 2.0,
            top: (size.height() - Self::BOARD.1 * scale) / 2.0,
            scale,
        };
        draw_drive(p, board, trader)?;
        draw_racks(p, board, trader)?;
        draw_hull(p, board)?;
        draw_scanner(p, board, trader)?;
        draw_wire(p, board, trader)?;
        for (equipment, part, text) in [
            (Equipment::Drive, (112.0, 126.0), (24.0, 30.0)),
            (Equipment::Racks, (211.0, 92.0), (232.0, 30.0)),
            (Equipment::Scanner, (478.0, 66.0), (500.0, 18.0)),
            (Equipment::Wire, (470.0, 226.0), (500.0, 262.0)),
        ] {
            let mark = trader.mark(equipment);
            board.callout(p, part, text, &format!("{}, {mark}", equipment.label()))?;
        }
        Ok(())
    }

    fn inspect(&self) -> ComponentDetails {
        ComponentDetails {
            semantics: Some(Semantics::new(SemanticRole::Image).name("Drawing of the ship")),
            ..ComponentDetails::default()
        }
    }
}

/// Where the drawing board lies on the component.
#[derive(Clone, Copy)]
struct Board {
    left: f32,
    top: f32,
    scale: f32,
}

impl Board {
    fn at(self, x: f32, y: f32) -> (f32, f32) {
        (self.left + x * self.scale, self.top + y * self.scale)
    }

    fn shape(self, corners: &[(f32, f32)]) -> Result<Path, DrawError> {
        let corners: Vec<_> = corners.iter().map(|(x, y)| self.at(*x, *y)).collect();
        polygon(&corners)
    }

    fn rect(self, x: f32, y: f32, width: f32, height: f32) -> Result<Rect, GeometryError> {
        let (left, top) = self.at(x, y);
        Rect::new(left, top, width * self.scale, height * self.scale)
    }

    fn line(self, p: &mut Painter, points: &[(f32, f32)], color: Color) -> Result<(), DrawError> {
        let points = points
            .iter()
            .map(|(x, y)| {
                let (x, y) = self.at(*x, *y);
                Point::new(x, y)
            })
            .collect::<Result<Vec<_>, _>>()?;
        p.stroke_polyline(&points, StrokeStyle::new(Length::new(1.5)?), color)
    }

    /// Writes a name beside the drawing, with a line to the part it is about.
    fn callout(
        self,
        p: &mut Painter,
        part: (f32, f32),
        text: (f32, f32),
        name: &str,
    ) -> Result<(), DrawError> {
        let color = p.color(ColorRole::Muted);
        let label = p.text(name, None, TextStyle::MonospaceCaption)?;
        let (x, y) = self.at(text.0, text.1);
        label.paint(p, Point::new(x, y - label.size().height() / 2.0)?, color)?;
        // The line leaves the text on the side the part is at.
        let edge = label.size().height() / 2.0 + 2.0;
        let (to_x, to_y) = self.at(part.0, part.1);
        let from_y = if to_y > y { y + edge } else { y - edge };
        let line = [
            Point::new(x, from_y)?,
            Point::new(x + 18.0, from_y)?,
            Point::new(to_x, to_y)?,
        ];
        p.stroke_polyline(&line, StrokeStyle::new(Length::from(1)), color)?;
        p.fill_ellipse(Rect::new(to_x - 2.5, to_y - 2.5, 5.0, 5.0)?, color)
    }
}

fn polygon(corners: &[(f32, f32)]) -> Result<Path, DrawError> {
    let mut path = PathBuilder::new();
    for (index, (x, y)) in corners.iter().enumerate() {
        let point = Point::new(*x, *y)?;
        path = if index == 0 {
            path.move_to(point)
        } else {
            path.line_to(point)
        };
    }
    Ok(path.close().build()?)
}

fn plate(p: &mut Painter, shape: &Path, edge: Color) -> Result<(), DrawError> {
    let metal = p.color(ColorRole::SurfaceContainer).with_alpha(1.0)?;
    p.fill_path(shape, FillRule::NonZero, metal)?;
    p.stroke_path(shape, StrokeStyle::new(Length::new(1.5)?), edge)
}

fn draw_hull(p: &mut Painter, board: Board) -> Result<(), DrawError> {
    let edge = p.color(ColorRole::OnSurface);
    let faint = edge.scale_alpha(0.35)?;
    // The spine, the engine block and the command section.
    let spine = [
        (170.0, 138.0),
        (420.0, 138.0),
        (420.0, 162.0),
        (170.0, 162.0),
    ];
    plate(p, &board.shape(&spine)?, edge)?;
    for index in 0..10_u8 {
        let x = 172.0 + f32::from(index) * 25.0;
        board.line(
            p,
            &[(x, 162.0), (x + 12.5, 138.0), (x + 25.0, 162.0)],
            faint,
        )?;
    }
    let engine = [
        (112.0, 112.0),
        (158.0, 104.0),
        (176.0, 122.0),
        (176.0, 178.0),
        (158.0, 196.0),
        (112.0, 188.0),
    ];
    plate(p, &board.shape(&engine)?, edge)?;
    board.line(p, &[(134.0, 108.0), (134.0, 192.0)], faint)?;
    let command = [
        (414.0, 116.0),
        (450.0, 100.0),
        (512.0, 104.0),
        (572.0, 134.0),
        (590.0, 152.0),
        (566.0, 172.0),
        (506.0, 194.0),
        (450.0, 198.0),
        (414.0, 184.0),
    ];
    plate(p, &board.shape(&command)?, edge)?;
    board.line(p, &[(414.0, 152.0), (590.0, 152.0)], faint)?;
    board.line(p, &[(450.0, 100.0), (450.0, 198.0)], faint)?;
    let glass = [
        (520.0, 114.0),
        (564.0, 136.0),
        (548.0, 142.0),
        (512.0, 130.0),
    ];
    p.fill_path(
        &board.shape(&glass)?,
        FillRule::NonZero,
        p.color(ColorRole::Secondary).scale_alpha(0.8)?,
    )?;
    let window = p.color(ColorRole::Primary);
    for index in 0..4_u8 {
        let x = 462.0 + f32::from(index) * 14.0;
        p.fill_rect(board.rect(x, 166.0, 7.0, 4.0)?, window);
    }
    Ok(())
}

/// One nozzle and a longer flame for every mark.
fn draw_drive(p: &mut Painter, board: Board, trader: &Trader) -> Result<(), DrawError> {
    let edge = p.color(ColorRole::OnSurface);
    let flame = p.color(ColorRole::Secondary);
    let count = trader.mark(Equipment::Drive).number();
    let length = 24.0 + 14.0 * count as f32;
    for index in 0..count {
        let y = 150.0 + (index as f32 - (count - 1) as f32 / 2.0) * 19.0;
        for (width, alpha) in [(1.0, 0.25), (0.6, 0.45), (0.3, 0.9)] {
            let jet = [
                (92.0, y - 6.0 * width),
                (92.0 - length * width, y),
                (92.0, y + 6.0 * width),
            ];
            let color = flame.scale_alpha(alpha)?;
            p.fill_path(&board.shape(&jet)?, FillRule::NonZero, color)?;
        }
        let nozzle = [
            (113.0, y - 5.0),
            (92.0, y - 8.0),
            (92.0, y + 8.0),
            (113.0, y + 5.0),
        ];
        plate(p, &board.shape(&nozzle)?, edge)?;
    }
    Ok(())
}

/// Two more containers for every mark, filled as far as the hold is.
fn draw_racks(p: &mut Painter, board: Board, trader: &Trader) -> Result<(), DrawError> {
    let edge = p.color(ColorRole::OnSurface);
    let cargo = p.color(ColorRole::Primary).scale_alpha(0.75)?;
    let count = 2 * trader.mark(Equipment::Racks).number();
    let full = trader.tonnes() as f32 / trader.capacity().max(1) as f32 * count as f32;
    for index in 0..count {
        let x = 186.0 + (index / 2) as f32 * 57.0;
        let y = if index % 2 == 0 { 92.0 } else { 166.0 };
        let (width, height) = (50.0, 42.0);
        let corners = [
            (x, y),
            (x + width, y),
            (x + width, y + height),
            (x, y + height),
        ];
        plate(p, &board.shape(&corners)?, edge)?;
        let share = (full - index as f32).clamp(0.0, 1.0);
        let load = (height - 8.0) * share;
        p.fill_rect(
            board.rect(x + 4.0, y + height - 4.0 - load, width - 8.0, load)?,
            cargo,
        );
    }
    Ok(())
}

/// A dish with one more wave for every mark.
fn draw_scanner(p: &mut Painter, board: Board, trader: &Trader) -> Result<(), DrawError> {
    let edge = p.color(ColorRole::OnSurface);
    let wave = p.color(ColorRole::Secondary);
    board.line(p, &[(478.0, 102.0), (478.0, 78.0)], edge)?;
    let dish = [(466.0, 66.0), (478.0, 80.0), (494.0, 74.0)];
    plate(p, &board.shape(&dish)?, edge)?;
    for index in 0..trader.mark(Equipment::Scanner).number() {
        let radius = 14.0 + 9.0 * index as f32;
        let arc: Vec<_> = (0..=10_u8)
            .map(|step| {
                let angle = (-112.0 + 7.0 * f32::from(step)).to_radians();
                (482.0 + radius * angle.cos(), 72.0 + radius * angle.sin())
            })
            .collect();
        board.line(p, &arc, wave)?;
    }
    Ok(())
}

/// A mast with one more crossbar for every mark.
fn draw_wire(p: &mut Painter, board: Board, trader: &Trader) -> Result<(), DrawError> {
    let edge = p.color(ColorRole::OnSurface);
    let count = trader.mark(Equipment::Wire).number();
    let end = 212.0 + 9.0 * count as f32;
    board.line(p, &[(470.0, 197.0), (470.0, end)], edge)?;
    for index in 0..count {
        let y = 212.0 + 9.0 * index as f32;
        let half = 14.0 - 2.0 * index as f32;
        board.line(p, &[(470.0 - half, y), (470.0 + half, y)], edge)?;
    }
    Ok(())
}
