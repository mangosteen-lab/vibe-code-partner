use serde::{Deserialize, Serialize};

use crate::{
    game::{Game, HUMAN, Phase, SEATS},
    personality::Style,
    presentation,
    roster::{self, Persona},
    scoring::Settlement,
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum Level {
    #[default]
    Standard,
    Relaxed,
    /// DouZero's trained networks choose the plays.
    Expert,
}

impl Level {
    /// Settings cycle from the easiest to the hardest.
    /// The Level now only sets Tab suggestions, since each opponent's skill
    /// comes from its tier: it switches between Standard and Expert.
    pub fn next(self) -> Self {
        match self {
            Self::Standard => Self::Expert,
            Self::Expert | Self::Relaxed => Self::Standard,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum Appearance {
    #[default]
    Auto,
    Monochrome,
}

/// How long AI players take over their moves.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum Pace {
    /// Each player thinks for 1 to 15 seconds, as its character and the
    /// position suggest.
    #[default]
    Natural,
    /// AI players move at once.
    Quick,
}

/// The base each bid is multiplied by. Ten makes the bids worth 10/20/30.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum Stake {
    #[default]
    One,
    Ten,
    Hundred,
    Thousand,
    TenThousand,
}

impl Stake {
    pub fn base(self) -> u32 {
        match self {
            Self::One => 1,
            Self::Ten => 10,
            Self::Hundred => 100,
            Self::Thousand => 1_000,
            Self::TenThousand => 10_000,
        }
    }

    const ALL: [Self; 5] = [
        Self::One,
        Self::Ten,
        Self::Hundred,
        Self::Thousand,
        Self::TenThousand,
    ];

    /// The highest stake a score allows: 1 below 10, 10 from 10, 100 from
    /// 100, 1000 from 1000 and 10000 from 10000.
    pub fn max_for(score: i64) -> Self {
        Self::ALL
            .into_iter()
            .rev()
            .find(|stake| score >= i64::from(stake.base()))
            .unwrap_or(Self::One)
    }

    /// The next stake the score allows, wrapping back to 1.
    pub fn next_allowed(self, score: i64) -> Self {
        let next = match self {
            Self::One => Self::Ten,
            Self::Ten => Self::Hundred,
            Self::Hundred => Self::Thousand,
            Self::Thousand => Self::TenThousand,
            Self::TenThousand => Self::One,
        };
        if next.base() > Self::max_for(score).base() {
            Self::One
        } else {
            next
        }
    }

    /// The stake after this one, whatever the score: what the player is
    /// working towards.
    pub fn following(self) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|stake| stake.base() > self.base())
    }
}

/// The most the multipliers may reach (封顶).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum Cap {
    #[default]
    Off,
    X8,
    X16,
    X32,
    X64,
}

