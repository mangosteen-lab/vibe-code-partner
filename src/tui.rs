use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use ratatui::{
    Frame,
    style::Style,
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::{
    cards::RANKS,
    game::{Action, HUMAN, Phase, SEATS},
    input::{App, Screen},
    presentation::{self, Theme, label},
    roster::{self, Engine},
    rules::classify,
    session::{NICKNAME_MAX, Record, Stake},
};

const MAX_WIDTH: usize = 68;

pub fn render(frame: &mut Frame<'_>, app: &mut App) {
    render_area(frame, frame.area(), app);
}

/// Renders the game into `area` of the frame, as the whole screen or as the
/// game panel of work mode.
pub fn render_area(frame: &mut Frame<'_>, area: ratatui::layout::Rect, app: &mut App) {
    if area.is_empty() {
        return;
    }
    let width = usize::from(area.width).min(MAX_WIDTH);
    let height = usize::from(area.height);
    let theme = Theme::new(
        app.session().settings.appearance,
        Theme::terminal_allows_color(),
    );
    let mut lines = match app.screen {
        Screen::Table => table(app, theme, width, height),
        Screen::Help => help(theme, width),
        Screen::Profile => profile(app, theme, width),
        Screen::Settings => settings(app, theme, width),
        Screen::History => history(app, theme, width),
        Screen::Players => players(app, theme, width),
    };
    if app.screen != Screen::Table {
        show_message(app, &mut lines);
        lines.extend(shortcuts(&[(label::ESC, label::BACK)], width));
    }
    lines.extend(shortcuts(
        &[
            (label::F1, label::HELP),
            (label::F2, label::PROFILE),
            (label::F3, label::SETTINGS),
            (label::F4, label::HISTORY),
            (label::F5, label::PLAYERS),
        ],
        width,
    ));

    let mut wrapped = Vec::new();
    for line in lines {
        wrap(line, width, &mut wrapped);
    }
    app.scroll = app.scroll.min(wrapped.len().saturating_sub(height));
    let visible: Vec<_> = wrapped.into_iter().skip(app.scroll).take(height).collect();
    frame.render_widget(Paragraph::new(visible), area);
}

fn table(app: &App, theme: Theme, width: usize, height: usize) -> Vec<Line<'static>> {
    let game = app.game();
    let phase = game.phase();
    let finished = matches!(phase, Phase::Finished(_));
    let compact = height < 12 || width < 36;
    let column = field_column(width);
    let session = format!("{} {:03}", label::SESSION, game.round());
    let total = game.scores()[HUMAN];
    let score = match phase {
        Phase::Finished(result) => result.delta[HUMAN],
        _ => total,
    };
    let total_label = format!("{}: ", label::TOTAL);
    let total_text = presentation::number(total);
    let (round_label, round_value, breakdown) = round_stake(app);
    let round_label = format!("  {round_label}: ");
    let score_width = total_label.len()
        + total_text.len()
        + round_label.len()
        + round_value.len()
        + breakdown.len();
    let round_style = if finished {
        theme.score(score)
    } else {
        Style::new()
    };
    let score_spans = [
        Span::raw(total_label),
        Span::styled(total_text, theme.score(total)),
        Span::raw(round_label),
        Span::styled(round_value, round_style),
        Span::raw(breakdown),
    ];
    let (header, mut extra_score) = if session.len() + score_width + 2 <= width {
        let gap = " ".repeat(width - session.len() - score_width);
        let mut heading = vec![Span::styled(session, theme.heading()), Span::raw(gap)];
        heading.extend(score_spans);
        (Line::from(heading), Vec::new())
    } else if score_width <= width {
        (
            Line::styled(session, theme.heading()),
            vec![Line::from(score_spans.to_vec())],
        )
    } else {
        // Too narrow for one line: give Total and Round a line each.
        let [total_label, total_text, round_label, round_value, breakdown] = score_spans;
        let round_label = Span::raw(round_label.content.trim_start().to_owned());
        (
            Line::styled(session, theme.heading()),
            vec![
                Line::from(vec![total_label, total_text]),
                Line::from(vec![round_label, round_value, breakdown]),
            ],
        )
    };

    let context = match phase {
        Phase::Bidding | Phase::Grabbing => field(
            label::BID,
            format!(
                "{}   {} {}",
                game.bid_value(),
                label::STAKE,
                presentation::stake(game.base())
            ),
            column,
        ),
        Phase::Playing => field(
            label::TARGET,
            game.target()
                .map_or_else(|| label::EMPTY.to_owned(), |target| target.cards.display()),
            column,
        ),
        Phase::Finished(result) => {
            let mut spans = vec![
                Span::raw(field_label(label::RESULT, column)),
                Span::styled(presentation::outcome(score), theme.heading()),
            ];
            if let Some(spring) = result.spring {
                spans.push(Span::raw(format!("  {}", presentation::spring(spring))));
            }
            Line::from(spans)
        }
    };

    let final_play = final_line(app, column);
    let doubles = doubles_line(app, column);
    let mut lines = vec![header];
    let available = available(app, theme, column);
    let counter = counter(app, theme, width, column);
    let mut reserve = game
        .revealed_bottom()
        .map(|cards| field(label::RESERVE, cards.display(), column));
    let mut details = Vec::new();
    show_message(app, &mut details);
    if finished
        && let Some(record) = app
            .session()
            .new_records()
            .into_iter()
            .find(|record| record.record == Record::LargestGain)
    {
        details.push(Line::styled(label::NEW_RECORD, theme.heading()));
        details.push(Line::from(vec![
            Span::raw(format!("{}  ", presentation::record(record.record))),
            Span::styled(
                presentation::signed(record.previous),
                theme.score(record.previous),
            ),
            Span::raw(" -> "),
            Span::styled(
                presentation::signed(record.current),
                theme.score(record.current),
            ),
        ]));
    }
    if finished && app.session().out_for_today(app.today) {
        details.push(Line::styled(label::OUT_FOR_TODAY, theme.warning()));
    }
    if finished && let Some((before, after)) = app.session().title_change() {
        let heading = if after.level > before.level {
            label::PROMOTED
        } else {
            label::DEMOTED
        };
        details.push(Line::styled(heading, theme.heading()));
        details.push(Line::from(format!(
            "{}  {} -> {}",
            label::TITLE,
            presentation::title(before),
            presentation::title(after)
        )));
    }
    let mut controls: Vec<(&str, &str)> = match phase {
        Phase::Bidding => vec![(label::BID_KEYS, label::BID), (label::SPACE, label::SKIP)],
        Phase::Grabbing => vec![(label::G, label::GRAB), (label::SPACE, label::SKIP)],
        Phase::Playing => vec![
            (label::ENTER, label::APPLY),
            (label::TAB, label::SUGGEST),
            (label::SPACE, label::SKIP),
            (label::ESC, label::CLEAR),
        ],
        Phase::Finished(_) if app.session().out_for_today(app.today) => {
            let mut keys = vec![(label::E, label::EXPORT)];
            if !app.revealed {
                keys.insert(0, (label::ENTER, label::REVEAL));
            }
            keys
        }
        Phase::Finished(_) => vec![
            (
                label::ENTER,
                if app.revealed {
                    label::CONTINUE
                } else {
                    label::REVEAL
                },
            ),
            (label::S, label::SHOW_DEAL),
            (label::E, label::EXPORT),
        ],
    };
    // Show cards (明牌) is offered while it can still be used.
    if game.shown().1.is_none() && !finished {
        let human_turn = game.turn() == HUMAN;
        match phase {
            Phase::Bidding | Phase::Grabbing if human_turn => {
                controls.push((label::S, label::SHOW_AUCTION));
            }
            Phase::Playing if human_turn && game.counts().iter().sum::<usize>() == 54 => {
                controls.push((label::S, label::SHOW_PLAY));
            }
            _ => {}
        }
    }
    let controls = controls.as_slice();

    if !compact || finished {
        lines.extend(std::mem::take(&mut extra_score));
    }
    if !compact {
        lines.push(separator(width));
    }
    if (!compact || (width >= 24 && height >= 8))
        && let Some(reserve) = reserve.take()
    {
        lines.push(reserve);
        lines.push(separator(width));
    }

    if compact {
        if finished {
            lines.push(context);
            lines.extend(final_play);
            lines.extend(shortcuts(controls, width));
            lines.extend(participants(app, theme, width));
            lines.extend(details);
        } else {
            lines.extend(details);
            if width >= 24 && height >= 8 {
                lines.push(context);
                lines.push(available);
            } else {
                lines.push(available);
                lines.push(context);
            }
            lines.extend(shown_line(app, column));
            lines.extend(counter);
        }
        if let Some(reserve) = reserve {
            lines.push(separator(width));
            lines.push(reserve);
        }
        lines.extend(extra_score);
        if !finished {
            lines.extend(shortcuts(controls, width));
            lines.extend(participants(app, theme, width));
        }
    } else {
        lines.extend(participants(app, theme, width));
        lines.push(opponents_line(app, column));
        lines.push(separator(width));
        lines.push(context);
        lines.extend(doubles);
        lines.extend(shown_line(app, column));
        lines.extend(final_play);
        if !finished {
            lines.push(available);
        }
        lines.extend(counter);
        lines.extend(details);
        lines.push(separator(width));
        lines.extend(shortcuts(controls, width));
    }
    lines
}

