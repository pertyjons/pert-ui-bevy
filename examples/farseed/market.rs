//! What systems pay for goods, and what the traveller owns.

use super::{
    outfit::{Equipment, Mark, Rank},
    survey::{Dice, Economy, Seed, Stream},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    f32::consts::TAU,
    fmt,
};

/// What sort of goods a table lists together.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) enum Kind {
    Provisions,
    Materials,
    Energy,
    Technology,
    Health,
    Culture,
}

impl Kind {
    pub(crate) const ALL: [Self; 6] = [
        Self::Provisions,
        Self::Materials,
        Self::Energy,
        Self::Technology,
        Self::Health,
        Self::Culture,
    ];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Provisions => "Provisions",
            Self::Materials => "Materials",
            Self::Energy => "Energy",
            Self::Technology => "Technology",
            Self::Health => "Health",
            Self::Culture => "Culture",
        }
    }

    pub(crate) fn goods(self) -> impl Iterator<Item = Good> {
        Good::ALL
            .into_iter()
            .filter(move |good| good.kind() == self)
    }
}

/// Something sold by the tonne everywhere. Prices depend on the order, so new
/// goods come last.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Good {
    WaterIce,
    Grain,
    Textiles,
    Ore,
    FuelCells,
    Machinery,
    Medicine,
    HullPlate,
    Records,
    Lenses,
    Spirits,
    Relics,
    Fruit,
    Protein,
    Spices,
    RareMetals,
    Polymers,
    Timber,
    Coolant,
    ReactorRods,
    Computers,
    Robots,
    Sensors,
    Antitoxins,
    Implants,
    SeedBanks,
    Artwork,
    Instruments,
    Games,
    StarCharts,
}

impl Good {
    pub(crate) const ALL: [Self; 30] = [
        Self::WaterIce,
        Self::Grain,
        Self::Textiles,
        Self::Ore,
        Self::FuelCells,
        Self::Machinery,
        Self::Medicine,
        Self::HullPlate,
        Self::Records,
        Self::Lenses,
        Self::Spirits,
        Self::Relics,
        Self::Fruit,
        Self::Protein,
        Self::Spices,
        Self::RareMetals,
        Self::Polymers,
        Self::Timber,
        Self::Coolant,
        Self::ReactorRods,
        Self::Computers,
        Self::Robots,
        Self::Sensors,
        Self::Antitoxins,
        Self::Implants,
        Self::SeedBanks,
        Self::Artwork,
        Self::Instruments,
        Self::Games,
        Self::StarCharts,
    ];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::WaterIce => "Water ice",
            Self::Grain => "Grain",
            Self::Textiles => "Textiles",
            Self::Ore => "Ore",
            Self::FuelCells => "Fuel cells",
            Self::Machinery => "Machinery",
            Self::Medicine => "Medicine",
            Self::HullPlate => "Hull plate",
            Self::Records => "Old records",
            Self::Lenses => "Lenses",
            Self::Spirits => "Spirits",
            Self::Relics => "Relics",
            Self::Fruit => "Fruit",
            Self::Protein => "Protein",
            Self::Spices => "Spices",
            Self::RareMetals => "Rare metals",
            Self::Polymers => "Polymers",
            Self::Timber => "Timber",
            Self::Coolant => "Coolant",
            Self::ReactorRods => "Reactor rods",
            Self::Computers => "Computers",
            Self::Robots => "Robots",
            Self::Sensors => "Sensors",
            Self::Antitoxins => "Antitoxins",
            Self::Implants => "Implants",
            Self::SeedBanks => "Seed banks",
            Self::Artwork => "Artwork",
            Self::Instruments => "Instruments",
            Self::Games => "Games",
            Self::StarCharts => "Star charts",
        }
    }

    pub(crate) const fn kind(self) -> Kind {
        match self {
            Self::WaterIce
            | Self::Grain
            | Self::Spirits
            | Self::Fruit
            | Self::Protein
            | Self::Spices => Kind::Provisions,
            Self::Textiles
            | Self::Ore
            | Self::HullPlate
            | Self::RareMetals
            | Self::Polymers
            | Self::Timber => Kind::Materials,
            Self::FuelCells | Self::Coolant | Self::ReactorRods => Kind::Energy,
            Self::Machinery | Self::Lenses | Self::Computers | Self::Robots | Self::Sensors => {
                Kind::Technology
            }
            Self::Medicine | Self::Antitoxins | Self::Implants | Self::SeedBanks => Kind::Health,
            Self::Records
            | Self::Relics
            | Self::Artwork
            | Self::Instruments
            | Self::Games
            | Self::StarCharts => Kind::Culture,
        }
    }

    /// The good with this label.
    pub(crate) fn named(label: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|good| good.label() == label)
    }

    /// Usual price in credits, and the share of it that prices swing by.
    const fn character(self) -> (f32, f32) {
        match self {
            Self::WaterIce => (14.0, 0.10),
            Self::Grain => (22.0, 0.14),
            Self::Textiles => (38.0, 0.10),
            Self::Ore => (46.0, 0.12),
            Self::FuelCells => (74.0, 0.26),
            Self::Machinery => (118.0, 0.09),
            Self::Medicine => (186.0, 0.22),
            Self::HullPlate => (142.0, 0.12),
            Self::Records => (96.0, 0.30),
            Self::Lenses => (264.0, 0.12),
            Self::Spirits => (158.0, 0.20),
            Self::Relics => (390.0, 0.34),
            Self::Fruit => (31.0, 0.18),
            Self::Protein => (44.0, 0.11),
            Self::Spices => (124.0, 0.28),
            Self::RareMetals => (228.0, 0.17),
            Self::Polymers => (52.0, 0.10),
            Self::Timber => (88.0, 0.15),
            Self::Coolant => (35.0, 0.16),
            Self::ReactorRods => (312.0, 0.21),
            Self::Computers => (276.0, 0.13),
            Self::Robots => (345.0, 0.11),
            Self::Sensors => (204.0, 0.14),
            Self::Antitoxins => (238.0, 0.27),
            Self::Implants => (365.0, 0.16),
            Self::SeedBanks => (148.0, 0.12),
            Self::Artwork => (298.0, 0.32),
            Self::Instruments => (134.0, 0.13),
            Self::Games => (62.0, 0.24),
            Self::StarCharts => (176.0, 0.25),
        }
    }
}

