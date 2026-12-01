use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::{Arc, atomic::AtomicBool},
    time::{Duration, Instant},
};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use rand::{SeedableRng, rngs::StdRng};
use ratatui::{Terminal, backend::TestBackend, layout::Rect};
use vbcparter::{
    game::Game,
    input::{App, Command},
    work::{
        GameInput, Layout, Outcome, Panel, Saved, Work, close_button, encode_key,
        pty::Pty,
        reader::{self, Article, Bookmarks, NewsStatus, Reader, Source, stories},
    },
};

const AREA: Rect = Rect {
    x: 0,
    y: 0,
    width: 100,
    height: 40,
};

fn alt(ch: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(ch), KeyModifiers::ALT)
}

fn mouse(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
    MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    }
}

fn work() -> Work {
    let mut work = Work::new(Saved::default());
    work.arrange(AREA);
    work
}

fn rect_of(work: &Work, panel: Panel) -> Rect {
    work.rects()
        .iter()
        .find(|(p, _)| *p == panel)
        .map(|(_, rect)| *rect)
        .unwrap()
}

#[test]
fn three_panels_fill_left_half_right_top_and_right_bottom() {
    let rects = Layout::default().rects(AREA);
    assert_eq!(
        rects,
        vec![
            (Panel::Terminal, Rect::new(0, 0, 50, 40)),
            (Panel::Reader, Rect::new(50, 0, 50, 20)),
            (Panel::Game, Rect::new(50, 20, 50, 20)),
        ]
    );
}

#[test]
fn closed_panels_leave_room_to_the_others() {
    let mut layout = Layout::default();
    layout.open[Panel::Reader.index()] = false;
    assert_eq!(
        layout.rects(AREA),
        vec![
            (Panel::Terminal, Rect::new(0, 0, 50, 40)),
            (Panel::Game, Rect::new(50, 0, 50, 40)),
        ]
    );
    layout.open[Panel::Terminal.index()] = false;
    assert_eq!(layout.rects(AREA), vec![(Panel::Game, AREA)]);
    layout.open[Panel::Game.index()] = false;
    assert!(layout.rects(AREA).is_empty());
}

#[test]
fn resizing_keeps_every_panel_usable() {
    let mut layout = Layout::default();
    for _ in 0..40 {
        layout.resize_x(-50);
        layout.resize_y(50);
    }
    let rects = layout.rects(AREA);
    assert!(
        rects
            .iter()
            .all(|(_, rect)| rect.width >= 10 && rect.height >= 4)
    );
    assert_eq!(
        rects.iter().map(|(_, r)| r.area()).sum::<u32>(),
        AREA.area()
    );
}

#[test]
fn alt_keys_close_reopen_and_focus_panels() {
    let mut work = work();
    assert_eq!(work.focus, Panel::Terminal);
    assert_eq!(work.key(alt('w')), Outcome::Redraw);
    assert!(!work.layout.is_open(Panel::Terminal));
    assert_eq!(work.focus, Panel::Reader);
    assert_eq!(work.key(alt('3')), Outcome::Redraw);
    assert_eq!(work.focus, Panel::Game);
    assert_eq!(work.key(alt('1')), Outcome::Redraw);
    assert!(work.layout.is_open(Panel::Terminal));
    assert_eq!(work.focus, Panel::Terminal);
    assert!(work.take_changed());
    assert_eq!(work.key(alt('q')), Outcome::Leave);
}

#[test]
fn alt_arrows_move_the_borders() {
    let mut work = work();
    work.key(KeyEvent::new(KeyCode::Right, KeyModifiers::ALT));
    work.key(KeyEvent::new(KeyCode::Down, KeyModifiers::ALT));
    assert_eq!(work.layout.split_x, 550);
    assert_eq!(work.layout.split_y, 550);
    work.key(alt('r'));
    assert_eq!(work.layout, Layout::default());
}

