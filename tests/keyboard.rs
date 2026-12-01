use std::io;

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use rand::{SeedableRng, rngs::StdRng};
use ratatui::{Terminal, backend::TestBackend, style::Modifier};
use vbcparter::{
    cards::{Cards, rank_of},
    game::{Game, HUMAN, Phase},
    input::{App, Command, Effect, Screen, decode},
    rules::{classify, legal_plays},
    session::{Appearance, Session},
    tui,
};

fn human_starts() -> (App, StdRng) {
    let mut rng = StdRng::seed_from_u64(48);
    loop {
        let game = Game::new(&mut rng);
        // Neither AI would grab, so bidding 3 makes ME the landlord.
        let weak = |seat| !vbcparter::ai::grab(&game.view(seat));
        if game.turn() == HUMAN
            && game.hand(HUMAN).0[rank_of('T').unwrap()] >= 2
            && weak(1)
            && weak(2)
        {
            return (App::new(game), rng);
        }
    }
}

fn keyboard(code: KeyCode, modifiers: KeyModifiers) -> Command {
    decode(KeyEvent::new(code, modifiers)).unwrap()
}

fn key(code: KeyCode) -> Command {
    keyboard(code, KeyModifiers::NONE)
}

#[test]
fn decodes_keyboard_only_bindings() {
    use KeyCode::*;
    for (code, expected) in [
        (Char('3'), Command::Rank('3')),
        (Char('t'), Command::Rank('t')),
        (Char(' '), Command::Pass),
        (Enter, Command::Enter),
        (Tab, Command::Hint),
        (Backspace, Command::Undo),
        (Esc, Command::Clear),
        (Up, Command::ScrollUp),
        (Down, Command::ScrollDown),
        (F(1), Command::Open(Screen::Help)),
        (F(2), Command::Open(Screen::Profile)),
        (F(3), Command::Open(Screen::Settings)),
        (F(4), Command::Open(Screen::History)),
    ] {
        assert_eq!(key(code), expected);
    }
    for (code, expected) in [
        ('s', Command::Save),
        ('q', Command::Quit),
        ('z', Command::Suspend),
    ] {
        assert_eq!(keyboard(Char(code), KeyModifiers::CONTROL), expected);
    }
    for rank in vbcparter::cards::RANKS {
        assert_eq!(
            keyboard(Char(rank), KeyModifiers::SHIFT),
            Command::Rank(rank)
        );
        let lower = rank.to_ascii_lowercase();
        assert_eq!(
            keyboard(Char(lower), KeyModifiers::NONE),
            Command::Rank(lower)
        );
    }
    assert!(decode(KeyEvent::new(Char('t'), KeyModifiers::ALT)).is_none());
    assert!(decode(KeyEvent::new(Char('x'), KeyModifiers::NONE)).is_none());
    assert!(
        decode(KeyEvent::new_with_kind(
            Char('3'),
            KeyModifiers::NONE,
            KeyEventKind::Release
        ))
        .is_none()
    );
    assert!(
        decode(KeyEvent::new_with_kind(
            Char('3'),
            KeyModifiers::NONE,
            KeyEventKind::Repeat
        ))
        .is_some()
    );
}

#[test]
fn selection_highlights_caps_and_undoes_in_input_order() {
    let (mut app, mut rng) = human_starts();
    let mut save = |_: &Session| Ok(());
    app.handle(key(KeyCode::F(3)), &mut rng, &mut save);
    app.handle(key(KeyCode::Char('2')), &mut rng, &mut save);
    assert_eq!(app.session().settings.appearance, Appearance::Monochrome);
    app.handle(key(KeyCode::Esc), &mut rng, &mut save);
    app.handle(key(KeyCode::Char('3')), &mut rng, &mut save);
    while app.advance_ai(&mut rng, &mut save) {}
    let rank = rank_of('T').unwrap();
    for i in 0..8 {
        let input = if i % 2 == 0 { 't' } else { 'T' };
        app.handle(key(KeyCode::Char(input)), &mut rng, &mut save);
    }
    let tens = app.game().hand(HUMAN).0[rank];
    assert_eq!(app.selected().0[rank], tens);
    let other = app.game().hand(HUMAN).ranks().find(|&r| r != rank).unwrap();
    app.handle(
        Command::Rank(vbcparter::cards::RANKS[other]),
        &mut rng,
        &mut save,
    );
    app.handle(key(KeyCode::Backspace), &mut rng, &mut save);
    assert_eq!(app.selected().len(), usize::from(tens));
    app.handle(key(KeyCode::Backspace), &mut rng, &mut save);
    assert_eq!(app.selected().0[rank], tens - 1);

    for (width, height) in [(80, 24), (20, 8), (12, 5)] {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| tui::render(frame, &mut app)).unwrap();
        let reversed = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .filter(|cell| cell.modifier.contains(Modifier::REVERSED))
            .collect::<Vec<_>>();
        assert_eq!(reversed.len(), usize::from(tens - 1));
        assert!(reversed.iter().all(|cell| cell.symbol() == "T"));
        assert!(
            terminal
                .backend()
                .buffer()
                .content
                .iter()
                .all(|cell| cell.fg == ratatui::style::Color::Reset
                    && cell.bg == ratatui::style::Color::Reset)
        );
    }

    app.handle(key(KeyCode::Esc), &mut rng, &mut save);
    assert_eq!(app.selected(), Cards::default());
}

