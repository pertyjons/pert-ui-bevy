//! Where every system lies in the galaxy, and the way between two of them.

use super::survey::{Dice, Seed, Stream};
use std::{
    cmp::Reverse,
    collections::{BinaryHeap, HashMap},
    f32::consts::TAU,
    rc::Rc,
};

/// Light years from the center to the rim, which is at distance 1.
pub(crate) const RADIUS_LY: f32 = 50_000.0;

/// A place in the plane of the galaxy.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Place {
    pub(crate) x: f32,
    pub(crate) y: f32,
}

impl Place {
    pub(crate) fn distance(self, other: Self) -> f32 {
        (self.x - other.x).hypot(self.y - other.y)
    }
}

/// The way to a chosen system.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Route {
    /// No other system is chosen.
    Nowhere,
    /// The systems to visit, both ends included.
    Jumps(Rc<[Seed]>),
    /// The gaps on the way are wider than a jump, or the search gave up.
    OutOfReach,
}

impl Route {
    /// The first system to jump to.
    pub(crate) fn first_stop(&self) -> Option<Seed> {
        match self {
            Self::Jumps(stops) => stops.get(1).copied(),
            Self::Nowhere | Self::OutOfReach => None,
        }
    }
}

/// Places of all systems, sorted into the cells of a square grid.
#[derive(Debug)]
pub(crate) struct Galaxy {
    /// By number of the system.
    places: Vec<Place>,
    /// Systems ordered by cell.
    systems: Vec<Seed>,
    /// Where each cell begins in `systems`, and the end of the last.
    cells: Vec<u32>,
}

/// Cells along each side of the grid, which spans from `-EXTENT` to `EXTENT`.
const CELLS: usize = 256;
const EXTENT: f32 = 1.1;
/// Systems with consecutive numbers that share a cluster.
const CLUSTER_SIZE: u32 = 64;
/// How far a system can be from the center of its cluster, along each axis.
const CLUSTER_WIDTH: f32 = 0.03;
const ARMS: u32 = 4;
/// Systems a route search looks at before it gives up.
const SEARCH_LIMIT: usize = 4_000;

impl Galaxy {
    pub(crate) fn new() -> Self {
        let mut places = Vec::with_capacity(Seed::MAX as usize + 1);
        let mut center = Place::default();
        for seed in Seed::all() {
            if seed.get().is_multiple_of(CLUSTER_SIZE) {
                center = cluster_center(seed);
            }
            let mut dice = Dice::new(seed, Stream::Cluster);
            places.push(Place {
                x: center.x + gather(&mut dice, CLUSTER_WIDTH),
                y: center.y + gather(&mut dice, CLUSTER_WIDTH),
            });
        }

        let mut cells = vec![0_u32; CELLS * CELLS + 1];
        for place in &places {
            cells[cell(*place) + 1] += 1;
        }
        for index in 1..cells.len() {
            cells[index] += cells[index - 1];
        }
        let mut free = cells.clone();
        let mut systems = vec![Seed::HOME; places.len()];
        for (seed, place) in Seed::all().zip(&places) {
            let slot = &mut free[cell(*place)];
            systems[*slot as usize] = seed;
            *slot += 1;
        }
        Self {
            places,
            systems,
            cells,
        }
    }

    pub(crate) fn place(&self, seed: Seed) -> Place {
        self.places[seed.get() as usize]
    }

    pub(crate) fn places(&self) -> &[Place] {
        &self.places
    }

    /// Systems in the cells that touch the rectangle between two corners, which
    /// includes some just outside it.
    pub(crate) fn between(&self, low: Place, high: Place) -> impl Iterator<Item = (Seed, Place)> {
        let (left, right) = (column(low.x), column(high.x));
        (column(low.y)..=column(high.y)).flat_map(move |row| {
            let from = self.cells[row * CELLS + left] as usize;
            let to = self.cells[row * CELLS + right + 1] as usize;
            self.systems[from..to]
                .iter()
                .map(|seed| (*seed, self.place(*seed)))
        })
    }