fn participants(app: &App, theme: Theme, width: usize) -> Vec<Line<'static>> {
    let game = app.game();
    let phase = game.phase();
    let counts = game.counts();
    let last = game.last();
    let remaining = game.remaining_hands().filter(|_| app.revealed);
    let last_column = if remaining.is_some() {
        label::AVAILABLE
    } else {
        label::LAST
    };
    let seats = [1, 2, HUMAN];
    let thinking = app.thinking_left(std::time::Instant::now());
    let active = |seat: usize| !matches!(phase, Phase::Finished(_)) && game.turn() == seat;
    let actions = seats.map(|seat| {
        if let Some(hands) = remaining {
            let hand = hands[seat];
            if hand.is_empty() {
                label::EMPTY.to_owned()
            } else {
                hand.display()
            }
        } else if active(seat) && seat == HUMAN {
            label::READY.to_owned()
        } else if let Some(left) = thinking.filter(|_| active(seat)) {
            format!("{} {left}s", label::THINKING)
        } else {
            match last[seat] {
                Action::None => label::EMPTY.to_owned(),
                Action::Bid(bid) => format!("{} {bid}", label::BID),
                Action::Grab => label::GRAB.to_owned(),
                Action::Pass => label::SKIP.to_owned(),
                Action::Play(cards) => cards.display(),
            }
        }
    });
    let (id_width, type_width, count_width) = (6, 6, 5);
    // NAME fits the longest name at the table. It is left out when it would
    // push the widest row past the terminal width.
    let session = app.session();
    let longest_name = seats
        .iter()
        .map(|&seat| UnicodeWidthStr::width(session.name(seat)))
        .max()
        .unwrap_or(0);
    let longest_action = actions
        .iter()
        .map(|action| action.len())
        .max()
        .unwrap_or(0)
        .max(last_column.len());
    let name_width = longest_name + 2;
    let name_width = if id_width + name_width + type_width + count_width + longest_action <= width {
        name_width
    } else {
        0
    };
    let header = format!(
        "{:<id_width$}{}{:<type_width$}{:<count_width$}{}",
        label::ID,
        pad(
            if name_width > 0 {
                label::NAME_HEADING
            } else {
                ""
            },
            name_width
        ),
        label::TYPE.to_ascii_uppercase(),
        label::LEFT.to_ascii_uppercase(),
        last_column.to_ascii_uppercase(),
    );
    let mut lines = vec![Line::styled(header, theme.heading())];
    for (seat, action) in seats.into_iter().zip(actions) {
        let active = active(seat);
        let id = if active {
            format!("> {}", presentation::seat(seat))
        } else {
            presentation::seat(seat)
        };
        let role = presentation::role(game.landlord(), seat);
        let count = format!("{:02}", counts[seat]);
        let padding =
            width.saturating_sub(id_width + name_width + type_width + count_width + action.len());
        let mut spans = vec![Span::raw(format!("{id:<id_width$}"))];
        if name_width > 0 {
            spans.push(Span::raw(pad(session.name(seat), name_width)));
        }
        spans.extend([
            Span::styled(role, theme.role(role, active)),
            Span::raw(" ".repeat(type_width - role.len())),
            Span::styled(
                format!("{count:<count_width$}"),
                if (1..6).contains(&counts[seat]) {
                    theme.warning()
                } else {
                    Style::new()
                },
            ),
            Span::raw(action),
        ]);
        if active {
            spans.push(Span::raw(" ".repeat(padding)));
        }
        let style = if active { theme.active() } else { Style::new() };
        lines.push(Line::from(spans).style(style));
    }
    lines
}