#[test]
fn invalid_submission_and_invalid_pass_keep_selection() {
    let (mut app, mut rng) = human_starts();
    let mut saved = 0;
    let mut save = |_: &Session| {
        saved += 1;
        Ok(())
    };
    app.handle(Command::Rank('3'), &mut rng, &mut save);
    while app.advance_ai(&mut rng, &mut save) {}
    let first = app.game().hand(HUMAN).ranks().next().unwrap();
    let second = app
        .game()
        .hand(HUMAN)
        .ranks()
        .find(|&rank| rank != first)
        .unwrap();
    for rank in [first, second] {
        app.handle(
            Command::Rank(vbcparter::cards::RANKS[rank]),
            &mut rng,
            &mut save,
        );
    }
    let selection = app.selected();
    let snapshot = app.game().clone();
    app.handle(Command::Enter, &mut rng, &mut save);
    assert_eq!(app.message, "Invalid selection");
    assert_eq!(app.selected(), selection);
    app.handle(Command::Pass, &mut rng, &mut save);
    assert_eq!(app.message, "Apply before skipping");
    assert_eq!(app.selected(), selection);
    assert_eq!(app.game(), &snapshot);
    // The bid, then both AI grab decisions.
    assert_eq!(saved, 3);
}

#[test]
fn hints_cycle_without_playing_and_enter_commits() {
    let (mut app, mut rng) = human_starts();
    let mut saves = Vec::new();
    let mut save = |game: &Session| {
        saves.push(game.clone());
        Ok(())
    };
    app.handle(Command::Rank('3'), &mut rng, &mut save);
    while app.advance_ai(&mut rng, &mut save) {}
    let before = app.game().clone();
    let expected = legal_plays(before.hand(HUMAN), None).len();
    let mut hints = std::collections::HashSet::new();
    let mut first = None;
    for _ in 0..expected {
        app.handle(Command::Hint, &mut rng, &mut save);
        first.get_or_insert(app.selected());
        assert!(hints.insert(app.selected()));
        assert!(classify(app.selected()).is_some());
        assert_eq!(app.game(), &before);
    }
    app.handle(Command::Hint, &mut rng, &mut save);
    assert_eq!(Some(app.selected()), first);
    app.handle(Command::Enter, &mut rng, &mut save);
    assert_ne!(app.game(), &before);
    assert!(app.selected().is_empty());
    // The bid, both AI grab decisions, then the play.
    assert_eq!(saves.len(), 4);
    assert_eq!(saves.last(), Some(app.session()));
}

#[test]
fn save_errors_allow_retries_and_quit_only_after_success() {
    let (mut app, mut rng) = human_starts();
    let mut save = |_: &Session| Ok(());
    app.handle(Command::Rank('3'), &mut rng, &mut save);
    while app.advance_ai(&mut rng, &mut save) {}
    app.handle(Command::Hint, &mut rng, &mut save);
    let selected = app.selected();
    let before = app.game().clone();
    let mut fail = |_: &Session| Err(io::Error::other("test failure"));
    assert_eq!(
        app.handle(Command::Enter, &mut rng, &mut fail),
        Effect::Continue
    );
    assert_eq!(app.selected(), selected);
    assert_eq!(app.game(), &before);
    assert_eq!(
        app.handle(Command::Quit, &mut rng, &mut fail),
        Effect::Continue
    );
    assert_eq!(app.message, "Save failed");
    assert_eq!(
        app.handle(Command::Save, &mut rng, &mut save),
        Effect::Continue
    );
    assert_eq!(app.message, "Saved");
    assert_eq!(app.handle(Command::Quit, &mut rng, &mut save), Effect::Quit);
    assert_eq!(
        app.handle(Command::Suspend, &mut rng, &mut save),
        Effect::Suspend
    );
}

