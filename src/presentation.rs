use ratatui::style::{Color, Modifier, Style};

use crate::{
    game::HUMAN,
    personality,
    rules::Kind,
    scoring::Spring,
    session::{Appearance, Level, Pace, Record, Title},
};

pub mod label {
    pub const SESSION: &str = "Session";
    pub const SESSIONS: &str = "Sessions";
    pub const SCORE: &str = "Score";
    pub const ID: &str = "ID";
    pub const TYPE: &str = "Type";
    pub const LEFT: &str = "Left";
    pub const LAST: &str = "Last";
    pub const ME: &str = "ME";
    pub const L: &str = "L";
    pub const F: &str = "F";
    pub const EMPTY: &str = "--";
    pub const READY: &str = "Ready";
    pub const BID: &str = "Bid";
    pub const TARGET: &str = "Target";
    pub const RESERVE: &str = "Reserve";
    pub const AVAILABLE: &str = "Available";
    pub const SELECTION: &str = "Selection";
    pub const APPLY: &str = "Apply";
    pub const SUGGEST: &str = "Suggest";
    pub const SKIP: &str = "Skip";
    pub const CLEAR: &str = "Clear";
    pub const CONTINUE: &str = "Continue";
    pub const REVEAL: &str = "Reveal hands";
    pub const STAKE_LOWERED: &str = "Score too low for the stake. Stake lowered to";
    pub const OUT_FOR_TODAY: &str = "Score below 0: no more sessions today. Come back tomorrow";
    pub const NEW_DAY: &str = "New day: score reset to 100, stake 1";
    pub const NEEDS_SCORE: &str = "needs a score of";
    pub const MAX: &str = "max";
    pub const NEW_PLAYERS: &str = "New players";
    pub const OPPONENTS: &str = "Opponents";
    pub const SHOWN: &str = "Shown";
    pub const BALANCED: &str = "Balanced";
    pub const RADICAL: &str = "Radical";
    pub const CONSERVATIVE: &str = "Conservative";
    pub const PLAYERS: &str = "Players";
    pub const HINTS: &str = "Hints";
    pub const NAME_HEADING: &str = "NAME";
    pub const NICKNAME: &str = "Nickname";
    pub const RESET_ALL: &str = "Reset all data";
    pub const CONFIRM_RESET: &str = "Reset all history and scores? Press 9 to continue";
    pub const CONFIRM_RESET_FINAL: &str =
        "Final confirmation: this cannot be undone. Press Enter to reset";
    pub const RESET_CANCELLED: &str = "Reset cancelled";
    pub const RESET_DONE: &str = "All data reset: score 100, stake 1, new opponents";
    pub const NICKNAME_TOO_LONG: &str = "Nickname must be under 15 characters";
    pub const DELETE: &str = "Delete";
    pub const CANCEL: &str = "Cancel";
    pub const F5: &str = "F5";
    pub const F6: &str = "F6";
    pub const WORK_MODE: &str = "Work mode";
    pub const KNOWN_FOR: &str = "Known for";
    pub const BIDDING: &str = "Bidding";
    pub const PLAY_STYLE: &str = "Play style";
    pub const KEY_TRAIT: &str = "Key trait";
    pub const PLAYS: &str = "Plays";
    pub const ROSTER: &str = "Roster";
    pub const BANNED_UNTIL: &str = "banned until";
    pub const EXPORT: &str = "Export";
    pub const EXPORTED: &str = "Exported to";
    pub const EXPORT_FAILED: &str = "Export failed";
    pub const E: &str = "E";
    pub const SUCCESS: &str = "Success";
    pub const FAILED: &str = "Failed";
    pub const HELP: &str = "Help";
    pub const PROFILE: &str = "Profile";
    pub const SETTINGS: &str = "Settings";
    pub const HISTORY: &str = "History";
    pub const RECORDS: &str = "Records";
    pub const NEW_RECORD: &str = "NEW RECORD";
    pub const BEST_SCORE: &str = "Best Score";
    pub const LARGEST_GAIN: &str = "Largest Gain";
    pub const SUCCESS_RATE: &str = "Success Rate";
    pub const TRACKED: &str = "Tracked";
    pub const LEVEL: &str = "Level";
    pub const STANDARD: &str = "Standard";
    pub const RELAXED: &str = "Relaxed";
    pub const EXPERT: &str = "Expert (DouZero)";
    pub const THEME: &str = "Theme";
    pub const AUTO: &str = "Auto";
    pub const MONOCHROME: &str = "Monochrome";
    pub const STAKE: &str = "Stake";
    pub const CAP: &str = "Cap";
    pub const COUNTER: &str = "Counter";
    pub const AI_PACE: &str = "AI pace";
    pub const NATURAL: &str = "Natural (1-15s)";
    pub const QUICK: &str = "Quick";
    pub const THINKING: &str = "Thinking";
    pub const ON: &str = "On";
    pub const OFF: &str = "Off";
    pub const GRAB: &str = "Grab";
    pub const SHOW: &str = "Show";
    pub const BOMB: &str = "Bomb";
    pub const DOUBLES: &str = "Doubles";
    pub const SHOW_AUCTION: &str = "Show cards x3";
    pub const SHOW_PLAY: &str = "Show cards x2";
    pub const SHOW_DEAL: &str = "Show and deal x6";
    pub const G: &str = "G";
    pub const S: &str = "S";
    pub const TOTAL: &str = "Total";
    pub const ROUND: &str = "Round";
    pub const NEXT_SESSION: &str = "Applies from the next session";
    pub const TITLE: &str = "Title";
    pub const PROMOTED: &str = "TITLE UP";
    pub const DEMOTED: &str = "TITLE DOWN";
    pub const FINAL: &str = "Final";
    pub const LED: &str = "led";
    pub const BEAT: &str = "beat";
    pub const RESULT: &str = "Result";
    pub const CHANGE: &str = "Change";
    pub const SPRING: &str = "Spring";
    pub const REVERSE_SPRING: &str = "Reverse spring";
    pub const EMPTY_HISTORY: &str = "No recorded sessions";
    pub const SAVED: &str = "Saved";
    pub const SAVE_FAILED: &str = "Save failed";
    pub const NO_SUGGESTION: &str = "No suggestion";
    pub const SUSPEND_UNAVAILABLE: &str = "Suspend unavailable";
    pub const BACK: &str = "Back";
    pub const SAVE: &str = "Save";
    pub const SAVE_EXIT: &str = "Save and exit";
    pub const SUSPEND: &str = "Suspend (Unix)";
    pub const UNDO: &str = "Undo";
    pub const SCROLL: &str = "Scroll";
    pub const RANKS: &str = "3,4,5,6,7,8,9,T,J,Q,K,A,2,N,M";
    pub const F1: &str = "F1";
    pub const F2: &str = "F2";
    pub const F3: &str = "F3";
    pub const F4: &str = "F4";
    pub const ENTER: &str = "Enter";
    pub const TAB: &str = "Tab";
    pub const SPACE: &str = "Space";
    pub const ESC: &str = "Esc";
    pub const BID_KEYS: &str = "1/2/3";
    pub const BACKSPACE: &str = "Backspace";
    pub const CTRL_S: &str = "Ctrl+S";
    pub const CTRL_Q: &str = "Ctrl+Q";
    pub const CTRL_Z: &str = "Ctrl+Z";
    pub const ARROWS: &str = "Up/Down";
}

