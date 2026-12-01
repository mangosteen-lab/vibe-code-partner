//! The reader panel: the latest news, fetched online one short item at a
//! time, or famous little stories (Aesop, Andersen, Grimm) embedded in the
//! executable.

use std::{
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::translate::{self, Translation, Translator};
use serde::{Deserialize, Serialize};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// One piece to read: a news item or a story.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Article {
    pub title: String,
    /// The news outlet, or the story's author.
    pub source: String,
    pub date: Option<String>,
    pub body: String,
    pub link: Option<String>,
}

// ---------------------------------------------------------------- stories

const COLLECTIONS: [&str; 3] = [
    include_str!("../../stories/aesop.txt"),
    include_str!("../../stories/grimm.txt"),
    include_str!("../../stories/andersen.txt"),
];

/// Parses a collection: a "# Author" line, then stories each opened by a
/// line "%% Title".
pub fn parse_collection(text: &str) -> Vec<Article> {
    let mut lines = text.lines();
    let author = lines
        .next()
        .and_then(|line| line.strip_prefix("# "))
        .unwrap_or("")
        .to_owned();
    let mut stories: Vec<Article> = Vec::new();
    for line in lines {
        if let Some(title) = line.strip_prefix("%% ") {
            stories.push(Article {
                title: title.to_owned(),
                source: author.clone(),
                ..Article::default()
            });
        } else if let Some(story) = stories.last_mut() {
            story.body.push_str(line);
            story.body.push('\n');
        }
    }
    stories
}

/// Every story, the collections taking turns so fables and fairy tales mix.
pub fn stories() -> &'static [Article] {
    static STORIES: OnceLock<Vec<Article>> = OnceLock::new();
    STORIES.get_or_init(|| {
        let mut collections: Vec<std::vec::IntoIter<Article>> = COLLECTIONS
            .iter()
            .map(|text| parse_collection(text).into_iter())
            .collect();
        let mut all = Vec::new();
        loop {
            let before = all.len();
            for (index, collection) in collections.iter_mut().enumerate() {
                // Fables are short, so three come for each fairy tale.
                let take = if index == 0 { 3 } else { 1 };
                all.extend(collection.by_ref().take(take));
            }
            if all.len() == before {
                return all;
            }
        }
    })
}

// ------------------------------------------------------------------- news

/// The feeds read by default. `DOUDIZHU_NEWS_FEEDS` (comma-separated URLs)
/// replaces them.
pub const FEEDS: [&str; 5] = [
    "https://feeds.bbci.co.uk/news/world/rss.xml",
    "https://feeds.npr.org/1001/rss.xml",
    "https://www.aljazeera.com/xml/rss/all.xml",
    "https://rss.nytimes.com/services/xml/rss/nyt/World.xml",
    "https://www.theguardian.com/world/rss",
];

/// A news summary longer than this is cut, so every item stays short.
pub const SUMMARY_WORDS: usize = 90;

pub fn feeds() -> Vec<String> {
    match std::env::var("DOUDIZHU_NEWS_FEEDS") {
        Ok(list) if !list.trim().is_empty() => list
            .split(',')
            .map(|url| url.trim().to_owned())
            .filter(|url| !url.is_empty())
            .collect(),
        _ => FEEDS.iter().map(|url| (*url).to_owned()).collect(),
    }
}

