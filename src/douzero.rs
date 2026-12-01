//! The Expert level: DouZero's pretrained card-play networks
//! (<https://github.com/kwai/DouZero>, Apache-2.0, ADP objective).
//!
//! DouZero scores each legal move with a network per position. This module
//! rebuilds DouZero's features from public information only (the
//! `PlayerView`) and runs the network in plain Rust, so the game needs no
//! Python or PyTorch. The weights were converted with
//! `tools/convert_douzero.py`. DouZero does not bid, so bidding and grabbing
//! stay with the heuristic AI.

use std::sync::OnceLock;

use crate::{
    cards::{BIG_JOKER, Cards, DECK, SMALL_JOKER},
    game::{PlayerView, SEATS, next},
    personality::Style,
    rules::{Play, classify, legal_plays},
};

const HIDDEN: usize = 128;
const LSTM_INPUT: usize = 162;
const WIDTH: usize = 512;
const HISTORY: usize = 15;

static LANDLORD: &[u8] = include_bytes!("../models/douzero_adp/landlord.bin");
static LANDLORD_UP: &[u8] = include_bytes!("../models/douzero_adp/landlord_up.bin");
static LANDLORD_DOWN: &[u8] = include_bytes!("../models/douzero_adp/landlord_down.bin");

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Position {
    Landlord,
    /// Plays just before L.
    Up,
    /// Plays just after L.
    Down,
}

impl Position {
    fn features(self) -> usize {
        match self {
            Self::Landlord => 373,
            Self::Up | Self::Down => 484,
        }
    }
}

struct Dense {
    weight: Vec<f32>,
    bias: Vec<f32>,
    inputs: usize,
}

struct Net {
    /// Input-to-hidden LSTM weights, 4 gates (i, f, g, o) x 128 rows.
    lstm_ih: Vec<f32>,
    lstm_hh: Vec<f32>,
    /// bias_ih + bias_hh.
    lstm_bias: Vec<f32>,
    dense: Vec<Dense>,
}

fn net(position: Position) -> &'static Net {
    static NETS: [OnceLock<Net>; 3] = [OnceLock::new(), OnceLock::new(), OnceLock::new()];
    let (index, bytes) = match position {
        Position::Landlord => (0, LANDLORD),
        Position::Up => (1, LANDLORD_UP),
        Position::Down => (2, LANDLORD_DOWN),
    };
    NETS[index].get_or_init(|| Net::parse(bytes, position.features()))
}

impl Net {
    fn parse(bytes: &[u8], features: usize) -> Self {
        let mut reader = Reader { bytes, at: 0 };
        assert_eq!(reader.take(4), b"DZW1", "DouZero weights header");
        assert_eq!(reader.u32(), 16, "DouZero tensor count");
        let mut tensor = |shape: &[usize]| {
            let rank = reader.u32();
            assert_eq!(rank, shape.len(), "DouZero tensor rank");
            for &dim in shape {
                assert_eq!(reader.u32(), dim, "DouZero tensor shape");
            }
            let count = shape.iter().product::<usize>();
            reader
                .take(4 * count)
                .chunks_exact(4)
                .map(|chunk| f32::from_le_bytes(chunk.try_into().unwrap()))
                .collect::<Vec<_>>()
        };
        let lstm_ih = tensor(&[4 * HIDDEN, LSTM_INPUT]);
        let lstm_hh = tensor(&[4 * HIDDEN, HIDDEN]);
        let bias_ih = tensor(&[4 * HIDDEN]);
        let bias_hh = tensor(&[4 * HIDDEN]);
        let lstm_bias = bias_ih.iter().zip(&bias_hh).map(|(a, b)| a + b).collect();
        let mut dense = Vec::new();
        for (inputs, outputs) in [
            (HIDDEN + features, WIDTH),
            (WIDTH, WIDTH),
            (WIDTH, WIDTH),
            (WIDTH, WIDTH),
            (WIDTH, WIDTH),
            (WIDTH, 1),
        ] {
            let weight = tensor(&[outputs, inputs]);
            let bias = tensor(&[outputs]);
            dense.push(Dense {
                weight,
                bias,
                inputs,
            });
        }
        assert_eq!(reader.at, bytes.len(), "DouZero weights length");
        Self {
            lstm_ih,
            lstm_hh,
            lstm_bias,
            dense,
        }
    }