/// Pads text to a display width; wide characters count as two cells.
fn pad(text: &str, width: usize) -> String {
    let used = UnicodeWidthStr::width(text);
    format!("{text}{}", " ".repeat(width.saturating_sub(used)))
}

/// The card counter: each rank, and below it how many of that rank are still
/// out (not in your hand, not played). Ranks that are all gone show "-".
/// Narrow panels get the grid on its own lines, split in two if need be.
fn counter(app: &App, theme: Theme, width: usize, column: usize) -> Vec<Line<'static>> {
    let game = app.game();
    if !app.session().settings.card_counter || matches!(game.phase(), Phase::Finished(_)) {
        return Vec::new();
    }
    let unseen = game.unseen(HUMAN);
    let grid = |ranks: std::ops::Range<usize>, label: String| {
        let indent = " ".repeat(label.len());
        let mut names = vec![Span::raw(label)];
        let mut counts = vec![Span::raw(indent)];
        for rank in ranks {
            let left = unseen.0[rank];
            let style = theme.count(left);
            names.push(Span::styled(format!("{} ", RANKS[rank]), style));
            let count = if left == 0 {
                "-".to_owned()
            } else {
                left.to_string()
            };
            counts.push(Span::styled(format!("{count} "), style));
        }
        [Line::from(names), Line::from(counts)]
    };
    let all = RANKS.len();
    let label = field_label(label::COUNTER, column);
    if label.len() + 2 * all <= width {
        return grid(0..all, label).to_vec();
    }
    let mut lines = vec![Line::styled(label::COUNTER, theme.heading())];
    if 2 * all <= width {
        lines.extend(grid(0..all, String::new()));
    } else {
        let half = all.div_ceil(2);
        lines.extend(grid(0..half, String::new()));
        lines.extend(grid(half..all, String::new()));
    }
    lines
}