#[test]
fn keyboard_drives_a_full_round_with_automatic_ai_and_autosave() {
    let directory = tempfile::tempdir().unwrap();
    let store = vbcparter::persistence::Store::open(directory.path()).unwrap();
    let (app, mut rng) = human_starts();
    // Start today's scores, so the next deal carries them on.
    let mut session = app.session().clone();
    assert!(session.refresh_day(vbcparter::day::today()));
    session.refresh_players(vbcparter::day::today(), &mut rng);
    let mut app = App::new(session);
    let mut save = |game: &Session| store.save(game);
    app.handle(key(KeyCode::Char('3')), &mut rng, &mut save);
    for _ in 0..140 {
        if matches!(app.game().phase(), Phase::Finished(_)) {
            break;
        }
        if app.has_ai_turn() {
            assert!(app.advance_ai(&mut rng, &mut save));
        } else {
            app.handle(key(KeyCode::Tab), &mut rng, &mut save);
            let action = if app.selected().is_empty() {
                KeyCode::Char(' ')
            } else {
                KeyCode::Enter
            };
            app.handle(key(action), &mut rng, &mut save);
        }
        assert_eq!(store.load().unwrap().as_ref(), Some(app.session()));
    }
    assert!(matches!(app.game().phase(), Phase::Finished(_)));
    let scores = app.game().scores();
    // The first Enter reveals the hands, the second deals.
    app.handle(key(KeyCode::Enter), &mut rng, &mut save);
    assert!(app.revealed);
    assert!(matches!(app.game().phase(), Phase::Finished(_)));
    app.handle(key(KeyCode::Enter), &mut rng, &mut save);
    assert!(!app.revealed);
    assert_eq!(app.game().phase(), Phase::Bidding);
    assert_eq!(app.game().round(), 2);
    assert_eq!(app.game().scores(), scores);
    assert_eq!(store.load().unwrap().as_ref(), Some(app.session()));
}

fn screen_text(app: &mut App, width: u16, height: u16) -> String {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| tui::render(frame, app)).unwrap();
    terminal
        .backend()
        .buffer()
        .content
        .chunks(usize::from(width))
        .map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>())
        .map(|line| line.trim_end().to_owned())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn screens_preserve_selection_and_save_settings() {
    use vbcparter::session::Level;

    let directory = tempfile::tempdir().unwrap();
    let store = vbcparter::persistence::Store::open(directory.path()).unwrap();
    let mut save = |session: &Session| store.save(session);
    let (mut app, mut rng) = human_starts();
    let bidding = screen_text(&mut app, 52, 16);
    assert!(!bidding.contains("Reserve"));
    app.handle(key(KeyCode::Char('3')), &mut rng, &mut save);
    while app.advance_ai(&mut rng, &mut save) {}
    app.handle(key(KeyCode::Tab), &mut rng, &mut save);
    let selection = app.selected();
    let before = app.game().clone();
    let table = screen_text(&mut app, 52, 16);
    assert!(table.contains("Session 001"));
    assert!(table.contains("ID    NAME      TYPE  LEFT LAST"), "{table}");
    assert!(
        table.contains("> ME  Me        L     20   Ready"),
        "{table}"
    );
    assert!(table.contains("Available   "));
    let reserve = app.game().revealed_bottom().unwrap().display();
    let divider = "-".repeat(52);
    assert!(table.contains(&format!(
        "\n{divider}\nReserve     {reserve}\n{divider}\nID"
    )));
    let compact = screen_text(&mut app, 26, 9);
    let divider = "-".repeat(26);
    let (_, compact_table) = compact
        .split_once(&format!("Reserve   {reserve}\n{divider}\n"))
        .expect("the compact layout separates Reserve from the table");
    assert!(compact_table.contains("Target"));
    assert!(!table.contains("Selection"));
    assert!(table.contains("Enter Apply   Tab Suggest   Space Skip   Esc Clear"));

    for (number, screen, content) in [
        (1, Screen::Help, "Selection"),
        (2, Screen::Profile, "Success Rate"),
        (4, Screen::History, "No recorded sessions"),
    ] {
        app.handle(key(KeyCode::F(number)), &mut rng, &mut save);
        assert_eq!(app.screen, screen);
        assert!(screen_text(&mut app, 52, 18).contains(content));
        app.handle(key(KeyCode::Enter), &mut rng, &mut save);
        assert_eq!(app.game(), &before);
    }
    app.handle(key(KeyCode::F(3)), &mut rng, &mut save);
    assert_eq!(app.screen, Screen::Settings);
    let mut fail = |_: &Session| Err(io::Error::other("test failure"));
    app.handle(key(KeyCode::Char('1')), &mut rng, &mut fail);
    assert_eq!(app.session().settings.level, Level::Standard);
    app.handle(key(KeyCode::Char('1')), &mut rng, &mut save);
    app.handle(key(KeyCode::Char('2')), &mut rng, &mut save);
    let settings = screen_text(&mut app, 52, 12);
    assert!(settings.contains("1 Hints     Expert (DouZero)"));
    assert!(settings.contains("2 Theme     Monochrome"));
    assert_eq!(store.load().unwrap().as_ref(), Some(app.session()));

    app.handle(key(KeyCode::Esc), &mut rng, &mut save);
    assert_eq!(app.screen, Screen::Table);
    assert_eq!(app.game(), &before);
    assert_eq!(app.selected(), selection);
}

