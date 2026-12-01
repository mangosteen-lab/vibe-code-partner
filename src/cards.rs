use rand::{Rng, seq::SliceRandom};
use serde::{Deserialize, Serialize};

pub const RANKS: [char; 15] = [
    '3', '4', '5', '6', '7', '8', '9', 'T', 'J', 'Q', 'K', 'A', '2', 'N', 'M',
];
pub const ACE: usize = 11;
pub const TWO: usize = 12;
pub const SMALL_JOKER: usize = 13;
pub const BIG_JOKER: usize = 14;
pub const DECK: Cards = Cards([4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 1, 1]);

#[derive(
    Clone, Copy, Debug, Default, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize,
)]
pub struct Cards(pub [u8; RANKS.len()]);

impl Cards {
    pub fn len(self) -> usize {
        self.0.iter().map(|&count| usize::from(count)).sum()
    }

    pub fn is_empty(self) -> bool {
        self == Self::default()
    }

    pub fn contains(self, other: Self) -> bool {
        self.0.iter().zip(other.0).all(|(&have, take)| have >= take)
    }

    pub fn take(&mut self, other: Self) {
        for (have, take) in self.0.iter_mut().zip(other.0) {
            *have -= take;
        }
    }

    pub fn add(&mut self, other: Self) {
        for (have, add) in self.0.iter_mut().zip(other.0) {
            *have += add;
        }
    }

    pub fn ranks(self) -> impl Iterator<Item = usize> {
        self.0
            .into_iter()
            .enumerate()
            .flat_map(|(rank, count)| std::iter::repeat_n(rank, usize::from(count)))
    }

    pub fn display(self) -> String {
        let mut text = String::new();
        for rank in self.ranks() {
            if !text.is_empty() {
                text.push(',');
            }
            text.push(RANKS[rank]);
        }
        text
    }
}

pub fn rank_of(key: char) -> Option<usize> {
    RANKS
        .iter()
        .position(|&rank| rank == key.to_ascii_uppercase())
}

pub fn deal(rng: &mut impl Rng) -> ([Cards; 3], Cards) {
    let mut deck: Vec<_> = DECK.ranks().collect();
    deck.shuffle(rng);
    let mut hands = [Cards::default(); 3];
    let mut bottom = Cards::default();
    for (index, rank) in deck.into_iter().enumerate() {
        if index < 51 {
            hands[index % 3].0[rank] += 1;
        } else {
            bottom.0[rank] += 1;
        }
    }
    (hands, bottom)
}