/// Replaces character references.
pub fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let window = rest
            .char_indices()
            .take_while(|(i, _)| *i < 12)
            .last()
            .map_or(0, |(i, c)| i + c.len_utf8());
        let Some(end) = rest[..window].find(';') else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let name = &rest[1..end];
        let decoded = match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            "rsquo" | "lsquo" => Some('\''),
            "rdquo" | "ldquo" => Some('"'),
            "mdash" => Some('—'),
            "ndash" => Some('–'),
            "hellip" => Some('…'),
            _ => name
                .strip_prefix("#x")
                .or_else(|| name.strip_prefix("#X"))
                .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                .or_else(|| name.strip_prefix('#').and_then(|dec| dec.parse().ok()))
                .and_then(char::from_u32),
        };
        match decoded {
            Some(ch) => {
                out.push(ch);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Removes HTML tags, keeping their text. Block tags such as `<p>` and
/// `<br>` part words; inline tags such as `<a>` and `<em>` do not.
pub fn strip_tags(text: &str) -> String {
    const BLOCKS: [&str; 12] = [
        "p", "br", "div", "li", "ul", "ol", "h1", "h2", "h3", "h4", "tr", "td",
    ];
    let mut out = String::with_capacity(text.len());
    let mut tag: Option<String> = None;
    for ch in text.chars() {
        match (&mut tag, ch) {
            (None, '<') => tag = Some(String::new()),
            (None, _) => out.push(ch),
            (Some(name), '>') => {
                let name = name
                    .trim_start_matches('/')
                    .split(|c: char| c.is_whitespace() || c == '/')
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if BLOCKS.contains(&name.as_str()) {
                    out.push(' ');
                }
                tag = None;
            }
            (Some(name), _) => name.push(ch),
        }
    }
    out
}

/// The text of an XML element's content: CDATA unwrapped, entities decoded,
/// markup inside removed and spaces collapsed.
fn text_of(raw: &str) -> String {
    let mut text = String::new();
    let mut rest = raw;
    while let Some(start) = rest.find("<![CDATA[") {
        text.push_str(&decode_entities(&rest[..start]));
        rest = &rest[start + 9..];
        let end = rest.find("]]>").unwrap_or(rest.len());
        text.push_str(&rest[..end]);
        rest = &rest[(end + 3).min(rest.len())..];
    }
    text.push_str(&decode_entities(rest));
    // Escaped HTML in a description is markup once decoded.
    let text = decode_entities(&strip_tags(&text));
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The content of the first element named `name` in `xml`, and its opening
/// tag's attributes.
fn element<'a>(xml: &'a str, name: &str) -> Option<(&'a str, &'a str)> {
    let open = format!("<{name}");
    let mut from = 0;
    loop {
        let at = from + xml[from..].find(&open)?;
        let after = &xml[at + open.len()..];
        let next = after.chars().next()?;
        if next == '>' || next == '/' || next.is_whitespace() {
            let close = after.find('>')?;
            let attributes = &after[..close];
            if attributes.ends_with('/') {
                return Some(("", attributes));
            }
            let content = &after[close + 1..];
            let end = content.find(&format!("</{name}>")).unwrap_or(content.len());
            return Some((&content[..end], attributes));
        }
        from = at + 1;
    }
}

fn attribute<'a>(attributes: &'a str, name: &str) -> Option<&'a str> {
    let at = attributes.find(&format!("{name}=\""))? + name.len() + 2;
    let end = attributes[at..].find('"')?;
    Some(&attributes[at..at + end])
}

/// Shortens a summary to `words` words.
pub fn shorten(text: &str, words: usize) -> String {
    let all: Vec<&str> = text.split_whitespace().collect();
    if all.len() <= words {
        return all.join(" ");
    }
    format!("{}…", all[..words].join(" "))
}

/// Reads the items of an RSS or Atom feed.
pub fn parse_feed(xml: &str) -> Vec<Article> {
    let (tag, start) = match (element_start(xml, "item"), element_start(xml, "entry")) {
        (Some(item), _) => ("item", item),
        (None, Some(entry)) => ("entry", entry),
        (None, None) => return Vec::new(),
    };
    let source = element(&xml[..start], "title")
        .map(|(content, _)| outlet(&text_of(content)))
        .unwrap_or_default();
    let close = format!("</{tag}>");
    let mut items = Vec::new();
    let mut rest = &xml[start..];
    while let Some((content, _)) = element(rest, tag) {
        let title = element(content, "title")
            .map(|(c, _)| text_of(c))
            .unwrap_or_default();
        let body = ["description", "summary", "content"]
            .iter()
            .find_map(|name| element(content, name).map(|(c, _)| text_of(c)))
            .unwrap_or_default();
        let link = element(content, "link").and_then(|(c, attributes)| {
            let text = text_of(c);
            if text.is_empty() {
                attribute(attributes, "href").map(decode_entities)
            } else {
                Some(text)
            }
        });
        let date = ["pubDate", "published", "updated", "dc:date"]
            .iter()
            .find_map(|name| element(content, name).map(|(c, _)| text_of(c)))
            .filter(|date| !date.is_empty())
            .map(|date| short_date(&date));
        if !title.is_empty() {
            items.push(Article {
                title,
                source: source.clone(),
                date,
                body: shorten(&body, SUMMARY_WORDS),
                link,
            });
        }
        let Some(end) = rest.find(&close) else {
            break;
        };
        rest = &rest[end + close.len()..];
    }
    items
}

