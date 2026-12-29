//! The panels of `farseed`, compiled from that example.
//!
//! Its scenes come along, since the panels refer to them, but are not shown.

#[path = "../../../../examples/farseed/about.rs"]
mod about;
#[path = "../../../../examples/farseed/atlas.rs"]
mod atlas;
#[path = "../../../../examples/farseed/bridge.rs"]
mod bridge;
#[path = "../../../../examples/farseed/cockpit.rs"]
mod cockpit;
#[path = "../../../../examples/farseed/console.rs"]
pub(crate) mod console;
#[path = "../../../../examples/farseed/crawl.rs"]
mod crawl;
#[path = "../../../../examples/farseed/deck.rs"]
mod deck;
#[path = "../../../../examples/farseed/flight.rs"]
mod flight;
#[path = "../../../../examples/farseed/galaxy.rs"]
mod galaxy;
#[path = "../../../../examples/farseed/instruments.rs"]
mod instruments;
#[path = "../../../../examples/farseed/map.rs"]
mod map;
#[path = "../../../../examples/farseed/market.rs"]
mod market;
#[path = "../../../../examples/farseed/outfit.rs"]
mod outfit;
#[path = "../../../../examples/farseed/scene.rs"]
pub(crate) mod scene;
#[path = "../../../../examples/farseed/ship.rs"]
mod ship;
#[path = "../../../../examples/farseed/survey.rs"]
pub(crate) mod survey;
#[path = "../../../../examples/farseed/terrain.rs"]
pub(crate) mod terrain;
#[path = "../../../../examples/farseed/theme.rs"]
pub(crate) mod theme;
#[path = "../../../../examples/farseed/trade.rs"]
mod trade;
#[path = "../../../../examples/farseed/typefaces.rs"]
mod typefaces;

/// The versions this very build was resolved to.
const LOCK: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.lock"));
