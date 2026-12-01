use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use rand::{SeedableRng, rngs::StdRng};
use ratatui::{Terminal, backend::TestBackend};
use vbcparter::{
    ai,
    cards::{Cards, rank_of},
    douzero,
    game::{Game, HUMAN, Phase, PlayerView, Target},
    input::{App, Command, decode},
    personality::Style,
    roster::{self, Engine},
    session::Session,
    tui,
};

fn cards(text: &str) -> Cards {
    let mut cards = Cards::default();
    for rank in text.chars() {
        cards.0[rank_of(rank).unwrap()] += 1;
    }
    cards
}

fn key(code: KeyCode) -> Command {
    decode(KeyEvent::new(code, KeyModifiers::NONE)).unwrap()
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

/// Plays sessions to the end with the AI driving every seat.
fn finish(app: &mut App, rng: &mut StdRng) {
    let mut save = |_: &Session| Ok(());
    while !matches!(app.game().phase(), Phase::Finished(_)) {
        if app.has_ai_turn() {
            assert!(app.advance_ai(rng, &mut save));
            continue;
        }
        let command = match app.game().phase() {
            Phase::Bidding if app.game().bid_value() == 0 => Command::Rank('1'),
            Phase::Bidding | Phase::Grabbing => Command::Pass,
            _ => {
                app.handle(Command::Hint, rng, &mut save);
                if app.selected().is_empty() {
                    Command::Pass
                } else {
                    Command::Enter
                }
            }
        };
        app.handle(command, rng, &mut save);
    }
}

/// The position from exported session 0023: L has one card after bombing.
fn game_23() -> PlayerView {
    let history: Vec<Cards> = [
        "55667788", "", "", "QQ", "", "22", "9999", "", "", "J", "2", "", "AAAA",
    ]
    .into_iter()
    .map(cards)
    .collect();
    let mut played = Cards::default();
    history.iter().for_each(|&c| played.add(c));
    PlayerView {
        seat: 1,
        hand: cards("33346788TTTJJKNM"),
        counts: [1, 16, 15],
        landlord: Some(0),
        high_bid: 3,
        bidder: Some(0),
        revealed_bottom: Some(cards("4QA")),
        target: Some(Target {
            seat: 0,
            cards: cards("AAAA"),
        }),
        played,
        shown: None,
        history,
    }
}

#[test]
fn close_calls_follow_the_personality() {
    let view = game_23();
    let pick = |style| douzero::choose_styled(&view, style).map(|p| p.cards);
    assert_eq!(pick(Style::Balanced), None);
    assert_eq!(pick(Style::Conservative), None);
    assert_eq!(pick(Style::Radical), Some(cards("NM")));
}

#[test]
fn bidding_and_grabbing_follow_the_bid_shift() {
    let mut view = game_23();
    view.landlord = None;
    view.target = None;
    view.high_bid = 0;
    // A middling hand: the more a persona shifts down, the higher it bids.
    view.hand = cards("3334567899TJQKAA2");
    let bids: Vec<u8> = [3, 0, -3]
        .into_iter()
        .map(|shift| ai::bid_shifted(&view, shift))
        .collect();
    assert!(bids[0] <= bids[1] && bids[1] <= bids[2], "{bids:?}");
    assert!(bids[0] < bids[2], "{bids:?}");
    // Strength 14: grabs from 15 + shift.
    view.hand = cards("34567899TJQKAA22N");
    assert!(ai::grab_shifted(&view, -3));
    assert!(!ai::grab_shifted(&view, 0));
    assert!(!ai::grab_shifted(&view, 3));
}

#[test]
fn the_roster_sets_skill_by_tier_and_bans_by_score() {
    let roster = roster::roster();
    assert_eq!(roster.len(), 16);
    let engine = |id: &str| roster::find(id).unwrap().engine();
    assert_eq!(engine("gao-yuan"), Engine::Standard);
    assert_eq!(engine("jue-kai"), Engine::Standard);
    assert_eq!(engine("a-jiu"), Engine::Expert);
    assert_eq!(engine("wo-ai-pei-er"), Engine::Expert);
    for (score, days) in [
        (0, None),
        (-1, Some(1)),
        (-10_000, Some(1)),
        (-10_001, Some(3)),
        (-1_000_000, Some(3)),
        (-1_000_001, Some(7)),
    ] {
        assert_eq!(roster::ban_days(score), days, "{score}");
    }
    assert_eq!(roster::date(0), "1970-01-01");
    assert_eq!(roster::date(20_418), "2025-11-26");
    assert_eq!(roster::date(-1), "1969-12-31");
    assert_eq!(roster::date(11_016), "2000-02-29");
    let mut rng = StdRng::seed_from_u64(1);
    for persona in roster {
        let score = persona.initial_score(&mut rng);
        assert!(
            (persona.score[0]..=persona.score[1]).contains(&score),
            "{}",
            persona.name
        );
    }
}

fn seat(session: &mut Session, seat: usize, id: &str, today: i64) {
    // Free the persona first if it sits in the other seat.
    if session.persona(3 - seat).unwrap().id == id {
        session.next_player(3 - seat, today).unwrap();
    }
    for _ in 0..roster::roster().len() {
        if session.persona(seat).unwrap().id == id {
            return;
        }
        session.next_player(seat, today).unwrap();
    }
    panic!("could not seat {id}");
}

#[test]
fn players_keep_scores_get_banned_and_come_back() {
    let today = 20_000;
    let mut rng = StdRng::seed_from_u64(2);
    let mut session = Session::from(Game::new(&mut rng));
    session.refresh_players(today, &mut rng);
    assert_eq!(session.players().len(), 16);
    let p1 = session.persona(1).unwrap().id.clone();
    let p2 = session.persona(2).unwrap().id.clone();
    assert_ne!(p1, p2);
    // Seated scores are the persona records.
    assert_eq!(session.game.scores()[1], session.player(&p1).unwrap().score);

    // Seats stay through many sessions while scores carry on.
    let mut app = App::new(session);
    app.today = today;
    let mut save = |_: &Session| Ok(());
    for _ in 0..4 {
        finish(&mut app, &mut rng);
        let scores = app.game().scores();
        if app.session().out_for_today(today) {
            break;
        }
        if (1..3).any(|seat| scores[seat] < 0) {
            break;
        }
        app.handle(Command::Enter, &mut rng, &mut save);
        app.handle(Command::Enter, &mut rng, &mut save);
        assert_eq!(app.session().persona(1).unwrap().id, p1);
        assert_eq!(app.session().persona(2).unwrap().id, p2);
        assert_eq!(app.game().scores()[1], scores[1]);
        assert_eq!(app.game().scores()[2], scores[2]);
    }

    // A player below zero is banned, replaced at the next deal, and comes
    // back with a fresh score once the ban ends.
    let mut session = app.session().clone();
    let id = session.persona(1).unwrap().id.clone();
    session.game = Game::new(&mut rng);
    session.refresh_players(today, &mut rng);
    let mut finished = session.game.clone();
    // Play this deal out, then mark P1 as having lost heavily.
    while !matches!(finished.phase(), Phase::Finished(_)) {
        let s = finished.turn();
        let view = finished.view(s);
        match finished.phase() {
            Phase::Bidding => finished
                .bid(
                    s,
                    ai::bid(&view).max(u8::from(view.high_bid == 0 && s == HUMAN)),
                    &mut rng,
                )
                .unwrap(),
            Phase::Grabbing => finished.grab(s, false).unwrap(),
            _ => match ai::choose(&view) {
                Some(p) => finished.play(s, p.cards).unwrap(),
                None => finished.pass(s).unwrap(),
            },
        }
    }
    session.game = finished;
    let mut json = serde_json::to_value(&session).unwrap();
    json["game"]["scores"][1] = (-20_000).into();
    let mut session: Session = serde_json::from_value(json).unwrap();
    session.settle_players(today);
    assert_eq!(session.player(&id).unwrap().banned_until, Some(today + 3));
    assert!(!session.available(&id, today));
    session.game.next_round(&mut rng).unwrap();
    let notes = session.refresh_players(today, &mut rng);
    assert_ne!(session.persona(1).unwrap().id, id);
    assert!(
        notes.iter().any(|note| note.contains("is banned until")),
        "{notes:?}"
    );
    // The banned player cannot be picked either.
    for _ in 0..20 {
        session.next_player(1, today).unwrap();
        assert_ne!(session.persona(1).unwrap().id, id);
    }
    // Three days later the player is back with a score from its range.
    let notes = session.refresh_players(today + 3, &mut rng);
    let persona = roster::find(&id).unwrap();
    let record = session.player(&id).unwrap();
    assert_eq!(record.banned_until, None);
    assert!((persona.score[0]..=persona.score[1]).contains(&record.score));
    assert!(
        notes.iter().any(|note| note.contains("is back")),
        "{notes:?}"
    );
}

#[test]
fn the_players_screen_shows_details_and_changes_seats() {
    let today = 20_000;
    let mut rng = StdRng::seed_from_u64(3);
    let mut session = Session::from(Game::new(&mut rng));
    session.refresh_players(today, &mut rng);
    seat(&mut session, 1, "xiao-yao", today);
    seat(&mut session, 2, "ke-jie", today);
    let mut app = App::new(session);
    app.today = today;
    let mut save = |_: &Session| Ok(());
    let table = screen_text(&mut app, 68, 22);
    assert!(
        table.contains("Opponents   P1 Xiao Yao   P2 Ke Jie   (F5 Players)"),
        "{table}"
    );

    app.handle(key(KeyCode::F(5)), &mut rng, &mut save);
    let screen = screen_text(&mut app, 68, 60);
    println!("{screen}");
    for text in [
        "P1  Xiao Yao",
        "Outspoken \"大 嘴 遥 \"",
        "Talkative, confident",
        "Plays      Expert (DouZero), Radical",
        "P2  Ke Jie",
        "Deep calculation, slow and careful",
        "Roster",
        "1 Next P1   2 Next P2   7 New players",
    ] {
        assert!(screen.contains(text), "{text}: {screen}");
    }
    // Before anyone bids, 1 seats the next available player at once.
    app.handle(Command::Rank('1'), &mut rng, &mut save);
    assert_eq!(app.session().persona(1).unwrap().id, "ma-xiaoxing");
    assert_eq!(app.message, "Saved");
    // 7 seats two random players.
    app.handle(Command::Rank('7'), &mut rng, &mut save);
    assert_ne!(
        app.session().persona(1).unwrap().id,
        app.session().persona(2).unwrap().id
    );
    // Once a bid is made, seats wait for the next session.
    app.handle(key(KeyCode::Esc), &mut rng, &mut save);
    while app.game().untouched() {
        if app.has_ai_turn() {
            app.advance_ai(&mut rng, &mut save);
        } else {
            app.handle(Command::Rank('1'), &mut rng, &mut save);
        }
    }
    app.handle(key(KeyCode::F(5)), &mut rng, &mut save);
    let before = app.session().persona(1).unwrap().id.clone();
    app.handle(Command::Rank('1'), &mut rng, &mut save);
    assert_eq!(app.message, "Change players between sessions");
    assert_eq!(app.session().persona(1).unwrap().id, before);
    // Narrow terminals wrap the Chinese text without splitting it.
    let narrow = screen_text(&mut app, 30, 80);
    assert!(narrow.contains("P1"), "{narrow}");
}

#[test]
fn a_radical_landlord_shows_a_strong_hand() {
    // Find a deal where a Radical persona in P1 is landlord with a strong hand.
    let today = 20_000;
    let mut rng = StdRng::seed_from_u64(4);
    for _ in 0..3000 {
        let mut session = Session::from(Game::new(&mut rng));
        session.refresh_players(today, &mut rng);
        seat(&mut session, 1, "shen-zhi-1-shou-2", today);
        if session.game.turn() != 1 {
            continue;
        }
        session.game.bid(1, 3, &mut rng).unwrap();
        while session.game.phase() == Phase::Grabbing {
            let s = session.game.turn();
            session.game.grab(s, false).unwrap();
        }
        if !ai::wants_show(&session.game.view(1), Style::Radical) {
            continue;
        }
        assert!(!ai::wants_show(&session.game.view(1), Style::Balanced));
        let mut app = App::new(session);
        app.today = today;
        assert!(app.advance_ai(&mut rng, &mut |_: &Session| Ok(())));
        assert_eq!(app.game().shown(), (2, Some(1)));
        let table = screen_text(&mut app, 68, 24);
        assert!(table.contains("Show x2 (P1)"), "{table}");
        assert!(
            table.contains(&format!("Shown       P1 {}", app.game().hand(1).display())),
            "{table}"
        );
        return;
    }
    panic!("no deal with a strong Radical landlord");
}