/// A feed's title without its tagline: "Al Jazeera – Breaking News" is
/// "Al Jazeera", "World news | The Guardian" is "The Guardian".
pub fn outlet(title: &str) -> String {
    if let Some((_, name)) = title.rsplit_once(" | ") {
        return name.trim().to_owned();
    }
    for separator in [" – ", " — ", " - ", " > ", ": "] {
        if let Some((name, _)) = title.split_once(separator) {
            return name.trim().to_owned();
        }
    }
    title.trim().to_owned()
}

/// "Tue, 01 Dec 2026 06:44:31 +0000" reads "Tue, 01 Dec 2026 06:44 +0000".
pub fn short_date(date: &str) -> String {
    let parts: Vec<&str> = date.split_whitespace().collect();
    if parts.len() >= 5 && parts[4].matches(':').count() == 2 {
        let mut parts: Vec<String> = parts.iter().map(|part| (*part).to_owned()).collect();
        parts[4].truncate(5);
        return parts.join(" ");
    }
    date.to_owned()
}

/// Where the first element named `name` opens.
fn element_start(xml: &str, name: &str) -> Option<usize> {
    let open = format!("<{name}");
    xml.match_indices(&open).map(|(at, _)| at).find(|&at| {
        xml[at + open.len()..]
            .chars()
            .next()
            .is_some_and(|c| c == '>' || c.is_whitespace())
    })
}

/// Puts the feeds' items together, taking turns so the outlets mix, and
/// leaves out repeated headlines.
pub fn merge(feeds: Vec<Vec<Article>>) -> Vec<Article> {
    let mut iterators: Vec<_> = feeds.into_iter().map(Vec::into_iter).collect();
    let mut seen = std::collections::HashSet::new();
    let mut all = Vec::new();
    loop {
        let mut any = false;
        for iterator in &mut iterators {
            if let Some(item) = iterator.next() {
                any = true;
                if seen.insert(item.title.to_lowercase()) {
                    all.push(item);
                }
            }
        }
        if !any {
            return all;
        }
    }
}

fn fetch_feed(agent: &ureq::Agent, url: &str) -> Result<Vec<Article>, String> {
    let mut response = agent.get(url).call().map_err(|error| error.to_string())?;
    let text = response
        .body_mut()
        .read_to_string()
        .map_err(|error| error.to_string())?;
    Ok(parse_feed(&text))
}

/// Fetches every feed; fails only when none could be read.
pub fn fetch_news(urls: &[String]) -> Result<Vec<Article>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .user_agent("doudizhu-reader")
        .build()
        .into();
    let mut feeds = Vec::new();
    let mut errors = Vec::new();
    for url in urls {
        match fetch_feed(&agent, url) {
            Ok(items) if !items.is_empty() => feeds.push(items),
            Ok(_) => errors.push(format!("{url}: no items")),
            Err(error) => errors.push(format!("{url}: {error}")),
        }
    }
    if feeds.is_empty() {
        return Err(errors.first().cloned().unwrap_or_else(|| "no feeds".into()));
    }
    Ok(merge(feeds))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NewsStatus {
    /// Not asked for yet.
    Idle,
    Loading,
    Ready,
    Failed(String),
}

type Pending = Arc<Mutex<Option<Result<Vec<Article>, String>>>>;

// ----------------------------------------------------------------- layout

/// The widest a line of text gets, for comfortable reading.
pub const MAX_COLUMNS: usize = 80;

/// One line of an article as shown, and how to style it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub text: String,
    pub kind: RowKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    Title,
    Meta,
    Text,
}

/// Wraps text to `width` columns, splitting words longer than a line.
pub fn wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(4);
    let mut rows = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let word_width = word.width();
        if !line.is_empty() && line.width() + 1 + word_width > width {
            rows.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        if word_width > width {
            for ch in word.chars() {
                if line.width() + ch.width().unwrap_or(0) > width {
                    rows.push(std::mem::take(&mut line));
                }
                line.push(ch);
            }
        } else {
            line.push_str(word);
        }
    }
    if !line.is_empty() {
        rows.push(line);
    }
    rows
}