impl Cap {
    /// The cap value, or 0 for no cap.
    pub fn value(self) -> u32 {
        match self {
            Self::Off => 0,
            Self::X8 => 8,
            Self::X16 => 16,
            Self::X32 => 32,
            Self::X64 => 64,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::X8,
            Self::X8 => Self::X16,
            Self::X16 => Self::X32,
            Self::X32 => Self::X64,
            Self::X64 => Self::Off,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub level: Level,
    pub appearance: Appearance,
    pub stake: Stake,
    pub cap: Cap,
    /// Shows how many of each rank are still out: not in your hand and not
    /// played yet.
    pub card_counter: bool,
    pub pace: Pace,
}

/// A title earned from the cumulative score, from Lv1 to Lv8.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Title {
    pub level: u8,
    pub name: &'static str,
}

impl Title {
    pub fn for_score(score: i64) -> Self {
        let (level, name) = match score {
            i64::MIN..-1_000_000 => (1, "Bankrupt"),
            -1_000_000..-10_000 => (2, "Debtor"),
            -10_000..-100 => (3, "Tenant"),
            -100..0 => (4, "Apprentice"),
            0..=100 => (5, "Villager"),
            101..=10_000 => (6, "Squire"),
            10_001..=1_000_000 => (7, "Magnate"),
            _ => (8, "Tycoon"),
        };
        Self { level, name }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Completed {
    pub number: u64,
    pub landlord: usize,
    pub result: Settlement,
    pub score: i64,
    /// The local day it was played (days since 1970); 0 in older saves.
    #[serde(default)]
    pub day: i64,
}

impl Completed {
    pub fn delta(self) -> i64 {
        self.result.delta[HUMAN]
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Record {
    BestScore,
    LargestGain,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Improvement {
    pub record: Record,
    pub previous: i64,
    pub current: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Session {
    pub game: Game,
    #[serde(default)]
    pub settings: Settings,
    #[serde(default)]
    history: Vec<Completed>,
    /// Every persona's score, ban and last result.
    #[serde(default)]
    players: Vec<PlayerRecord>,
    /// The persona ids in P1 and P2.
    #[serde(default)]
    seats: [String; 2],
    /// The local day of the current scores; a new day resets them.
    #[serde(default)]
    day: Option<i64>,
    /// ME's nickname, when set.
    #[serde(default)]
    nickname: Option<String>,
}

/// The most characters a nickname may have.
pub const NICKNAME_MAX: usize = 14;

/// The nickname shown until the player sets one.
pub const DEFAULT_NICKNAME: &str = "Me";

/// Checks a nickname: 1 to 14 characters, no control characters, and no
/// spaces at either end.
pub fn check_nickname(name: &str) -> Result<&str, &'static str> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Nickname cannot be empty");
    }
    if name.chars().count() > NICKNAME_MAX {
        return Err("Nickname must be under 15 characters");
    }
    if name.chars().any(char::is_control) {
        return Err("Nickname cannot contain control characters");
    }
    Ok(name)
}

/// A persona's standing, kept from session to session.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PlayerRecord {
    pub id: String,
    pub score: i64,
    /// The local day the ban ends, when banned.
    #[serde(default)]
    pub banned_until: Option<i64>,
    /// Whether the persona lost its last session (for Tilt).
    #[serde(default)]
    pub lost_last: bool,
}

/// ME's score at the start of each day.
pub const DAILY_START: i64 = 100;

impl From<Game> for Session {
    fn from(game: Game) -> Self {
        let mut session = Self {
            game,
            settings: Settings::default(),
            history: Vec::new(),
            players: Vec::new(),
            seats: [String::new(), String::new()],
            day: None,
            nickname: None,
        };
        session.record_result();
        session
    }
}

impl Session {
    /// The persona in an AI seat. Until the roster is set up, P1 and P2
    /// are the first two personas.
    pub fn persona(&self, seat: usize) -> Option<&'static Persona> {
        (seat != HUMAN)
            .then(|| roster::find(&self.seats[seat - 1]).unwrap_or(&roster::roster()[seat - 1]))
    }

    /// Starts over as on a first launch today: a new deal, no history, a
    /// fresh roster and the day's starting score and stake. Preferences stay:
    /// the nickname, theme, hints and cap.
    pub fn reset(&mut self, today: i64, rng: &mut impl rand::Rng) {
        let settings = Settings {
            stake: Stake::One,
            ..self.settings
        };
        let nickname = self.nickname.take();
        *self = Session::from(Game::new(rng));
        self.settings = settings;
        self.nickname = nickname;
        self.refresh_day(today);
        self.refresh_players(today, rng);
        let _ = self.game.set_cap(self.settings.cap.value());
    }

    /// ME's nickname.
    pub fn nickname(&self) -> &str {
        self.nickname.as_deref().unwrap_or(DEFAULT_NICKNAME)
    }

    /// Sets ME's nickname after checking it.
    pub fn set_nickname(&mut self, name: &str) -> Result<(), &'static str> {
        self.nickname = Some(check_nickname(name)?.to_owned());
        Ok(())
    }

    /// The name shown for a seat: ME's nickname or the persona's name.
    pub fn name(&self, seat: usize) -> &str {
        match self.persona(seat) {
            Some(persona) => &persona.name,
            None => self.nickname(),
        }
    }

    /// The play style of a seat; ME is Balanced.
    pub fn style(&self, seat: usize) -> Style {
        self.persona(seat)
            .map_or(Style::Balanced, |persona| persona.style)
    }

    /// Every persona's standing: score, ban and last result.
    pub fn players(&self) -> &[PlayerRecord] {
        &self.players
    }

    pub fn player(&self, id: &str) -> Option<&PlayerRecord> {
        self.players.iter().find(|player| player.id == id)
    }

    /// Whether a persona can play today.
    pub fn available(&self, id: &str, today: i64) -> bool {
        self.player(id)
            .is_none_or(|player| player.banned_until.is_none_or(|until| until <= today))
    }

    /// Brings the roster up to date: adds new personas with a fresh score,
    /// brings back players whose ban is over with a fresh score, and seats
    /// a random available player wherever a seat is empty or banned.
    /// Returns what changed, for the message line.
    pub fn refresh_players(&mut self, today: i64, rng: &mut impl rand::Rng) -> Vec<String> {
        let mut notes = Vec::new();
        for persona in roster::roster() {
            if self.player(&persona.id).is_none() {
                self.players.push(PlayerRecord {
                    id: persona.id.clone(),
                    score: persona.initial_score(rng),
                    banned_until: None,
                    lost_last: false,
                });
            }
        }
        for player in &mut self.players {
            if player.banned_until.is_some_and(|until| until <= today) {
                let Some(persona) = roster::find(&player.id) else {
                    continue;
                };
                player.banned_until = None;
                player.lost_last = false;
                player.score = persona.initial_score(rng);
                notes.push(format!(
                    "{} is back with {}",
                    persona.name,
                    presentation::number(player.score)
                ));
            }
        }
        for index in 0..2 {
            let id = self.seats[index].clone();
            let other = self.seats[1 - index].clone();
            let valid = roster::find(&id).is_some() && self.available(&id, today) && id != other;
            if valid {
                continue;
            }
            let choices: Vec<&'static Persona> = roster::roster()
                .iter()
                .filter(|p| p.id != other && p.id != id && self.available(&p.id, today))
                .collect();
            let Some(&new) = choices.get(rng.gen_range(0..choices.len().max(1))) else {
                continue;
            };
            if let (Some(old), Some(player)) = (roster::find(&id), self.player(&id))
                && let Some(until) = player.banned_until
            {
                notes.push(format!(
                    "{} is banned until {}; {} takes P{}",
                    old.name,
                    roster::date(until),
                    new.name,
                    index + 1
                ));
            }
            self.seats[index] = new.id.clone();
        }
        self.sync_seat_scores();
        notes
    }

    /// Puts the seated personas' scores on a fresh deal.
    fn sync_seat_scores(&mut self) {
        for seat in 1..SEATS {
            let id = self.persona(seat).expect("an AI seat").id.clone();
            if let Some(score) = self.player(&id).map(|player| player.score) {
                let _ = self.game.set_seat_score(seat, score);
            }
        }
    }

    /// After a session, carries the AI players' scores back to their
    /// records and bans any that fell below zero.
    pub fn settle_players(&mut self, today: i64) {
        let Phase::Finished(result) = self.game.phase() else {
            return;
        };
        for seat in 1..SEATS {
            let id = self.persona(seat).expect("an AI seat").id.clone();
            let score = self.game.scores()[seat];
            if let Some(player) = self.players.iter_mut().find(|player| player.id == id) {
                player.score = score;
                player.lost_last = result.delta[seat] < 0;
                if let Some(days) = roster::ban_days(score) {
                    player.banned_until = Some(today + days);
                }
            }
        }
    }

    /// Whether the seats can change now: between sessions or before a bid.
    pub fn can_change_players(&self) -> bool {
        self.game.untouched() || matches!(self.game.phase(), Phase::Finished(_))
    }

    /// Seats the next available persona, in roster order, in `seat`.
    pub fn next_player(
        &mut self,
        seat: usize,
        today: i64,
    ) -> Result<&'static Persona, &'static str> {
        if !self.can_change_players() {
            return Err("Change players between sessions");
        }
        let roster = roster::roster();
        let current = roster
            .iter()
            .position(|p| p.id == self.persona(seat).expect("an AI seat").id)
            .unwrap_or(0);
        let other = self.persona(3 - seat).expect("an AI seat").id.clone();
        let next = (1..roster.len())
            .map(|step| &roster[(current + step) % roster.len()])
            .find(|p| p.id != other && self.available(&p.id, today))
            .ok_or("No other player is available")?;
        self.seats[seat - 1] = next.id.clone();
        self.sync_seat_scores();
        Ok(next)
    }

    /// Seats two random available personas.
    pub fn new_players(
        &mut self,
        today: i64,
        rng: &mut impl rand::Rng,
    ) -> Result<(), &'static str> {
        if !self.can_change_players() {
            return Err("Change players between sessions");
        }
        let mut choices: Vec<&'static Persona> = roster::roster()
            .iter()
            .filter(|p| self.available(&p.id, today))
            .collect();
        if choices.len() < 2 {
            return Err("No other player is available");
        }
        for index in 0..2 {
            let pick = choices.remove(rng.gen_range(0..choices.len()));
            self.seats[index] = pick.id.clone();
        }
        self.sync_seat_scores();
        Ok(())
    }