/// What an economy makes, which is cheap there, and what it lacks.
const fn trades(economy: Economy) -> (&'static [Good], &'static [Good]) {
    match economy {
        Economy::IceMining => (
            &[
                Good::WaterIce,
                Good::Ore,
                Good::FuelCells,
                Good::Coolant,
                Good::RareMetals,
            ],
            &[
                Good::Grain,
                Good::Machinery,
                Good::Spirits,
                Good::Fruit,
                Good::Timber,
                Good::Implants,
            ],
        ),
        Economy::DeepFarming => (
            &[
                Good::Grain,
                Good::Textiles,
                Good::Spirits,
                Good::Fruit,
                Good::Protein,
                Good::Spices,
                Good::SeedBanks,
            ],
            &[
                Good::WaterIce,
                Good::Machinery,
                Good::Medicine,
                Good::Robots,
                Good::Coolant,
                Good::Antitoxins,
            ],
        ),
        Economy::Shipyards => (
            &[
                Good::HullPlate,
                Good::Machinery,
                Good::FuelCells,
                Good::ReactorRods,
                Good::Sensors,
            ],
            &[
                Good::Ore,
                Good::Lenses,
                Good::Textiles,
                Good::RareMetals,
                Good::Polymers,
                Good::Computers,
            ],
        ),
        Economy::Archives => (
            &[
                Good::Records,
                Good::Relics,
                Good::Lenses,
                Good::StarCharts,
                Good::Artwork,
                Good::SeedBanks,
            ],
            &[
                Good::Grain,
                Good::FuelCells,
                Good::Spirits,
                Good::Protein,
                Good::Computers,
                Good::Coolant,
            ],
        ),
        Economy::Salvage => (
            &[
                Good::HullPlate,
                Good::Relics,
                Good::Ore,
                Good::Robots,
                Good::Games,
            ],
            &[
                Good::Medicine,
                Good::WaterIce,
                Good::Grain,
                Good::Fruit,
                Good::Antitoxins,
                Good::Polymers,
            ],
        ),
        Economy::FineInstruments => (
            &[
                Good::Lenses,
                Good::Medicine,
                Good::Machinery,
                Good::Computers,
                Good::Sensors,
                Good::Implants,
                Good::Instruments,
            ],
            &[
                Good::Ore,
                Good::Records,
                Good::Textiles,
                Good::RareMetals,
                Good::Artwork,
                Good::Timber,
            ],
        ),
        Economy::Tourism => (
            &[
                Good::Spirits,
                Good::Textiles,
                Good::Records,
                Good::Artwork,
                Good::Games,
                Good::Instruments,
            ],
            &[
                Good::Relics,
                Good::Grain,
                Good::WaterIce,
                Good::Spices,
                Good::Protein,
                Good::StarCharts,
            ],
        ),
        Economy::HeavyIndustry => (
            &[
                Good::Machinery,
                Good::HullPlate,
                Good::Medicine,
                Good::Polymers,
                Good::Robots,
                Good::ReactorRods,
            ],
            &[
                Good::Ore,
                Good::FuelCells,
                Good::Spirits,
                Good::SeedBanks,
                Good::Spices,
                Good::Sensors,
            ],
        ),
    }
}