/// Lays out an article: its title, where it is from, then its paragraphs.
pub fn layout(article: &Article, width: usize) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut push = |text: String, kind| rows.push(Row { text, kind });
    for line in wrap(&article.title, width) {
        push(line, RowKind::Title);
    }
    let meta = match &article.date {
        Some(date) => format!("{} · {date}", article.source),
        None => article.source.clone(),
    };
    for line in wrap(&meta, width) {
        push(line, RowKind::Meta);
    }
    let paragraphs = article
        .body
        .split("\n\n")
        .filter(|paragraph| !paragraph.trim().is_empty());
    for paragraph in paragraphs {
        push(String::new(), RowKind::Text);
        for line in wrap(paragraph, width) {
            push(line, RowKind::Text);
        }
    }
    if let Some(link) = &article.link {
        push(String::new(), RowKind::Text);
        for line in wrap(link, width) {
            push(line, RowKind::Meta);
        }
    }
    rows
}

// ----------------------------------------------------------------- reader

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum Source {
    #[default]
    News,
    Stories,
}

/// What the reader remembers between runs.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Bookmarks {
    pub source: Source,
    /// The story being read.
    pub story: usize,
}

/// A word in the laid-out article: its row, and its place in the row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct WordAt {
    pub row: usize,
    pub word: usize,
}

/// The words of a row: byte range, then column range, of each.
pub fn word_spans(text: &str) -> Vec<(std::ops::Range<usize>, std::ops::Range<usize>)> {
    let mut spans = Vec::new();
    let mut column = 0;
    let mut start: Option<(usize, usize)> = None;
    for (at, ch) in text.char_indices() {
        if ch.is_whitespace() {
            if let Some((byte, col)) = start.take() {
                spans.push((byte..at, col..column));
            }
        } else if start.is_none() {
            start = Some((at, column));
        }
        column += ch.width().unwrap_or(0);
    }
    if let Some((byte, col)) = start {
        spans.push((byte..text.len(), col..column));
    }
    spans
}

/// The translation shown for the selection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TranslationState {
    Hidden,
    Loading(String),
    Ready(Translation),
    Failed(String, String),
}

type PendingTranslation = Arc<Mutex<Option<Result<Translation, String>>>>;

pub struct Reader {
    pub source: Source,
    pub story: usize,
    pub news: Vec<Article>,
    pub news_index: usize,
    pub status: NewsStatus,
    /// The first visible row of the article.
    pub top: usize,
    /// Visible text rows, as last drawn.
    pub height: usize,
    pending: Option<Pending>,
    /// Set when fetched news arrives, so the screen is redrawn.
    dirty: Arc<AtomicBool>,
    rows: Vec<Row>,
    /// What `rows` was laid out for: source, index and width.
    laid_out: Option<(Source, usize, usize)>,
    feeds: Vec<String>,
    /// Whether keys move a word cursor to select text.
    pub selecting: bool,
    /// The selected words: where the selection started, and where it ends now.
    selection: Option<(WordAt, WordAt)>,
    pub translation: TranslationState,
    pending_translation: Option<PendingTranslation>,
    translations: std::collections::HashMap<String, Translation>,
    translator: Translator,
}

impl Reader {
    pub fn new(bookmarks: Bookmarks, dirty: Arc<AtomicBool>) -> Self {
        Self {
            source: bookmarks.source,
            story: bookmarks.story % stories().len(),
            news: Vec::new(),
            news_index: 0,
            status: NewsStatus::Idle,
            top: 0,
            height: 1,
            pending: None,
            dirty,
            rows: Vec::new(),
            laid_out: None,
            feeds: feeds(),
            selecting: false,
            selection: None,
            translation: TranslationState::Hidden,
            pending_translation: None,
            translations: std::collections::HashMap::new(),
            translator: translate::translate,
        }
    }

    /// Translates with `translator` instead of the online services.
    pub fn set_translator(&mut self, translator: Translator) {
        self.translator = translator;
    }

    /// Reads news from these feeds instead.
    pub fn set_feeds(&mut self, feeds: Vec<String>) {
        self.feeds = feeds;
    }

    pub fn bookmarks(&self) -> Bookmarks {
        Bookmarks {
            source: self.source,
            story: self.story,
        }
    }