#[test]
fn keys_go_to_the_focused_panel() {
    let mut work = work();
    work.key(alt('3'));
    let enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(work.key(enter), Outcome::Game(GameInput::Key(enter)));
    work.key(alt('2'));
    assert_eq!(work.reader.source, Source::News);
    work.key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
    assert_eq!(work.reader.source, Source::Stories);
    work.key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::NONE));
    assert_eq!(work.reader.story, 1);
}
#[test]
fn dragging_the_borders_resizes_panels() {
    let mut work = work();
    let border = rect_of(&work, Panel::Terminal).right() - 1;
    work.mouse(mouse(MouseEventKind::Down(MouseButton::Left), border, 10));
    work.mouse(mouse(MouseEventKind::Drag(MouseButton::Left), 30, 10));
    work.mouse(mouse(MouseEventKind::Up(MouseButton::Left), 30, 10));
    assert_eq!(work.layout.split_x, 300);

    work.arrange(AREA);
    let reader = rect_of(&work, Panel::Reader);
    work.mouse(mouse(
        MouseEventKind::Down(MouseButton::Left),
        reader.x + 5,
        reader.bottom() - 1,
    ));
    work.mouse(mouse(
        MouseEventKind::Drag(MouseButton::Left),
        reader.x + 5,
        10,
    ));
    work.mouse(mouse(
        MouseEventKind::Up(MouseButton::Left),
        reader.x + 5,
        10,
    ));
    assert_eq!(work.layout.split_y, 250);
    assert!(work.take_changed());
}

#[test]
fn dragging_a_title_bar_onto_another_panel_swaps_them() {
    let mut work = work();
    let game = rect_of(&work, Panel::Game);
    work.mouse(mouse(
        MouseEventKind::Down(MouseButton::Left),
        game.x + 3,
        game.y,
    ));
    assert_eq!(work.focus, Panel::Game);
    work.mouse(mouse(MouseEventKind::Drag(MouseButton::Left), 10, 20));
    work.mouse(mouse(MouseEventKind::Up(MouseButton::Left), 10, 20));
    assert_eq!(
        work.layout.slots,
        [Panel::Game, Panel::Reader, Panel::Terminal]
    );
    work.arrange(AREA);
    assert_eq!(rect_of(&work, Panel::Game), Rect::new(0, 0, 50, 40));
}

#[test]
fn the_close_button_closes_a_panel() {
    let mut work = work();
    let reader = rect_of(&work, Panel::Reader);
    let button = close_button(reader);
    work.mouse(mouse(
        MouseEventKind::Down(MouseButton::Left),
        button.x + 1,
        button.y,
    ));
    assert!(!work.layout.is_open(Panel::Reader));
    work.arrange(AREA);
    assert_eq!(rect_of(&work, Panel::Game), Rect::new(50, 0, 50, 40));
}

#[test]
fn the_wheel_scrolls_the_panel_under_the_mouse() {
    let mut work = work();
    let game = rect_of(&work, Panel::Game);
    assert_eq!(
        work.mouse(mouse(MouseEventKind::ScrollDown, game.x + 5, game.y + 5)),
        Outcome::Game(GameInput::Command(Command::ScrollDown))
    );
    // A long fairy tale, on a small page.
    work.reader.source = Source::Stories;
    work.reader.story = 3;
    work.reader.layout(40, 10);
    let reader = rect_of(&work, Panel::Reader);
    work.mouse(mouse(
        MouseEventKind::ScrollDown,
        reader.x + 5,
        reader.y + 5,
    ));
    assert_eq!(work.reader.top, 3);
}
#[test]
fn stories_are_short_and_mix_the_collections() {
    let all = stories();
    assert!(all.len() > 300);
    assert!(all.iter().all(|story| !story.title.is_empty()));
    assert!(
        all.iter()
            .all(|story| story.body.split_whitespace().count() <= 3000)
    );
    assert!(all.iter().all(|story| !story.body.contains("Gutenberg")));
    assert_eq!(all[0].title, "The Fox and the Grapes");
    assert_eq!(all[0].source, "Aesop (tr. V. S. Vernon Jones)");
    assert!(all[..8].iter().any(|story| story.source.contains("Grimm")));
    assert!(
        all[..8]
            .iter()
            .any(|story| story.source.contains("Andersen"))
    );
    let titles: Vec<&str> = all.iter().map(|story| story.title.as_str()).collect();
    for famous in [
        "The Emperor's New Clothes",
        "The Little Match Girl",
        "The Frog-prince",
        "The Hare and the Tortoise",
    ] {
        assert!(titles.contains(&famous), "{famous} is missing");
    }
}