    /// The LSTM's output after the last of the five history rows.
    fn history(&self, rows: &[[f32; LSTM_INPUT]; 5]) -> [f32; HIDDEN] {
        let mut h = [0.0f32; HIDDEN];
        let mut c = [0.0f32; HIDDEN];
        for row in rows {
            let mut gates = self.lstm_bias.clone();
            for (gate, value) in gates.iter_mut().enumerate() {
                *value += dot(&self.lstm_ih[gate * LSTM_INPUT..][..LSTM_INPUT], row)
                    + dot(&self.lstm_hh[gate * HIDDEN..][..HIDDEN], &h);
            }
            for unit in 0..HIDDEN {
                let input = sigmoid(gates[unit]);
                let forget = sigmoid(gates[HIDDEN + unit]);
                let cell = gates[2 * HIDDEN + unit].tanh();
                let output = sigmoid(gates[3 * HIDDEN + unit]);
                c[unit] = forget * c[unit] + input * cell;
                h[unit] = output * c[unit].tanh();
            }
        }
        h
    }

    /// Scores each action. `state` is everything before the action features;
    /// the first layer's state part is shared, so each action only adds the
    /// columns of its own cards.
    fn score(&self, lstm: &[f32; HIDDEN], state: &[f32], actions: &[[f32; 54]]) -> Vec<f32> {
        let first = &self.dense[0];
        let shared_inputs = HIDDEN + state.len();
        assert_eq!(shared_inputs + 54, first.inputs);
        let mut input = Vec::with_capacity(shared_inputs);
        input.extend_from_slice(lstm);
        input.extend_from_slice(state);
        let shared: Vec<f32> = (0..WIDTH)
            .map(|row| {
                first.bias[row] + dot(&first.weight[row * first.inputs..][..shared_inputs], &input)
            })
            .collect();

        actions
            .iter()
            .map(|action| {
                let ones: Vec<usize> = (0..54).filter(|&i| action[i] != 0.0).collect();
                let mut layer: Vec<f32> = (0..WIDTH)
                    .map(|row| {
                        let weights = &first.weight[row * first.inputs + shared_inputs..][..54];
                        let sum = shared[row] + ones.iter().map(|&i| weights[i]).sum::<f32>();
                        sum.max(0.0)
                    })
                    .collect();
                for (index, dense) in self.dense.iter().enumerate().skip(1) {
                    let last = index == self.dense.len() - 1;
                    layer = (0..dense.bias.len())
                        .map(|row| {
                            let sum = dense.bias[row]
                                + dot(&dense.weight[row * dense.inputs..][..dense.inputs], &layer);
                            if last { sum } else { sum.max(0.0) }
                        })
                        .collect();
                }
                layer[0]
            })
            .collect()
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn take(&mut self, count: usize) -> &[u8] {
        let slice = &self.bytes[self.at..self.at + count];
        self.at += count;
        slice
    }

    fn u32(&mut self) -> usize {
        u32::from_le_bytes(self.take(4).try_into().unwrap()) as usize
    }
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    // Eight independent accumulators let the compiler vectorize the loop.
    let mut sums = [0.0f32; 8];
    let chunks = a.len() / 8 * 8;
    for (x, y) in a[..chunks].chunks_exact(8).zip(b[..chunks].chunks_exact(8)) {
        for lane in 0..8 {
            sums[lane] += x[lane] * y[lane];
        }
    }
    let tail: f32 = a[chunks..]
        .iter()
        .zip(&b[chunks..])
        .map(|(x, y)| x * y)
        .sum();
    sums.iter().sum::<f32>() + tail
}

fn sigmoid(x: f32) -> f32 {
    1.0 / (1.0 + (-x).exp())
}

/// DouZero's 54-wide card encoding: four slots per rank from 3 to 2, filled
/// with one per copy, then the small and big joker.
fn encode(cards: Cards) -> [f32; 54] {
    let mut out = [0.0; 54];
    for rank in 0..SMALL_JOKER {
        for copy in 0..usize::from(cards.0[rank]) {
            out[rank * 4 + copy] = 1.0;
        }
    }
    out[52] = f32::from(cards.0[SMALL_JOKER]);
    out[53] = f32::from(cards.0[BIG_JOKER]);
    out
}

fn one_hot(value: usize, size: usize) -> Vec<f32> {
    let mut out = vec![0.0; size];
    // DouZero writes index value - 1, which wraps to the end for zero.
    out[(value + size - 1) % size] = 1.0;
    out
}

/// What DouZero sees: features excluding the action, and the history rows.
struct Observation {
    position: Position,
    state: Vec<f32>,
    rows: [[f32; LSTM_INPUT]; 5],
}

fn observe(view: &PlayerView) -> Option<Observation> {
    let landlord = view.landlord?;
    let down = next(landlord);
    let up = next(down);
    let position = if view.seat == landlord {
        Position::Landlord
    } else if view.seat == up {
        Position::Up
    } else {
        Position::Down
    };

    let mut played = [Cards::default(); SEATS];
    let mut last_move = [Cards::default(); SEATS];
    let mut bombs = 0;
    for (index, &cards) in view.history.iter().enumerate() {
        let seat = (landlord + index) % SEATS;
        played[seat].add(cards);
        last_move[seat] = cards;
        if classify(cards).is_some_and(|combo| combo.explosive()) {
            bombs += 1;
        }
    }
    let mut others = DECK;
    others.take(view.hand);
    others.take(view.played);
    let target = view
        .target
        .map_or_else(Cards::default, |target| target.cards);

    let mut state = Vec::with_capacity(position.features() - 54);
    let mut push = |values: &[f32]| state.extend_from_slice(values);
    push(&encode(view.hand));
    push(&encode(others));
    match position {
        Position::Landlord => {
            push(&encode(target));
            push(&encode(played[up]));
            push(&encode(played[down]));
            push(&one_hot(view.counts[up], 17));
            push(&one_hot(view.counts[down], 17));
        }
        Position::Up | Position::Down => {
            let teammate = if position == Position::Up { down } else { up };
            push(&encode(played[landlord]));
            push(&encode(played[teammate]));
            push(&encode(target));
            push(&encode(last_move[landlord]));
            push(&encode(last_move[teammate]));
            push(&one_hot(view.counts[landlord], 20));
            push(&one_hot(view.counts[teammate], 17));
        }
    }
    // Unlike card counts, DouZero's bomb count is indexed directly.
    let mut bomb = [0.0; 15];
    bomb[bombs.min(14)] = 1.0;
    push(&bomb);
    debug_assert_eq!(state.len(), position.features() - 54);

    let recent = &view.history[view.history.len().saturating_sub(HISTORY)..];
    let mut rows = [[0.0; LSTM_INPUT]; 5];
    let padding = HISTORY - recent.len();
    for (index, &cards) in recent.iter().enumerate() {
        let slot = padding + index;
        rows[slot / 3][(slot % 3) * 54..][..54].copy_from_slice(&encode(cards));
    }
    Some(Observation {
        position,
        state,
        rows,
    })
}

/// The legal moves, a pass included when following, ranked best first.
/// A pass is an empty `cards` entry.
pub fn rank(view: &PlayerView) -> Vec<(Cards, f32)> {
    let Some(observation) = observe(view) else {
        return Vec::new();
    };
    let target = view.target.map(|target| target.combo());
    let mut moves: Vec<Cards> = legal_plays(view.hand, target)
        .into_iter()
        .map(|play| play.cards)
        .collect();
    if target.is_some() {
        moves.push(Cards::default());
    }
    if moves.len() <= 1 {
        return moves.into_iter().map(|cards| (cards, 0.0)).collect();
    }
    let net = net(observation.position);
    let lstm = net.history(&observation.rows);
    let actions: Vec<[f32; 54]> = moves.iter().map(|&cards| encode(cards)).collect();
    let scores = net.score(&lstm, &observation.state, &actions);
    let mut ranked: Vec<_> = moves.into_iter().zip(scores).collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
    ranked
}

/// DouZero's ranking with one safeguard: a play that empties the hand wins
/// at once, so it goes first. DouZero was trained on slightly different
/// rules and very occasionally passes such a win up.
///
/// A second rule, never passing when an opponent with one card made the play
/// to beat, was tried and rejected: over 3,000 benchmark deals it saved one
/// session but doubled the loss in nine, because after the forced beat the
/// farmers usually still had to lead a single the landlord could beat.
fn ranked_plays(view: &PlayerView) -> Vec<Cards> {
    let mut ranked: Vec<Cards> = rank(view).into_iter().map(|(cards, _)| cards).collect();
    if let Some(index) = ranked.iter().position(|&cards| cards == view.hand) {
        let finish = ranked.remove(index);
        ranked.insert(0, finish);
    }
    ranked
}

/// DouZero's move: `None` passes.
pub fn choose(view: &PlayerView) -> Option<Play> {
    let cards = *ranked_plays(view).first()?;
    classify(cards).map(|combo| Play { cards, combo })
}

/// How far below DouZero's best score a move may be and still count as a
/// close call that a personality may settle its own way.
pub const CLOSE_CALL: f32 = 0.5;

/// A personality's nudge to a close call: Radical leans to bombs and to
/// beating rather than passing; Conservative only leans to keeping its bombs.
/// (Leaning Conservative towards passing as well was measured and dropped:
/// as a farmer it gave up too many turns and won 41% instead of 58%.)
fn style_bias(cards: Cards, following: bool, style: Style) -> f32 {
    let explosive = classify(cards).is_some_and(|combo| combo.explosive());
    match style {
        Style::Balanced => 0.0,
        Style::Radical => {
            let mut bias = 0.0;
            if explosive {
                bias += CLOSE_CALL;
            }
            if following && !cards.is_empty() {
                bias += CLOSE_CALL / 2.0;
            }
            bias
        }
        Style::Conservative if explosive => -CLOSE_CALL,
        Style::Conservative => 0.0,
    }
}

/// DouZero's move as played by a style: only moves scored within
/// `CLOSE_CALL` of the best are reordered, and going out always comes first.
pub fn choose_styled(view: &PlayerView, style: Style) -> Option<Play> {
    choose_quirky(view, style, Quirks::default())
}

/// The quirks a persona adds to its style.
#[derive(Clone, Copy, Debug, Default)]
pub struct Quirks {
    /// Prefer playing more cards in close calls.
    pub tempo: bool,
    /// As a farmer, let a teammate's play stand in close calls.
    pub team: bool,
    /// Take the second-best close call this time.
    pub bluff: bool,
}

pub fn choose_quirky(view: &PlayerView, style: Style, quirks: Quirks) -> Option<Play> {
    let plain = style == Style::Balanced && !quirks.tempo && !quirks.team && !quirks.bluff;
    let finishing = legal_plays(view.hand, view.target.map(|t| t.combo()))
        .iter()
        .any(|play| play.cards == view.hand);
    if plain || finishing {
        return choose(view);
    }
    let ranked = rank(view);
    let best = ranked.first()?.1;
    let following = view.target.is_some();
    let teammate_led = view.target.is_some_and(|target| {
        view.landlord
            .is_some_and(|l| target.seat != l && view.seat != l && target.seat != view.seat)
    });
    let mut close: Vec<(Cards, f32)> = ranked
        .into_iter()
        .filter(|&(_, score)| score >= best - CLOSE_CALL)
        .map(|(cards, score)| {
            let mut adjusted = score + style_bias(cards, following, style);
            if quirks.tempo {
                adjusted += 0.05 * cards.len() as f32;
            }
            if quirks.team && teammate_led && cards.is_empty() {
                adjusted += CLOSE_CALL;
            }
            (cards, adjusted)
        })
        .collect();
    close.sort_by(|a, b| b.1.total_cmp(&a.1));
    let pick = if quirks.bluff && close.len() >= 2 {
        1
    } else {
        0
    };
    let cards = close.get(pick)?.0;
    classify(cards).map(|combo| Play { cards, combo })
}

/// The suggestions DouZero would make, best first, passes left out.
pub fn recommend(view: &PlayerView) -> Vec<Play> {
    ranked_plays(view)
        .into_iter()
        .filter_map(|cards| classify(cards).map(|combo| Play { cards, combo }))
        .collect()
}