    /// Starts fetching the news in the background.
    pub fn refresh(&mut self) {
        if self.status == NewsStatus::Loading {
            return;
        }
        self.status = NewsStatus::Loading;
        let pending: Pending = Arc::new(Mutex::new(None));
        self.pending = Some(pending.clone());
        let dirty = self.dirty.clone();
        let feeds = self.feeds.clone();
        let spawned = thread::Builder::new().name("news".into()).spawn(move || {
            let result = fetch_news(&feeds);
            *pending.lock().unwrap_or_else(|p| p.into_inner()) = Some(result);
            dirty.store(true, Ordering::Release);
        });
        if let Err(error) = spawned {
            self.pending = None;
            self.status = NewsStatus::Failed(error.to_string());
        }
    }

    /// Takes in fetched news once it arrives, and starts the first fetch
    /// when news is shown. Called before each draw.
    pub fn poll(&mut self) {
        self.poll_translation();
        if self.source == Source::News && self.status == NewsStatus::Idle {
            self.refresh();
        }
        let Some(pending) = &self.pending else {
            return;
        };
        let Some(result) = pending.lock().unwrap_or_else(|p| p.into_inner()).take() else {
            return;
        };
        self.pending = None;
        match result {
            Ok(items) => {
                // Stay on the headline being read if it is still there.
                let current = self
                    .news
                    .get(self.news_index)
                    .map(|item| item.title.clone());
                self.news = items;
                self.news_index = current
                    .and_then(|title| self.news.iter().position(|item| item.title == title))
                    .unwrap_or(0);
                self.status = NewsStatus::Ready;
            }
            Err(error) => self.status = NewsStatus::Failed(error),
        }
        self.laid_out = None;
    }

    /// Whether news is being fetched.
    pub fn loading(&self) -> bool {
        self.status == NewsStatus::Loading
    }

    /// The article being read, if there is one.
    pub fn article(&self) -> Option<&Article> {
        match self.source {
            Source::News => self.news.get(self.news_index),
            Source::Stories => stories().get(self.story),
        }
    }

    /// Where the article is in its list, and how long the list is.
    pub fn position(&self) -> (usize, usize) {
        match self.source {
            Source::News => (self.news_index, self.news.len()),
            Source::Stories => (self.story, stories().len()),
        }
    }

    /// Lays the article out `width` columns wide, `height` rows high.
    pub fn layout(&mut self, width: usize, height: usize) {
        self.height = height.max(1);
        let width = width.clamp(8, MAX_COLUMNS);
        let key = (self.source, self.position().0, width);
        if self.laid_out != Some(key) {
            let same_article = self
                .laid_out
                .is_some_and(|(source, index, _)| (source, index) == (key.0, key.1));
            self.rows = self
                .article()
                .map(|article| layout(article, width))
                .unwrap_or_default();
            if !same_article {
                self.top = 0;
            }
            self.laid_out = Some(key);
            // Words move when the text is laid out again.
            self.selection = None;
            self.selecting = false;
        }
        self.top = self.top.min(self.last_top());
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    fn last_top(&self) -> usize {
        self.rows.len().saturating_sub(self.height)
    }

    pub fn scroll(&mut self, delta: isize) {
        self.top = self.top.saturating_add_signed(delta).min(self.last_top());
    }

    /// Moves to the next (`1`) or previous (`-1`) article.
    pub fn step(&mut self, delta: isize) {
        self.clear_selection();
        match self.source {
            Source::News => {
                if self.news.is_empty() {
                    return;
                }
                self.news_index = self
                    .news_index
                    .saturating_add_signed(delta)
                    .min(self.news.len() - 1);
            }
            Source::Stories => {
                let count = stories().len() as isize;
                self.story = (self.story as isize + delta).rem_euclid(count) as usize;
            }
        }
        self.top = 0;
    }

    /// Switches between news and stories.
    pub fn switch(&mut self) {
        self.clear_selection();
        self.source = match self.source {
            Source::News => Source::Stories,
            Source::Stories => Source::News,
        };
        self.top = 0;
    }

    pub fn key(&mut self, key: KeyEvent) {
        if !matches!(key.modifiers, KeyModifiers::NONE | KeyModifiers::SHIFT) {
            return;
        }
        if self.selecting {
            self.select_key(key);
            return;
        }
        match key.code {
            KeyCode::Char('v') => {
                self.start_selecting();
                return;
            }
            KeyCode::Char('t') => {
                if self.selection.is_some() {
                    self.translate_selection();
                } else {
                    self.start_selecting();
                }
                return;
            }
            KeyCode::Esc => {
                self.clear_selection();
                return;
            }
            _ => {}
        }
        let page = self.height.saturating_sub(1).max(1) as isize;
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => self.scroll(-1),
            KeyCode::Down | KeyCode::Char('j') => self.scroll(1),
            KeyCode::PageUp | KeyCode::Char('b') => self.scroll(-page),
            KeyCode::PageDown => self.scroll(page),
            // Space turns the page, and at the end goes on to the next one.
            KeyCode::Char(' ') => {
                if self.top >= self.last_top() {
                    self.step(1);
                } else {
                    self.scroll(page);
                }
            }
            KeyCode::Char('n' | 'l') | KeyCode::Right | KeyCode::Enter => self.step(1),
            KeyCode::Char('p' | 'h') | KeyCode::Left => self.step(-1),
            KeyCode::Home | KeyCode::Char('g') => self.top = 0,
            KeyCode::End | KeyCode::Char('G') => self.top = self.last_top(),
            KeyCode::Tab | KeyCode::BackTab | KeyCode::Char('s') => self.switch(),
            KeyCode::Char('r') => match self.source {
                Source::News => self.refresh(),
                Source::Stories => {
                    use rand::Rng;
                    self.story = rand::thread_rng().gen_range(0..stories().len());
                    self.top = 0;
                }
            },
            _ => {}
        }
    }