#[test]
fn articles_fit_the_page_and_keep_every_word() {
    let story = &stories()[3];
    for width in [12, 47, 80] {
        let rows = reader::layout(story, width);
        assert!(
            rows.iter()
                .all(|row| unicode_width::UnicodeWidthStr::width(row.text.as_str()) <= width)
        );
        let letters = |text: &str| text.chars().filter(|c| !c.is_whitespace()).count();
        let body: usize = rows
            .iter()
            .filter(|row| row.kind == reader::RowKind::Text)
            .map(|row| letters(&row.text))
            .sum();
        assert_eq!(body, letters(&story.body));
    }
}

const FEED: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:media="http://search.yahoo.com/mrss/"><channel>
<title><![CDATA[Daily Test News]]></title>
<item>
  <title><![CDATA[Rain &amp; sun expected]]></title>
  <description>&lt;p&gt;Forecasters say &lt;b&gt;both&lt;/b&gt; will come.&lt;/p&gt;</description>
  <link>https://example.com/weather</link>
  <media:title>not this</media:title>
  <pubDate>Tue, 01 Dec 2026 07:34:11 GMT</pubDate>
</item>
<item><title>Second story</title><description><![CDATA[<p>A very long summary REPEAT</p>]]></description></item>
</channel></rss>"#;

#[test]
fn feeds_parse_into_short_items() {
    let long = FEED.replace("REPEAT", &"word ".repeat(200));
    let items = reader::parse_feed(&long);
    assert_eq!(items.len(), 2);
    assert_eq!(
        items[0],
        Article {
            title: "Rain & sun expected".into(),
            source: "Daily Test News".into(),
            date: Some("Tue, 01 Dec 2026 07:34 GMT".into()),
            body: "Forecasters say both will come.".into(),
            link: Some("https://example.com/weather".into()),
        }
    );
    assert_eq!(
        items[1].body.split_whitespace().count(),
        reader::SUMMARY_WORDS
    );
    assert!(items[1].body.ends_with('…'));

    let atom = r#"<feed><title>Atom Daily</title><entry><title>Hello</title>
        <link href="https://example.com/a?x=1&amp;y=2"/><summary>Short.</summary>
        <updated>2026-12-01</updated></entry></feed>"#;
    let items = reader::parse_feed(atom);
    assert_eq!(
        items[0].link.as_deref(),
        Some("https://example.com/a?x=1&y=2")
    );
    assert_eq!(items[0].source, "Atom Daily");
}

#[test]
fn only_block_tags_part_words() {
    assert_eq!(
        reader::strip_tags(
            "<p>drone \u{201c}<a href=\"x\">ghost</a> strikes\u{201d}</p><p>Next<br/>line</p>"
        ),
        " drone \u{201c}ghost strikes\u{201d}  Next line "
    );
}

#[test]
fn outlet_names_drop_their_taglines() {
    assert_eq!(
        reader::outlet("Al Jazeera – Breaking News, World News and Video from Al Jazeera"),
        "Al Jazeera"
    );
    assert_eq!(reader::outlet("World news | The Guardian"), "The Guardian");
    assert_eq!(reader::outlet("NYT > World News"), "NYT");
    assert_eq!(reader::outlet("BBC News"), "BBC News");
}

#[test]
fn merged_feeds_take_turns_and_drop_repeats() {
    let item = |title: &str| Article {
        title: title.into(),
        ..Article::default()
    };
    let merged = reader::merge(vec![
        vec![item("a1"), item("a2"), item("same")],
        vec![item("b1"), item("Same")],
    ]);
    let titles: Vec<_> = merged.iter().map(|a| a.title.as_str()).collect();
    assert_eq!(titles, ["a1", "b1", "a2", "Same"]);
}

/// Serves `body` over HTTP once per connection, `count` times.
fn serve(body: &'static str, count: usize) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/feed.xml", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming().take(count) {
            let mut stream = stream.unwrap();
            let mut request = [0u8; 4096];
            let _ = stream.read(&mut request);
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/rss+xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    url
}

#[test]
fn news_is_fetched_in_the_background_one_item_at_a_time() {
    let dirty = Arc::new(AtomicBool::new(false));
    let mut reader = Reader::new(Bookmarks::default(), dirty.clone());
    reader.set_feeds(vec![serve(FEED, 1)]);
    reader.poll();
    assert_eq!(reader.status, NewsStatus::Loading);
    let deadline = Instant::now() + Duration::from_secs(10);
    while reader.status == NewsStatus::Loading && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
        reader.poll();
    }
    assert_eq!(reader.status, NewsStatus::Ready);
    assert!(dirty.load(std::sync::atomic::Ordering::Acquire));
    assert_eq!(reader.position(), (0, 2));
    assert_eq!(reader.article().unwrap().title, "Rain & sun expected");
    reader.key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::NONE));
    assert_eq!(reader.article().unwrap().title, "Second story");
    // The end of the list stays there.
    reader.key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::NONE));
    assert_eq!(reader.position(), (1, 2));
}

