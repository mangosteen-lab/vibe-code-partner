use rand::Rng;
use serde::{Deserialize, Serialize};

use crate::{
    cards::{Cards, DECK, deal},
    rules::{Combo, classify},
    scoring::{BASES, CAPS, Doubles, SHOW_FACTORS, Settlement, default_base, default_show, settle},
};

pub const HUMAN: usize = 0;
pub const SEATS: usize = 3;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum Action {
    #[default]
    None,
    Bid(u8),
    Grab,
    Pass,
    Play(Cards),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Phase {
    Bidding,
    /// After the bids, the others may grab (抢地主) the landlord seat, each grab x2.
    Grabbing,
    Playing,
    Finished(Settlement),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Target {
    pub seat: usize,
    pub cards: Cards,
}

impl Target {
    pub fn combo(self) -> Combo {
        classify(self.cards).expect("a target is a validated play")
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Game {
    round: u64,
    scores: [i64; SEATS],
    hands: [Cards; SEATS],
    bottom: Cards,
    played: Cards,
    phase: Phase,
    starter: usize,
    turn: usize,
    high_bid: u8,
    bidder: Option<usize>,
    landlord: Option<usize>,
    passes: u8,
    target: Option<Target>,
    last: [Action; SEATS],
    plays: [u8; SEATS],
    explosive_plays: u8,
    #[serde(default = "default_base")]
    base: u32,
    /// The play the winning play beat, if it was not a lead.
    #[serde(default)]
    beaten: Option<Target>,
    /// Multiplier cap (封顶); 0 is no cap.
    #[serde(default)]
    cap: u32,
    /// Number of grabs (抢地主).
    #[serde(default)]
    grabs: u8,
    /// The winning bidder, who may grab back after being grabbed from.
    #[serde(default)]
    caller: Option<usize>,
    /// Grab decisions made so far.
    #[serde(default)]
    grab_step: u8,
    /// Show-card (明牌) factor: 1, or 6/3/2 by when the cards were shown.
    #[serde(default = "default_show")]
    show: u8,
    #[serde(default)]
    shown_by: Option<usize>,
    /// Every card-play turn in order from L's first, a pass being empty.
    /// The seat of entry i is L + i. Older saves may start a round without it.
    #[serde(default)]
    history: Vec<Cards>,
    /// The hands as dealt, for exporting a finished session. Empty in older saves.
    #[serde(default)]
    dealt: [Cards; SEATS],
    /// Every bid and grab decision in order.
    #[serde(default)]
    auction: Vec<(usize, Action)>,
}

pub struct PlayerView {
    pub seat: usize,
    pub hand: Cards,
    pub counts: [usize; SEATS],
    pub landlord: Option<usize>,
    pub high_bid: u8,
    pub bidder: Option<usize>,
    pub revealed_bottom: Option<Cards>,
    pub target: Option<Target>,
    pub played: Cards,
    /// A hand shown to everyone (明牌), with its seat.
    pub shown: Option<(usize, Cards)>,
    /// Every card-play turn in order from L's first, a pass being empty.
    pub history: Vec<Cards>,
}

impl Game {
    pub fn new(rng: &mut impl Rng) -> Self {
        let starter = rng.gen_range(0..SEATS);
        Self::deal(1, [0; SEATS], starter, 1, 0, rng)
    }

    fn deal(
        round: u64,
        scores: [i64; SEATS],
        starter: usize,
        base: u32,
        cap: u32,
        rng: &mut impl Rng,
    ) -> Self {
        let (hands, bottom) = deal(rng);
        Self {
            round,
            scores,
            hands,
            bottom,
            played: Cards::default(),
            phase: Phase::Bidding,
            starter,
            turn: starter,
            high_bid: 0,
            bidder: None,
            landlord: None,
            passes: 0,
            target: None,
            last: [Action::None; SEATS],
            plays: [0; SEATS],
            explosive_plays: 0,
            base,
            beaten: None,
            cap,
            grabs: 0,
            caller: None,
            grab_step: 0,
            show: 1,
            shown_by: None,
            history: Vec::new(),
            dealt: hands,
            auction: Vec::new(),
        }
    }

    /// Whether no one has bid yet in this deal.
    pub fn untouched(&self) -> bool {
        self.phase == Phase::Bidding && self.auction.is_empty()
    }

    /// Starts a new day's score for ME. Only before anyone has bid.
    pub(crate) fn start_day(&mut self, score: i64) -> Result<(), &'static str> {
        self.set_seat_score(HUMAN, score)
    }

    /// Sets one seat's score, for a new day or a newly seated player. Only
    /// before anyone has bid.
    pub(crate) fn set_seat_score(&mut self, seat: usize, score: i64) -> Result<(), &'static str> {
        if !self.untouched() || seat >= SEATS {
            return Err("Round in progress");
        }
        self.scores[seat] = score;
        Ok(())
    }

    pub fn starter(&self) -> usize {
        self.starter
    }

    /// The hands as dealt, if this save recorded them.
    pub fn dealt(&self) -> Option<[Cards; SEATS]> {
        (self.dealt != [Cards::default(); SEATS]).then_some(self.dealt)
    }

    pub fn auction(&self) -> &[(usize, Action)] {
        &self.auction
    }

    /// Every card-play turn from L's first; a pass is empty.
    pub fn history(&self) -> &[Cards] {
        &self.history
    }

    /// Replays the session from the deal and returns what the acting player
    /// saw before each card-play turn in `history`.
    pub fn replay_views(&self) -> Option<Vec<PlayerView>> {
        let dealt = self.dealt()?;
        let mut game = self.clone();
        game.scores = [0; SEATS];
        game.hands = dealt;
        game.played = Cards::default();
        game.phase = Phase::Bidding;
        game.turn = self.starter;
        game.high_bid = 0;
        game.bidder = None;
        game.landlord = None;
        game.passes = 0;
        game.target = None;
        game.last = [Action::None; SEATS];
        game.plays = [0; SEATS];
        game.explosive_plays = 0;
        game.beaten = None;
        game.grabs = 0;
        game.caller = None;
        game.grab_step = 0;
        game.history.clear();
        game.auction.clear();
        // A recorded auction never throws the hand in, so no redeal draws from this.
        let mut rng = rand::rngs::mock::StepRng::new(0, 1);
        for &(seat, action) in &self.auction {
            match (game.phase, action) {
                (Phase::Bidding, Action::Bid(bid)) => game.bid(seat, bid, &mut rng).ok()?,
                (Phase::Bidding, Action::Pass) => game.bid(seat, 0, &mut rng).ok()?,
                (Phase::Grabbing, Action::Grab) => game.grab(seat, true).ok()?,
                (Phase::Grabbing, Action::Pass) => game.grab(seat, false).ok()?,
                _ => return None,
            }
        }
        let mut views = Vec::with_capacity(self.history.len());
        for &cards in &self.history {
            let seat = game.turn;
            views.push(game.view(seat));
            if cards.is_empty() {
                game.pass(seat).ok()?;
            } else {
                game.play(seat, cards).ok()?;
            }
        }
        Some(views)
    }

    fn before_play(&self) -> bool {
        matches!(self.phase, Phase::Bidding | Phase::Grabbing)
    }

    pub fn cap(&self) -> u32 {
        self.cap
    }

    /// Changes the multiplier cap. Allowed only before the cards are played.
    pub fn set_cap(&mut self, cap: u32) -> Result<(), &'static str> {
        if !self.before_play() {
            return Err("Round in progress");
        }
        if !CAPS.contains(&cap) {
            return Err("Action unavailable");
        }
        self.cap = cap;
        Ok(())
    }

    pub fn grabs(&self) -> u8 {
        self.grabs
    }

    /// The show-card factor (1 when no one showed) and who showed.
    pub fn shown(&self) -> (u8, Option<usize>) {
        (self.show, self.shown_by)
    }

    pub fn doubles(&self) -> Doubles {
        Doubles {
            grabs: self.grabs,
            show: self.show,
            bombs: self.explosive_plays,
            cap: self.cap,
        }
    }

    /// Show cards (明牌): x3 during the auction, x2 after it but before the
    /// first play. Showing before the deal (x6) is `next_round_showing`.
    pub fn show(&mut self, seat: usize) -> Result<(), &'static str> {
        if seat >= SEATS || self.shown_by.is_some() {
            return Err("Already shown");
        }
        let factor = match self.phase {
            Phase::Bidding | Phase::Grabbing => 3,
            Phase::Playing if self.plays == [0; SEATS] => 2,
            _ => return Err("Too late to show"),
        };
        self.show = factor;
        self.shown_by = Some(seat);
        Ok(())
    }

    pub fn base(&self) -> u32 {
        self.base
    }

    /// Changes the stake base. Allowed only before the cards are played.
    pub fn set_base(&mut self, base: u32) -> Result<(), &'static str> {
        if !self.before_play() {
            return Err("Round in progress");
        }
        if !BASES.contains(&base) {
            return Err("Action unavailable");
        }
        self.base = base;
        Ok(())
    }

    /// The winning play and the play it beat, once the round is finished.
    pub fn final_play(&self) -> Option<(Target, Option<Target>)> {
        match self.phase {
            Phase::Finished(_) => self.target.map(|target| (target, self.beaten)),
            _ => None,
        }
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }
    pub fn turn(&self) -> usize {
        self.turn
    }
    pub fn round(&self) -> u64 {
        self.round
    }
    pub fn scores(&self) -> [i64; SEATS] {
        self.scores
    }
    pub fn landlord(&self) -> Option<usize> {
        self.landlord
    }
    pub fn bid_value(&self) -> u8 {
        self.high_bid
    }
    pub fn target(&self) -> Option<Target> {
        self.target
    }
    pub fn last(&self) -> [Action; SEATS] {
        self.last
    }
    pub fn hand(&self, seat: usize) -> Cards {
        self.hands[seat]
    }
    pub fn revealed_bottom(&self) -> Option<Cards> {
        self.landlord.map(|_| self.bottom)
    }
    pub fn remaining_hands(&self) -> Option<[Cards; SEATS]> {
        matches!(self.phase, Phase::Finished(_)).then_some(self.hands)
    }
    /// Every card played so far this session.
    pub fn played(&self) -> Cards {
        self.played
    }
    /// The cards `seat` cannot see: not in its hand and not played yet.
    pub fn unseen(&self, seat: usize) -> Cards {
        let mut unseen = DECK;
        unseen.take(self.played);
        unseen.take(self.hands[seat]);
        unseen
    }
    pub fn counts(&self) -> [usize; SEATS] {
        self.hands.map(Cards::len)
    }
    pub fn multiplier(&self) -> u32 {
        match self.phase {
            Phase::Finished(result) => result.multiplier,
            _ => self.doubles().multiplier(false),
        }
    }

    pub fn view(&self, seat: usize) -> PlayerView {
        PlayerView {
            seat,
            hand: self.hands[seat],
            counts: self.counts(),
            landlord: self.landlord,
            high_bid: self.high_bid,
            bidder: self.bidder,
            revealed_bottom: self.revealed_bottom(),
            target: self.target,
            played: self.played,
            shown: self.shown_by.map(|shown| (shown, self.hands[shown])),
            history: self.history.clone(),
        }
    }

    pub fn bid(&mut self, seat: usize, bid: u8, rng: &mut impl Rng) -> Result<(), &'static str> {
        if self.phase != Phase::Bidding || self.turn != seat {
            return Err("Cannot bid now");
        }
        if bid > 3 || (bid != 0 && bid <= self.high_bid) {
            return Err("Bid must be higher");
        }
        self.auction.push((
            seat,
            if bid == 0 {
                Action::Pass
            } else {
                Action::Bid(bid)
            },
        ));
        if bid == 0 {
            self.last[seat] = Action::Pass;
            self.passes += 1;
            if self.high_bid == 0 && self.passes == 3 {
                let (show, shown_by) = (self.show, self.shown_by);
                *self = Self::deal(
                    self.round,
                    self.scores,
                    next(self.starter),
                    self.base,
                    self.cap,
                    rng,
                );
                // Showing before the deal carries over; showing a hand that was
                // thrown in does not.
                if show == 6 {
                    (self.show, self.shown_by) = (show, shown_by);
                }
                return Ok(());
            }
        } else {
            self.last[seat] = Action::Bid(bid);
            self.high_bid = bid;
            self.bidder = Some(seat);
            self.passes = 0;
        }

        if let Some(caller) = self.bidder
            && (bid == 3 || self.passes == 2)
        {
            self.phase = Phase::Grabbing;
            self.caller = Some(caller);
            self.grab_step = 0;
            self.turn = next(caller);
            self.passes = 0;
            self.last = [Action::None; SEATS];
            return Ok(());
        }
        self.turn = next(seat);
        Ok(())
    }

    /// Grab (抢地主) or decline. The two other players decide in turn; if
    /// either grabbed, the original caller may grab back. Each grab is x2.
    pub fn grab(&mut self, seat: usize, take: bool) -> Result<(), &'static str> {
        if self.phase != Phase::Grabbing || self.turn != seat {
            return Err("Cannot grab now");
        }
        let caller = self.caller.expect("grabbing has a caller");
        self.auction
            .push((seat, if take { Action::Grab } else { Action::Pass }));
        if take {
            self.grabs += 1;
            self.bidder = Some(seat);
            self.last[seat] = Action::Grab;
        } else {
            self.last[seat] = Action::Pass;
        }
        self.grab_step += 1;
        match self.grab_step {
            1 => self.turn = next(next(caller)),
            2 if self.grabs > 0 => self.turn = caller,
            _ => {
                let landlord = self.bidder.expect("grabbing has a bidder");
                self.landlord = Some(landlord);
                self.hands[landlord].add(self.bottom);
                self.phase = Phase::Playing;
                self.turn = landlord;
                self.last = [Action::None; SEATS];
            }
        }
        Ok(())
    }

    pub fn play(&mut self, seat: usize, cards: Cards) -> Result<(), &'static str> {
        if self.phase != Phase::Playing || self.turn != seat {
            return Err("Not your turn");
        }
        if cards.is_empty() {
            return Err("Select cards");
        }
        if !self.hands[seat].contains(cards) {
            return Err("Cards unavailable");
        }
        let combo = classify(cards).ok_or("Invalid combination")?;
        if self
            .target
            .is_some_and(|target| !combo.beats(target.combo()))
        {
            return Err("Does not beat target");
        }

        let winning = cards == self.hands[seat];
        let explosive_plays = self.explosive_plays + u8::from(combo.explosive());
        let mut plays = self.plays;
        plays[seat] += 1;
        if winning {
            let result = settle(
                self.landlord.expect("play requires a landlord"),
                seat,
                self.high_bid,
                self.base,
                Doubles {
                    bombs: explosive_plays,
                    ..self.doubles()
                },
                plays,
            );
            self.beaten = self.target;
            let mut scores = self.scores;
            for (score, delta) in scores.iter_mut().zip(result.delta) {
                *score = score.checked_add(delta).ok_or("Score limit reached")?;
            }
            self.scores = scores;
            self.phase = Phase::Finished(result);
        } else {
            self.turn = next(seat);
        }

        self.hands[seat].take(cards);
        self.played.add(cards);
        self.plays = plays;
        self.explosive_plays = explosive_plays;
        self.passes = 0;
        self.last[seat] = Action::Play(cards);
        self.target = Some(Target { seat, cards });
        self.history.push(cards);
        Ok(())
    }

    pub fn pass(&mut self, seat: usize) -> Result<(), &'static str> {
        if self.phase != Phase::Playing || self.turn != seat {
            return Err("Not your turn");
        }
        let target = self.target.ok_or("Must lead a play")?;
        self.last[seat] = Action::Pass;
        self.history.push(Cards::default());
        self.passes += 1;
        if self.passes == 2 {
            self.turn = target.seat;
            self.target = None;
            self.passes = 0;
            self.last = [Action::None; SEATS];
        } else {
            self.turn = next(seat);
        }
        Ok(())
    }

    pub fn next_round(&mut self, rng: &mut impl Rng) -> Result<(), &'static str> {
        if !matches!(self.phase, Phase::Finished(_)) {
            return Err("Round in progress");
        }
        let round = self.round.checked_add(1).ok_or("Round limit reached")?;
        *self = Self::deal(
            round,
            self.scores,
            next(self.starter),
            self.base,
            self.cap,
            rng,
        );
        Ok(())
    }

    /// Starts the next round with `seat` showing cards before the deal (x6).
    pub fn next_round_showing(
        &mut self,
        seat: usize,
        rng: &mut impl Rng,
    ) -> Result<(), &'static str> {
        if seat >= SEATS {
            return Err("Action unavailable");
        }
        self.next_round(rng)?;
        self.show = 6;
        self.shown_by = Some(seat);
        Ok(())
    }

    fn dealt_valid(&self) -> bool {
        if self.dealt().is_none() {
            return true;
        }
        let mut all = self.bottom;
        for hand in self.dealt {
            if hand.len() != 17 {
                return false;
            }
            all.add(hand);
        }
        all == DECK
    }

    pub(crate) fn valid(&self) -> bool {
        let valid_seat = |seat: usize| seat < SEATS;
        if self.round == 0
            || !valid_seat(self.starter)
            || !valid_seat(self.turn)
            || !self.bidder.is_none_or(valid_seat)
            || !self.landlord.is_none_or(valid_seat)
            || self.high_bid > 3
            || (self.high_bid == 0) != self.bidder.is_none()
            || self.bottom.len() != 3
            || !DECK.contains(self.bottom)
            || !DECK.contains(self.played)
            || self.explosive_plays > 14
            || !BASES.contains(&self.base)
            || !CAPS.contains(&self.cap)
            || !SHOW_FACTORS.contains(&self.show)
            || (self.show == 1) != self.shown_by.is_none()
            || !self.shown_by.is_none_or(valid_seat)
            || !self.caller.is_none_or(valid_seat)
            || self.grabs > 3
            || self.grab_step > 3
            || !self.dealt_valid()
            || !self.auction.iter().all(|&(seat, action)| {
                valid_seat(seat)
                    && matches!(action, Action::Bid(1..=3) | Action::Pass | Action::Grab)
            })
            || self.grabs > self.grab_step
            || !self
                .beaten
                .is_none_or(|target| valid_seat(target.seat) && classify(target.cards).is_some())
            || !self.hands.iter().all(|&hand| DECK.contains(hand))
        {
            return false;
        }
        let mut remaining = DECK;
        let reserve = if self.before_play() {
            self.bottom
        } else {
            self.played
        };
        remaining.take(reserve);
        for &hand in &self.hands {
            if !remaining.contains(hand) {
                return false;
            }
            remaining.take(hand);
        }
        if !remaining.is_empty() {
            return false;
        }
        if self.before_play() {
            let grabbing = self.phase == Phase::Grabbing;
            let bids_valid = if grabbing {
                self.high_bid > 0 && self.caller.is_some() && self.passes == 0 && self.grab_step < 3
            } else {
                self.high_bid < 3
                    && self.caller.is_none()
                    && self.grabs == 0
                    && self.grab_step == 0
                    && self.passes <= if self.high_bid == 0 { 2 } else { 1 }
            };
            return bids_valid
                && self.landlord.is_none()
                && self.target.is_none()
                && self.played.is_empty()
                && self.history.is_empty()
                && self.plays == [0; SEATS]
                && self.explosive_plays == 0
                && self.counts() == [17; SEATS]
                && self.last.iter().all(|action| match action {
                    Action::Bid(bid) => !grabbing && (1..=self.high_bid).contains(bid),
                    Action::Grab => grabbing,
                    Action::Play(_) => false,
                    _ => true,
                });
        }

        let Some(landlord) = self.landlord else {
            return false;
        };
        if !self.history.is_empty() {
            let mut replay = [Cards::default(); SEATS];
            for (index, &cards) in self.history.iter().enumerate() {
                if !cards.is_empty() && classify(cards).is_none() {
                    return false;
                }
                replay[(landlord + index) % SEATS].add(cards);
            }
            let mut total = Cards::default();
            for (seat, cards) in replay.into_iter().enumerate() {
                if usize::from(self.plays[seat]) > cards.len() {
                    return false;
                }
                total.add(cards);
            }
            if total != self.played {
                return false;
            }
        }
        if self.bidder != Some(landlord)
            || self.passes > 1
            || !self.last.iter().all(|action| match *action {
                Action::Play(cards) => self.played.contains(cards) && classify(cards).is_some(),
                Action::Bid(_) | Action::Grab => false,
                _ => true,
            })
        {
            return false;
        }
        for (seat, count) in self.counts().into_iter().enumerate() {
            let dealt = if seat == landlord { 20 } else { 17 };
            if count > dealt || usize::from(self.plays[seat]) > dealt - count {
                return false;
            }
        }
        if let Some(target) = self.target {
            if !valid_seat(target.seat) || self.last[target.seat] != Action::Play(target.cards) {
                return false;
            }
        } else if self.passes != 0 || self.last != [Action::None; SEATS] {
            return false;
        }

        match self.phase {
            Phase::Playing => self.counts().iter().all(|&count| count > 0),
            Phase::Finished(result) => {
                valid_seat(result.winner)
                    && self.hands[result.winner].is_empty()
                    && self
                        .target
                        .is_some_and(|target| target.seat == result.winner)
                    && self.turn == result.winner
                    && result
                        == settle(
                            landlord,
                            result.winner,
                            self.high_bid,
                            self.base,
                            self.doubles(),
                            self.plays,
                        )
            }
            Phase::Bidding | Phase::Grabbing => false,
        }
    }
}

pub fn next(seat: usize) -> usize {
    (seat + 1) % SEATS
}
