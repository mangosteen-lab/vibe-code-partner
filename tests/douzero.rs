use rand::{SeedableRng, rngs::StdRng};
use vbcparter::{
    ai,
    cards::{Cards, DECK},
    douzero,
    game::{Game, Phase, PlayerView, SEATS, next},
};

/// DouZero's card integers: 3..=14, 17 for 2, 20 and 30 for the jokers.
fn ints(cards: Cards) -> Vec<u8> {
    const VALUE: [u8; 15] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 17, 20, 30];
    cards.ranks().map(|rank| VALUE[rank]).collect()
}

fn position(view: &PlayerView, seat: usize) -> &'static str {
    let landlord = view.landlord.unwrap();
    if seat == landlord {
        "landlord"
    } else if seat == next(landlord) {
        "landlord_down"
    } else {
        "landlord_up"
    }
}

fn dump(view: &PlayerView) -> serde_json::Value {
    let landlord = view.landlord.unwrap();
    let mut played = serde_json::Map::new();
    let mut last = serde_json::Map::new();
    let mut counts = serde_json::Map::new();
    for seat in 0..SEATS {
        let key = position(view, seat).to_owned();
        let mine: Vec<Cards> = view
            .history
            .iter()
            .enumerate()
            .filter(|(index, _)| (landlord + index) % SEATS == seat)
            .map(|(_, &cards)| cards)
            .collect();
        let mut total = Cards::default();
        mine.iter().for_each(|&cards| total.add(cards));
        played.insert(key.clone(), ints(total).into());
        last.insert(
            key.clone(),
            ints(mine.last().copied().unwrap_or_default()).into(),
        );
        counts.insert(key, view.counts[seat].into());
    }
    let mut others = DECK;
    others.take(view.hand);
    others.take(view.played);
    let bombs = view
        .history
        .iter()
        .filter(|&&cards| vbcparter::rules::classify(cards).is_some_and(|c| c.explosive()))
        .count();
    let ranked = douzero::rank(view);
    serde_json::json!({
        "position": position(view, view.seat),
        "hand": ints(view.hand),
        "other": ints(others),
        "last_move": ints(view.target.map_or_else(Cards::default, |t| t.cards)),
        "last_move_dict": last,
        "played": played,
        "num_left": counts,
        "bomb_num": bombs,
        "seq": view.history.iter().map(|&c| ints(c)).collect::<Vec<_>>(),
        "actions": ranked.iter().map(|(c, _)| ints(*c)).collect::<Vec<_>>(),
        "scores": ranked.iter().map(|(_, s)| *s).collect::<Vec<_>>(),
    })
}

/// Writes positions for tools/check_douzero.py. Run with
/// DOUZERO_DUMP=<file> cargo test --release --test douzero -- --ignored
#[test]
#[ignore]
fn dump_positions_for_the_reference_check() {
    let path = std::env::var("DOUZERO_DUMP").expect("DOUZERO_DUMP");
    let mut rng = StdRng::seed_from_u64(2024);
    let mut out = Vec::new();
    for _ in 0..12 {
        let mut game = Game::new(&mut rng);
        while !matches!(game.phase(), Phase::Finished(_)) {
            let seat = game.turn();
            let view = game.view(seat);
            match game.phase() {
                Phase::Bidding => game
                    .bid(
                        seat,
                        ai::bid(&view).max(u8::from(view.high_bid == 0 && seat == 0)),
                        &mut rng,
                    )
                    .unwrap(),
                Phase::Grabbing => game.grab(seat, false).unwrap(),
                Phase::Playing => {
                    if douzero::rank(&view).len() > 1 {
                        out.push(dump(&view));
                    }
                    match douzero::choose(&view) {
                        Some(play) => game.play(seat, play.cards).unwrap(),
                        None => game.pass(seat).unwrap(),
                    }
                }
                Phase::Finished(_) => unreachable!(),
            }
        }
    }
    std::fs::write(path, serde_json::to_string(&out).unwrap()).unwrap();
    println!("dumped {} positions", out.len());
}