    // ------------------------------------------------------- selection

    /// The words of laid-out row `row`.
    fn words(&self, row: usize) -> Vec<(std::ops::Range<usize>, std::ops::Range<usize>)> {
        self.rows
            .get(row)
            .map(|row| word_spans(&row.text))
            .unwrap_or_default()
    }

    /// The word at `column` of laid-out row `row`, or the nearest on that row.
    pub fn word_at(&self, row: usize, column: usize) -> Option<WordAt> {
        let words = self.words(row);
        let word = words
            .iter()
            .position(|(_, columns)| column < columns.end)
            .unwrap_or(words.len().checked_sub(1)?);
        Some(WordAt { row, word })
    }

    /// The selection, first word first.
    pub fn selection(&self) -> Option<(WordAt, WordAt)> {
        let (anchor, cursor) = self.selection?;
        Some((anchor.min(cursor), anchor.max(cursor)))
    }

    /// The byte ranges selected in laid-out row `row`.
    pub fn selected_in(&self, row: usize) -> Option<std::ops::Range<usize>> {
        let (first, last) = self.selection()?;
        if row < first.row || row > last.row {
            return None;
        }
        let words = self.words(row);
        let from = if row == first.row { first.word } else { 0 };
        let to = if row == last.row {
            last.word
        } else {
            words.len().checked_sub(1)?
        };
        Some(words.get(from)?.0.start..words.get(to.min(words.len() - 1))?.0.end)
    }

    /// The selected text, ready to translate.
    pub fn selected_text(&self) -> String {
        let Some((first, last)) = self.selection() else {
            return String::new();
        };
        let mut parts = Vec::new();
        for row in first.row..=last.row {
            if let (Some(range), Some(line)) = (self.selected_in(row), self.rows.get(row)) {
                parts.push(&line.text[range]);
            }
        }
        translate::clean_selection(&parts.join(" "))
    }

    pub fn clear_selection(&mut self) {
        self.selection = None;
        self.selecting = false;
        self.translation = TranslationState::Hidden;
        self.pending_translation = None;
    }

    /// Starts a selection at `word`, as a mouse press does.
    pub fn begin_selection(&mut self, word: WordAt) {
        self.selecting = false;
        self.translation = TranslationState::Hidden;
        self.pending_translation = None;
        self.selection = Some((word, word));
    }

    /// Moves the selection's end to `word`, as dragging does.
    pub fn extend_selection(&mut self, word: WordAt) {
        if let Some((_, cursor)) = &mut self.selection {
            *cursor = word;
        }
    }

    /// The first word on or after the top of the page.
    fn first_visible_word(&self) -> Option<WordAt> {
        (self.top..self.rows.len())
            .find(|&row| !self.words(row).is_empty())
            .map(|row| WordAt { row, word: 0 })
    }

    fn start_selecting(&mut self) {
        if let Some(word) = self.first_visible_word() {
            self.translation = TranslationState::Hidden;
            self.selection = Some((word, word));
            self.selecting = true;
        }
    }

