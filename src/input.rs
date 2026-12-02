use std::{
    io,
    time::{Duration, Instant},
};

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use rand::Rng;

use crate::{
    ai,
    cards::{Cards, rank_of},
    douzero,
    game::{Action, Game, HUMAN, Phase},
    presentation::{feedback, label},
    roster::{self, Engine, Trait},
    rules::Play,
    rules::legal_plays,
    session::{Appearance, Level, NICKNAME_MAX, Pace, Session, Settings},
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Screen {
    #[default]
    Table,
    Help,
    Profile,
    Settings,
    History,
    Players,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Command {
    Rank(char),
    Enter,
    Hint,
    Pass,
    Grab,
    Show,
    Export,
    Undo,
    Clear,
    Save,
    Quit,
    Suspend,
    ScrollUp,
    ScrollDown,
    Open(Screen),
}

pub fn decode(key: KeyEvent) -> Option<Command> {
    if !matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat) {
        return None;
    }
    if key.modifiers == KeyModifiers::CONTROL {
        return match key.code {
            KeyCode::Char('s' | 'S') => Some(Command::Save),
            KeyCode::Char('q' | 'Q' | 'c' | 'C') => Some(Command::Quit),
            KeyCode::Char('z' | 'Z') => Some(Command::Suspend),
            _ => None,
        };
    }
    if !matches!(key.modifiers, KeyModifiers::NONE | KeyModifiers::SHIFT) {
        return None;
    }
    match key.code {
        KeyCode::Char(' ') => Some(Command::Pass),
        KeyCode::Char('g' | 'G') => Some(Command::Grab),
        KeyCode::Char('s' | 'S') => Some(Command::Show),
        KeyCode::Char('e' | 'E') => Some(Command::Export),
        KeyCode::Char(rank) if rank_of(rank).is_some() || rank == '1' => Some(Command::Rank(rank)),
        KeyCode::Enter => Some(Command::Enter),
        KeyCode::Tab => Some(Command::Hint),
        KeyCode::Backspace => Some(Command::Undo),
        KeyCode::Esc => Some(Command::Clear),
        KeyCode::Up => Some(Command::ScrollUp),
        KeyCode::Down => Some(Command::ScrollDown),
        KeyCode::F(1) => Some(Command::Open(Screen::Help)),
        KeyCode::F(2) => Some(Command::Open(Screen::Profile)),
        KeyCode::F(3) => Some(Command::Open(Screen::Settings)),
        KeyCode::F(4) => Some(Command::Open(Screen::History)),
        KeyCode::F(5) => Some(Command::Open(Screen::Players)),
        _ => None,
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Effect {
    Continue,
    Quit,
    Suspend,
    /// Write `contents` to the export file `name`, then report it with
    /// `App::exported`.
    Export {
        name: String,
        contents: String,
    },
}

pub struct App {
    session: Session,
    pub screen: Screen,
    selection: Vec<usize>,
    hints: Option<(Vec<Play>, usize)>,
    pub message: String,
    pub scroll: usize,
    /// After a game ends, the table first keeps each player's last play so
    /// the finish can be followed; Enter then reveals the remaining hands.
    pub revealed: bool,
    /// The local day (days since 1970), refreshed by the caller before each
    /// key; it decides the daily reset and whether play is over for today.
    pub today: i64,
    /// The nickname being typed in Settings, while editing.
    pub editing: Option<String>,
    /// How far Settings is through confirming a reset of all data: 0 not
    /// asked, 1 after the first 9, 2 after the second 9.
    pub reset_step: u8,
    /// The AI move being thought over, and when it will be played.
    thinking: Option<Thinking>,
}

/// An AI player thinking over a move it has already chosen.
#[derive(Clone, Debug)]
struct Thinking {
    /// Which move: the session, the auction and play so far, and the seat.
    key: (u64, usize, usize, usize),
    due: Instant,
    /// The game after the move, and whether the move was allowed.
    plan: (Game, Result<(), &'static str>),
}

/// A key while typing a nickname.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TextKey {
    Char(char),
    Backspace,
    Enter,
    Esc,
}

/// Maps a key to text editing, for use while `App::editing` is set.
pub fn decode_text(key: KeyEvent) -> Option<TextKey> {
    if !matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat) {
        return None;
    }
    if !matches!(key.modifiers, KeyModifiers::NONE | KeyModifiers::SHIFT) {
        return None;
    }
    match key.code {
        KeyCode::Char(ch) => Some(TextKey::Char(ch)),
        KeyCode::Backspace => Some(TextKey::Backspace),
        KeyCode::Enter => Some(TextKey::Enter),
        KeyCode::Esc => Some(TextKey::Esc),
        _ => None,
    }
}

impl App {
    pub fn new(session: impl Into<Session>) -> Self {
        Self {
            session: session.into(),
            screen: Screen::Table,
            selection: Vec::new(),
            hints: None,
            message: String::new(),
            scroll: 0,
            revealed: false,
            today: crate::day::today(),
            editing: None,
            reset_step: 0,
            thinking: None,
        }
    }

    /// Types into the nickname being edited: Enter saves it, Esc cancels.
    pub fn edit_text(&mut self, key: TextKey, save: &mut impl FnMut(&Session) -> io::Result<()>) {
        let Some(draft) = self.editing.as_mut() else {
            return;
        };
        match key {
            TextKey::Char(ch) if ch.is_control() => {}
            TextKey::Char(ch) => {
                if draft.chars().count() >= NICKNAME_MAX {
                    self.message = label::NICKNAME_TOO_LONG.into();
                } else {
                    draft.push(ch);
                    self.message.clear();
                }
            }
            TextKey::Backspace => {
                draft.pop();
                self.message.clear();
            }
            TextKey::Esc => {
                self.editing = None;
                self.message.clear();
            }
            TextKey::Enter => {
                let draft = draft.clone();
                let before = self.session.clone();
                if let Err(reason) = self.session.set_nickname(&draft) {
                    self.message = reason.into();
                    return;
                }
                self.editing = None;
                self.message = if save(&self.session).is_ok() {
                    label::SAVED.into()
                } else {
                    self.session = before;
                    label::SAVE_FAILED.into()
                };
            }
        }
    }

    pub fn game(&self) -> &Game {
        &self.session.game
    }

    pub fn session(&self) -> &Session {
        &self.session
    }

    pub fn selected(&self) -> Cards {
        let mut cards = Cards::default();
        for &rank in &self.selection {
            cards.0[rank] += 1;
        }
        cards
    }

    pub fn has_ai_turn(&self) -> bool {
        self.game().turn() != HUMAN && !matches!(self.game().phase(), Phase::Finished(_))
    }

    fn move_key(&self) -> (u64, usize, usize, usize) {
        let game = self.game();
        (
            game.round(),
            game.auction().len(),
            game.history().len(),
            game.turn(),
        )
    }

    /// When the AI to move will play. The first call for a move draws its
    /// thinking time, from the player's character and the position; later
    /// calls, such as after a key you press meanwhile, keep it.
    pub fn ai_due(&mut self, now: Instant, rng: &mut impl Rng) -> Option<Instant> {
        if !self.has_ai_turn() {
            self.thinking = None;
            return None;
        }
        let key = self.move_key();
        if let Some(thinking) = &self.thinking
            && thinking.key == key
        {
            return Some(thinking.due);
        }
        // The move is chosen first, so an obvious pass needs no thought.
        let plan = self.plan(rng);
        let time = if self.obvious_pass(&plan.0) {
            Duration::ZERO
        } else {
            self.think_time(rng)
        };
        let due = now + time;
        self.thinking = Some(Thinking { key, due, plan });
        Some(due)
    }

    /// Whether `planned` is a pass that took no choosing: nothing but a bomb
    /// beats the target, as when a joker or the top card is out.
    fn obvious_pass(&self, planned: &Game) -> bool {
        let game = self.game();
        let seat = game.turn();
        game.phase() == Phase::Playing
            && planned.last()[seat] == Action::Pass
            && game.target().is_some_and(|target| {
                legal_plays(game.hand(seat), Some(target.combo()))
                    .iter()
                    .all(|play| play.combo.explosive())
            })
    }

    /// The whole seconds left before the AI to move plays, while it thinks.
    pub fn thinking_left(&self, now: Instant) -> Option<u64> {
        let thinking = self.thinking.as_ref().filter(|thinking| {
            self.has_ai_turn() && thinking.key == self.move_key() && thinking.due > now
        })?;
        Some((thinking.due - now).as_millis().div_ceil(1000) as u64)
    }

    /// How long the AI to move thinks: within its persona's range, short for
    /// the auction and forced moves, longer when it leads or the end is near.
    pub fn think_time(&self, rng: &mut impl Rng) -> Duration {
        if self.session.settings.pace == Pace::Quick || !self.has_ai_turn() {
            return Duration::ZERO;
        }
        let game = self.game();
        let seat = game.turn();
        let Some(persona) = self.session.persona(seat) else {
            return Duration::ZERO;
        };
        let (low, high) = persona.think_range();
        let roll: f64 = rng.r#gen();
        let share = match game.phase() {
            Phase::Bidding | Phase::Grabbing => 0.4 * roll,
            Phase::Playing => {
                let hand = game.hand(seat);
                let target = game.target().map(|target| target.combo());
                let plays = legal_plays(hand, target);
                if plays.is_empty() {
                    // Nothing beats the target: passing takes no thought.
                    return Duration::ZERO;
                }
                if plays.iter().any(|play| play.cards == hand) {
                    // The whole hand goes out at once.
                    0.15 * roll
                } else if game.counts().iter().any(|&count| count <= 2) {
                    0.4 + 0.6 * roll
                } else if target.is_none() {
                    0.2 + 0.8 * roll
                } else {
                    roll.powf(1.5)
                }
            }
            Phase::Finished(_) => 0.0,
        };
        let seconds = (low + (high - low) * share)
            .clamp(f64::from(roster::MIN_THINK), f64::from(roster::MAX_THINK));
        Duration::from_millis((seconds * 10.0).round() as u64 * 100)
    }

    pub fn advance_ai(
        &mut self,
        rng: &mut impl Rng,
        save: &mut impl FnMut(&Session) -> io::Result<()>,
    ) -> bool {
        if !self.has_ai_turn() {
            return false;
        }
        let key = self.move_key();
        let (game, result) = match self.thinking.take() {
            Some(thinking) if thinking.key == key => thinking.plan,
            _ => self.plan(rng),
        };
        self.commit(game, result, save)
    }

    /// The AI to move chooses its move: the game after it, and whether it
    /// was allowed.
    fn plan(&self, rng: &mut impl Rng) -> (Game, Result<(), &'static str>) {
        let mut game = self.game().clone();
        let seat = game.turn();
        let view = game.view(seat);
        let persona = self.session.persona(seat).expect("an AI seat");
        let style = persona.style;
        // Tilt: after a lost session the persona bids rashly and plays like
        // the heuristic AI.
        let tilted = persona.has(Trait::Tilt)
            && self
                .session
                .player(&persona.id)
                .is_some_and(|p| p.lost_last);
        let shift = persona.bid_shift - if tilted { 3 } else { 0 };
        let engine = if tilted {
            Engine::Standard
        } else {
            persona.engine()
        };
        let bluff = persona.has(Trait::Bluff) && rng.gen_bool(roster::BLUFF_CHANCE);
        let result = match game.phase() {
            Phase::Bidding => game.bid(seat, ai::bid_shifted(&view, shift), rng),
            Phase::Grabbing => game.grab(seat, ai::grab_shifted(&view, shift)),
            Phase::Playing => {
                // A Radical landlord with a very strong hand shows it (x2)
                // before its first play.
                if ai::wants_show(&view, style) {
                    let _ = game.show(seat);
                }
                let play = match engine {
                    Engine::Standard => {
                        ai::choose_quirky(&view, style, persona.has(Trait::Tempo), bluff)
                    }
                    Engine::Expert => douzero::choose_quirky(
                        &view,
                        style,
                        douzero::Quirks {
                            tempo: persona.has(Trait::Tempo),
                            team: persona.has(Trait::Team),
                            bluff,
                        },
                    ),
                };
                match play {
                    Some(play) => game.play(seat, play.cards),
                    None => game.pass(seat),
                }
            }
            Phase::Finished(_) => unreachable!(),
        };
        (game, result)
    }

    pub fn handle(
        &mut self,
        command: Command,
        rng: &mut impl Rng,
        save: &mut impl FnMut(&Session) -> io::Result<()>,
    ) -> Effect {
        match command {
            Command::Save | Command::Quit => {
                self.message = if save(&self.session).is_ok() {
                    if command == Command::Quit {
                        return Effect::Quit;
                    }
                    label::SAVED.into()
                } else {
                    label::SAVE_FAILED.into()
                };
                self.scroll = 0;
                return Effect::Continue;
            }
            Command::Suspend => return Effect::Suspend,
            Command::ScrollUp => {
                self.scroll = self.scroll.saturating_sub(1);
                return Effect::Continue;
            }
            Command::ScrollDown => {
                self.scroll = self.scroll.saturating_add(1);
                return Effect::Continue;
            }
            Command::Open(screen) => {
                self.open(if self.screen == screen {
                    Screen::Table
                } else {
                    screen
                });
                return Effect::Continue;
            }
            Command::Clear if self.screen != Screen::Table => {
                self.open(Screen::Table);
                return Effect::Continue;
            }
            _ => {}
        }

        if self.screen != Screen::Table {
            if self.screen == Screen::Settings {
                self.change_setting(command, rng, save);
            }
            if self.screen == Screen::Players {
                self.change_player(command, rng, save);
            }
            return Effect::Continue;
        }
        // Exporting never changes the session, so it need not wait for the AI.
        if command == Command::Export {
            self.scroll = 0;
            return self.export();
        }
        if self.has_ai_turn() {
            return Effect::Continue;
        }
        self.scroll = 0;
        let mut game = self.game().clone();
        let result = match (game.phase(), command) {
            (Phase::Finished(_), Command::Enter) if !self.revealed => {
                self.revealed = true;
                self.message.clear();
                return Effect::Continue;
            }
            (Phase::Finished(_), Command::Enter | Command::Show) => {
                self.start_round(command == Command::Show, rng, save);
                return Effect::Continue;
            }
            (Phase::Grabbing, Command::Grab) => game.grab(HUMAN, true),
            (Phase::Grabbing, Command::Pass) => game.grab(HUMAN, false),
            (Phase::Bidding | Phase::Grabbing | Phase::Playing, Command::Show) => game.show(HUMAN),
            (Phase::Bidding, Command::Rank(key @ ('1' | '2' | '3'))) => {
                game.bid(HUMAN, key as u8 - b'0', rng)
            }
            (Phase::Bidding, Command::Pass) => game.bid(HUMAN, 0, rng),
            (Phase::Playing, Command::Enter) => game.play(HUMAN, self.selected()),
            (Phase::Playing, Command::Pass) => game.pass(HUMAN),
            (Phase::Playing, Command::Rank(key)) => {
                if let Some(rank) = rank_of(key)
                    && self.selected().0[rank] < game.hand(HUMAN).0[rank]
                {
                    self.selection.push(rank);
                    self.hints = None;
                    self.message.clear();
                }
                return Effect::Continue;
            }
            (Phase::Playing, Command::Undo) => {
                self.selection.pop();
                self.hints = None;
                self.message.clear();
                return Effect::Continue;
            }
            (Phase::Playing, Command::Clear) => {
                self.clear();
                return Effect::Continue;
            }
            (Phase::Playing, Command::Hint) => {
                self.hint();
                return Effect::Continue;
            }
            _ => return Effect::Continue,
        };
        self.commit(game, result, save);
        Effect::Continue
    }

    fn export(&mut self) -> Effect {
        match crate::export::export(&self.session) {
            Ok(record) => {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |time| time.as_secs());
                Effect::Export {
                    name: crate::export::file_name(&self.session, now),
                    contents: serde_json::to_string_pretty(&record).expect("an export serializes"),
                }
            }
            Err(reason) => {
                self.message = reason.into();
                Effect::Continue
            }
        }
    }

    /// Reports where an export was written, or that writing it failed.
    pub fn exported(&mut self, result: io::Result<std::path::PathBuf>) {
        self.message = match result {
            Ok(path) => format!("{} {}", label::EXPORTED, path.display()),
            Err(_) => label::EXPORT_FAILED.into(),
        };
    }

    fn hint(&mut self) {
        let (plays, index) = self.hints.get_or_insert_with(|| {
            let view = self.session.game.view(HUMAN);
            let plays = match self.session.settings.level {
                Level::Expert => douzero::recommend(&view),
                _ => ai::recommend(&view),
            };
            (plays, 0)
        });
        if plays.is_empty() {
            self.message = label::NO_SUGGESTION.into();
            return;
        }
        self.selection = plays[*index].cards.ranks().collect();
        self.message = format!("{} {}/{}", label::SUGGEST, *index + 1, plays.len());
        *index = (*index + 1) % plays.len();
    }

    fn clear(&mut self) {
        self.selection.clear();
        self.hints = None;
        self.message.clear();
    }

    fn open(&mut self, screen: Screen) {
        self.reset_step = 0;
        self.screen = screen;
        self.scroll = 0;
        self.message.clear();
    }

    fn change_setting(
        &mut self,
        command: Command,
        rng: &mut impl Rng,
        save: &mut impl FnMut(&Session) -> io::Result<()>,
    ) {
        // Reset all data is confirmed twice: 9, 9 again, then Enter. Any
        // other key calls it off.
        let step = std::mem::take(&mut self.reset_step);
        match (step, command) {
            (0, Command::Rank('9')) => {
                self.reset_step = 1;
                self.message = label::CONFIRM_RESET.into();
                return;
            }
            (1, Command::Rank('9')) => {
                self.reset_step = 2;
                self.message = label::CONFIRM_RESET_FINAL.into();
                return;
            }
            (2, Command::Enter) => {
                self.reset_all(rng, save);
                return;
            }
            (1 | 2, _) => {
                self.message = label::RESET_CANCELLED.into();
                return;
            }
            _ => {}
        }
        let before = self.session.clone();
        let old = self.session.settings;
        match command {
            Command::Rank('1') => {
                self.session.settings.level = old.level.next();
            }
            Command::Rank('2') => {
                self.session.settings.appearance = match old.appearance {
                    Appearance::Auto => Appearance::Monochrome,
                    Appearance::Monochrome => Appearance::Auto,
                };
            }
            Command::Rank('3') => {
                let score = self.session.game.scores()[HUMAN];
                let next = old.stake.next_allowed(score);
                if next == old.stake {
                    let wanted = old.stake.following().unwrap_or(old.stake).base();
                    let wanted = crate::presentation::stake(wanted);
                    self.message =
                        format!("{} {wanted} {} {wanted}", label::STAKE, label::NEEDS_SCORE);
                    return;
                }
                self.session.settings.stake = next;
            }
            Command::Rank('4') => {
                self.session.settings.cap = old.cap.next();
            }
            Command::Rank('6') => {
                self.session.settings.card_counter = !old.card_counter;
            }
            Command::Rank('7') => {
                self.session.settings.pace = match old.pace {
                    Pace::Natural => Pace::Quick,
                    Pace::Quick => Pace::Natural,
                };
            }
            Command::Rank('5') => {
                self.editing = Some(self.session.nickname().to_owned());
                self.message.clear();
                return;
            }
            _ => return,
        }

        // Stake and cap change the current session only while it is still in the auction.
        let applied = apply_rules(&mut self.session.game, self.session.settings).is_ok();
        let rules_changed =
            self.session.settings.stake != old.stake || self.session.settings.cap != old.cap;
        if save(&self.session).is_err() {
            self.session = before;
            self.message = label::SAVE_FAILED.into();
        } else if !applied && rules_changed {
            self.message = format!("{}. {}", label::SAVED, label::NEXT_SESSION);
        } else {
            self.message = label::SAVED.into();
        }
        self.scroll = 0;
    }

    fn commit(
        &mut self,
        game: Game,
        result: Result<(), &'static str>,
        save: &mut impl FnMut(&Session) -> io::Result<()>,
    ) -> bool {
        self.scroll = 0;
        if let Err(error) = result {
            self.message = feedback(error).into();
            return false;
        }
        let previous = std::mem::replace(&mut self.session.game, game);
        let before = self.session.clone();
        let settings = self.session.settings;
        let recorded = self.session.record_result();
        if recorded {
            self.session.settle_players(self.today);
        }
        // A lower score may no longer allow the stake.
        let lowered = if recorded {
            self.session.clamp_stake()
        } else {
            None
        };
        if save(&self.session).is_err() {
            self.session = before;
            self.session.game = previous;
            self.session.settings = settings;
            if recorded {
                self.session.remove_last_result();
            }
            self.message = label::SAVE_FAILED.into();
            return false;
        }
        if !matches!(self.session.game.phase(), Phase::Finished(_)) {
            self.revealed = false;
        }
        self.clear();
        if let Some(stake) = lowered {
            self.message = format!(
                "{} {}",
                label::STAKE_LOWERED,
                crate::presentation::stake(stake.base())
            );
        }
        true
    }

    /// Deals the next session, or explains why not: play stops for the day
    /// once the day's score is below zero. The first session of a new day
    /// starts at 100 with stake 1.
    fn start_round(
        &mut self,
        show: bool,
        rng: &mut impl Rng,
        save: &mut impl FnMut(&Session) -> io::Result<()>,
    ) {
        if self.session.out_for_today(self.today) {
            self.message = label::OUT_FOR_TODAY.into();
            return;
        }
        let before = self.session.clone();
        let dealt = if show {
            self.session.game.next_round_showing(HUMAN, rng)
        } else {
            self.session.game.next_round(rng)
        };
        if let Err(error) = dealt {
            self.session = before;
            self.message = feedback(error).into();
            return;
        }
        let new_day = self.session.refresh_day(self.today);
        let notes = self.session.refresh_players(self.today, rng);
        let _ = apply_rules(&mut self.session.game, self.session.settings);
        if save(&self.session).is_err() {
            self.session = before;
            self.message = label::SAVE_FAILED.into();
            return;
        }
        self.revealed = false;
        self.clear();
        let mut lines = Vec::new();
        if new_day {
            lines.push(label::NEW_DAY.to_owned());
        }
        lines.extend(notes);
        self.message = lines.join(". ");
    }

    /// Clears all history and scores and starts over as on a first launch.
    fn reset_all(&mut self, rng: &mut impl Rng, save: &mut impl FnMut(&Session) -> io::Result<()>) {
        let before = self.session.clone();
        self.session.reset(self.today, rng);
        if save(&self.session).is_err() {
            self.session = before;
            self.message = label::SAVE_FAILED.into();
            return;
        }
        self.revealed = false;
        self.clear();
        self.message = label::RESET_DONE.into();
    }

    /// Players screen keys: 1 or 2 seats the next available player in P1 or
    /// P2, 7 seats two random ones. Opponents otherwise stay as they are.
    fn change_player(
        &mut self,
        command: Command,
        rng: &mut impl Rng,
        save: &mut impl FnMut(&Session) -> io::Result<()>,
    ) {
        let before = self.session.clone();
        let result = match command {
            Command::Rank(key @ ('1' | '2')) => self
                .session
                .next_player(usize::from(key as u8 - b'0'), self.today)
                .map(|_| ()),
            Command::Rank('7') => self.session.new_players(self.today, rng),
            _ => return,
        };
        self.scroll = 0;
        if let Err(reason) = result {
            self.message = reason.into();
            return;
        }
        if save(&self.session).is_err() {
            self.session = before;
            self.message = label::SAVE_FAILED.into();
            return;
        }
        self.message = if self.session.game.untouched() {
            label::SAVED.into()
        } else {
            format!("{}. {}", label::SAVED, label::NEXT_SESSION)
        };
    }
}

fn apply_rules(game: &mut Game, settings: Settings) -> Result<(), &'static str> {
    game.set_base(settings.stake.base())?;
    game.set_cap(settings.cap.value())
}
