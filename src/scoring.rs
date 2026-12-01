use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Spring {
    Landlord,
    Farmers,
}

/// Stake bases: a base of 10 makes the three bids worth 10/20/30.
pub const BASES: [u32; 5] = [1, 10, 100, 1_000, 10_000];

/// Multiplier caps (封顶). Zero means no cap.
pub const CAPS: [u32; 5] = [0, 8, 16, 32, 64];

/// Show-card (明牌) factors: none, before the play, after the deal, before the deal.
pub const SHOW_FACTORS: [u8; 4] = [1, 2, 3, 6];

pub(crate) fn default_base() -> u32 {
    1
}

pub(crate) fn default_show() -> u8 {
    1
}

/// Everything that doubles the stake except spring, which is known only at the end.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Doubles {
    /// Grabs (抢地主), each x2.
    pub grabs: u8,
    /// Show cards (明牌): x6 before the deal, x3 after it, x2 before the first play.
    pub show: u8,
    /// Bombs and rockets, each x2.
    pub bombs: u8,
    /// Maximum multiplier, or 0 for no cap.
    pub cap: u32,
}

impl Default for Doubles {
    fn default() -> Self {
        Self {
            grabs: 0,
            show: 1,
            bombs: 0,
            cap: 0,
        }
    }
}

impl Doubles {
    /// The uncapped product of every factor.
    pub fn raw(self, spring: bool) -> u64 {
        u64::from(self.show) << (u32::from(self.grabs) + u32::from(self.bombs) + u32::from(spring))
    }

    pub fn multiplier(self, spring: bool) -> u32 {
        let raw = self.raw(spring);
        let capped = if self.cap == 0 {
            raw
        } else {
            raw.min(u64::from(self.cap))
        };
        u32::try_from(capped).unwrap_or(u32::MAX)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Settlement {
    pub winner: usize,
    pub spring: Option<Spring>,
    pub multiplier: u32,
    pub delta: [i64; 3],
    #[serde(default = "default_base")]
    pub base: u32,
}

pub fn settle(
    landlord: usize,
    winner: usize,
    bid: u8,
    base: u32,
    doubles: Doubles,
    plays: [u8; 3],
) -> Settlement {
    let landlord_won = winner == landlord;
    let spring = if landlord_won && (0..3).all(|seat| seat == landlord || plays[seat] == 0) {
        Some(Spring::Landlord)
    } else if !landlord_won && plays[landlord] == 1 {
        Some(Spring::Farmers)
    } else {
        None
    };
    let multiplier = doubles.multiplier(spring.is_some());
    let stake = i64::from(bid) * i64::from(base) * i64::from(multiplier);
    let farmer_delta = if landlord_won { -stake } else { stake };
    let mut delta = [farmer_delta; 3];
    delta[landlord] = -2 * farmer_delta;
    Settlement {
        winner,
        spring,
        multiplier,
        delta,
        base,
    }
}