    pub fn history(&self) -> &[Completed] {
        &self.history
    }

    pub fn completed_count(&self) -> u64 {
        self.game.round() - 1 + u64::from(matches!(self.game.phase(), Phase::Finished(_)))
    }

    pub fn record_result(&mut self) -> bool {
        let Phase::Finished(result) = self.game.phase() else {
            return false;
        };
        let number = self.game.round();
        if self.history.last().is_some_and(|row| row.number >= number) {
            return false;
        }
        self.history.push(Completed {
            number,
            landlord: self
                .game
                .landlord()
                .expect("a completed game has a landlord"),
            result,
            score: self.game.scores()[HUMAN],
            day: self.day.unwrap_or(0),
        });
        true
    }

    pub fn day(&self) -> Option<i64> {
        self.day
    }

    /// On a new day, resets ME's score to 100 and the stake to 1. It waits
    /// for a fresh deal, so a session in progress finishes on the old scores.
    /// Returns whether the reset happened.
    pub fn refresh_day(&mut self, today: i64) -> bool {
        if self.day == Some(today) || self.game.start_day(DAILY_START).is_err() {
            return false;
        }
        self.settings.stake = Stake::One;
        self.game
            .set_base(Stake::One.base())
            .expect("a fresh deal takes a stake");
        self.day = Some(today);
        true
    }

