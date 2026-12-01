use std::collections::BTreeSet;

use rand::{SeedableRng, rngs::StdRng};
use vbcparter::{
    ai,
    cards::{Cards, DECK, rank_of},
    game::{Game, Phase, PlayerView, Target, next},
    persistence::Store,
    rules::{Kind, classify, legal_plays},
    scoring::{Doubles, Spring, settle},
    session::Session,
};

fn decline_grabs(game: &mut Game) {
    while game.phase() == Phase::Grabbing {
        game.grab(game.turn(), false).unwrap();
    }
}

fn cards(text: &str) -> Cards {
    let mut cards = Cards::default();
    for key in text.chars().filter(|&key| key != ',') {
        cards.0[rank_of(key).unwrap()] += 1;
    }
    cards
}

#[test]
fn combo_families_and_ordering() {
    use Kind::*;
    for (text, kind) in [
        ("M", Single),
        ("22", Pair),
        ("222", Triple),
        ("333N", TripleSingle),
        ("33322", TriplePair),
        ("TJQKA", Straight),
        ("334455", PairRun),
        ("KKKAAA", TripleRun),
        ("33344477", AirplaneSingles),
        ("3334442M", AirplaneSingles),
        ("3334447788", AirplanePairs),
        ("333347", FourSingles),
        ("33334455", FourPairs),
        ("3333", Bomb),
        ("NM", Rocket),
    ] {
        assert_eq!(classify(cards(text)).unwrap().kind, kind, "{text}");
    }
    for text in [
        "",
        "NN",
        "33333",
        "3456",
        "9TJQKAMA",
        "JQKA2",
        "334466",
        "KKAA22",
        "AAA222",
        "33344445",
        "333444NM",
        "3334447778",
        "333344",
        "3333NM",
        "33334444",
        "333444556",
    ] {
        assert!(classify(cards(text)).is_none(), "{text}");
    }
    let beats = |a, b| {
        classify(cards(a))
            .unwrap()
            .beats(classify(cards(b)).unwrap())
    };
    assert!(beats("4443", "333M"));
    assert!(beats("45678", "34567"));
    assert!(!beats("456789", "34567"));
    assert!(!beats("33334455", "333347"));
    assert!(beats("3333", "222"));
    assert!(beats("3333", "444456"));
    assert!(beats("4444", "3333"));
    assert!(!beats("3333", "4444"));
    assert!(beats("NM", "2222"));
    assert!(!beats("2222", "NM"));
    assert!(!beats("NM", "NM"));
    assert_eq!(cards("n22Mtt333").display(), "3,3,3,T,T,2,2,N,M");
}

#[test]
fn generated_plays_match_exhaustive_subsets() {
    fn enumerate(hand: Cards, rank: usize, cards: Cards, actual: &mut BTreeSet<Cards>) {
        if rank == hand.0.len() {
            if classify(cards).is_some() {
                actual.insert(cards);
            }
            return;
        }
        for count in 0..=hand.0[rank] {
            let mut next = cards;
            next.0[rank] = count;
            enumerate(hand, rank + 1, next, actual);
        }
    }
    for hand in [
        "3333444555667789NM",
        "345667789TJQKA22NM",
        "3334445556667778992",
    ] {
        let hand = cards(hand);
        let mut expected = BTreeSet::new();
        enumerate(hand, 0, Cards::default(), &mut expected);
        let generated = legal_plays(hand, None);
        assert_eq!(generated.len(), expected.len());
        assert_eq!(
            generated.iter().map(|p| p.cards).collect::<BTreeSet<_>>(),
            expected
        );
        let target = classify(cards("33344477")).unwrap();
        let responses = legal_plays(hand, Some(target));
        assert_eq!(
            responses.iter().map(|p| p.cards).collect::<BTreeSet<_>>(),
            expected
                .into_iter()
                .filter(|&c| classify(c).unwrap().beats(target))
                .collect()
        );
    }
}

