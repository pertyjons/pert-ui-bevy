//! What a seed says about a star system. Everything here is a pure function of
//! the [`Seed`], so the same number shows the same system to everyone.

use std::fmt;

/// Number of a star system, from 0 through [`Seed::MAX`].
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) struct Seed(u32);

/// A number that is not the number of a star system.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct NoSuchSystem;

impl fmt::Display for NoSuchSystem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "a system number is between 0 and {}", Seed::MAX)
    }
}

impl std::error::Error for NoSuchSystem {}

impl TryFrom<i64> for Seed {
    type Error = NoSuchSystem;

    fn try_from(number: i64) -> Result<Self, NoSuchSystem> {
        u32::try_from(number)
            .ok()
            .filter(|number| *number <= Self::MAX)
            .map(Self)
            .ok_or(NoSuchSystem)
    }
}

impl From<Seed> for i64 {
    fn from(seed: Seed) -> Self {
        Self::from(seed.0)
    }
}

impl fmt::Display for Seed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:06}", self.0)
    }
}

impl Seed {
    pub(crate) const MAX: u32 = 999_999;
    /// The system the demo opens with.
    pub(crate) const HOME: Self = Self(8795);

    pub(crate) const fn get(self) -> u32 {
        self.0
    }

    /// The system after this one; the last is followed by the first.
    pub(crate) const fn next(self) -> Self {
        Self((self.0 + 1) % (Self::MAX + 1))
    }

    /// The system before this one; the first is preceded by the last.
    pub(crate) const fn previous(self) -> Self {
        Self((self.0 + Self::MAX) % (Self::MAX + 1))
    }

    /// A far system. Repeated jumps visit scattered systems, in an order that is
    /// the same every time.
    pub(crate) fn jump(self) -> Self {
        Self(Dice::new(self, Stream::Jump).below(Self::MAX + 1))
    }

    /// Every system, in order.
    pub(crate) fn all() -> impl Iterator<Item = Self> {
        (0..=Self::MAX).map(Self)
    }
}

/// Independent purposes a seed is used for. Adding one, or drawing more numbers
/// from one, does not change what the others produce.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Stream {
    // Renumbering a stream changes every system. 1 is no longer used.
    Jump = 2,
    Name,
    World,
    Society,
    Story,
    Moons,
    Stars,
    Cluster,
    Galaxy,
    Market,
}

/// Repeatable random numbers (SplitMix64).
#[derive(Clone, Debug)]
pub(crate) struct Dice(u64);

impl Dice {
    pub(crate) fn new(seed: Seed, stream: Stream) -> Self {
        Self(u64::from(seed.0) << 8 | stream as u64)
    }

    fn roll(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ z >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ z >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ z >> 31
    }

    /// From 0 up to but not including `end`, which must not be 0.
    pub(crate) fn below(&mut self, end: u32) -> u32 {
        (self.roll() % u64::from(end)) as u32
    }

    pub(crate) fn between(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * (self.roll() >> 40) as f32 / (1 << 24) as f32
    }

    fn pick<T: Copy>(&mut self, options: &[T]) -> T {
        options[self.below(options.len() as u32) as usize]
    }
}

/// Kind of world, which decides the colors of its surface.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Climate {
    Temperate,
    Desert,
    Frozen,
    Volcanic,
    Exotic,
}

impl Climate {
    pub(crate) const ALL: [Self; 5] = [
        Self::Temperate,
        Self::Desert,
        Self::Frozen,
        Self::Volcanic,
        Self::Exotic,
    ];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Temperate => "Temperate",
            Self::Desert => "Desert",
            Self::Frozen => "Frozen",
            Self::Volcanic => "Volcanic",
            Self::Exotic => "Exotic",
        }
    }

    /// Mean surface temperatures it occurs at, in degrees Celsius.
    const fn temperatures(self) -> (f32, f32) {
        match self {
            Self::Temperate => (4.0, 27.0),
            Self::Desert => (31.0, 68.0),
            Self::Frozen => (-140.0, -22.0),
            Self::Volcanic => (90.0, 420.0),
            Self::Exotic => (-18.0, 74.0),
        }
    }
}

/// What a system lives on, which decides what is cheap there.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Economy {
    IceMining,
    DeepFarming,
    Shipyards,
    Archives,
    Salvage,
    FineInstruments,
    Tourism,
    HeavyIndustry,
}

impl Economy {
    const ALL: [Self; 8] = [
        Self::IceMining,
        Self::DeepFarming,
        Self::Shipyards,
        Self::Archives,
        Self::Salvage,
        Self::FineInstruments,
        Self::Tourism,
        Self::HeavyIndustry,
    ];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::IceMining => "Ice mining",
            Self::DeepFarming => "Deep farming",
            Self::Shipyards => "Shipyards",
            Self::Archives => "Archives",
            Self::Salvage => "Salvage",
            Self::FineInstruments => "Fine instruments",
            Self::Tourism => "Tourism",
            Self::HeavyIndustry => "Heavy industry",
        }
    }
}

/// Shape and weather of a world. Every value is a fraction from 0 through 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct WorldSettings {
    pub(crate) relief: f32,
    pub(crate) sea: f32,
    pub(crate) detail: f32,
    pub(crate) ice: f32,
    pub(crate) clouds: f32,
    pub(crate) air: f32,
}

/// A moon, in planet radii.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Moon {
    pub(crate) radius: f32,
    pub(crate) distance: f32,
    pub(crate) phase: f32,
    pub(crate) tilt: f32,
}