#[test]
fn unreachable_news_reports_an_error() {
    let mut reader = Reader::new(Bookmarks::default(), Arc::new(AtomicBool::new(false)));
    reader.set_feeds(vec!["http://127.0.0.1:9/feed.xml".into()]);
    reader.poll();
    let deadline = Instant::now() + Duration::from_secs(20);
    while reader.status == NewsStatus::Loading && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
        reader.poll();
    }
    assert!(
        matches!(reader.status, NewsStatus::Failed(_)),
        "{:?}",
        reader.status
    );
    assert!(reader.article().is_none());
}

#[test]
fn the_reader_remembers_the_story_between_runs() {
    let mut reader = Reader::new(Bookmarks::default(), Arc::new(AtomicBool::new(false)));
    reader.key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
    reader.layout(30, 5);
    reader.key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::NONE));
    reader.key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::NONE));
    // Space pages through a story, then moves to the next.
    reader.layout(30, 5);
    let rows = reader.rows().len();
    let mut presses = 0;
    while reader.story == 2 && presses < 1000 {
        reader.key(KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE));
        reader.layout(30, 5);
        presses += 1;
    }
    // One press per 4-row page, and one more to move on.
    assert_eq!(presses, (rows - 5).div_ceil(4) + 1);
    assert_eq!(reader.story, 3);
    assert_eq!(reader.top, 0);
    reader.key(KeyEvent::new(KeyCode::Char('p'), KeyModifiers::NONE));
    let again = Reader::new(reader.bookmarks(), Arc::new(AtomicBool::new(false)));
    assert_eq!(again.source, Source::Stories);
    assert_eq!(again.story, 2);
    // Going back from the first story wraps to the last.
    let mut first = Reader::new(
        Bookmarks {
            source: Source::Stories,
            story: 0,
        },
        Arc::new(AtomicBool::new(false)),
    );
    first.key(KeyEvent::new(KeyCode::Char('p'), KeyModifiers::NONE));
    assert_eq!(first.story, stories().len() - 1);
}

#[test]
fn keys_encode_as_a_terminal_sends_them() {
    let key = |code, modifiers| encode_key(KeyEvent::new(code, modifiers), false).unwrap();
    assert_eq!(key(KeyCode::Char('a'), KeyModifiers::NONE), b"a");
    assert_eq!(key(KeyCode::Char('c'), KeyModifiers::CONTROL), [3]);
    assert_eq!(key(KeyCode::Char('b'), KeyModifiers::ALT), b"\x1bb");
    assert_eq!(key(KeyCode::Enter, KeyModifiers::NONE), b"\r");
    assert_eq!(key(KeyCode::Backspace, KeyModifiers::NONE), [0x7f]);
    assert_eq!(key(KeyCode::Up, KeyModifiers::NONE), b"\x1b[A");
    assert_eq!(key(KeyCode::Left, KeyModifiers::CONTROL), b"\x1b[1;5D");
    assert_eq!(key(KeyCode::PageDown, KeyModifiers::NONE), b"\x1b[6~");
    assert_eq!(key(KeyCode::F(1), KeyModifiers::NONE), b"\x1bOP");
    assert_eq!(key(KeyCode::F(5), KeyModifiers::NONE), b"\x1b[15~");
    assert_eq!(
        encode_key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE), true).unwrap(),
        b"\x1bOA"
    );
}

#[test]
fn queries_get_answers() {
    let mut parser = vt100::Parser::new(5, 20, 0);
    let mut replies = Vec::new();
    vbcparter::work::pty::feed(&mut parser, b"ab\x1b[6ncd", &mut replies);
    assert_eq!(replies, b"\x1b[1;3R");
    assert_eq!(parser.screen().contents(), "abcd");
}