#[test]
fn auction_redeals_rejects_lower_bids_and_awards_the_bottom() {
    let mut rng = StdRng::seed_from_u64(19);
    let mut game = Game::new(&mut rng);
    let starter = game.turn();
    let mut deck = DECK;
    for hand in (0..3).map(|seat| game.hand(seat)) {
        assert_eq!(hand.len(), 17);
        assert!(deck.contains(hand));
        deck.take(hand);
    }
    assert_eq!(deck.len(), 3);
    for _ in 0..3 {
        game.bid(game.turn(), 0, &mut rng).unwrap();
    }
    assert_eq!(game.round(), 1);
    assert_eq!(game.turn(), next(starter));
    assert_eq!(game.scores(), [0; 3]);

    let first = game.turn();
    let mut reserve = DECK;
    for seat in 0..3 {
        reserve.take(game.hand(seat));
        assert_eq!(game.view(seat).revealed_bottom, None);
    }
    assert_eq!(game.remaining_hands(), None);
    game.bid(first, 1, &mut rng).unwrap();
    let second = game.turn();
    let snapshot = game.clone();
    assert!(game.bid(second, 1, &mut rng).is_err());
    assert!(game.bid(first, 2, &mut rng).is_err());
    assert_eq!(game, snapshot);
    game.bid(second, 2, &mut rng).unwrap();
    for _ in 0..2 {
        game.bid(game.turn(), 0, &mut rng).unwrap();
    }
    assert_eq!(game.phase(), Phase::Grabbing);
    assert_eq!(game.revealed_bottom(), None);
    decline_grabs(&mut game);
    assert_eq!(game.phase(), Phase::Playing);
    assert_eq!(game.landlord(), Some(second));
    assert_eq!(game.turn(), second);
    assert_eq!(game.hand(second).len(), 20);
    assert_eq!(game.bid_value(), 2);
    assert_eq!(game.revealed_bottom(), Some(reserve));
    for seat in 0..3 {
        assert_eq!(game.view(seat).revealed_bottom, Some(reserve));
    }
    assert_eq!(game.remaining_hands(), None);
}

#[test]
fn tricks_return_to_the_leader_after_two_passes() {
    let mut rng = StdRng::seed_from_u64(9);
    let mut game = Game::new(&mut rng);
    let lead = game.turn();
    game.bid(lead, 3, &mut rng).unwrap();
    decline_grabs(&mut game);
    let snapshot = game.clone();
    assert!(game.pass(lead).is_err());
    assert!(game.play(next(lead), cards("3")).is_err());
    assert!(game.play(lead, cards("NN")).is_err());
    assert_eq!(game, snapshot);
    let mut single = Cards::default();
    single.0[game.hand(lead).ranks().next().unwrap()] = 1;
    game.play(lead, single).unwrap();
    assert_eq!(
        game.target(),
        Some(Target {
            seat: lead,
            cards: single
        })
    );
    game.pass(next(lead)).unwrap();
    assert!(game.target().is_some());
    game.pass(game.turn()).unwrap();
    assert_eq!(game.turn(), lead);
    assert_eq!(game.target(), None);
    assert_eq!(game.hand(lead).len(), 19);
}

#[test]
fn bombs_and_rocket_double_the_live_multiplier() {
    let mut rng = StdRng::seed_from_u64(2);
    let (mut game, explosive) = (0..500)
        .find_map(|_| {
            let mut game = Game::new(&mut rng);
            let seat = game.turn();
            game.bid(seat, 3, &mut rng).unwrap();
            decline_grabs(&mut game);
            let plays = legal_plays(game.hand(seat), None);
            let bomb = plays.iter().find(|p| p.combo.kind == Kind::Bomb)?.cards;
            let rocket = plays.iter().find(|p| p.combo.kind == Kind::Rocket)?.cards;
            Some((game, [bomb, rocket]))
        })
        .expect("deal containing a bomb and a rocket");
    for (index, play) in explosive.into_iter().enumerate() {
        game.play(game.turn(), play).unwrap();
        assert_eq!(game.multiplier(), 2 << index);
        game.pass(game.turn()).unwrap();
        game.pass(game.turn()).unwrap();
    }
}

