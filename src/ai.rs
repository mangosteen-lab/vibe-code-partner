use std::cmp::Reverse;

use crate::{
    cards::{ACE, BIG_JOKER, Cards, DECK, SMALL_JOKER, TWO},
    game::{PlayerView, next},
    personality::Style,
    rules::{Combo, Kind, Play, legal_plays},
};

fn strength(hand: Cards) -> u8 {
    let mut strength =
        2 * hand.0[ACE] + 3 * hand.0[TWO] + 4 * hand.0[SMALL_JOKER] + 5 * hand.0[BIG_JOKER];
    strength += 6 * hand.0.iter().filter(|&&count| count == 4).count() as u8;
    strength += hand.0.iter().filter(|&&count| count == 3).count() as u8;
    if hand.0[SMALL_JOKER] == 1 && hand.0[BIG_JOKER] == 1 {
        strength += 3;
    }
    strength
}

pub fn bid(view: &PlayerView) -> u8 {
    bid_shifted(view, 0)
}

/// A bid where `shift` moves the strength needed for each level: negative
/// bids on weaker hands.
pub fn bid_shifted(view: &PlayerView, shift: i16) -> u8 {
    let desired = match i16::from(strength(view.hand)) - shift {
        ..=9 => 0,
        10..=14 => 1,
        15..=20 => 2,
        _ => 3,
    };
    if desired > view.high_bid { desired } else { 0 }
}

/// Grab (抢地主), or grab back, only with a hand strong enough to bid 2 or more.
pub fn grab(view: &PlayerView) -> bool {
    grab_shifted(view, 0)
}

pub fn grab_shifted(view: &PlayerView, shift: i16) -> bool {
    i16::from(strength(view.hand)) >= 15 + shift
}

/// Whether to show cards (明牌) as L before the first play, for x2: only
/// styles that show strong hands, and only with a very strong hand.
pub fn wants_show(view: &PlayerView, style: Style) -> bool {
    style.shows_strong_hands()
        && view.landlord == Some(view.seat)
        && view.shown.is_none()
        && view.played.is_empty()
        && strength(view.hand) >= SHOW_STRENGTH
}

/// Hand strength from which a Radical landlord shows cards.
pub const SHOW_STRENGTH: u8 = 24;

pub fn recommend(view: &PlayerView) -> Vec<Play> {
    recommend_styled(view, Style::Balanced)
}

/// What a bomb or rocket costs in the play ranking: bolder styles spend them
/// more readily.
fn bomb_cost(style: Style) -> i32 {
    match style {
        Style::Balanced => 52,
        Style::Radical => 30,
        Style::Conservative => 80,
    }
}

pub fn recommend_styled(view: &PlayerView, style: Style) -> Vec<Play> {
    let target = view.target.map(|target| target.combo());
    let mut continuations = legal_plays(view.hand, None);
    let mut candidates: Vec<_> = continuations
        .iter()
        .copied()
        .filter(|play| target.is_none_or(|target| play.combo.beats(target)))
        .collect();
    continuations.sort_unstable_by_key(|play| Reverse(play.cards.len()));

    let unseen = unseen_cards(view);
    let next_seat = next(view.seat);
    let next_is_partner = teammates(view, next_seat);
    let next_count = view.counts[next_seat];
    let enemy_min = (0..view.counts.len())
        .filter(|&seat| seat != view.seat && !teammates(view, seat))
        .map(|seat| view.counts[seat])
        .min()
        .unwrap_or(0);

    candidates.sort_by_cached_key(|play| {
        let mut left = view.hand;
        left.take(play.cards);
        let mut cost = -13 * play.cards.len() as i32;
        if left.is_empty() {
            cost -= 10_000;
        } else {
            cost += 14 * remaining_turns(left, &continuations);
        }
        cost += i32::try_from(play.combo.high).unwrap();
        cost += conservation_cost(view.hand, *play);
        cost += kicker_cost(*play);
        if play.combo.explosive() {
            cost += bomb_cost(style);
        }

        if let Some(target) = view.target {
            if !teammates(view, target.seat) && view.counts[target.seat] <= 2 {
                cost -= 5 * play.combo.high as i32;
            }
        } else if next_is_partner && next_count <= 2 && play.cards.len() == next_count {
            cost -= 40 - 2 * play.combo.high as i32;
        } else if !next_is_partner && next_count <= 2 && play.cards.len() == next_count {
            cost += 45 - 4 * play.combo.high as i32;
        }

        if enemy_min <= 2 && play.cards.len() > enemy_min {
            cost -= 15;
        }
        if is_top_basic(play.combo, unseen) && !left.is_empty() {
            if crate::rules::classify(left).is_some() {
                // An unbeatable play followed by one combo finishes the hand.
                cost -= 200;
            } else if view.target.is_none() {
                // Leading keeps the turn anyway, so an unbeatable card is
                // worth more held back to win a later lead.
                cost += 30;
            } else {
                cost -= 8;
            }
        }
        (cost, play.combo.high, play.cards)
    });
    candidates
}