#[test]
fn expert_level_plays_full_games_with_douzero() {
    use vbcparter::{
        input::{App, Command},
        session::{Level, Session},
    };
    let mut rng = StdRng::seed_from_u64(77);
    let mut session = Session::from(Game::new(&mut rng));
    session.settings.level = Level::Expert;
    let mut app = App::new(session);
    let mut save = |_: &Session| Ok(());
    for _ in 0..3 {
        for _ in 0..400 {
            if matches!(app.game().phase(), Phase::Finished(_)) {
                break;
            }
            if app.has_ai_turn() {
                assert!(app.advance_ai(&mut rng, &mut save));
                continue;
            }
            match app.game().phase() {
                Phase::Bidding if app.game().bid_value() == 0 => {
                    app.handle(Command::Rank('1'), &mut rng, &mut save)
                }
                Phase::Bidding => app.handle(Command::Pass, &mut rng, &mut save),
                Phase::Grabbing => app.handle(Command::Pass, &mut rng, &mut save),
                _ => {
                    // Tab suggests DouZero's best play when there is one.
                    app.handle(Command::Hint, &mut rng, &mut save);
                    let command = if app.selected().is_empty() {
                        Command::Pass
                    } else {
                        Command::Enter
                    };
                    app.handle(command, &mut rng, &mut save)
                }
            };
        }
        assert!(matches!(app.game().phase(), Phase::Finished(_)));
        app.handle(Command::Enter, &mut rng, &mut save);
        app.handle(Command::Enter, &mut rng, &mut save);
        assert_eq!(app.game().phase(), Phase::Bidding);
    }
}

#[test]
fn douzero_prefers_finishing_and_ranks_every_legal_move() {
    use vbcparter::{cards::rank_of, game::Target};
    let cards = |text: &str| {
        let mut cards = Cards::default();
        for rank in text.chars() {
            cards.0[rank_of(rank).unwrap()] += 1;
        }
        cards
    };
    // L can go out with the pair, so that comes first.
    let view = PlayerView {
        seat: 0,
        hand: cards("99"),
        counts: [2, 5, 6],
        landlord: Some(0),
        high_bid: 1,
        bidder: Some(0),
        revealed_bottom: None,
        target: None,
        played: Cards::default(),
        shown: None,
        history: Vec::new(),
    };
    assert_eq!(douzero::choose(&view).unwrap().cards, cards("99"));
    // Following, the ranking covers each beating play plus the pass.
    let following = PlayerView {
        hand: cards("579QK"),
        counts: [5, 10, 12],
        target: Some(Target {
            seat: 2,
            cards: cards("6"),
        }),
        played: cards("6"),
        history: vec![cards("6")],
        landlord: Some(2),
        bidder: Some(2),
        ..view
    };
    let ranked = douzero::rank(&following);
    assert_eq!(ranked.len(), 5);
    assert!(ranked.iter().any(|(cards, _)| cards.is_empty()));
}

#[test]
fn finished_sessions_export_for_review() {
    use vbcparter::{
        input::{App, Command, Effect},
        persistence::Store,
        session::{Level, Session},
    };
    let mut rng = StdRng::seed_from_u64(88);
    let mut session = Session::from(Game::new(&mut rng));
    session.settings.level = Level::Expert;
    // Seat two Balanced DouZero players without quirks, so every AI turn is
    // DouZero's own choice.
    let today = vbcparter::day::today();
    session.refresh_players(today, &mut rng);
    for (seat, id) in [(1, "xiu-yan"), (2, "tian-ci")] {
        while session.persona(seat).unwrap().id != id {
            session.next_player(seat, today).unwrap();
        }
    }
    let mut app = App::new(session);
    let mut save = |_: &Session| Ok(());

    // Mid-session there is nothing to export yet.
    assert_eq!(
        app.handle(Command::Export, &mut rng, &mut save),
        Effect::Continue
    );
    assert_eq!(app.message, "Finish the session to export it");

    while !matches!(app.game().phase(), Phase::Finished(_)) {
        if app.has_ai_turn() {
            assert!(app.advance_ai(&mut rng, &mut save));
            continue;
        }
        let command = match app.game().phase() {
            Phase::Bidding if app.game().bid_value() == 0 => Command::Rank('2'),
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

    let Effect::Export { name, contents } = app.handle(Command::Export, &mut rng, &mut save) else {
        panic!("expected an export: {}", app.message);
    };
    assert!(name.starts_with("game-0001-") && name.ends_with(".json"));
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    let path = store.export(&name, &contents).unwrap();
    app.exported(Ok(path.clone()));
    assert!(app.message.starts_with("Exported to "));

    let record: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(record["format"], "vbcparter-game-1");
    assert_eq!(record["players"]["P1"]["name"], "Xiu Yan");
    assert_eq!(record["players"]["P1"]["engine"], "DouZero");
    assert_eq!(record["players"]["P2"]["engine"], "DouZero");
    let turns = record["turns"].as_array().unwrap();
    assert_eq!(turns.len(), app.game().history().len());
    // Expert seats play DouZero's choice, so their turns match it.
    for turn in turns.iter().filter(|turn| turn["seat"] != "ME") {
        assert_eq!(turn["played"], turn["douzero"], "{turn}");
    }
    let dealt: usize = record["dealt"]
        .as_object()
        .unwrap()
        .values()
        .map(|hand| hand.as_str().unwrap().split(',').count())
        .sum();
    assert_eq!(dealt, 51);
    for line in record["transcript"].as_array().unwrap() {
        println!("{}", line.as_str().unwrap());
    }
}