fn bombs(bombs: u8) -> Doubles {
    Doubles {
        bombs,
        ..Doubles::default()
    }
}

#[test]
fn scoring_covers_both_springs_and_ordinary_results() {
    let sweep = settle(0, 0, 3, 1, bombs(3), [5, 0, 0]);
    assert_eq!(sweep.spring, Some(Spring::Landlord));
    assert_eq!(sweep.multiplier, 16);
    assert_eq!(sweep.delta, [96, -48, -48]);
    let caught = settle(1, 2, 2, 1, bombs(1), [0, 1, 4]);
    assert_eq!(caught.spring, Some(Spring::Farmers));
    assert_eq!(caught.delta, [8, -16, 8]);
    assert_eq!(settle(1, 2, 2, 1, bombs(1), [0, 2, 4]).delta, [4, -8, 4]);
    let ordinary = settle(2, 2, 1, 1, bombs(0), [1, 0, 4]);
    assert_eq!(ordinary.spring, None);
    assert_eq!(ordinary.delta, [-1, -1, 2]);
    assert_eq!(
        settle(2, 2, 1, 100, bombs(0), [1, 0, 4]).delta,
        [-100, -100, 200]
    );
    assert_eq!(
        settle(0, 0, 3, 10, bombs(3), [5, 0, 0]).delta,
        [960, -480, -480]
    );
}

#[test]
fn partner_is_respected_unless_ai_can_finish() {
    let mut view = PlayerView {
        seat: 2,
        hand: cards("7A"),
        counts: [5, 8, 2],
        landlord: Some(0),
        high_bid: 2,
        bidder: Some(0),
        revealed_bottom: None,
        target: Some(Target {
            seat: 1,
            cards: cards("6"),
        }),
        played: cards("6"),
        shown: None,
        history: Vec::new(),
    };
    assert!(ai::choose(&view).is_none());
    assert!(!ai::recommend(&view).is_empty());
    view.hand = cards("7");
    view.counts[2] = 1;
    assert_eq!(ai::choose(&view).unwrap().cards, cards("7"));
    view.hand = cards("7A");
    view.counts[2] = 2;
    view.target.as_mut().unwrap().seat = 0;
    assert!(ai::choose(&view).is_some());

    view.target.as_mut().unwrap().seat = 1;
    view.hand = cards("7M");
    view.counts[0] = 1;
    assert_eq!(ai::choose(&view).unwrap().cards, cards("M"));
}

#[test]
fn full_rounds_advance_and_resume_at_every_transition() {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open(directory.path()).unwrap();
    let mut rng = StdRng::seed_from_u64(23);
    let mut session = Session::from(Game::new(&mut rng));
    let mut previous_scores = [0; 3];
    for round in 1..=16 {
        assert_eq!(session.game.round(), round);
        for _ in 0..250 {
            let game = &mut session.game;
            let seat = game.turn();
            let view = game.view(seat);
            match game.phase() {
                Phase::Bidding => game.bid(seat, ai::bid(&view), &mut rng).unwrap(),
                Phase::Grabbing => game.grab(seat, ai::grab(&view)).unwrap(),
                Phase::Playing => match ai::choose(&view) {
                    Some(play) => game.play(seat, play.cards).unwrap(),
                    None => game.pass(seat).unwrap(),
                },
                Phase::Finished(_) => break,
            }
            session.record_result();
            store.save(&session).unwrap();
            assert_eq!(store.load().unwrap(), Some(session.clone()));
        }
        let game = &mut session.game;
        let Phase::Finished(result) = game.phase() else {
            panic!("round stalled")
        };
        let scores = game.scores();
        assert_eq!(scores.iter().sum::<i64>(), 0);
        assert_eq!(
            scores,
            std::array::from_fn(|p| previous_scores[p] + result.delta[p])
        );
        assert!(game.hand(result.winner).is_empty());
        assert_eq!(session.history().last().unwrap().result, result);
        assert_eq!(session.completed_count(), round);
        previous_scores = scores;
        session.game.next_round(&mut rng).unwrap();
        assert_eq!(session.game.scores(), scores);
    }
    assert_eq!(session.history().len(), 16);
}