fn available(app: &App, theme: Theme, column: usize) -> Line<'static> {
    let mut spans = vec![Span::raw(field_label(label::AVAILABLE, column))];
    let mut selected = app.selected();
    let hand = app.game().hand(HUMAN);
    for (index, rank) in hand.ranks().enumerate() {
        if index != 0 {
            spans.push(Span::raw(","));
        }
        let digit = RANKS[rank].to_string();
        if selected.0[rank] > 0 {
            selected.0[rank] -= 1;
            spans.push(Span::styled(digit, theme.selection()));
        } else {
            spans.push(Span::raw(digit));
        }
    }
    if hand.is_empty() {
        spans.push(Span::raw(label::EMPTY));
    }
    Line::from(spans)
}

fn help(theme: Theme, width: usize) -> Vec<Line<'static>> {
    let mut lines = vec![Line::styled(label::HELP, theme.heading())];
    let column = field_column(width);
    for (key, action) in [
        (label::BID_KEYS, label::BID),
        (label::G, label::GRAB),
        (label::S, label::SHOW),
        (label::E, label::EXPORT),
        (label::SELECTION, label::RANKS),
        (label::ENTER, label::APPLY),
        (label::TAB, label::SUGGEST),
        (label::SPACE, label::SKIP),
        (label::BACKSPACE, label::UNDO),
        (label::ESC, label::CLEAR),
        (label::CTRL_S, label::SAVE),
        (label::CTRL_Q, label::SAVE_EXIT),
        (label::CTRL_Z, label::SUSPEND),
        (label::ARROWS, label::SCROLL),
        (label::F6, label::WORK_MODE),
    ] {
        lines.push(field(key, action, column));
    }
    lines
}