/// An amount of money.
#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct Credits(u32);

impl Credits {
    pub(crate) const fn new(credits: u32) -> Self {
        Self(credits)
    }

    pub(crate) const fn get(self) -> u32 {
        self.0
    }

    pub(crate) const fn times(self, tonnes: u32) -> Self {
        Self(self.0.saturating_mul(tonnes))
    }

    /// What a buyer gives for something sold at this price.
    pub(crate) const fn paid_by_market(self) -> Self {
        Self(self.0.saturating_mul(95) / 100)
    }
}

impl fmt::Display for Credits {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let digits = self.0.to_string();
        for (index, digit) in digits.chars().enumerate() {
            if index > 0 && (digits.len() - index).is_multiple_of(3) {
                f.write_str(" ")?;
            }
            write!(f, "{digit}")?;
        }
        f.write_str(" cr")
    }
}

/// A day since the traveller's calendar began.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct Day(u32);

impl Day {
    /// Late enough for prices to have a past.
    const FIRST: Self = Self(300);

    pub(crate) const fn get(self) -> u32 {
        self.0
    }

    pub(crate) const fn back(self, days: u32) -> Self {
        Self(self.0.saturating_sub(days))
    }

    pub(crate) const fn after(self, days: u32) -> Self {
        Self(self.0.saturating_add(days))
    }
}

/// Price of a tonne in a system with the given economy.
pub(crate) fn price(seed: Seed, economy: Economy, good: Good, day: Day) -> Credits {
    let (usual, swing) = good.character();
    let (made, lacked) = trades(economy);
    let supply = if made.contains(&good) {
        0.62
    } else if lacked.contains(&good) {
        1.48
    } else {
        1.0
    };
    let mut dice = Dice::new(seed, Stream::Market);
    // Each good uses its own part of the same numbers.
    for _ in Good::ALL.iter().take_while(|other| **other != good) {
        for _ in 0..PER_GOOD {
            dice.between(0.0, 1.0);
        }
    }
    let local = dice.between(0.88, 1.12);
    let waves: f32 = WAVES
        .iter()
        .map(|(shortest, longest, share)| {
            let period = dice.between(*shortest, *longest);
            let phase = dice.between(0.0, TAU);
            share * (day.0 as f32 / period * TAU + phase).sin()
        })
        .sum();
    let price = usual * supply * local * (1.0 + swing * waves);
    Credits(price.round().max(1.0) as u32)
}

/// Shortest and longest period in days of each wave in a price, and its share.
const WAVES: [(f32, f32, f32); 3] = [(24.0, 41.0, 0.55), (9.0, 15.0, 0.30), (3.1, 5.3, 0.15)];
/// Random numbers a price takes.
const PER_GOOD: usize = 1 + 2 * WAVES.len();

/// What the traveller has of one good.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Lot {
    pub(crate) tonnes: u32,
    /// What all of it cost.
    pub(crate) cost: Credits,
}

/// Why a trade or a fitting was refused.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TradeError {
    TooExpensive,
    NoRoom,
    NotAboard,
    /// Only for travellers of this rank.
    RankTooLow(Rank),
    /// There is nothing better.
    BestFitted,
}

impl fmt::Display for TradeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooExpensive => f.write_str("not enough credits"),
            Self::NoRoom => f.write_str("not enough room in the hold"),
            Self::NotAboard => f.write_str("not that much aboard"),
            Self::RankTooLow(rank) => write!(f, "only for a {} or better", rank.label()),
            Self::BestFitted => f.write_str("there is nothing better"),
        }
    }
}

impl std::error::Error for TradeError {}

/// Money, cargo, ship, reputation and date.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Trader {
    credits: Credits,
    hold: BTreeMap<Good, Lot>,
    day: Day,
    /// Equipment better than the first mark.
    fitted: BTreeMap<Equipment, Mark>,
    visited: BTreeSet<Seed>,
    /// Points for new systems.
    discoveries: u32,
    /// Won by selling for more than was paid. Losses are not deducted.
    profit: Credits,
}