#[test]
fn store_locks_and_preserves_invalid_files() {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open(directory.path()).unwrap();
    assert!(Store::open(directory.path()).is_err());
    assert_eq!(store.load().unwrap(), None);
    let session = Session::from(Game::new(&mut StdRng::seed_from_u64(35)));
    store.save(&session).unwrap();
    drop(store);
    let store = Store::open(directory.path()).unwrap();
    assert_eq!(store.load().unwrap(), Some(session));
    let path = directory.path().join("game.json");
    let mut json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    json["game"]["turn"] = 9.into();
    let bytes = serde_json::to_vec(&json).unwrap();
    std::fs::write(&path, &bytes).unwrap();
    assert!(store.load().is_err());
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
}

#[test]
fn legacy_save_keeps_scores_and_recovers_the_available_result() {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open(directory.path()).unwrap();
    let mut rng = StdRng::seed_from_u64(67);
    let mut game = Game::new(&mut rng);
    let path = directory.path().join("game.json");
    for _ in 0..2 {
        while !matches!(game.phase(), Phase::Finished(_)) {
            let seat = game.turn();
            if game.phase() == Phase::Bidding {
                game.bid(seat, 3, &mut rng).unwrap();
            } else if game.phase() == Phase::Grabbing {
                game.grab(seat, false).unwrap();
            } else if let Some(play) = ai::choose(&game.view(seat)) {
                game.play(seat, play.cards).unwrap();
            } else {
                game.pass(seat).unwrap();
            }
        }
        if game.round() == 1 {
            game.next_round(&mut rng).unwrap();
        }
    }
    let legacy = serde_json::json!({ "version": 1, "game": game });
    std::fs::write(&path, serde_json::to_vec(&legacy).unwrap()).unwrap();
    let migrated = store.load().unwrap().unwrap();
    assert_eq!(migrated.game, game);
    assert_eq!(migrated.completed_count(), 2);
    assert_eq!(migrated.history().len(), 1);
    assert_eq!(migrated.history()[0].number, 2);
    assert_eq!(migrated.history()[0].score, game.scores()[0]);
    store.save(&migrated).unwrap();
    assert_eq!(store.load().unwrap(), Some(migrated));
    let upgraded: serde_json::Value =
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(upgraded["version"], 2);
}

#[test]
fn theme_retains_non_color_cues() {
    use ratatui::style::Modifier;
    use vbcparter::{
        presentation::{Theme, label},
        session::Appearance,
    };

    let color = Theme::new(Appearance::Auto, true);
    assert_ne!(
        color.role(label::L, false).fg,
        color.role(label::F, false).fg
    );
    assert!(color.role(label::L, false).bg.is_some());
    assert!(color.active().bg.is_some());
    assert_ne!(color.score(1).fg, color.score(-1).fg);
    for theme in [
        Theme::new(Appearance::Auto, false),
        Theme::new(Appearance::Monochrome, true),
    ] {
        assert!(theme.active().bg.is_none());
        assert!(theme.active().add_modifier.contains(Modifier::BOLD));
        assert_ne!(theme.role(label::L, false), theme.role(label::F, false));
        assert!(theme.selection().add_modifier.contains(Modifier::REVERSED));
        assert!(theme.score(1).fg.is_none());
        assert!(theme.score(-1).fg.is_none());
    }
}