    /// Whether play is over for today: the day's score fell below zero.
    pub fn out_for_today(&self, today: i64) -> bool {
        self.day == Some(today) && self.game.scores()[HUMAN] < 0
    }

    /// Lowers the stake to the most the score allows. Returns the new stake
    /// when it changed.
    pub fn clamp_stake(&mut self) -> Option<Stake> {
        let allowed = Stake::max_for(self.game.scores()[HUMAN]);
        (self.settings.stake.base() > allowed.base()).then(|| {
            self.settings.stake = allowed;
            allowed
        })
    }

    pub(crate) fn remove_last_result(&mut self) {
        self.history.pop();
    }

    pub fn best_score(&self) -> i64 {
        records(&self.history, self.game.scores()[HUMAN])[0]
    }

    pub fn largest_gain(&self) -> i64 {
        records(&self.history, self.game.scores()[HUMAN])[1]
    }

    pub fn title(&self) -> Title {
        Title::for_score(self.game.scores()[HUMAN])
    }

    /// The previous and new title when the latest result changed it.
    pub fn title_change(&self) -> Option<(Title, Title)> {
        let latest = self.history.last()?;
        if !matches!(self.game.phase(), Phase::Finished(_)) || latest.number != self.game.round() {
            return None;
        }
        let before = Title::for_score(latest.score.saturating_sub(latest.delta()));
        let after = Title::for_score(latest.score);
        (before != after).then_some((before, after))
    }

    pub fn new_records(&self) -> Vec<Improvement> {
        let Some((latest, previous)) = self.history.split_last() else {
            return Vec::new();
        };
        if !matches!(self.game.phase(), Phase::Finished(_)) || latest.number != self.game.round() {
            return Vec::new();
        }
        let baseline = latest.score.saturating_sub(latest.delta());
        let [best_score, largest_gain] = records(previous, baseline);
        [
            (Record::BestScore, best_score, latest.score),
            (Record::LargestGain, largest_gain, latest.delta()),
        ]
        .into_iter()
        .filter(|&(_, previous, current)| previous < current)
        .map(|(record, previous, current)| Improvement {
            record,
            previous,
            current,
        })
        .collect()
    }

    pub(crate) fn valid(&self) -> bool {
        if !self.game.valid()
            || !self
                .nickname
                .as_deref()
                .is_none_or(|name| check_nickname(name) == Ok(name))
        {
            return false;
        }
        let count = self.completed_count();
        let mut previous: Option<Completed> = None;
        for &row in &self.history {
            if row.number == 0
                || row.number > count
                || row.landlord >= SEATS
                || row.result.winner >= SEATS
                || row.delta() == 0
                || row.result.multiplier == 0
                || row
                    .result
                    .delta
                    .iter()
                    .map(|&delta| i128::from(delta))
                    .sum::<i128>()
                    != 0
                || row.score.checked_sub(row.delta()).is_none()
                || previous.is_some_and(|p| {
                    // Scores carry on within a day; a new day starts at 100.
                    let carried = p.score.checked_add(row.delta()) == Some(row.score);
                    let new_day =
                        p.day != row.day && row.score.checked_sub(row.delta()) == Some(DAILY_START);
                    p.number.checked_add(1) != Some(row.number) || !(carried || new_day)
                })
            {
                return false;
            }
            previous = Some(row);
        }
        if let Some(latest) = previous {
            let score = self.game.scores()[HUMAN];
            let reset_since = !matches!(self.game.phase(), Phase::Finished(_))
                && self.day != Some(latest.day)
                && score == DAILY_START;
            if latest.number != count || (latest.score != score && !reset_since) {
                return false;
            }
            if let Phase::Finished(result) = self.game.phase() {
                return latest.result == result && Some(latest.landlord) == self.game.landlord();
            }
        }
        true
    }
}

fn records(history: &[Completed], baseline: i64) -> [i64; 2] {
    let initial_score = history
        .first()
        .map_or(baseline, |row| row.score.saturating_sub(row.delta()));
    history
        .iter()
        .fold([initial_score.max(0), 0], |[score, gain], row| {
            [score.max(row.score), gain.max(row.delta())]
        })
}
