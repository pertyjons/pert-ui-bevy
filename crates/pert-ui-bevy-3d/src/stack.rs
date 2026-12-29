//! How high things lie: each on top of what it covers.

/// A box in window coordinates: left, top, width and height in logical pixels.
pub(crate) type Area = [f32; 4];

/// Neighbors that share an edge do not cover each other.
const TOUCH: f32 = 0.5;

/// Everything placed so far, with the height of its upper side.
#[derive(Debug, Default)]
pub(crate) struct Stack(Vec<(Area, f32)>);

impl Stack {
    /// The highest side that any of `areas` would rest on, and at least `floor`.
    pub(crate) fn below(&self, areas: &[Area], floor: f32) -> f32 {
        let covered = self
            .0
            .iter()
            .filter(|(placed, _)| areas.iter().any(|area| meet(area, placed)));
        covered.map(|(_, top)| *top).fold(floor, f32::max)
    }

    pub(crate) fn place(&mut self, areas: &[Area], top: f32) {
        self.0.extend(areas.iter().map(|area| (*area, top)));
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
