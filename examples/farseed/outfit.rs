//! What a ship can be fitted with, and what its owner is known as.

use super::market::Credits;
use std::fmt;

/// How well known a traveller is, from the least to the most.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Rank {
    Lost,
    Drifter,
    Surveyor,
    Pathfinder,
    Legend,
}

impl Rank {
    pub(crate) const ALL: [Self; 5] = [
        Self::Lost,
        Self::Drifter,
        Self::Surveyor,
        Self::Pathfinder,
        Self::Legend,
    ];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Lost => "Lost",
            Self::Drifter => "Drifter",
            Self::Surveyor => "Surveyor",
            Self::Pathfinder => "Pathfinder",
            Self::Legend => "Legend",
        }
    }

    /// Points it takes.
    pub(crate) const fn points(self) -> u32 {
        match self {
            Self::Lost => 0,
            Self::Drifter => 40,
            Self::Surveyor => 150,
            Self::Pathfinder => 400,
            Self::Legend => 1_000,
        }
    }

    pub(crate) fn with(points: u32) -> Self {
        Self::ALL
            .into_iter()
            .rev()
            .find(|rank| rank.points() <= points)
            .unwrap_or(Self::Lost)
    }

    pub(crate) fn next(self) -> Option<Self> {
        Self::ALL.into_iter().find(|rank| *rank > self)
    }
}

/// How advanced a piece of equipment is.
#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Mark {
    #[default]
    One,
    Two,
    Three,
    Four,
}

impl Mark {
    pub(crate) const fn next(self) -> Option<Self> {
        match self {
            Self::One => Some(Self::Two),
            Self::Two => Some(Self::Three),
            Self::Three => Some(Self::Four),
            Self::Four => None,
        }
    }

    pub(crate) const fn number(self) -> u32 {
        match self {
            Self::One => 1,
            Self::Two => 2,
            Self::Three => 3,
            Self::Four => 4,
        }
    }

    /// Who a yard fits it for.
    pub(crate) const fn rank(self) -> Rank {
        match self {
            Self::One | Self::Two => Rank::Lost,
            Self::Three => Rank::Drifter,
            Self::Four => Rank::Surveyor,
        }
    }

    const fn pick(self, values: [u32; 4]) -> u32 {
        let [one, two, three, four] = values;
        match self {
            Self::One => one,
            Self::Two => two,
            Self::Three => three,
            Self::Four => four,
        }
    }
}

impl fmt::Display for Mark {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::One => "Mark I",
            Self::Two => "Mark II",
            Self::Three => "Mark III",
            Self::Four => "Mark IV",
        })
    }
}

/// A part of the ship that can be replaced by a better one.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Equipment {
    Racks,
    Drive,
    Scanner,
    Wire,
}

impl Equipment {
    pub(crate) const ALL: [Self; 4] = [Self::Racks, Self::Drive, Self::Scanner, Self::Wire];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Racks => "Cargo racks",
            Self::Drive => "Jump drive",
            Self::Scanner => "Survey scanner",
            Self::Wire => "Market wire",
        }
    }

    pub(crate) const fn purpose(self) -> &'static str {
        match self {
            Self::Racks => "Room for more cargo.",
            Self::Drive => "Longer jumps on the galaxy map.",
            Self::Scanner => "More points for every new system.",
            Self::Wire => "Prices of coming days in the chart.",
        }
    }

    /// What it does: tonnes, light years, points or days.
    pub(crate) const fn strength(self, mark: Mark) -> u32 {
        mark.pick(match self {
            Self::Racks => [40, 60, 85, 120],
            Self::Drive => [600, 800, 1_100, 1_500],
            Self::Scanner => [5, 8, 12, 20],
            Self::Wire => [0, 5, 10, 20],
        })
    }

    pub(crate) const fn unit(self) -> &'static str {
        match self {
            Self::Racks => "t",
            Self::Drive => "ly",
            Self::Scanner => "points",
            Self::Wire => "days",
        }
    }

    /// Price of fitting it, whatever is there before.
    pub(crate) const fn cost(self, mark: Mark) -> Credits {
        Credits::new(mark.pick(match self {
            Self::Racks => [0, 800, 2_400, 6_000],
            Self::Drive => [0, 1_200, 3_600, 9_000],
            Self::Scanner => [0, 600, 1_800, 5_000],
            Self::Wire => [0, 900, 2_500, 7_000],
        }))
    }
}