    /// Systems no farther than `reach` from `center`, with their distances.
    pub(crate) fn within(&self, center: Place, reach: f32) -> impl Iterator<Item = (Seed, f32)> {
        self.between(
            Place {
                x: center.x - reach,
                y: center.y - reach,
            },
            Place {
                x: center.x + reach,
                y: center.y + reach,
            },
        )
        .map(move |(seed, place)| (seed, place.distance(center)))
        .filter(move |(_, distance)| *distance <= reach)
    }

    /// The `count` systems nearest to `center`, the nearest first.
    pub(crate) fn nearest(&self, center: Place, count: usize) -> Vec<(Seed, f32)> {
        let mut reach = 0.002;
        loop {
            let mut found: Vec<_> = self.within(center, reach).collect();
            if found.len() >= count || reach > 2.0 * EXTENT {
                found.sort_by(|a, b| a.1.total_cmp(&b.1));
                found.truncate(count);
                return found;
            }
            reach *= 1.5;
        }
    }

    /// Finds a way from one system to another in jumps of at most `reach`.
    ///
    /// It always tries the system nearest to the goal next, so the way is
    /// direct but not always the one with the fewest jumps.
    pub(crate) fn route(&self, from: Seed, to: Seed, reach: f32) -> Route {
        if from == to {
            return Route::Nowhere;
        }
        let goal = self.place(to);
        // Whole units, which a heap can order, and the number to break ties.
        let left = |seed: Seed| {
            let distance = (self.place(seed).distance(goal) * 1e8) as u64;
            Reverse((distance, seed.get()))
        };
        let mut came_from = HashMap::from([(from, from)]);
        let mut waiting = BinaryHeap::from([(left(from), Ahead(from))]);
        for _ in 0..SEARCH_LIMIT {
            let Some((_, Ahead(here))) = waiting.pop() else {
                break;
            };
            if here == to {
                let mut stops = vec![to];
                let mut at = to;
                while at != from {
                    at = came_from[&at];
                    stops.push(at);
                }
                stops.reverse();
                return Route::Jumps(stops.into());
            }
            for (next, _) in self.within(self.place(here), reach) {
                came_from.entry(next).or_insert_with(|| {
                    waiting.push((left(next), Ahead(next)));
                    here
                });
            }
        }
        Route::OutOfReach
    }

    /// Total length of a way, in light years.
    pub(crate) fn length_ly(&self, stops: &[Seed]) -> f32 {
        stops
            .windows(2)
            .map(|leg| self.place(leg[0]).distance(self.place(leg[1])))
            .sum::<f32>()
            * RADIUS_LY
    }
}

/// A system in the search queue, whose order never depends on it.
struct Ahead(Seed);

impl PartialEq for Ahead {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}
impl Eq for Ahead {}
impl PartialOrd for Ahead {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Ahead {
    fn cmp(&self, _: &Self) -> std::cmp::Ordering {
        std::cmp::Ordering::Equal
    }
}

fn column(position: f32) -> usize {
    let share = (position + EXTENT) / (2.0 * EXTENT);
    // A cast saturates, so everything left of the grid is in the first column.
    ((share * CELLS as f32) as usize).min(CELLS - 1)
}

fn cell(place: Place) -> usize {
    column(place.y) * CELLS + column(place.x)
}

/// Between `-width` and `width`, and more often close to zero.
fn gather(dice: &mut Dice, width: f32) -> f32 {
    (0..3).map(|_| dice.between(-width, width)).sum::<f32>() / 3.0
}

/// Spreads the clusters over a bulge, spiral arms and a thin disc between them.
fn cluster_center(first: Seed) -> Place {
    let mut dice = Dice::new(first, Stream::Galaxy);
    let mut spread = |width| gather(&mut dice, width);
    let kind = first.get() / CLUSTER_SIZE % 8;
    if kind == 0 {
        return Place {
            x: spread(0.27),
            y: spread(0.21),
        };
    }
    let scatter = spread(if kind == 1 { 3.6 } else { 0.42 });
    let wobble = spread(0.036);
    let radius = 0.07 + 0.90 * dice.between(0.0, 1.0).powf(0.75);
    let arm = dice.below(ARMS) as f32 / ARMS as f32 * TAU;
    // Logarithmic spirals keep the same angle to the center everywhere.
    let angle = arm + 2.6 * (radius / 0.07).ln() + scatter;
    let radius = radius + wobble;
    Place {
        x: radius * angle.cos(),
        y: radius * angle.sin(),
    }
}