fn profile(app: &App, theme: Theme, width: usize) -> Vec<Line<'static>> {
    let column = if width >= 20 { 14 } else { field_column(width) };
    let session = app.session();
    let total = session.completed_count();
    let tracked = session.history().len();
    let successes = session
        .history()
        .iter()
        .filter(|row| row.delta() > 0)
        .count();
    let rate = if tracked == 0 {
        label::EMPTY.to_owned()
    } else {
        format!("{:.0}%", 100.0 * successes as f64 / tracked as f64)
    };
    let mut lines = vec![
        Line::styled(label::PROFILE, theme.heading()),
        Line::from(vec![
            Span::raw(field_label(label::TITLE, column)),
            Span::styled(presentation::title(session.title()), theme.heading()),
        ]),
        field(
            label::SESSIONS,
            presentation::number(i64::try_from(total).unwrap_or(i64::MAX)),
            column,
        ),
        field(label::SUCCESS_RATE, rate, column),
    ];
    if total > tracked as u64 {
        lines.push(field(label::TRACKED, format!("{tracked}/{total}"), column));
    }
    lines.push(Line::styled(label::RECORDS, theme.heading()));
    lines.push(score_field(
        label::BEST_SCORE,
        session.best_score(),
        theme,
        column,
    ));
    lines.push(score_field(
        label::LARGEST_GAIN,
        session.largest_gain(),
        theme,
        column,
    ));
    lines.push(Line::styled(label::SCORE, theme.heading()));
    for seat in [HUMAN, 1, 2] {
        let name = format!("{} {}", presentation::seat(seat), app.session().name(seat));
        lines.push(score_field(&name, app.game().scores()[seat], theme, column));
    }
    lines
}

fn settings(app: &App, theme: Theme, width: usize) -> Vec<Line<'static>> {
    let column = field_column(width);
    let settings = app.session().settings;
    let mut lines = vec![
        Line::styled(label::SETTINGS, theme.heading()),
        field(
            &format!("1 {}", label::HINTS),
            presentation::level(settings.level),
            column,
        ),
        field(
            &format!("2 {}", label::THEME),
            presentation::appearance(settings.appearance),
            column,
        ),
        field(
            &format!("3 {}", label::STAKE),
            format!(
                "{}   ({} {})",
                presentation::stake(settings.stake.base()),
                label::MAX,
                presentation::stake(Stake::max_for(app.game().scores()[HUMAN]).base())
            ),
            column,
        ),
        field(
            &format!("4 {}", label::CAP),
            presentation::cap(settings.cap.value()),
            column,
        ),
    ];
    match &app.editing {
        Some(draft) => {
            lines.push(Line::from(vec![
                Span::raw(field_label(&format!("5 {}", label::NICKNAME), column)),
                Span::styled(format!("{draft}_"), theme.selection()),
            ]));
            lines.push(Line::from(format!(
                "{} {}/{}",
                label::NICKNAME,
                draft.chars().count(),
                NICKNAME_MAX
            )));
            lines.extend(shortcuts(
                &[
                    (label::ENTER, label::SAVE),
                    (label::BACKSPACE, label::DELETE),
                    (label::ESC, label::CANCEL),
                ],
                width,
            ));
        }
        None => lines.push(field(
            &format!("5 {}", label::NICKNAME),
            app.session().nickname(),
            column,
        )),
    }
    lines.push(field(
        &format!("6 {}", label::COUNTER),
        presentation::switch(settings.card_counter),
        column,
    ));
    lines.push(field(
        &format!("7 {}", label::AI_PACE),
        presentation::pace(settings.pace),
        column,
    ));
    lines.push(Line::styled(
        format!("9 {}", label::RESET_ALL),
        if app.reset_step > 0 {
            theme.warning()
        } else {
            Style::new()
        },
    ));
    lines
}