/// The survey record of one system.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Survey {
    pub(crate) seed: Seed,
    pub(crate) name: String,
    pub(crate) climate: Climate,
    pub(crate) settings: WorldSettings,
    pub(crate) moons: Vec<Moon>,
    pub(crate) ringed: bool,
    pub(crate) economy: Economy,
    pub(crate) government: &'static str,
    /// From 1 through 15.
    pub(crate) tech_level: u32,
    pub(crate) population_millions: u32,
    pub(crate) radius_km: u32,
    pub(crate) temperature: i32,
    pub(crate) day_hours: f32,
    pub(crate) story: String,
}

impl Survey {
    pub(crate) fn new(seed: Seed) -> Self {
        let mut world = Dice::new(seed, Stream::World);
        let climate = world.pick(&Climate::ALL);
        let (coldest, warmest) = climate.temperatures();
        let sea = match climate {
            Climate::Temperate => (0.42, 0.66),
            Climate::Desert => (0.10, 0.32),
            Climate::Frozen | Climate::Exotic => (0.30, 0.62),
            Climate::Volcanic => (0.25, 0.48),
        };
        let ice = match climate {
            Climate::Temperate => (0.12, 0.32),
            Climate::Frozen => (0.45, 0.80),
            Climate::Desert | Climate::Volcanic => (0.0, 0.04),
            Climate::Exotic => (0.0, 0.25),
        };
        let settings = WorldSettings {
            relief: world.between(0.30, 0.75),
            sea: world.between(sea.0, sea.1),
            detail: world.between(0.35, 0.80),
            ice: world.between(ice.0, ice.1),
            clouds: world.between(0.05, 0.45),
            air: world.between(0.25, 0.90),
        };
        let radius_km = 2_400 + world.below(6_800);
        let temperature = world.between(coldest, warmest).round() as i32;
        let day_hours = world.between(7.0, 61.0);
        let ringed = world.below(4) == 0;

        let mut society = Dice::new(seed, Stream::Society);
        let name = system_name(seed);
        Self {
            seed,
            climate,
            settings,
            moons: moons(seed),
            ringed,
            economy: society.pick(&Economy::ALL),
            government: society.pick(&[
                "None that answers",
                "Harbor council",
                "Guild assembly",
                "Hereditary board",
                "Rotating crew",
                "Machine custodian",
                "Free communes",
            ]),
            tech_level: 1 + society.below(15),
            population_millions: 1 + society.below(9_000),
            radius_km,
            temperature,
            day_hours,
            story: story(seed, &name),
            name,
        }
    }
}

/// Name of a system, without the cost of its whole record.
pub(crate) fn system_name(seed: Seed) -> String {
    name_parts(seed).concat()
}

/// Whether the name of `seed` begins with `start`, which must be lowercase.
pub(crate) fn name_starts_with(seed: Seed, start: &str) -> bool {
    let parts = name_parts(seed);
    let mut name = parts.iter().flat_map(|part| part.bytes());
    start
        .bytes()
        .all(|byte| name.next().is_some_and(|b| b.to_ascii_lowercase() == byte))
}

/// The syllables of a name, of which the third can be empty.
fn name_parts(seed: Seed) -> [&'static str; 4] {
    const START: [&str; 16] = [
        "Va", "Ore", "Ti", "Ked", "Su", "Mar", "Ly", "Osk", "Bre", "Na", "Ul", "Fen", "Ira", "Cho",
        "Hal", "Ze",
    ];
    const MIDDLE: [&str; 12] = [
        "ra", "li", "no", "ve", "su", "dri", "ma", "the", "ko", "ri", "la", "mo",
    ];
    const END: [&str; 12] = [
        "n", "th", "s", "dor", "ria", "x", "lle", "m", "sk", "ne", "ros", "ta",
    ];
    let mut dice = Dice::new(seed, Stream::Name);
    let start = dice.pick(&START);
    let long = dice.below(2) == 1;
    let middle = dice.pick(&MIDDLE);
    let second = if long { dice.pick(&MIDDLE) } else { "" };
    [start, middle, second, dice.pick(&END)]
}

fn moons(seed: Seed) -> Vec<Moon> {
    let mut dice = Dice::new(seed, Stream::Moons);
    let mut distance = 1.7;
    (0..dice.below(4))
        .map(|_| {
            distance += dice.between(0.25, 0.6);
            Moon {
                radius: dice.between(0.05, 0.16),
                distance,
                phase: dice.between(0.0, std::f32::consts::TAU),
                tilt: dice.between(-0.3, 0.3),
            }
        })
        .collect()
}

fn story(seed: Seed, name: &str) -> String {
    let mut dice = Dice::new(seed, Stream::Story);
    let quality = dice.pick(&[
        "quietly famous",
        "best avoided",
        "often misspelled",
        "mostly remembered",
        "envied",
        "politely ignored",
    ]);
    let reason = dice.pick(&[
        "its singing glaciers",
        "tea that predicts the weather",
        "a lighthouse with no sea",
        "its competitive librarians",
        "soup of legal significance",
        "migrating furniture",
        "its unusually honest pilots",
        "clocks that disagree on principle",
    ]);
    let warning = dice.pick(&[
        "Visitors should not feed the elevators.",
        "Docking fees are paid in riddles.",
        "The locals wave with both hands; do the same.",
        "Maps are sold by weight.",
        "Bring your own horizon.",
        "The moonrise is by appointment only.",
        "Never compliment the bridge.",
    ]);
    format!("{name} is {quality} for {reason}. {warning}")
}