pub fn choose(view: &PlayerView) -> Option<Play> {
    choose_styled(view, Style::Balanced)
}

pub fn choose_styled(view: &PlayerView, style: Style) -> Option<Play> {
    choose_from(view, recommend_styled(view, style), style)
}

/// A persona's play with the heuristic AI: `tempo` prefers the runner-up
/// when it plays more cards, `bluff` takes the runner-up outright.
pub fn choose_quirky(view: &PlayerView, style: Style, tempo: bool, bluff: bool) -> Option<Play> {
    let mut plays = recommend_styled(view, style);
    if plays.len() >= 2
        && (bluff || (tempo && plays[1].cards.len() > plays[0].cards.len()))
        && plays[0].cards != view.hand
    {
        plays.swap(0, 1);
    }
    choose_from(view, plays, style)
}

pub fn choose_relaxed(view: &PlayerView) -> Option<Play> {
    let mut plays = legal_plays(view.hand, view.target.map(|target| target.combo()));
    plays.sort_by_key(|play| {
        (
            play.cards != view.hand,
            play.combo.explosive(),
            Reverse(play.cards.len()),
            play.combo.high,
        )
    });
    choose_from(view, plays, Style::Balanced)
}

fn choose_from(view: &PlayerView, recommendations: Vec<Play>, style: Style) -> Option<Play> {
    let play = *recommendations.first()?;
    if play.cards == view.hand {
        return Some(play);
    }
    let Some(target) = view.target else {
        return Some(play);
    };
    if teammates(view, target.seat) {
        let following = next(view.seat);
        let count = view.counts[following];
        let unseen = unseen_cards(view);
        if !teammates(view, following) && can_finish_short(target.combo(), count, unseen) {
            return recommendations
                .into_iter()
                .find(|play| !can_finish_short(play.combo, count, unseen));
        }
        // When the landlord is down to one or two cards, take the lead with a
        // play it cannot answer, so this farmer can keep leading combos the
        // landlord cannot beat. A teammate about to go out is left alone.
        if let Some(landlord) = view.landlord {
            let left = view.counts[landlord];
            if left <= 2 && view.counts[target.seat] > 2 {
                return recommendations
                    .into_iter()
                    .find(|play| !play.combo.explosive() && !can_answer(play.combo, left, unseen));
            }
        }
        return None;
    }
    // Bombing an opponent far from going out is saved for later, unless the
    // style is bold; a cautious style saves it longer.
    let hold_above = match style {
        Style::Radical => usize::MAX,
        Style::Balanced => 5,
        Style::Conservative => 3,
    };
    if play.combo.explosive() && view.counts[target.seat] > hold_above {
        let mut left = view.hand;
        left.take(play.cards);
        if crate::rules::classify(left).is_none() {
            return recommendations
                .into_iter()
                .find(|play| !play.combo.explosive());
        }
    }
    Some(play)
}

