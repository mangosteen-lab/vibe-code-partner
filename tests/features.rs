use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use rand::{SeedableRng, rngs::StdRng};
use ratatui::{Terminal, backend::TestBackend, style::Color};
use vbcparter::{
    ai,
    cards::{Cards, rank_of},
    game::{Game, HUMAN, Phase, PlayerView, Target},
    input::{App, Command, decode},
    presentation::Theme,
    session::{Appearance, Session, Stake, Title},
    tui,
};

fn cards(text: &str) -> Cards {
    let mut cards = Cards::default();
    for rank in text.chars() {
        cards.0[rank_of(rank).unwrap()] += 1;
    }
    cards
}

fn view(hand: &str, counts: [usize; 3], target: Option<(usize, &str)>) -> PlayerView {
    PlayerView {
        seat: 1,
        hand: cards(hand),
        counts,
        landlord: Some(1),
        high_bid: 1,
        bidder: Some(1),
        revealed_bottom: None,
        target: target.map(|(seat, text)| Target {
            seat,
            cards: cards(text),
        }),
        played: Cards::default(),
        shown: None,
        history: Vec::new(),
    }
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

/// Plays every seat with the standard AI until the round ends.
fn autoplay(game: &mut Game, rng: &mut StdRng) {
    while !matches!(game.phase(), Phase::Finished(_)) {
        let seat = game.turn();
        let view = game.view(seat);
        match game.phase() {
            Phase::Bidding => game
                .bid(
                    seat,
                    ai::bid(&view).max(u8::from(seat == HUMAN && view.high_bid == 0)),
                    rng,
                )
                .unwrap(),
            Phase::Grabbing => game.grab(seat, false).unwrap(),
            Phase::Playing => match ai::choose(&view) {
                Some(play) => game.play(seat, play.cards).unwrap(),
                None => game.pass(seat).unwrap(),
            },
            Phase::Finished(_) => unreachable!(),
        }
    }
}

#[test]
fn suggestions_use_the_lowest_kickers() {
    let best = |hand| ai::recommend(&view(hand, [15, 7, 15], None))[0].cards;
    assert_eq!(best("34777A2"), cards("3777"));
    assert_eq!(best("3477722"), cards("3777"));
    assert_eq!(best("4777A"), cards("4777"));
    assert_eq!(best("33447772"), cards("33777"));
}

#[test]
fn ai_keeps_its_control_card_when_leading() {
    let lead = |counts| ai::choose(&view("39M", counts, None)).unwrap().cards;
    assert_eq!(lead([10, 3, 10]), cards("3"));
    // Even with a one-card opponent next, burning M first gains nothing.
    assert_eq!(lead([10, 3, 1]), cards("9"));
    // An unbeatable card that leaves one finishing combo is played first.
    assert_eq!(lead_with("99M"), cards("M"));
    fn lead_with(hand: &str) -> Cards {
        ai::choose(&view(hand, [10, 3, 10], None)).unwrap().cards
    }
}

#[test]
fn stake_setting_scales_the_settlement() {
    let mut rng = StdRng::seed_from_u64(7);
    // The day starts at 100, which allows stakes up to 100.
    let mut session = Session::from(Game::new(&mut rng));
    assert!(session.refresh_day(vbcparter::day::today()));
    let mut app = App::new(session);
    let mut save = |_: &Session| Ok(());
    app.handle(key(KeyCode::F(3)), &mut rng, &mut save);
    app.handle(Command::Rank('3'), &mut rng, &mut save);
    assert_eq!(app.session().settings.stake, Stake::Ten);
    assert_eq!(app.game().base(), 10);
    assert!(screen_text(&mut app, 52, 12).contains("3 Stake     10   (max 100)"));
    app.handle(key(KeyCode::Esc), &mut rng, &mut save);
    assert!(screen_text(&mut app, 52, 16).contains("Stake 10"));

    let mut session = app.session().clone();
    autoplay(&mut session.game, &mut rng);
    let Phase::Finished(result) = session.game.phase() else {
        unreachable!()
    };
    assert_eq!(result.base, 10);
    assert!(result.delta.iter().all(|delta| delta % 10 == 0));

    // Changing the stake mid-session waits for the next session.
    let score = session.game.scores()[HUMAN];
    let expected = Stake::Ten.next_allowed(score);
    let mut app = App::new(session);
    app.handle(key(KeyCode::F(3)), &mut rng, &mut save);
    app.handle(Command::Rank('3'), &mut rng, &mut save);
    assert_eq!(app.session().settings.stake, expected);
    assert_eq!(app.game().base(), 10);
    assert!(app.message.contains("next session"), "{}", app.message);
    app.handle(key(KeyCode::Esc), &mut rng, &mut save);
    app.handle(key(KeyCode::Enter), &mut rng, &mut save);
    app.handle(key(KeyCode::Enter), &mut rng, &mut save);
    assert_eq!(app.game().phase(), Phase::Bidding);
    assert_eq!(app.game().base(), expected.base());
}

#[test]
fn result_screen_explains_the_final_play() {
    let mut rng = StdRng::seed_from_u64(11);
    let mut game = Game::new(&mut rng);
    autoplay(&mut game, &mut rng);
    let (play, beaten) = game.final_play().unwrap();
    let mut app = App::new(game);
    let screen = screen_text(&mut app, 64, 24);
    println!("{screen}");
    // Before Enter, LAST still shows the winning play and the play it beat.
    let row = |seat: usize| {
        let id = vbcparter::presentation::seat(seat);
        screen
            .lines()
            .find(|line| line.starts_with(&format!("{id:<6}")))
            .unwrap()
            .to_owned()
    };
    assert!(row(play.seat).ends_with(&play.cards.display()), "{screen}");
    let beaten = beaten.expect("this deal ends by beating a play");
    assert!(
        row(beaten.seat).ends_with(&beaten.cards.display()),
        "{screen}"
    );
    let final_line = screen
        .lines()
        .find(|line| line.starts_with("Final"))
        .unwrap();
    assert!(final_line.contains(&play.cards.display()), "{screen}");
    assert!(final_line.contains(" beat ") || final_line.contains(" led "));
}

#[test]
fn titles_follow_score_thresholds() {
    let level = |score| Title::for_score(score).level;
    let cases = [
        (-1_000_001, 1),
        (-1_000_000, 2),
        (-10_001, 2),
        (-10_000, 3),
        (-101, 3),
        (-100, 4),
        (-1, 4),
        (0, 5),
        (100, 5),
        (101, 6),
        (10_000, 6),
        (10_001, 7),
        (1_000_000, 7),
        (1_000_001, 8),
    ];
    for (score, expected) in cases {
        assert_eq!(level(score), expected, "{score}");
    }
    let mut rng = StdRng::seed_from_u64(3);
    let mut app = App::new(Game::new(&mut rng));
    let mut save = |_: &Session| Ok(());
    app.handle(key(KeyCode::F(2)), &mut rng, &mut save);
    assert!(screen_text(&mut app, 52, 18).contains("Title         Lv5 Villager"));
}

#[test]
fn low_card_counts_use_the_warning_style() {
    assert_eq!(
        Theme::new(Appearance::Auto, true).warning().fg,
        Some(Color::Indexed(196))
    );
}

#[test]
fn saves_without_a_stake_load_at_base_one() {
    let mut rng = StdRng::seed_from_u64(5);
    let mut game = Game::new(&mut rng);
    autoplay(&mut game, &mut rng);
    let mut json = serde_json::to_value(Session::from(game)).unwrap();
    let object = json["game"].as_object_mut().unwrap();
    for field in [
        "base",
        "beaten",
        "cap",
        "grabs",
        "caller",
        "grab_step",
        "show",
        "shown_by",
        "history",
        "dealt",
        "auction",
    ] {
        object.remove(field);
    }
    json["game"]["phase"]["Finished"]
        .as_object_mut()
        .unwrap()
        .remove("base");
    json["settings"].as_object_mut().unwrap().remove("stake");
    json["settings"].as_object_mut().unwrap().remove("cap");
    let dir = tempfile::tempdir().unwrap();
    let mut save = serde_json::Map::new();
    save.insert("version".into(), 2.into());
    save.extend(json.as_object().unwrap().clone());
    std::fs::write(
        dir.path().join("game.json"),
        serde_json::to_string(&save).unwrap(),
    )
    .unwrap();
    let session = vbcparter::persistence::Store::open(dir.path())
        .unwrap()
        .load()
        .unwrap()
        .unwrap();
    assert_eq!(session.game.base(), 1);
    assert_eq!(session.settings.stake, Stake::One);
    assert!(session.game.final_play().unwrap().1.is_none());
    assert_eq!(session.game.cap(), 0);
    assert_eq!(session.game.shown(), (1, None));
    assert_eq!(
        vbcparter::export::export(&session),
        Err("This session was saved without its deal")
    );
}

#[test]
fn header_separates_total_from_the_round_value() {
    let mut rng = StdRng::seed_from_u64(21);
    let mut game = Game::new(&mut rng);
    game.set_base(1000).unwrap();
    while game.turn() != HUMAN {
        game.bid(game.turn(), 0, &mut rng).unwrap();
    }
    game.bid(HUMAN, 3, &mut rng).unwrap();
    while game.phase() == Phase::Grabbing {
        game.grab(game.turn(), false).unwrap();
    }
    let mut app = App::new(game);
    let screen = screen_text(&mut app, 64, 16);
    println!("{screen}");
    assert!(
        screen.contains("Total: 0  Round: 6000 (1x3000x2)"),
        "{screen}"
    );
    let narrow = screen_text(&mut app, 24, 16);
    println!("{narrow}");
    assert!(
        narrow.contains("\nTotal: 0\nRound: 6000 (1x3000x2)"),
        "{narrow}"
    );
}

/// Bids 1 from the starter and has the others pass, leaving the grab step.
fn to_grabbing(rng: &mut StdRng) -> (Game, usize) {
    let mut game = Game::new(rng);
    let caller = game.turn();
    game.bid(caller, 1, rng).unwrap();
    game.bid(game.turn(), 0, rng).unwrap();
    game.bid(game.turn(), 0, rng).unwrap();
    assert_eq!(game.phase(), Phase::Grabbing);
    (game, caller)
}

#[test]
fn grabs_double_and_move_the_landlord_seat() {
    use vbcparter::game::next;
    let mut rng = StdRng::seed_from_u64(31);

    // Nobody grabs: the caller is landlord after two decisions.
    let (mut game, caller) = to_grabbing(&mut rng);
    assert_eq!(game.turn(), next(caller));
    assert!(game.grab(caller, true).is_err());
    game.grab(next(caller), false).unwrap();
    game.grab(next(next(caller)), false).unwrap();
    assert_eq!(game.phase(), Phase::Playing);
    assert_eq!(game.landlord(), Some(caller));
    assert_eq!(game.multiplier(), 1);

    // Both grab and the caller grabs back: x8 and the caller keeps it.
    let (mut game, caller) = to_grabbing(&mut rng);
    game.grab(next(caller), true).unwrap();
    game.grab(next(next(caller)), true).unwrap();
    assert_eq!(game.turn(), caller);
    assert_eq!(game.revealed_bottom(), None);
    game.grab(caller, true).unwrap();
    assert_eq!(game.landlord(), Some(caller));
    assert_eq!(game.hand(caller).len(), 20);
    assert_eq!(game.multiplier(), 8);

    // One grab that the caller lets go: the grabber is landlord at x2.
    let (mut game, caller) = to_grabbing(&mut rng);
    game.grab(next(caller), true).unwrap();
    game.grab(next(next(caller)), false).unwrap();
    game.grab(caller, false).unwrap();
    assert_eq!(game.landlord(), Some(next(caller)));
    assert_eq!(game.multiplier(), 2);
    assert_eq!(game.bid_value(), 1);
}

#[test]
fn showing_cards_multiplies_by_when_it_happens() {
    let mut rng = StdRng::seed_from_u64(41);
    let (mut game, caller) = to_grabbing(&mut rng);
    game.show(HUMAN).unwrap();
    assert_eq!(game.shown(), (3, Some(HUMAN)));
    assert!(game.show(HUMAN).is_err());
    assert_eq!(game.multiplier(), 3);
    while game.phase() == Phase::Grabbing {
        game.grab(game.turn(), false).unwrap();
    }
    let view = game.view(next_seat(caller));
    assert_eq!(view.shown, Some((HUMAN, game.hand(HUMAN))));

    // Before the first play: x2. After it: too late.
    let (mut game, _) = to_grabbing(&mut rng);
    while game.phase() == Phase::Grabbing {
        game.grab(game.turn(), false).unwrap();
    }
    let mut early = game.clone();
    early.show(HUMAN).unwrap();
    assert_eq!(early.multiplier(), 2);
    let seat = game.turn();
    let lead = vbcparter::rules::legal_plays(game.hand(seat), None)[0].cards;
    game.play(seat, lead).unwrap();
    assert!(game.show(HUMAN).is_err());

    // Before the deal: x6, kept through a thrown-in redeal.
    let mut game = Game::new(&mut rng);
    autoplay(&mut game, &mut rng);
    game.next_round_showing(HUMAN, &mut rng).unwrap();
    assert_eq!(game.shown(), (6, Some(HUMAN)));
    for _ in 0..3 {
        game.bid(game.turn(), 0, &mut rng).unwrap();
    }
    assert_eq!(game.shown(), (6, Some(HUMAN)));
}

fn next_seat(seat: usize) -> usize {
    vbcparter::game::next(seat)
}

#[test]
fn cap_limits_the_multiplier() {
    use vbcparter::scoring::{Doubles, settle};
    let doubles = Doubles {
        grabs: 2,
        show: 6,
        bombs: 1,
        cap: 0,
    };
    assert_eq!(doubles.multiplier(true), 4 * 6 * 2 * 2);
    assert_eq!(Doubles { cap: 64, ..doubles }.multiplier(true), 64);
    assert_eq!(Doubles { cap: 64, ..doubles }.multiplier(false), 48);
    // bid 3 x base 1000 x 4(grab) x 2(bomb), landlord wins: farmers -24000 each.
    let result = settle(
        0,
        0,
        3,
        1000,
        Doubles {
            grabs: 2,
            bombs: 1,
            ..Doubles::default()
        },
        [3, 1, 1],
    );
    assert_eq!(result.delta, [48000, -24000, -24000]);

    let mut rng = StdRng::seed_from_u64(51);
    let mut app = App::new(Game::new(&mut rng));
    let mut save = |_: &Session| Ok(());
    app.handle(key(KeyCode::F(3)), &mut rng, &mut save);
    app.handle(Command::Rank('4'), &mut rng, &mut save);
    assert_eq!(app.game().cap(), 8);
    assert!(screen_text(&mut app, 52, 12).contains("4 Cap       x8"));
}

#[test]
fn keys_grab_and_show_from_the_table() {
    let mut rng = StdRng::seed_from_u64(61);
    let mut save = |_: &Session| Ok(());
    let mut game;
    loop {
        game = Game::new(&mut rng);
        if game.turn() != HUMAN {
            break;
        }
    }
    // An AI bids 1, the next passes; ME decides whether to grab.
    let caller = game.turn();
    game.bid(caller, 1, &mut rng).unwrap();
    while game.phase() == Phase::Bidding {
        let bid = 0;
        game.bid(game.turn(), bid, &mut rng).unwrap();
    }
    while game.turn() != HUMAN {
        game.grab(game.turn(), false).unwrap();
    }
    let mut app = App::new(game);
    let screen = screen_text(&mut app, 64, 20);
    println!("{screen}");
    assert!(screen.contains("G Grab"), "{screen}");
    assert!(screen.contains("S Show cards x3"), "{screen}");
    app.handle(key(KeyCode::Char('s')), &mut rng, &mut save);
    app.handle(key(KeyCode::Char('g')), &mut rng, &mut save);
    while app.advance_ai(&mut rng, &mut save) {}
    let screen = screen_text(&mut app, 64, 20);
    println!("{screen}");
    assert!(app.game().grabs() >= 1);
    assert!(screen.contains("Doubles"), "{screen}");
    assert!(screen.contains("Show x3 (ME)"), "{screen}");
}

#[test]
fn numbers_group_by_four_digits() {
    use vbcparter::presentation::{number, signed, stake};
    for (value, text) in [
        (0, "0"),
        (9999, "9999"),
        (1_0000, "1,0000"),
        (51_0015, "51,0015"),
        (1_2345_6789, "1,2345,6789"),
        (-24000, "-2,4000"),
        (i64::MIN, "-922,3372,0368,5477,5808"),
    ] {
        assert_eq!(number(value), text);
    }
    assert_eq!(signed(51_0015), "+51,0015");
    assert_eq!(signed(0), "+0");
    assert_eq!(signed(-20), "-20");
    assert_eq!(stake(10_000), "1,0000");
}

#[test]
fn large_scores_use_grouped_numbers_on_the_table() {
    let mut rng = StdRng::seed_from_u64(21);
    let mut game = Game::new(&mut rng);
    game.set_base(10_000).unwrap();
    while game.turn() != HUMAN {
        game.bid(game.turn(), 0, &mut rng).unwrap();
    }
    game.bid(HUMAN, 3, &mut rng).unwrap();
    while game.phase() == Phase::Grabbing {
        game.grab(game.turn(), false).unwrap();
    }
    let mut app = App::new(game);
    let screen = screen_text(&mut app, 64, 16);
    println!("{screen}");
    assert!(screen.contains("Round: 6,0000 (1x3,0000x2)"), "{screen}");
}

#[test]
fn nickname_can_be_set_in_settings_and_shows_on_the_table() {
    use vbcparter::{input::TextKey, persistence::Store, session::check_nickname};
    let mut rng = StdRng::seed_from_u64(12);
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    let mut app = App::new(Session::from(Game::new(&mut rng)));
    let mut save = |session: &Session| store.save(session);
    assert_eq!(app.session().nickname(), "Me");

    app.handle(key(KeyCode::F(3)), &mut rng, &mut save);
    assert!(screen_text(&mut app, 52, 14).contains("5 Nickname  Me"));
    app.handle(Command::Rank('5'), &mut rng, &mut save);
    assert_eq!(app.editing.as_deref(), Some("Me"));
    for _ in 0..2 {
        app.edit_text(TextKey::Backspace, &mut save);
    }
    // Letters that are game keys elsewhere (g, s, e, 3) are just text here.
    for ch in "gse3 小王".chars() {
        app.edit_text(TextKey::Char(ch), &mut save);
    }
    let editing = screen_text(&mut app, 52, 16);
    assert!(editing.contains("Nickname 7/14"), "{editing}");
    assert!(
        editing.contains("Enter Save   Backspace Delete   Esc Cancel"),
        "{editing}"
    );
    // Fifteen characters are one too many.
    for ch in "abcdefgh".chars() {
        app.edit_text(TextKey::Char(ch), &mut save);
    }
    assert_eq!(app.editing.as_ref().unwrap().chars().count(), 14);
    assert_eq!(app.message, "Nickname must be under 15 characters");
    app.edit_text(TextKey::Enter, &mut save);
    assert_eq!(app.editing, None);
    assert_eq!(app.session().nickname(), "gse3 小王abcdefg");

    // Esc throws an edit away; an empty name is refused.
    app.handle(Command::Rank('5'), &mut rng, &mut save);
    app.edit_text(TextKey::Char('x'), &mut save);
    app.edit_text(TextKey::Esc, &mut save);
    assert_eq!(app.session().nickname(), "gse3 小王abcdefg");
    app.handle(Command::Rank('5'), &mut rng, &mut save);
    for _ in 0..20 {
        app.edit_text(TextKey::Backspace, &mut save);
    }
    app.edit_text(TextKey::Enter, &mut save);
    assert_eq!(app.message, "Nickname cannot be empty");
    assert!(app.editing.is_some());
    for ch in "Sosohu".chars() {
        app.edit_text(TextKey::Char(ch), &mut save);
    }
    app.edit_text(TextKey::Enter, &mut save);
    app.handle(key(KeyCode::Esc), &mut rng, &mut save);

    // The table has a NAME column; the nickname survives a reload.
    let table = screen_text(&mut app, 68, 20);
    assert!(table.contains("ID    NAME      TYPE  LEFT LAST"), "{table}");
    assert!(
        table
            .lines()
            .any(|line| line.starts_with("ME    Sosohu    ")),
        "{table}"
    );
    let loaded = store.load().unwrap().unwrap();
    assert_eq!(loaded.nickname(), "Sosohu");
    assert_eq!(check_nickname("  Padded  "), Ok("Padded"));
    assert!(check_nickname("123456789012345").is_err());
    assert!(check_nickname("12345678901234").is_ok());
}

#[test]
fn reset_all_data_needs_confirming_and_starts_over() {
    use vbcparter::persistence::Store;
    let mut rng = StdRng::seed_from_u64(13);
    let today = vbcparter::day::today();
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    let mut session = Session::from(Game::new(&mut rng));
    session.refresh_day(today);
    session.refresh_players(today, &mut rng);
    session.set_nickname("Sosohu").unwrap();
    session.settings.appearance = Appearance::Monochrome;
    let mut app = App::new(session);
    let mut save = |session: &Session| store.save(session);
    // Play two sessions so there is history to clear.
    for _ in 0..2 {
        while !matches!(app.game().phase(), Phase::Finished(_)) {
            if app.has_ai_turn() {
                assert!(app.advance_ai(&mut rng, &mut save));
                continue;
            }
            let command = match app.game().phase() {
                Phase::Bidding if app.game().bid_value() == 0 => Command::Rank('1'),
                Phase::Bidding | Phase::Grabbing => Command::Pass,
                _ => {
                    app.handle(Command::Hint, &mut rng, &mut save);
                    if app.selected().is_empty() {
                        Command::Pass
                    } else {
                        Command::Enter
                    }
                }
            };
            app.handle(command, &mut rng, &mut save);
        }
        if app.session().out_for_today(app.today) {
            break;
        }
        app.handle(Command::Enter, &mut rng, &mut save);
        app.handle(Command::Enter, &mut rng, &mut save);
    }
    assert!(!app.session().history().is_empty());

    app.handle(key(KeyCode::F(3)), &mut rng, &mut save);
    // The first 9 asks, the second asks again, and only Enter resets.
    app.handle(Command::Rank('9'), &mut rng, &mut save);
    assert_eq!(
        app.message,
        "Reset all history and scores? Press 9 to continue"
    );
    app.handle(Command::Rank('9'), &mut rng, &mut save);
    assert_eq!(
        app.message,
        "Final confirmation: this cannot be undone. Press Enter to reset"
    );
    // A third 9 is not Enter: it calls the reset off.
    app.handle(Command::Rank('9'), &mut rng, &mut save);
    assert_eq!(app.message, "Reset cancelled");
    assert_eq!(app.reset_step, 0);
    // Another key after the first 9 calls it off too, and changes nothing.
    let theme = app.session().settings.appearance;
    app.handle(Command::Rank('9'), &mut rng, &mut save);
    app.handle(Command::Rank('2'), &mut rng, &mut save);
    assert_eq!(app.message, "Reset cancelled");
    assert_eq!(app.session().settings.appearance, theme);
    // So does leaving Settings.
    app.handle(Command::Rank('9'), &mut rng, &mut save);
    app.handle(Command::Rank('9'), &mut rng, &mut save);
    app.handle(key(KeyCode::F(3)), &mut rng, &mut save);
    app.handle(key(KeyCode::F(3)), &mut rng, &mut save);
    assert_eq!(app.reset_step, 0);
    app.handle(Command::Enter, &mut rng, &mut save);
    assert!(!app.session().history().is_empty());
    // 9, 9, Enter resets.
    app.handle(Command::Rank('9'), &mut rng, &mut save);
    app.handle(Command::Rank('9'), &mut rng, &mut save);
    assert!(!app.session().history().is_empty());
    app.handle(Command::Enter, &mut rng, &mut save);
    assert_eq!(
        app.message,
        "All data reset: score 100, stake 1, new opponents"
    );
    let session = store.load().unwrap().unwrap();
    assert!(session.history().is_empty());
    assert_eq!(session.completed_count(), 0);
    assert_eq!(session.game.round(), 1);
    assert_eq!(session.game.phase(), Phase::Bidding);
    assert_eq!(session.game.scores()[HUMAN], 100);
    assert_eq!(session.settings.stake, Stake::One);
    assert_eq!(session.best_score(), 100);
    assert_eq!(session.players().len(), 16);
    for player in session.players() {
        let persona = vbcparter::roster::find(&player.id).unwrap();
        assert!((persona.score[0]..=persona.score[1]).contains(&player.score));
        assert_eq!(player.banned_until, None);
    }
    // Preferences stay.
    assert_eq!(session.nickname(), "Sosohu");
    assert_eq!(session.settings.appearance, Appearance::Monochrome);
}

#[test]
fn card_counter_is_off_until_turned_on_in_settings() {
    let mut rng = StdRng::seed_from_u64(71);
    let mut game = Game::new(&mut rng);
    // Bid until someone is landlord, then let the first player lead.
    while game.phase() != Phase::Playing {
        match game.phase() {
            Phase::Bidding => game.bid(game.turn(), 3, &mut rng).unwrap(),
            Phase::Grabbing => game.grab(game.turn(), false).unwrap(),
            _ => unreachable!(),
        }
    }
    let leader = game.turn();
    let mut lead = Cards::default();
    lead.0[game.hand(leader).ranks().next().unwrap()] = 1;
    game.play(leader, lead).unwrap();

    // What ME cannot see: the deck less ME's hand and the played card.
    let unseen = game.unseen(HUMAN);
    assert_eq!(unseen.len(), 54 - game.hand(HUMAN).len() - 1);
    assert_eq!(game.played(), lead);

    let mut app = App::new(game.clone());
    let mut save = |_: &Session| Ok(());
    assert!(!screen_text(&mut app, 64, 24).contains("Counter"));

    app.handle(key(KeyCode::F(3)), &mut rng, &mut save);
    assert!(screen_text(&mut app, 64, 24).contains("6 Counter   Off"));
    app.handle(Command::Rank('6'), &mut rng, &mut save);
    assert!(app.session().settings.card_counter);
    assert!(screen_text(&mut app, 64, 24).contains("6 Counter   On"));
    app.handle(key(KeyCode::Esc), &mut rng, &mut save);

    let screen = screen_text(&mut app, 64, 30);
    let lines: Vec<&str> = screen.lines().collect();
    let at = lines
        .iter()
        .position(|line| line.starts_with("Counter"))
        .expect(&screen);
    assert_eq!(lines[at], "Counter     3 4 5 6 7 8 9 T J Q K A 2 N M");
    let expected: Vec<String> = unseen
        .0
        .iter()
        .map(|&left| {
            if left == 0 {
                "-".into()
            } else {
                left.to_string()
            }
        })
        .collect();
    assert_eq!(lines[at + 1].trim(), expected.join(" "));

    // A narrow panel splits the grid in two rows of ranks.
    let narrow = screen_text(&mut app, 24, 40);
    assert!(narrow.contains("3 4 5 6 7 8 9 T"), "{narrow}");
    assert!(narrow.contains("J Q K A 2 N M"), "{narrow}");
}

#[test]
fn old_settings_load_with_the_card_counter_off() {
    let settings: vbcparter::session::Settings =
        serde_json::from_str(r#"{"level":"Expert","appearance":"Auto","stake":"One","cap":"X8"}"#)
            .unwrap();
    assert!(!settings.card_counter);
}

#[test]
fn card_counter_colors_go_from_red_to_plain() {
    let theme = Theme::new(Appearance::Auto, true);
    let colors: Vec<_> = (0..=4).map(|left| theme.count(left).fg).collect();
    assert_eq!(
        colors,
        [
            None,
            Some(Color::Indexed(78)),
            Some(Color::Indexed(220)),
            Some(Color::Indexed(208)),
            Some(Color::Indexed(196)),
        ]
    );
    // Monochrome keeps the plain look: bold while any are out.
    let plain = Theme::new(Appearance::Monochrome, true);
    assert_eq!(plain.count(4).fg, None);
    assert_eq!(plain.count(0), ratatui::style::Style::new());
}

#[test]
fn farmer_takes_the_lead_from_its_teammate_when_the_landlord_is_nearly_out() {
    // Round 35 of a real session: ME led 4,4, the landlord P1 holds one card,
    // and P2 used to pass with J,J in hand.
    let at = |landlord_left: usize, teammate_left: usize| PlayerView {
        seat: 2,
        hand: cards("4567789TTJJ"),
        counts: [teammate_left, landlord_left, 11],
        landlord: Some(1),
        high_bid: 3,
        bidder: Some(1),
        revealed_bottom: None,
        target: Some(Target {
            seat: HUMAN,
            cards: cards("44"),
        }),
        played: Cards::default(),
        shown: None,
        history: Vec::new(),
    };
    let play = ai::choose(&at(1, 8)).expect("beats the teammate's pair");
    assert_eq!(play.cards.len(), 2);
    assert!(play.cards == cards("JJ") || play.cards == cards("TT") || play.cards == cards("77"));

    // Otherwise the teammate's play still stands.
    assert!(ai::choose(&at(10, 8)).is_none());
    // And a teammate about to go out is left alone.
    assert!(ai::choose(&at(1, 2)).is_none());
}

#[test]
fn ai_players_think_as_long_as_their_character_suggests() {
    use std::time::{Duration, Instant};
    use vbcparter::roster::{self, find};

    for persona in roster::roster() {
        let (low, high) = persona.think_range();
        assert!((1.0..=15.0).contains(&low) && low <= high && high <= 15.0);
    }
    let quick = find("ren-shuai").unwrap().think_range();
    let slow = find("ke-jie").unwrap().think_range();
    assert!(quick.1 < slow.0, "Ren Shuai is fast, Ke Jie deliberate");

    let mut rng = StdRng::seed_from_u64(81);
    let mut game;
    loop {
        game = Game::new(&mut rng);
        if game.turn() != HUMAN {
            break;
        }
    }
    let mut app = App::new(game);
    let seat = app.game().turn();
    let (low, high) = app.session().persona(seat).unwrap().think_range();
    for _ in 0..50 {
        let secs = app.think_time(&mut rng).as_secs_f64();
        // The auction takes at most 40% of the persona's range.
        assert!(secs >= low.max(1.0) - 1e-9 && secs <= low + 0.4 * (high - low) + 0.05);
    }

    // The time is drawn once per move: a key meanwhile does not restart it.
    let now = Instant::now();
    let due = app.ai_due(now, &mut rng).unwrap();
    let mut save = |_: &Session| Ok(());
    app.handle(key(KeyCode::Char('3')), &mut rng, &mut save);
    assert_eq!(
        app.ai_due(now + Duration::from_millis(300), &mut rng),
        Some(due)
    );
    let left = app.thinking_left(now).unwrap();
    assert!((1..=15).contains(&left));
    assert!(screen_text(&mut app, 64, 24).contains("Thinking "));

    // Quick pace in Settings makes them move at once.
    app.handle(key(KeyCode::F(3)), &mut rng, &mut save);
    assert!(screen_text(&mut app, 64, 24).contains("7 AI pace   Natural (1-15s)"));
    app.handle(Command::Rank('7'), &mut rng, &mut save);
    assert_eq!(app.think_time(&mut rng), Duration::ZERO);
}

#[test]
fn obvious_passes_are_instant() {
    use std::time::Instant;
    use vbcparter::{game::Action, rules::legal_plays};

    let mut rng = StdRng::seed_from_u64(91);
    let mut save = |_: &Session| Ok(());
    let (mut forced, mut top) = (false, false);
    // The leader plays its highest single; the AI after it either cannot
    // beat it at all, or only with a bomb.
    for _ in 0..3000 {
        let mut game = Game::new(&mut rng);
        while game.phase() != Phase::Playing {
            match game.phase() {
                Phase::Bidding => game.bid(game.turn(), 3, &mut rng).unwrap(),
                Phase::Grabbing => game.grab(game.turn(), false).unwrap(),
                _ => unreachable!(),
            }
        }
        let leader = game.turn();
        let mut single = Cards::default();
        single.0[game.hand(leader).ranks().last().unwrap()] = 1;
        game.play(leader, single).unwrap();
        let seat = game.turn();
        if seat == HUMAN {
            continue;
        }
        let plays = legal_plays(game.hand(seat), Some(game.target().unwrap().combo()));
        let bombs_only = !plays.is_empty() && plays.iter().all(|play| play.combo.explosive());
        if !plays.is_empty() && !bombs_only {
            continue;
        }
        let mut app = App::new(game);
        let now = Instant::now();
        let due = app.ai_due(now, &mut rng).unwrap();
        app.advance_ai(&mut rng, &mut save);
        let passed = app.game().last()[seat] == Action::Pass;
        if plays.is_empty() {
            assert!(passed);
            assert_eq!(due, now, "a forced pass is instant");
            forced = true;
        } else {
            // Holding only a bomb: passing is instant, bombing is thought over.
            assert_eq!(due == now, passed);
            top |= passed;
        }
        if forced && top {
            return;
        }
    }
    panic!("forced {forced}, top {top}");
}