// "P1 Gao Yuan   P2 Ke Jie": who sits in each AI seat.
fn opponents_line(app: &App, column: usize) -> Line<'static> {
    let session = app.session();
    let parts: Vec<String> = (1..SEATS)
        .map(|seat| {
            let persona = session.persona(seat).expect("an AI seat");
            format!("{} {}", presentation::seat(seat), persona.name)
        })
        .collect();
    Line::from(format!(
        "{}{}   ({} {})",
        field_label(label::OPPONENTS, column),
        parts.join("   "),
        label::F5,
        label::PLAYERS
    ))
}

// F5: the seated players' details, then the whole roster.
fn players(app: &App, theme: Theme, width: usize) -> Vec<Line<'static>> {
    let session = app.session();
    let column = if width >= 36 { 13 } else { field_column(width) };
    let mut lines = vec![Line::styled(label::PLAYERS, theme.heading())];
    for seat in 1..SEATS {
        let persona = session.persona(seat).expect("an AI seat");
        let score = session.game.scores()[seat];
        lines.push(Line::from(vec![
            Span::styled(
                format!("{}  {}  ", presentation::seat(seat), persona.name),
                theme.heading(),
            ),
            Span::styled(presentation::signed(score), theme.score(score)),
        ]));
        for (name, value) in [
            (label::KNOWN_FOR, persona.known_for.clone()),
            (label::BIDDING, persona.bidding.clone()),
            (label::PLAY_STYLE, Some(persona.play_style.clone())),
            (label::KEY_TRAIT, persona.key_trait.clone()),
        ] {
            if let Some(value) = value {
                lines.push(field(&format!("  {name}"), value, column));
            }
        }
        let engine = match persona.engine() {
            Engine::Standard => label::STANDARD,
            Engine::Expert => label::EXPERT,
        };
        lines.push(field(
            &format!("  {}", label::PLAYS),
            format!("{engine}, {}", presentation::style(persona.style)),
            column,
        ));
    }
    lines.push(Line::styled(label::ROSTER, theme.heading()));
    let name_width = roster::roster()
        .iter()
        .map(|persona| persona.name.len())
        .max()
        .unwrap_or(0)
        + 2;
    for persona in roster::roster() {
        let record = session.player(&persona.id);
        let score = record.map_or(persona.score[0], |player| player.score);
        let mut spans = vec![
            Span::raw(format!("{:<name_width$}", persona.name)),
            Span::styled(
                format!("{:<14}", presentation::signed(score)),
                theme.score(score),
            ),
        ];
        let seat =
            (1..SEATS).find(|&seat| session.persona(seat).is_some_and(|p| p.id == persona.id));
        if let Some(seat) = seat {
            spans.push(Span::styled(presentation::seat(seat), theme.heading()));
        } else if let Some(until) = record.and_then(|player| player.banned_until)
            && until > app.today
        {
            spans.push(Span::styled(
                format!("{} {}", label::BANNED_UNTIL, roster::date(until)),
                theme.warning(),
            ));
        }
        lines.push(Line::from(spans));
    }
    lines.extend(shortcuts(
        &[
            ("1", "Next P1"),
            ("2", "Next P2"),
            ("7", label::NEW_PLAYERS),
        ],
        width,
    ));
    lines
}