#[test]
fn result_profiles_and_history_show_record_values() {
    use vbcparter::session::{Improvement, Record};

    let (app, mut rng) = human_starts();
    let mut session = app.session().clone();
    let win_as_landlord = |game: &mut Game, rng: &mut StdRng, bid| {
        while game.turn() != HUMAN {
            game.bid(game.turn(), 0, rng).unwrap();
        }
        game.bid(HUMAN, bid, rng).unwrap();
        while game.phase() == Phase::Bidding {
            game.bid(game.turn(), 0, rng).unwrap();
        }
        while game.phase() == Phase::Grabbing {
            game.grab(game.turn(), false).unwrap();
        }
        while game.phase() == Phase::Playing {
            let mut single = Cards::default();
            single.0[game.hand(HUMAN).ranks().next().unwrap()] = 1;
            game.play(HUMAN, single).unwrap();
            if game.phase() == Phase::Playing {
                game.pass(game.turn()).unwrap();
                game.pass(game.turn()).unwrap();
            }
        }
    };
    win_as_landlord(&mut session.game, &mut rng, 3);
    assert!(session.record_result());
    assert!(!session.record_result());
    assert_eq!(
        session.new_records(),
        [
            Improvement {
                record: Record::BestScore,
                previous: 0,
                current: 12
            },
            Improvement {
                record: Record::LargestGain,
                previous: 0,
                current: 12
            },
        ]
    );
    let mut app = App::new(session);
    let mut save = |_: &Session| Ok(());
    // First the table as the game ended: each player's last play.
    let finish = screen_text(&mut app, 52, 18);
    assert!(
        finish.contains("ID    NAME      TYPE  LEFT LAST"),
        "{finish}"
    );
    assert!(finish.contains("Enter Reveal hands"), "{finish}");
    assert!(!finish.contains("AVAILABLE"), "{finish}");
    app.handle(key(KeyCode::Enter), &mut rng, &mut save);
    let result = screen_text(&mut app, 52, 18);
    // At 52 columns a full hand leaves no room for NAME, so the column
    // steps aside rather than wrap the hands.
    assert!(result.contains("ID    TYPE  LEFT AVAILABLE"), "{result}");
    let hands = app.game().remaining_hands().unwrap();
    for (seat, id) in [(1, "P1"), (2, "P2")] {
        let row = format!("{id}    F     17   {}", hands[seat].display());
        assert!(result.contains(&row), "{row}\n{result}");
    }
    assert!(result.contains("ME    L     00   --"));
    // At 68 columns NAME and the hands both fit.
    let wide = screen_text(&mut app, 68, 18);
    assert!(
        wide.contains("ID    NAME      TYPE  LEFT AVAILABLE"),
        "{wide}"
    );
    assert!(
        wide.contains(&format!(
            "P1    Gao Yuan  F     17   {}",
            hands[1].display()
        )),
        "{wide}"
    );
    for label in [
        "Success",
        "Total: 12  Change: +12 (2x3x2)",
        "NEW RECORD",
        "Largest Gain  +0 -> +12",
        "Enter Continue",
    ] {
        assert!(result.contains(label), "{label}: {result}");
    }
    assert!(!result.contains("Best Score"));

    app.handle(key(KeyCode::F(2)), &mut rng, &mut save);
    let profile = screen_text(&mut app, 52, 18);
    assert!(profile.contains("Success Rate  100%"));
    assert!(profile.contains("Records"));
    assert!(profile.contains("Best Score    +12"));
    app.handle(key(KeyCode::F(4)), &mut rng, &mut save);
    let history = screen_text(&mut app, 52, 18);
    assert!(history.contains("001     L    Success +12    +12"));

    let mut next = app.session().clone();
    next.game.next_round(&mut rng).unwrap();
    win_as_landlord(&mut next.game, &mut rng, 1);
    assert!(next.record_result());
    assert_eq!(next.game.scores()[HUMAN], 16);
    let mut app = App::new(next);
    let result = screen_text(&mut app, 52, 18);
    assert!(result.contains("Total: 16  Change: +4 (2x1x2)"), "{result}");
    assert!(!result.contains("+16"));
    assert!(!result.contains("NEW RECORD"));
    let compact = screen_text(&mut app, 20, 5);
    assert!(compact.contains("Change: +4"), "{compact}");
}