fn wait_for(pty: &Pty, text: &str) -> String {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let contents = pty.parser.lock().unwrap().screen().contents();
        if contents.contains(text) || Instant::now() > deadline {
            return contents;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(unix)]
#[test]
fn programs_run_in_a_pseudo_terminal() {
    let dirty = Arc::new(AtomicBool::new(false));
    let mut pty = Pty::spawn(
        "/bin/sh",
        &["-c", "stty size; echo ready; exec cat"],
        12,
        34,
        dirty.clone(),
    )
    .unwrap();
    assert!(wait_for(&pty, "12 34").contains("12 34"));
    // Type only once the shell is about to start cat, so the echo comes
    // after everything the shell prints.
    assert!(wait_for(&pty, "ready").contains("ready"));
    pty.write(b"typed\r");
    assert!(wait_for(&pty, "typed\ntyped").contains("typed\ntyped"));
    assert!(dirty.load(std::sync::atomic::Ordering::Acquire));
    pty.write(&[4]);
    let deadline = Instant::now() + Duration::from_secs(10);
    while !pty.exited() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(pty.exited());
}

#[cfg(unix)]
#[test]
fn work_mode_draws_all_three_panels() {
    let mut rng = StdRng::seed_from_u64(7);
    let mut app = App::new(Game::new(&mut rng));
    let mut work = Work::new(Saved {
        reader: Bookmarks {
            source: Source::Stories,
            story: 0,
        },
        ..Saved::default()
    });
    work.command = Some((
        "/bin/sh".into(),
        vec!["-c".into(), "echo shell-ready; cat".into()],
    ));
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
    terminal.draw(|frame| work.render(frame, &mut app)).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut screen = String::new();
    while Instant::now() < deadline {
        terminal.draw(|frame| work.render(frame, &mut app)).unwrap();
        let buffer = terminal.backend().buffer();
        screen = (0..buffer.area.height)
            .map(|y| {
                (0..buffer.area.width)
                    .map(|x| buffer[(x, y)].symbol().to_string())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        if screen.contains("shell-ready") {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(screen.contains("shell-ready"), "{screen}");
    assert!(screen.contains(" Terminal "));
    assert!(screen.contains("Reader: Stories"));
    assert!(screen.contains("The Fox and the Grapes"));
    assert!(screen.contains(" 1/358"));
    assert!(screen.contains(" Arena "));
    assert!(screen.contains("[x]"));
    assert!(screen.contains("Alt+Q"));
    // The terminal fills the left half inside its border.
    let size = work.terminal().unwrap().size();
    assert_eq!(size, (37, 58));
}

// ------------------------------------------------------------ translation

use vbcparter::work::{
    reader::{TranslationState, WordAt, word_spans},
    translate::{self, Translation},
};

fn fake_translate(text: &str) -> Result<Translation, String> {
    if text.contains("fail") {
        return Err("offline".into());
    }
    Ok(Translation {
        source: text.into(),
        text: format!("中文:{text}"),
        ..Translation::default()
    })
}

fn wait_translation(reader: &mut Reader) -> TranslationState {
    let deadline = Instant::now() + Duration::from_secs(10);
    while matches!(reader.translation, TranslationState::Loading(_)) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
        reader.poll();
    }
    reader.translation.clone()
}

/// A reader on the first story ("The Fox and the Grapes"), 40 columns wide.
fn story_reader() -> Reader {
    let mut reader = Reader::new(
        Bookmarks {
            source: Source::Stories,
            story: 0,
        },
        Arc::new(AtomicBool::new(false)),
    );
    reader.set_translator(fake_translate);
    reader.layout(40, 20);
    reader
}

#[test]
fn google_answers_give_text_pronunciation_and_meanings() {
    let json = r#"{"sentences":[{"trans":"收成","orig":"harvest"},{"translit":"Shōuchéng","src_translit":"ˈhärvəst"}],
        "dict":[{"pos":"noun","terms":["收成","收","年成"]},{"pos":"verb","terms":["收获"]}],"src":"en"}"#;
    let translation = translate::parse_google("harvest", json).unwrap();
    assert_eq!(translation.text, "收成");
    assert_eq!(translation.phonetic.as_deref(), Some("ˈhärvəst"));
    assert_eq!(
        translation.meanings,
        vec![
            (
                "noun".to_owned(),
                vec!["收成".to_owned(), "收".to_owned(), "年成".to_owned()]
            ),
            ("verb".to_owned(), vec!["收获".to_owned()]),
        ]
    );
    let sentences = r#"{"sentences":[{"trans":"他们正在努力。","orig":"They try. "},{"trans":"第二句。","orig":"Second."}]}"#;
    assert_eq!(
        translate::parse_google("x", sentences).unwrap().text,
        "他们正在努力。第二句。"
    );
    assert!(translate::parse_google("x", "not json").is_none());

    let mymemory =
        r#"{"responseData":{"translatedText":"采摘橄榄","match":0.85},"quotaFinished":false}"#;
    assert_eq!(
        translate::parse_mymemory("x", mymemory).unwrap().text,
        "采摘橄榄"
    );
}

#[test]
fn selections_are_tidied_for_translation() {
    assert_eq!(translate::clean_selection("“Grapes,”"), "Grapes");
    assert_eq!(
        translate::clean_selection("\"I thought those\n  Grapes were ripe,"),
        "I thought those Grapes were ripe"
    );
    assert_eq!(translate::clean_selection("quite sour.\""), "quite sour.");
    assert_eq!(
        translate::clean_selection(&"word ".repeat(500))
            .chars()
            .count(),
        translate::MAX_CHARS
    );
}

#[test]
fn word_spans_count_columns() {
    let spans = word_spans("A  hungry 狐狸 fox");
    let columns: Vec<_> = spans.iter().map(|(_, columns)| columns.clone()).collect();
    assert_eq!(columns, [0..1, 3..9, 10..14, 15..18]);
    assert_eq!(&"A  hungry 狐狸 fox"[spans[2].0.clone()], "狐狸");
}

#[test]
fn keys_select_words_and_translate_them() {
    let mut reader = story_reader();
    let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
    reader.key(key(KeyCode::Char('v')));
    assert!(reader.selecting);
    assert_eq!(reader.selected_text(), "The");
    reader.key(key(KeyCode::Right));
    assert_eq!(reader.selected_text(), "Fox");
    reader.key(KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT));
    reader.key(KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT));
    assert_eq!(reader.selected_text(), "Fox and the");
    reader.key(key(KeyCode::Enter));
    assert_eq!(
        wait_translation(&mut reader),
        TranslationState::Ready(fake_translate("Fox and the").unwrap())
    );
    // The body starts two rows below the title and source.
    // "A hungry Fox saw" is on row 3.
    reader.key(key(KeyCode::Down));
    reader.key(key(KeyCode::Down));
    assert_eq!(reader.selection().unwrap().0.row, 3);
    // Moving down keeps to the same column and drops back to one word.
    assert_eq!(reader.selected_text(), "Fox");
    assert_eq!(reader.translation, TranslationState::Hidden);
    reader.key(key(KeyCode::Esc));
    assert!(!reader.selecting);
    assert!(reader.selection().is_none());
    // Out of select mode, the arrows still change the story.
    reader.key(key(KeyCode::Right));
    assert_eq!(reader.story, 1);
}

#[test]
fn a_failed_translation_says_why() {
    let mut reader = story_reader();
    reader.begin_selection(WordAt { row: 0, word: 0 });
    reader.extend_selection(WordAt { row: 0, word: 0 });
    reader.translate_selection();
    assert!(matches!(
        wait_translation(&mut reader),
        TranslationState::Ready(_)
    ));
    fn failing(_: &str) -> Result<Translation, String> {
        Err("offline".into())
    }
    reader.set_translator(failing);
    reader.begin_selection(WordAt { row: 3, word: 1 });
    reader.translate_selection();
    assert_eq!(
        wait_translation(&mut reader),
        TranslationState::Failed("hungry".into(), "offline".into())
    );
    // Known text comes from memory, without asking again.
    reader.begin_selection(WordAt { row: 0, word: 0 });
    reader.translate_selection();
    assert!(matches!(reader.translation, TranslationState::Ready(_)));
}

#[test]
fn dragging_over_words_selects_and_translates_them() {
    let mut work = Work::new(Saved {
        reader: Bookmarks {
            source: Source::Stories,
            story: 0,
        },
        ..Saved::default()
    });
    work.reader.set_translator(fake_translate);
    work.arrange(AREA);
    let page = Rect::new(52, 3, 40, 15);
    work.place_reader(page);
    // Row 3 of the page holds "A hungry Fox saw some fine bunches of".
    let row = page.y + 3;
    assert_eq!(
        work.mouse(mouse(
            MouseEventKind::Down(MouseButton::Left),
            page.x + 3,
            row
        )),
        Outcome::Redraw
    );
    assert_eq!(work.focus, Panel::Reader);
    work.mouse(mouse(
        MouseEventKind::Drag(MouseButton::Left),
        page.x + 10,
        row,
    ));
    work.mouse(mouse(
        MouseEventKind::Up(MouseButton::Left),
        page.x + 10,
        row,
    ));
    assert_eq!(work.reader.selected_text(), "hungry Fox");
    assert_eq!(
        wait_translation(&mut work.reader),
        TranslationState::Ready(fake_translate("hungry Fox").unwrap())
    );
    // A click selects one word.
    work.mouse(mouse(
        MouseEventKind::Down(MouseButton::Left),
        page.x + 14,
        row,
    ));
    work.mouse(mouse(
        MouseEventKind::Up(MouseButton::Left),
        page.x + 14,
        row,
    ));
    assert_eq!(work.reader.selected_text(), "saw");
    // Esc closes the translation.
    work.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert_eq!(work.reader.translation, TranslationState::Hidden);
}

#[test]
fn alt_x_quits_from_any_panel() {
    let mut work = work();
    for panel in ['1', '2', '3'] {
        work.key(alt(panel));
        assert_eq!(work.key(alt('x')), Outcome::Quit);
    }
}

#[test]
fn the_selection_and_its_translation_are_drawn() {
    let mut rng = StdRng::seed_from_u64(7);
    let mut app = App::new(Game::new(&mut rng));
    let mut work = Work::new(Saved {
        reader: Bookmarks {
            source: Source::Stories,
            story: 0,
        },
        focus: Some(Panel::Reader),
        ..Saved::default()
    });
    work.layout.open[Panel::Terminal.index()] = false;
    work.reader.set_translator(fake_translate);
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    terminal.draw(|frame| work.render(frame, &mut app)).unwrap();
    for key in [KeyCode::Char('v'), KeyCode::Right, KeyCode::Enter] {
        work.key(KeyEvent::new(key, KeyModifiers::NONE));
    }
    wait_translation(&mut work.reader);
    terminal.draw(|frame| work.render(frame, &mut app)).unwrap();
    let buffer = terminal.backend().buffer();
    let marked: String = (0..buffer.area.height)
        .flat_map(|y| (0..buffer.area.width).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            let cell = &buffer[(x, y)];
            cell.bg == ratatui::style::Color::Yellow
                || cell.modifier.contains(ratatui::style::Modifier::REVERSED)
        })
        .map(|(x, y)| buffer[(x, y)].symbol().to_owned())
        .collect();
    assert!(marked.contains("Fox"), "{marked:?}");
    // A wide character fills two cells; the second is skipped.
    let screen: String = (0..buffer.area.height)
        .map(|y| {
            let mut line = String::new();
            let mut skip = 0;
            for x in 0..buffer.area.width {
                if skip > 0 {
                    skip -= 1;
                    continue;
                }
                let symbol = buffer[(x, y)].symbol();
                skip = unicode_width::UnicodeWidthStr::width(symbol).saturating_sub(1);
                line.push_str(symbol);
            }
            line + "\n"
        })
        .collect();
    assert!(screen.contains("中文"), "{screen}");
    assert!(screen.contains("中文:Fox"), "{screen}");
    assert!(screen.contains("Alt+X"));
}

#[test]
fn saves_move_over_from_the_earlier_name_once() {
    use vbcparter::persistence::Store;
    let root = tempfile::tempdir().unwrap();
    let earlier = root.path().join("doudizhu");
    std::fs::create_dir_all(&earlier).unwrap();
    std::fs::write(earlier.join("game.json"), "saved").unwrap();
    let directory = Store::directory_in(root.path());
    assert_eq!(directory, root.path().join("vbcparter"));
    assert_eq!(
        std::fs::read_to_string(directory.join("game.json")).unwrap(),
        "saved"
    );
    assert!(!earlier.exists());
    // With saves already in the new place, an old directory is left alone.
    std::fs::create_dir_all(&earlier).unwrap();
    std::fs::write(earlier.join("game.json"), "older").unwrap();
    let again = Store::directory_in(root.path());
    assert_eq!(
        std::fs::read_to_string(again.join("game.json")).unwrap(),
        "saved"
    );
    assert!(earlier.exists());
}