// The hand of an AI player that showed its cards (明牌).
fn shown_line(app: &App, column: usize) -> Option<Line<'static>> {
    let game = app.game();
    let (_, Some(seat)) = game.shown() else {
        return None;
    };
    if seat == HUMAN || matches!(game.phase(), Phase::Finished(_)) {
        return None;
    }
    Some(field(
        label::SHOWN,
        format!("{} {}", presentation::seat(seat), game.hand(seat).display()),
        column,
    ))
}

fn history(app: &App, theme: Theme, width: usize) -> Vec<Line<'static>> {
    let rows = app.session().history();
    let mut lines = vec![Line::styled(label::HISTORY, theme.heading())];
    if rows.is_empty() {
        lines.push(Line::from(label::EMPTY_HISTORY));
        return lines;
    }
    let session_width = rows
        .last()
        .map_or(8, |row| (row.number.to_string().len() + 1).max(8));
    let change_width = rows
        .iter()
        .map(|row| presentation::signed(row.delta()).len() + 1)
        .max()
        .unwrap_or(0)
        .max(7);
    let show_score = width >= session_width + 5 + 8 + change_width + label::SCORE.len();
    let columns = format!(
        "{:<session_width$}{:<5}{:<8}{:<change_width$}{}",
        label::SESSION,
        label::TYPE,
        label::RESULT,
        label::CHANGE,
        if show_score { label::SCORE } else { "" },
    );
    lines.push(Line::styled(columns.trim_end().to_owned(), theme.heading()));
    lines.extend(rows.iter().rev().map(|row| {
        let number = format!("{:03}", row.number);
        let role = presentation::role(Some(row.landlord), HUMAN);
        let delta = row.delta();
        let mut spans = vec![
            Span::raw(format!("{number:<session_width$}")),
            Span::styled(role, theme.role(role, false)),
            Span::raw(format!("    {:<8}", presentation::outcome(delta))),
        ];
        if show_score {
            let change = presentation::signed(delta);
            spans.push(Span::styled(
                format!("{change:<change_width$}"),
                theme.score(delta),
            ));
            spans.push(Span::styled(
                presentation::signed(row.score),
                theme.score(row.score),
            ));
        } else {
            spans.push(Span::styled(
                presentation::signed(delta),
                theme.score(delta),
            ));
        }
        Line::from(spans)
    }));
    lines
}

// What this session is worth to ME: multiplier x bid points, doubled for L.
// Returns the label, the value and its breakdown, e.g. ("Round", "24000", " (4x3000x2)").
fn round_stake(app: &App) -> (&'static str, String, String) {
    let game = app.game();
    let points = i64::from(game.bid_value()) * i64::from(game.base());
    if points == 0 {
        return (label::ROUND, label::EMPTY.to_owned(), String::new());
    }
    let multiplier = i64::from(game.multiplier());
    let landlord = game.landlord() == Some(HUMAN);
    let factor = if landlord { 2 } else { 1 };
    let value = multiplier * points * factor;
    let mut breakdown = format!(
        " ({}x{}",
        presentation::number(multiplier),
        presentation::number(points)
    );
    if landlord {
        breakdown.push_str("x2");
    }
    breakdown.push(')');
    match game.phase() {
        Phase::Finished(result) => (
            label::CHANGE,
            presentation::signed(result.delta[HUMAN]),
            breakdown,
        ),
        _ => (label::ROUND, presentation::number(value), breakdown),
    }
}

