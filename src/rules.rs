use crate::cards::{ACE, BIG_JOKER, Cards, DECK, RANKS, SMALL_JOKER};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Single,
    Pair,
    Triple,
    TripleSingle,
    TriplePair,
    Straight,
    PairRun,
    TripleRun,
    AirplaneSingles,
    AirplanePairs,
    FourSingles,
    FourPairs,
    Bomb,
    Rocket,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Combo {
    pub kind: Kind,
    pub high: usize,
    pub span: usize,
}

impl Combo {
    pub fn explosive(self) -> bool {
        matches!(self.kind, Kind::Bomb | Kind::Rocket)
    }

    pub fn beats(self, target: Self) -> bool {
        match (self.kind, target.kind) {
            (_, Kind::Rocket) => false,
            (Kind::Rocket, _) => true,
            (Kind::Bomb, Kind::Bomb) => self.high > target.high,
            (Kind::Bomb, _) => true,
            (_, Kind::Bomb) => false,
            _ => self.kind == target.kind && self.span == target.span && self.high > target.high,
        }
    }
}

pub fn classify(cards: Cards) -> Option<Combo> {
    use Kind::*;
    if !DECK.contains(cards) {
        return None;
    }
    let total = cards.len();
    let ranks: Vec<_> = (0..RANKS.len()).filter(|&rank| cards.0[rank] > 0).collect();
    let &high = ranks.last()?;
    let combo = |kind, high, span| Some(Combo { kind, high, span });

    if ranks.len() == 1 {
        let kind = match total {
            1 => Single,
            2 => Pair,
            3 => Triple,
            4 => Bomb,
            _ => return None,
        };
        return combo(kind, high, 1);
    }
    let both_jokers = cards.0[SMALL_JOKER] > 0 && cards.0[BIG_JOKER] > 0;
    if total == 2 && both_jokers {
        return combo(Rocket, high, 1);
    }

    if high <= ACE && ranks.len() == high - ranks[0] + 1 {
        for (copies, minimum, kind) in [(1, 5, Straight), (2, 3, PairRun), (3, 2, TripleRun)] {
            if ranks.len() >= minimum && ranks.iter().all(|&rank| cards.0[rank] == copies) {
                return combo(kind, high, ranks.len());
            }
        }
    }
    if total == 4 || total == 5 {
        let core = ranks.iter().copied().find(|&rank| cards.0[rank] == 3);
        if let Some(core) = core {
            if total == 4 {
                return combo(TripleSingle, core, 1);
            }
            if ranks.len() == 2 {
                return combo(TriplePair, core, 1);
            }
        }
    }
    if ranks.len() == 3
        && !both_jokers
        && let Some(core) = ranks.iter().copied().find(|&rank| cards.0[rank] == 4)
    {
        if total == 6 {
            return combo(FourSingles, core, 1);
        }
        if total == 8 && ranks.iter().all(|&rank| rank == core || cards.0[rank] == 2) {
            return combo(FourPairs, core, 1);
        }
    }
    for (group_size, kind) in [(4, AirplaneSingles), (5, AirplanePairs)] {
        if !total.is_multiple_of(group_size) || total / group_size < 2 {
            continue;
        }
        if kind == AirplaneSingles && both_jokers {
            continue;
        }
        let span = total / group_size;
        if span > ACE + 1 {
            continue;
        }
        for high in ((span - 1)..=ACE).rev() {
            let low = high + 1 - span;
            if !cards.0[low..=high].iter().all(|&count| count == 3) {
                continue;
            }
            let valid_wings = kind == AirplaneSingles
                || ranks
                    .iter()
                    .all(|&rank| (low..=high).contains(&rank) || cards.0[rank] == 2);
            if valid_wings {
                return combo(kind, high, span);
            }
        }
    }
    None
}

#[derive(Clone, Copy, Debug)]
pub struct Play {
    pub cards: Cards,
    pub combo: Combo,
}

pub fn legal_plays(hand: Cards, target: Option<Combo>) -> Vec<Play> {
    let mut candidates = Vec::new();
    let mut add = |cards| {
        if let Some(combo) = classify(cards)
            && target.is_none_or(|target| combo.beats(target))
        {
            candidates.push(Play { cards, combo });
        }
    };

    for (rank, available) in hand.0.into_iter().enumerate() {
        for copies in 1..=available {
            let mut core = Cards::default();
            core.0[rank] = copies;
            add(core);
            let mut wings = hand;
            wings.0[rank] = 0;
            match copies {
                3 => {
                    attach(wings, core, 1, 1, 1, 0, &mut add);
                    attach(wings, core, 1, 2, 1, 0, &mut add);
                }
                4 => {
                    attach(wings, core, 2, 1, 1, 0, &mut add);
                    attach(wings, core, 2, 2, 1, 0, &mut add);
                }
                _ => {}
            }
        }
    }

    let mut rocket = Cards::default();
    rocket.0[SMALL_JOKER] = 1;
    rocket.0[BIG_JOKER] = 1;
    if hand.contains(rocket) {
        add(rocket);
    }

    for (copies, minimum) in [(1, 5), (2, 3), (3, 2)] {
        for low in 0..=ACE {
            let mut core = Cards::default();
            let mut wings = hand;
            for high in low..=ACE {
                if hand.0[high] < copies {
                    break;
                }
                core.0[high] = copies;
                wings.0[high] = 0;
                let span = high + 1 - low;
                if span >= minimum {
                    add(core);
                    if copies == 3 {
                        attach(wings, core, span, 1, 4, 0, &mut add);
                        attach(wings, core, span, 2, 1, 0, &mut add);
                    }
                }
            }
        }
    }
    candidates.sort_unstable_by_key(|play| play.cards);
    candidates.dedup_by_key(|play| play.cards);
    candidates
}

// A wing unit is either one card or one pair. Repeated singleton ranks are
// allowed only on airplanes, while pairs always use distinct ranks.
fn attach(
    available: Cards,
    core: Cards,
    units: usize,
    copies: u8,
    max_units_per_rank: u8,
    first_rank: usize,
    add: &mut impl FnMut(Cards),
) {
    if units == 0 {
        add(core);
        return;
    }
    for rank in first_rank..RANKS.len() {
        let max = (available.0[rank] / copies).min(max_units_per_rank);
        for used in 1..=usize::from(max).min(units) {
            let mut cards = core;
            cards.0[rank] = used as u8 * copies;
            attach(
                available,
                cards,
                units - used,
                copies,
                max_units_per_rank,
                rank + 1,
                add,
            );
        }
    }
}
