//! The built-in AI players. Each persona has a nickname, a description, an
//! initial score range and the mechanics that make it play its way. The
//! roster lives in `roster.json` so names and descriptions are easy to edit.

use std::sync::OnceLock;

use rand::Rng;
use serde::Deserialize;

use crate::personality::Style;

/// A quirk with a mechanical effect on play.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
pub enum Trait {
    /// Now and then takes its second choice among close calls.
    Bluff,
    /// In close calls, prefers playing more cards at once.
    Tempo,
    /// As a farmer, lets a teammate's play stand in close calls.
    Team,
    /// After losing a session, bids rashly and plays like the Standard AI.
    Tilt,
    /// Thinks long before each move (see `Persona::think`).
    Slow,
}

/// Which AI decides the persona's plays.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Engine {
    /// The heuristic AI.
    Standard,
    /// DouZero.
    Expert,
}

#[derive(Debug, Deserialize)]
pub struct Persona {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub known_for: Option<String>,
    #[serde(default)]
    pub bidding: Option<String>,
    pub play_style: String,
    #[serde(default)]
    pub key_trait: Option<String>,
    /// The range a fresh score is drawn from, inclusive.
    pub score: [i64; 2],
    /// Added to the hand strength needed to bid or grab; negative bids more.
    pub bid_shift: i16,
    pub style: Style,
    /// The fewest and most seconds the persona takes over a move, within
    /// 1 to 15. Without it, Tempo players are quick and Slow ones slow.
    #[serde(default)]
    pub think: Option<[u8; 2]>,
    pub traits: Vec<Trait>,
}

/// The score from which a persona plays with DouZero.
pub const EXPERT_FROM: i64 = 1000;

/// The shortest and longest an AI player thinks over a move, in seconds.
pub const MIN_THINK: u8 = 1;
pub const MAX_THINK: u8 = 15;

/// How often a bluffing persona takes its second choice.
pub const BLUFF_CHANCE: f64 = 0.15;

impl Persona {
    /// The skill comes with the tier: personas starting below 1000 use the
    /// heuristic AI, the rest DouZero.
    pub fn engine(&self) -> Engine {
        if self.score[0] >= EXPERT_FROM {
            Engine::Expert
        } else {
            Engine::Standard
        }
    }

    /// The persona's thinking time range in seconds, within 1 to 15.
    pub fn think_range(&self) -> (f64, f64) {
        let [low, high] = self.think.unwrap_or(if self.has(Trait::Slow) {
            [6, 15]
        } else if self.has(Trait::Tempo) {
            [1, 3]
        } else {
            [2, 7]
        });
        let low = f64::from(low.clamp(MIN_THINK, MAX_THINK));
        (low, f64::from(high.clamp(MIN_THINK, MAX_THINK)).max(low))
    }

    pub fn has(&self, quirk: Trait) -> bool {
        self.traits.contains(&quirk)
    }

    /// A fresh score from the persona's range.
    pub fn initial_score(&self, rng: &mut impl Rng) -> i64 {
        rng.gen_range(self.score[0]..=self.score[1])
    }
}

pub fn roster() -> &'static [Persona] {
    static ROSTER: OnceLock<Vec<Persona>> = OnceLock::new();
    ROSTER.get_or_init(|| {
        let roster: Vec<Persona> =
            serde_json::from_str(include_str!("roster.json")).expect("roster.json is valid");
        assert!(roster.len() >= 2, "the roster seats two AI players");
        roster
    })
}

pub fn find(id: &str) -> Option<&'static Persona> {
    roster().iter().find(|persona| persona.id == id)
}

/// How many days a score below zero bans a persona for.
pub fn ban_days(score: i64) -> Option<i64> {
    match score {
        ..-1_000_000 => Some(7),
        -1_000_000..-10_000 => Some(3),
        -10_000..0 => Some(1),
        _ => None,
    }
}

/// A local day (days since 1970-01-01) as YYYY-MM-DD.
pub fn date(day: i64) -> String {
    // Howard Hinnant's civil_from_days.
    let z = day + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}