// Lists what multiplies the stake, e.g. "Grab x2  Show x6 (ME)  Bomb x4  Cap 64".
fn doubles_line(app: &App, column: usize) -> Option<Line<'static>> {
    let game = app.game();
    let doubles = game.doubles();
    let mut parts = Vec::new();
    if doubles.grabs > 0 {
        parts.push(format!("{} x{}", label::GRAB, 1u32 << doubles.grabs));
    }
    if let (show, Some(seat)) = game.shown() {
        parts.push(format!(
            "{} x{show} ({})",
            label::SHOW,
            presentation::seat(seat)
        ));
    }
    if doubles.bombs > 0 {
        parts.push(format!(
            "{} x{}",
            label::BOMB,
            presentation::number(1i64 << doubles.bombs)
        ));
    }
    if let Phase::Finished(result) = game.phase()
        && result.spring.is_some()
    {
        parts.push(format!("{} x2", label::SPRING));
    }
    if parts.is_empty() && doubles.cap == 0 {
        return None;
    }
    if doubles.cap > 0 {
        parts.push(format!("{} {}", label::CAP, doubles.cap));
    }
    Some(Line::from(format!(
        "{}{}",
        field_label(label::DOUBLES, column),
        parts.join("  ")
    )))
}

// Shows who went out and what that play beat, so the finish is explainable.
fn final_line(app: &App, column: usize) -> Option<Line<'static>> {
    let (play, beaten) = app.game().final_play()?;
    let kind = classify(play.cards).map_or("", |combo| presentation::kind(combo.kind));
    let winner = presentation::seat(play.seat);
    let cards = play.cards.display();
    let action = match beaten {
        Some(beaten) => format!(
            "{winner} {cards} {} {} {}",
            label::BEAT,
            presentation::seat(beaten.seat),
            beaten.cards.display()
        ),
        None => format!("{winner} {} {cards}", label::LED),
    };
    Some(Line::from(format!(
        "{}{action} ({kind})",
        field_label(label::FINAL, column)
    )))
}

fn score_field(name: &str, score: i64, theme: Theme, column: usize) -> Line<'static> {
    Line::from(vec![
        Span::raw(field_label(name, column)),
        Span::styled(presentation::signed(score), theme.score(score)),
    ])
}

fn field(name: &str, value: impl Into<String>, column: usize) -> Line<'static> {
    Line::from(format!("{}{}", field_label(name, column), value.into()))
}

fn field_column(width: usize) -> usize {
    if width >= 36 { 12 } else { 10 }
}

fn field_label(name: &str, column: usize) -> String {
    format!("{name:<padding$}", padding = column.max(name.len() + 1))
}

fn show_message(app: &App, lines: &mut Vec<Line<'static>>) {
    if !app.message.is_empty() {
        lines.push(Line::from(app.message.clone()));
    }
}

fn separator(width: usize) -> Line<'static> {
    Line::from("-".repeat(width))
}

fn shortcuts(items: &[(&str, &str)], width: usize) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for &(key, action) in items {
        let item = format!("{key} {action}");
        if !line.is_empty() && line.len() + 3 + item.len() > width {
            lines.push(Line::from(std::mem::take(&mut line)));
        }
        if !line.is_empty() {
            line.push_str("   ");
        }
        line.push_str(&item);
    }
    lines.push(Line::from(line));
    lines
}

fn wrap(line: Line<'static>, width: usize, out: &mut Vec<Line<'static>>) {
    // Wraps by display width, so wide characters such as Chinese names take
    // two cells and are never split.
    let mut used = 0;
    let mut row = Vec::new();
    for span in line.spans {
        let style = line.style.patch(span.style);
        let mut piece = String::new();
        for ch in span.content.chars() {
            let cells = UnicodeWidthChar::width(ch).unwrap_or(0);
            if used + cells > width && used > 0 {
                if !piece.is_empty() {
                    row.push(Span::styled(std::mem::take(&mut piece), style));
                }
                out.push(Line::from(std::mem::take(&mut row)));
                used = 0;
            }
            piece.push(ch);
            used += cells;
        }
        if !piece.is_empty() {
            row.push(Span::styled(piece, style));
        }
    }
    out.push(Line::from(row));
}
