//! Exports a finished session for review: the deal, the auction, every
//! card-play turn with what DouZero and the Standard AI would have played,
//! and a readable transcript.

use serde_json::{Value, json};

use crate::{
    ai,
    cards::Cards,
    douzero,
    game::{Action, Phase, SEATS},
    personality::Style,
    presentation::{self, seat},
    roster::{Engine, Trait},
    rules::classify,
    session::Session,
};

/// How many DouZero alternatives each turn lists.
const ALTERNATIVES: usize = 3;

pub const FORMAT: &str = "vbcparter-game-1";

/// A file name for the export, unique per session and export time.
pub fn file_name(session: &Session, unix_seconds: u64) -> String {
    format!("game-{:04}-{unix_seconds}.json", session.game.round())
}

/// The export of the finished session, or why there is none.
pub fn export(session: &Session) -> Result<Value, &'static str> {
    let game = &session.game;
    let Phase::Finished(result) = game.phase() else {
        return Err("Finish the session to export it");
    };
    let dealt = game
        .dealt()
        .ok_or("This session was saved without its deal")?;
    let views = game
        .replay_views()
        .ok_or("This session was saved without its deal")?;
    let landlord = game.landlord().expect("a finished session has a landlord");
    let cards = |cards: Cards| {
        if cards.is_empty() {
            "pass".to_owned()
        } else {
            cards.display()
        }
    };
    let kind = |cards: Cards| classify(cards).map_or("Pass", |c| presentation::kind(c.kind));

    let level = presentation::level(session.settings.level);
    let (show, shown_by) = game.shown();
    let mut transcript = vec![
        format!(
            "Session {:03}  Level {level}  Stake {}  Cap {}",
            game.round(),
            presentation::stake(game.base()),
            presentation::cap(game.cap()),
        ),
        format!("Deal (first to bid: {})", seat(game.starter())),
    ];
    for (id, hand) in dealt.iter().enumerate() {
        transcript.push(format!("  {:<3} {}", seat(id), hand.display()));
    }
    transcript.push(format!(
        "  Reserve {}",
        game.revealed_bottom()
            .map_or_else(String::new, Cards::display)
    ));
    let auction: Vec<Value> = game
        .auction()
        .iter()
        .map(|&(id, action)| {
            let text = match action {
                Action::Bid(bid) => format!("bid {bid}"),
                Action::Grab => "grab".to_owned(),
                _ => "pass".to_owned(),
            };
            json!({ "seat": seat(id), "action": text })
        })
        .collect();
    transcript.push(format!(
        "Auction: {}",
        auction
            .iter()
            .map(|entry| format!(
                "{} {}",
                entry["seat"].as_str().unwrap(),
                entry["action"].as_str().unwrap()
            ))
            .collect::<Vec<_>>()
            .join(", ")
    ));
    transcript.push(format!(
        "L: {}  bid {}  grabs {}",
        seat(landlord),
        game.bid_value(),
        game.grabs()
    ));
    if let Some(id) = shown_by {
        transcript.push(format!("Show cards: {} x{show}", seat(id)));
    }
    let mut players = serde_json::Map::new();
    let mut opponents = Vec::new();
    for id in 1..SEATS {
        let persona = session.persona(id).expect("an AI seat");
        let engine = engine_name(persona.engine());
        let traits: Vec<String> = persona.traits.iter().map(|t| format!("{t:?}")).collect();
        players.insert(
            seat(id),
            json!({
                "id": persona.id,
                "name": persona.name,
                "engine": engine,
                "style": presentation::style(persona.style),
                "traits": traits,
                "bid_shift": persona.bid_shift,
            }),
        );
        opponents.push(format!(
            "{} {} ({engine}, {})",
            seat(id),
            persona.name,
            presentation::style(persona.style)
        ));
    }
    transcript.insert(1, format!("Opponents: {}", opponents.join(", ")));

    let mut turns = Vec::new();
    for (index, (view, &played)) in views.iter().zip(game.history()).enumerate() {
        let actor = view.seat;
        let ranked = douzero::rank(view);
        let alternatives: Vec<Value> = ranked
            .iter()
            .take(ALTERNATIVES)
            .map(|&(option, score)| {
                json!({ "cards": cards(option), "score": (score * 1000.0).round() / 1000.0 })
            })
            .collect();
        let douzero_pick = douzero::choose(view).map_or_else(Cards::default, |p| p.cards);
        let standard_pick = ai::choose(view).map_or_else(Cards::default, |p| p.cards);
        // What this seat's persona picks with its engine and quirks; a bluff
        // is random, so it shows as a move that differs from this pick.
        let persona = session.persona(actor);
        let style_pick = persona.map(|persona| {
            let tempo = persona.has(Trait::Tempo);
            match persona.engine() {
                Engine::Expert => douzero::choose_quirky(
                    view,
                    persona.style,
                    douzero::Quirks {
                        tempo,
                        team: persona.has(Trait::Team),
                        bluff: false,
                    },
                ),
                Engine::Standard => ai::choose_quirky(view, persona.style, tempo, false),
            }
            .map_or_else(Cards::default, |p| p.cards)
        });
        let style = session.style(actor);
        let mut left = view.hand;
        left.take(played);
        let role = presentation::role(Some(landlord), actor);
        turns.push(json!({
            "turn": index + 1,
            "seat": seat(actor),
            "role": role,
            "target": view.target.map(|target| json!({
                "seat": seat(target.seat),
                "cards": target.cards.display(),
            })),
            "hand": view.hand.display(),
            "played": cards(played),
            "type": kind(played),
            "left": left.len(),
            "douzero": cards(douzero_pick),
            "player": persona.map(|persona| persona.name.clone()),
            "persona_pick": style_pick.map(cards),
            "standard": cards(standard_pick),
            "douzero_ranking": alternatives,
        }));

        let mut line = format!(
            "{:>3}. {:<3}{} {:<22} left {:>2}",
            index + 1,
            seat(actor),
            if role == presentation::label::L {
                "(L)"
            } else {
                "   "
            },
            cards(played),
            left.len()
        );
        let mut notes = Vec::new();
        if let (Some(pick), Some(persona)) = (style_pick, persona) {
            if pick == played && pick != douzero_pick && style != Style::Balanced {
                notes.push(format!("{} choice", presentation::style(style)));
            } else if pick != played {
                notes.push(format!("{} off-script", persona.name));
            }
        }
        if douzero_pick != played {
            notes.push(format!("DouZero: {}", cards(douzero_pick)));
        }
        if standard_pick != played {
            notes.push(format!("Standard: {}", cards(standard_pick)));
        }
        if !notes.is_empty() {
            line.push_str(&format!("   [{}]", notes.join("; ")));
        }
        transcript.push(line);
    }

    let mut change = serde_json::Map::new();
    for id in 0..SEATS {
        change.insert(seat(id), result.delta[id].into());
    }
    transcript.push(format!(
        "Result: {} wins{}  multiplier x{}  ME {}",
        seat(result.winner),
        result
            .spring
            .map_or_else(String::new, |s| format!("  {}", presentation::spring(s))),
        result.multiplier,
        presentation::signed(result.delta[0]),
    ));

    Ok(json!({
        "format": FORMAT,
        "session": game.round(),
        "level": format!("{:?}", session.settings.level),
        "hints": presentation::level(session.settings.level),
        "stake": game.base(),
        "cap": game.cap(),
        "starter": seat(game.starter()),
        "dealt": (0..SEATS)
            .map(|id| (seat(id), Value::from(dealt[id].display())))
            .collect::<serde_json::Map<_, _>>(),
        "reserve": game.revealed_bottom().map(Cards::display),
        "auction": auction,
        "landlord": seat(landlord),
        "bid": game.bid_value(),
        "grabs": game.grabs(),
        "shown": shown_by.map(|id| json!({ "seat": seat(id), "factor": show })),
        "nickname": session.nickname(),
        "players": players,
        "turns": turns,
        "result": {
            "winner": seat(result.winner),
            "spring": result.spring.map(presentation::spring),
            "multiplier": result.multiplier,
            "change": change,
        },
        "transcript": transcript,
    }))
}

fn engine_name(engine: Engine) -> &'static str {
    match engine {
        Engine::Standard => "Standard",
        Engine::Expert => "DouZero",
    }
}
