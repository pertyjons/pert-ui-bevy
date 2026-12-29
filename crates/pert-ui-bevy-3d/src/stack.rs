//! How high things lie: each on top of what it covers.

/// A box in window coordinates: left, top, width and height in logical pixels.
pub(crate) type Area = [f32; 4];

/// Neighbors that share an edge do not cover each other.
const TOUCH: f32 = 0.5;

/// The upper side of something.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Top {
    pub(crate) height: f32,
    /// The place in the drawing order of what lies on it.
    pub(crate) level: u16,
}

/// Everything placed so far.
#[derive(Debug, Default)]
pub(crate) struct Stack(Vec<(Area, Top)>);

impl Stack {
    /// What any of `areas` would rest on. It is at least at `floor`.
    pub(crate) fn below(&self, areas: &[Area], floor: f32) -> Top {
        let covered = self
            .0
            .iter()
            .filter(|(placed, _)| areas.iter().any(|area| meet(area, placed)));
        let ground = Top {
            height: floor,
            level: 0,
        };
        covered.fold(ground, |below, (_, top)| Top {
            height: below.height.max(top.height),
            level: below.level.max(top.level),
        })
    }

    /// Adds the upper side of something that was drawn.
    pub(crate) fn place(&mut self, areas: &[Area], top: Top) {
        self.0.extend(areas.iter().map(|area| (*area, top)));
    }
}

impl Top {
    /// The upper side of what is drawn in the place `order` and ends at `height`.
    /// What lies on it is drawn later.
    pub(crate) const fn after(order: u16, height: f32) -> Self {
        Self {
            height,
            level: order.saturating_add(1),
        }
    }
}

fn meet(a: &Area, b: &Area) -> bool {
    let along = |i: usize| b[i] + TOUCH < a[i] + a[i + 2] && a[i] + TOUCH < b[i] + b[i + 2];
    along(0) && along(1)
}

/// What a border of `width` covers: its edges, and not what it surrounds.
pub(crate) fn edges([x, y, across, down]: Area, width: f32) -> [Area; 4] {
    // Wider than what counts as touching, or a thin border would cover nothing.
    let width = width.max(TOUCH * 2.2);
    [
        [x, y, across, width],
        [x, y + down - width, across, width],
        [x, y, width, down],
        [x + across - width, y, width, down],
    ]
}