pub fn feedback(error: &str) -> &'static str {
    match error {
        "Cannot bid now" => "Bid unavailable",
        "Bid must be higher" => "Bid must be higher",
        "Not your turn" => "Wait for Ready",
        "Select cards" => "Selection empty",
        "Cards unavailable" => "Rank unavailable",
        "Invalid combination" => "Invalid selection",
        "Does not beat target" => "Below target",
        "Score limit reached" => "Score limit reached",
        "Must lead a play" => "Apply before skipping",
        "Round in progress" => "Session in progress",
        "Round limit reached" => "Session limit reached",
        "Cannot grab now" => "Grab unavailable",
        "Already shown" => "Cards already shown",
        "Too late to show" => "Too late to show cards",
        _ => "Action unavailable",
    }
}

pub fn seat(id: usize) -> String {
    if id == HUMAN {
        label::ME.into()
    } else {
        format!("P{id}")
    }
}

pub fn role(landlord: Option<usize>, seat: usize) -> &'static str {
    match landlord {
        Some(landlord) if landlord == seat => label::L,
        Some(_) => label::F,
        None => label::EMPTY,
    }
}

pub fn outcome(delta: i64) -> &'static str {
    if delta > 0 {
        label::SUCCESS
    } else {
        label::FAILED
    }
}

pub fn spring(spring: Spring) -> &'static str {
    match spring {
        Spring::Landlord => label::SPRING,
        Spring::Farmers => label::REVERSE_SPRING,
    }
}

pub fn level(level: Level) -> &'static str {
    match level {
        Level::Standard => label::STANDARD,
        Level::Relaxed => label::RELAXED,
        Level::Expert => label::EXPERT,
    }
}

pub fn pace(pace: Pace) -> &'static str {
    match pace {
        Pace::Natural => label::NATURAL,
        Pace::Quick => label::QUICK,
    }
}

pub fn switch(on: bool) -> &'static str {
    if on { label::ON } else { label::OFF }
}

pub fn appearance(appearance: Appearance) -> &'static str {
    match appearance {
        Appearance::Auto => label::AUTO,
        Appearance::Monochrome => label::MONOCHROME,
    }
}