    /// The next word after `at` in reading order, or before it.
    fn neighbour(&self, at: WordAt, forward: bool) -> Option<WordAt> {
        if forward {
            if at.word + 1 < self.words(at.row).len() {
                return Some(WordAt {
                    word: at.word + 1,
                    ..at
                });
            }
            (at.row + 1..self.rows.len())
                .find(|&row| !self.words(row).is_empty())
                .map(|row| WordAt { row, word: 0 })
        } else {
            if at.word > 0 {
                return Some(WordAt {
                    word: at.word - 1,
                    ..at
                });
            }
            (0..at.row).rev().find_map(|row| {
                let count = self.words(row).len();
                (count > 0).then(|| WordAt {
                    row,
                    word: count - 1,
                })
            })
        }
    }

    /// The word above or below `at`, nearest its column.
    fn vertical(&self, at: WordAt, down: bool) -> Option<WordAt> {
        let column = self.words(at.row).get(at.word)?.1.start;
        let row = if down {
            (at.row + 1..self.rows.len()).find(|&row| !self.words(row).is_empty())?
        } else {
            (0..at.row).rev().find(|&row| !self.words(row).is_empty())?
        };
        self.word_at(row, column)
    }

    fn select_key(&mut self, key: KeyEvent) {
        let Some((anchor, cursor)) = self.selection else {
            self.selecting = false;
            return;
        };
        let extend = key.modifiers == KeyModifiers::SHIFT;
        let moved = match key.code {
            KeyCode::Right | KeyCode::Char('l' | 'L' | 'w') => self.neighbour(cursor, true),
            KeyCode::Left | KeyCode::Char('h' | 'H' | 'b') => self.neighbour(cursor, false),
            KeyCode::Down | KeyCode::Char('j' | 'J') => self.vertical(cursor, true),
            KeyCode::Up | KeyCode::Char('k' | 'K') => self.vertical(cursor, false),
            KeyCode::Enter | KeyCode::Char('t') => {
                self.translate_selection();
                return;
            }
            KeyCode::Esc | KeyCode::Char('v' | 'q') => {
                self.clear_selection();
                return;
            }
            _ => return,
        };
        let Some(moved) = moved else {
            return;
        };
        let extend = extend || matches!(key.code, KeyCode::Char('L' | 'H' | 'J' | 'K'));
        self.selection = Some((if extend { anchor } else { moved }, moved));
        if !extend {
            self.translation = TranslationState::Hidden;
        }
        // Keep the cursor on the page.
        if moved.row < self.top {
            self.top = moved.row;
        } else if moved.row >= self.top + self.height {
            self.top = (moved.row + 1 - self.height).min(self.last_top());
        }
    }

    /// Translates the selection in the background; known text shows at once.
    pub fn translate_selection(&mut self) {
        let text = self.selected_text();
        if text.is_empty() {
            return;
        }
        if let Some(known) = self.translations.get(&text) {
            self.translation = TranslationState::Ready(known.clone());
            self.pending_translation = None;
            return;
        }
        self.translation = TranslationState::Loading(text.clone());
        let pending: PendingTranslation = Arc::new(Mutex::new(None));
        self.pending_translation = Some(pending.clone());
        let dirty = self.dirty.clone();
        let translator = self.translator;
        let spawned = thread::Builder::new()
            .name("translate".into())
            .spawn(move || {
                let result = translator(&text);
                *pending.lock().unwrap_or_else(|p| p.into_inner()) = Some(result);
                dirty.store(true, Ordering::Release);
            });
        if let Err(error) = spawned {
            self.pending_translation = None;
            self.translation = TranslationState::Failed(self.selected_text(), error.to_string());
        }
    }

    fn poll_translation(&mut self) {
        let Some(pending) = &self.pending_translation else {
            return;
        };
        let Some(result) = pending.lock().unwrap_or_else(|p| p.into_inner()).take() else {
            return;
        };
        self.pending_translation = None;
        let TranslationState::Loading(text) = &self.translation else {
            return;
        };
        self.translation = match result {
            Ok(translation) => {
                self.translations.insert(text.clone(), translation.clone());
                TranslationState::Ready(translation)
            }
            Err(error) => TranslationState::Failed(text.clone(), error),
        };
    }
}