impl Trader {
    /// Profit that gives a point.
    pub(crate) const PROFIT_PER_POINT: u32 = 25;

    /// Someone who begins in a system.
    pub(crate) fn new(home: Seed) -> Self {
        Self {
            credits: Credits(1_500),
            hold: BTreeMap::new(),
            day: Day::FIRST,
            fitted: BTreeMap::new(),
            visited: BTreeSet::from([home]),
            discoveries: 0,
            profit: Credits(0),
        }
    }

    pub(crate) fn mark(&self, equipment: Equipment) -> Mark {
        self.fitted.get(&equipment).copied().unwrap_or_default()
    }

    /// What a piece of equipment does as it is fitted now.
    pub(crate) fn strength(&self, equipment: Equipment) -> u32 {
        equipment.strength(self.mark(equipment))
    }

    /// Tonnes the hold takes.
    pub(crate) fn capacity(&self) -> u32 {
        self.strength(Equipment::Racks)
    }

    pub(crate) fn systems(&self) -> usize {
        self.visited.len()
    }

    pub(crate) const fn profit(&self) -> Credits {
        self.profit
    }

    pub(crate) const fn points(&self) -> u32 {
        self.discoveries
            .saturating_add(self.profit.0 / Self::PROFIT_PER_POINT)
    }

    pub(crate) fn rank(&self) -> Rank {
        Rank::with(self.points())
    }

    /// Notes a journey of a day to a system.
    pub(crate) fn arrive(&mut self, system: Seed) {
        self.wait();
        if self.visited.insert(system) {
            self.discoveries = self
                .discoveries
                .saturating_add(self.strength(Equipment::Scanner));
        }
    }

    /// Replaces a piece of equipment by the next better one.
    pub(crate) fn fit(&mut self, equipment: Equipment) -> Result<(), TradeError> {
        let mark = self.mark(equipment).next().ok_or(TradeError::BestFitted)?;
        if self.rank() < mark.rank() {
            return Err(TradeError::RankTooLow(mark.rank()));
        }
        self.pay(equipment.cost(mark))?;
        self.fitted.insert(equipment, mark);
        Ok(())
    }

    fn pay(&mut self, cost: Credits) -> Result<(), TradeError> {
        let left = self.credits.0.checked_sub(cost.0);
        self.credits = Credits(left.ok_or(TradeError::TooExpensive)?);
        Ok(())
    }

    pub(crate) const fn credits(&self) -> Credits {
        self.credits
    }

    pub(crate) const fn day(&self) -> Day {
        self.day
    }

    pub(crate) fn lot(&self, good: Good) -> Lot {
        self.hold.get(&good).copied().unwrap_or_default()
    }

    pub(crate) fn tonnes(&self) -> u32 {
        self.hold.values().map(|lot| lot.tonnes).sum()
    }

    /// Lets a day pass.
    pub(crate) fn wait(&mut self) {
        self.day = self.day.after(1);
    }

    pub(crate) fn buy(
        &mut self,
        good: Good,
        tonnes: u32,
        price: Credits,
    ) -> Result<(), TradeError> {
        let cost = price.times(tonnes);
        if self.tonnes().saturating_add(tonnes) > self.capacity() {
            return Err(TradeError::NoRoom);
        }
        self.pay(cost)?;
        let lot = self.hold.entry(good).or_default();
        lot.tonnes += tonnes;
        lot.cost.0 += cost.0;
        Ok(())
    }

    /// Sells at the price of the system, of which its market keeps a share.
    pub(crate) fn sell(
        &mut self,
        good: Good,
        tonnes: u32,
        price: Credits,
    ) -> Result<(), TradeError> {
        let mut lot = self.lot(good);
        let kept = lot
            .tonnes
            .checked_sub(tonnes)
            .ok_or(TradeError::NotAboard)?;
        // `tonnes` is at most what is aboard, so this is at most the whole cost.
        let share = u64::from(lot.cost.0) * u64::from(tonnes) / u64::from(lot.tonnes.max(1));
        let cost = share as u32;
        if kept == 0 {
            self.hold.remove(&good);
        } else {
            lot.cost.0 -= cost;
            lot.tonnes = kept;
            self.hold.insert(good, lot);
        }
        let income = price.paid_by_market().times(tonnes);
        self.credits = Credits(self.credits.0.saturating_add(income.0));
        let won = income.0.saturating_sub(cost);
        self.profit = Credits(self.profit.0.saturating_add(won));
        Ok(())
    }
}