fn teammates(view: &PlayerView, other: usize) -> bool {
    view.landlord
        .is_some_and(|landlord| view.seat != landlord && other != landlord)
}

fn unseen_cards(view: &PlayerView) -> Cards {
    let mut unseen = DECK;
    unseen.take(view.hand);
    unseen.take(view.played);
    if let Some((seat, hand)) = view.shown
        && seat != view.seat
    {
        unseen.take(hand);
    }
    unseen
}

fn can_finish_short(target: Combo, count: usize, unseen: Cards) -> bool {
    match count {
        1 => target.kind == Kind::Single && !is_top_basic(target, unseen),
        2 => {
            (target.kind == Kind::Pair && !is_top_basic(target, unseen))
                || (target.kind != Kind::Rocket
                    && unseen.0[SMALL_JOKER] == 1
                    && unseen.0[BIG_JOKER] == 1)
        }
        _ => false,
    }
}

/// Whether a player holding `count` (one or two) of the unseen cards could
/// beat `combo`. Unseen cards may sit with the teammate too, so this errs on
/// the side of caution.
fn can_answer(combo: Combo, count: usize, unseen: Cards) -> bool {
    let rocket = count >= 2 && unseen.0[SMALL_JOKER] == 1 && unseen.0[BIG_JOKER] == 1;
    let higher = |copies: u8| {
        unseen.0[(combo.high + 1)..]
            .iter()
            .any(|&have| have >= copies)
    };
    match combo.kind {
        Kind::Single => count >= 1 && higher(1),
        Kind::Pair => rocket || (count >= 2 && higher(2)),
        Kind::Rocket => false,
        _ => rocket,
    }
}

fn remaining_turns(mut cards: Cards, continuations: &[Play]) -> i32 {
    let mut turns = 0;
    while !cards.is_empty() {
        let play = continuations
            .iter()
            .find(|play| cards.contains(play.cards))
            .expect("every card is a legal single");
        cards.take(play.cards);
        turns += 1;
    }
    turns
}

fn is_top_basic(combo: Combo, unseen: Cards) -> bool {
    let copies = match combo.kind {
        Kind::Single => 1,
        Kind::Pair => 2,
        Kind::Triple => 3,
        Kind::Bomb => 4,
        Kind::Rocket => return true,
        _ => return false,
    };
    !unseen.0[(combo.high + 1)..]
        .iter()
        .any(|&count| count >= copies)
}

// Kickers are thrown away, so the cheapest ranks should go first and the
// control cards (A, 2 and jokers) should stay in hand.
fn kicker_cost(play: Play) -> i32 {
    let (low, high, copies) = match play.combo.kind {
        Kind::TripleSingle | Kind::TriplePair | Kind::AirplaneSingles | Kind::AirplanePairs => {
            (play.combo.high + 1 - play.combo.span, play.combo.high, 3)
        }
        Kind::FourSingles | Kind::FourPairs => (play.combo.high, play.combo.high, 4),
        _ => return 0,
    };
    let mut wings = play.cards;
    for rank in low..=high {
        wings.0[rank] -= copies.min(wings.0[rank]);
    }
    wings
        .ranks()
        .map(|rank| rank as i32 + if rank >= ACE { 10 } else { 0 })
        .sum()
}

fn conservation_cost(hand: Cards, play: Play) -> i32 {
    let split_groups = hand
        .0
        .into_iter()
        .zip(play.cards.0)
        .map(|(have, used)| {
            if used == 0 || used == have {
                0
            } else if have == 4 {
                26
            } else {
                4
            }
        })
        .sum::<i32>();
    let split_rocket = hand.0[SMALL_JOKER] == 1
        && hand.0[BIG_JOKER] == 1
        && play.cards.0[SMALL_JOKER] != play.cards.0[BIG_JOKER];
    split_groups + if split_rocket { 23 } else { 0 }
}
