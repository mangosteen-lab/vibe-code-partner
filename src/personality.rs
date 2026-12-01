//! Play styles. A style changes how an AI player settles close calls in card
//! play and whether it shows strong hands. It never overrides a clear
//! decision: in card play it only reorders moves the AI rates nearly equal,
//! so each style keeps the AI's skill. Each persona in the roster has one.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum Style {
    #[default]
    Balanced,
    /// Shows strong hands, and in close calls plays bombs and beats rather
    /// than passes.
    Radical,
    /// In close calls keeps its bombs.
    Conservative,
}

impl Style {
    /// Whether this style shows a strong landlord hand (明牌) for x2.
    pub fn shows_strong_hands(self) -> bool {
        self == Self::Radical
    }
}