/// Groups digits by four (万) as Chinese readers expect: 510015 is "51,0015".
pub fn number(value: i64) -> String {
    let digits = value.unsigned_abs().to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 4 + 1);
    if value < 0 {
        out.push('-');
    }
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(4) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// `number` with a sign on every value, for changes: "+51,0015", "-20", "+0".
pub fn signed(value: i64) -> String {
    if value < 0 {
        number(value)
    } else {
        format!("+{}", number(value))
    }
}

pub fn stake(base: u32) -> String {
    number(i64::from(base))
}

pub fn style(style: personality::Style) -> &'static str {
    match style {
        personality::Style::Balanced => label::BALANCED,
        personality::Style::Radical => label::RADICAL,
        personality::Style::Conservative => label::CONSERVATIVE,
    }
}

pub fn cap(cap: u32) -> String {
    if cap == 0 {
        label::OFF.to_owned()
    } else {
        format!("x{cap}")
    }
}

pub fn title(title: Title) -> String {
    format!("Lv{} {}", title.level, title.name)
}

pub fn kind(kind: Kind) -> &'static str {
    match kind {
        Kind::Single => "Single",
        Kind::Pair => "Pair",
        Kind::Triple => "Triple",
        Kind::TripleSingle => "Triple+1",
        Kind::TriplePair => "Triple+pair",
        Kind::Straight => "Straight",
        Kind::PairRun => "Pair run",
        Kind::TripleRun => "Airplane",
        Kind::AirplaneSingles => "Airplane+1s",
        Kind::AirplanePairs => "Airplane+pairs",
        Kind::FourSingles => "Four+2",
        Kind::FourPairs => "Four+2 pairs",
        Kind::Bomb => "Bomb",
        Kind::Rocket => "Rocket",
    }
}

pub fn record(record: Record) -> &'static str {
    match record {
        Record::BestScore => label::BEST_SCORE,
        Record::LargestGain => label::LARGEST_GAIN,
    }
}

#[derive(Clone, Copy)]
pub struct Theme {
    color: bool,
}

impl Theme {
    pub fn new(appearance: Appearance, allow_color: bool) -> Self {
        Self {
            color: appearance == Appearance::Auto && allow_color,
        }
    }

    pub fn terminal_allows_color() -> bool {
        let term = std::env::var("TERM").unwrap_or_default();
        let monochrome = std::env::var_os("NO_COLOR").is_some_and(|value| !value.is_empty())
            || term == "dumb"
            || term.ends_with("-mono");
        !monochrome
            && (term.contains("256color") || crossterm::style::available_color_count() >= 256)
    }

    pub fn heading(self) -> Style {
        Style::new().add_modifier(Modifier::BOLD)
    }

    pub fn active(self) -> Style {
        if self.color {
            self.heading()
                .fg(Color::Indexed(252))
                .bg(Color::Indexed(236))
        } else {
            self.heading()
        }
    }

    pub fn role(self, role: &str, active: bool) -> Style {
        match (self.color, role, active) {
            (true, label::L, _) => self
                .heading()
                .fg(Color::Indexed(221))
                .bg(Color::Indexed(237)),
            (true, label::F, true) => self.active().fg(Color::Indexed(110)),
            (true, label::F, false) => Style::new().fg(Color::Indexed(67)),
            (_, _, true) => self.active(),
            (_, label::L, false) => self.heading(),
            _ => Style::new(),
        }
    }

    pub fn score(self, score: i64) -> Style {
        match (self.color, score.signum()) {
            (true, 1) => Style::new().fg(Color::Indexed(71)),
            (true, -1) => Style::new().fg(Color::Indexed(167)),
            _ => Style::new(),
        }
    }

    /// A player close to going out.
    pub fn warning(self) -> Style {
        if self.color {
            Style::new()
                .fg(Color::Indexed(196))
                .add_modifier(Modifier::BOLD)
        } else {
            self.heading()
        }
    }

    /// A count in the card counter: red when all four of a rank are still
    /// out, through orange, yellow and green, to the plain foreground
    /// (white on a dark terminal) when none are.
    pub fn count(self, left: u8) -> Style {
        if !self.color {
            return if left == 0 {
                Style::new()
            } else {
                self.heading()
            };
        }
        match left {
            0 => Style::new(),
            1 => Style::new().fg(Color::Indexed(78)),
            2 => Style::new().fg(Color::Indexed(220)),
            3 => Style::new().fg(Color::Indexed(208)),
            _ => Style::new()
                .fg(Color::Indexed(196))
                .add_modifier(Modifier::BOLD),
        }
    }

    pub fn selection(self) -> Style {
        Style::new().add_modifier(Modifier::REVERSED)
    }
}
