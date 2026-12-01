//! Work mode: a terminal, a news and story reader, and the game side by side.
//!
//! The screen holds up to three panels in three slots: the left half, the
//! right top and the right bottom. Panels can be focused, closed and reopened,
//! swapped by dragging their title bars, and resized by dragging the borders
//! between them or with Alt+arrows.

pub mod pty;
pub mod reader;
pub mod translate;

use std::{
    fs, io,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use crossterm::event::{
    KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::{
    Frame,
    layout::{Position, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Clear, Paragraph},
};
use serde::{Deserialize, Serialize};

use crate::{
    input::{App, Command},
    presentation::Theme,
};
use pty::Pty;
use reader::{Bookmarks, NewsStatus, Reader, RowKind, Source, TranslationState, WordAt};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Panel {
    Terminal,
    Reader,
    Game,
}

impl Panel {
    pub const ALL: [Panel; 3] = [Panel::Terminal, Panel::Reader, Panel::Game];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn name(self) -> &'static str {
        match self {
            Panel::Terminal => "Terminal",
            Panel::Reader => "Reader",
            Panel::Game => "Arena",
        }
    }
}

/// The smallest panel, in cells, that resizing leaves.
pub const MIN_WIDTH: u16 = 12;
pub const MIN_HEIGHT: u16 = 4;
/// How far one Alt+arrow moves a border, in thousandths of the screen.
pub const RESIZE_STEP: u16 = 50;
/// Lines one mouse wheel notch scrolls.
const WHEEL_LINES: usize = 3;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    /// The panel in each slot: left, right top, right bottom. When fewer
    /// panels are open, they fill the slots in this order.
    pub slots: [Panel; 3],
    /// Whether each panel is open, by `Panel::index`.
    pub open: [bool; 3],
    /// Where the vertical border sits, in thousandths of the width.
    pub split_x: u16,
    /// Where the right column's horizontal border sits, in thousandths of its height.
    pub split_y: u16,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            slots: Panel::ALL,
            open: [true; 3],
            split_x: 500,
            split_y: 500,
        }
    }
}

fn split(total: u16, permille: u16, min: u16) -> u16 {
    let min = min.min(total / 2);
    let at = (u32::from(total) * u32::from(permille.min(1000)) / 1000) as u16;
    at.clamp(min, total - min)
}

fn permille(offset: u16, total: u16) -> u16 {
    if total == 0 {
        return 500;
    }
    ((u32::from(offset) * 1000 + u32::from(total) / 2) / u32::from(total)).min(1000) as u16
}

impl Layout {
    pub fn is_open(&self, panel: Panel) -> bool {
        self.open[panel.index()]
    }

    /// The open panels in slot order.
    pub fn visible(&self) -> Vec<Panel> {
        self.slots
            .iter()
            .copied()
            .filter(|panel| self.is_open(*panel))
            .collect()
    }

    /// Where each open panel goes in `area`.
    pub fn rects(&self, area: Rect) -> Vec<(Panel, Rect)> {
        let visible = self.visible();
        if visible.len() < 2 {
            return visible.into_iter().map(|panel| (panel, area)).collect();
        }
        let left_width = split(area.width, self.split_x, MIN_WIDTH);
        let left = Rect {
            width: left_width,
            ..area
        };
        let right = Rect {
            x: area.x + left_width,
            width: area.width - left_width,
            ..area
        };
        if visible.len() == 2 {
            return vec![(visible[0], left), (visible[1], right)];
        }
        let top_height = split(area.height, self.split_y, MIN_HEIGHT);
        let top = Rect {
            height: top_height,
            ..right
        };
        let bottom = Rect {
            y: right.y + top_height,
            height: right.height - top_height,
            ..right
        };
        vec![(visible[0], left), (visible[1], top), (visible[2], bottom)]
    }

    pub fn swap(&mut self, a: Panel, b: Panel) {
        let i = self
            .slots
            .iter()
            .position(|p| *p == a)
            .expect("every panel has a slot");
        let j = self
            .slots
            .iter()
            .position(|p| *p == b)
            .expect("every panel has a slot");
        self.slots.swap(i, j);
    }

    pub fn resize_x(&mut self, delta: i32) {
        self.split_x = (i32::from(self.split_x) + delta).clamp(100, 900) as u16;
    }

    pub fn resize_y(&mut self, delta: i32) {
        self.split_y = (i32::from(self.split_y) + delta).clamp(100, 900) as u16;
    }
}

/// What work mode keeps between runs.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    /// Whether the game was last left in work mode.
    pub active: bool,
    pub layout: Layout,
    pub focus: Option<Panel>,
    pub reader: Bookmarks,
}

impl Saved {
    pub fn load(path: &Path) -> Self {
        fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn store(&self, path: &Path) -> io::Result<()> {
        let directory = path.parent().unwrap_or(Path::new("."));
        let mut file = tempfile::NamedTempFile::new_in(directory)?;
        serde_json::to_writer_pretty(&mut file, self)?;
        file.persist(path).map_err(|error| error.error)?;
        Ok(())
    }
}

/// Input meant for the game panel.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GameInput {
    Key(KeyEvent),
    Command(Command),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Outcome {
    /// Nothing changed.
    Ignored,
    Redraw,
    Game(GameInput),
    /// Return to the full-screen game.
    Leave,
    /// Save and close the whole program.
    Quit,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Drag {
    SplitX,
    SplitY,
    Move(Panel),
    /// Selecting words in the reader.
    Select,
}

pub struct Work {
    pub layout: Layout,
    pub focus: Panel,
    pub reader: Reader,
    term: Option<Pty>,
    term_error: Option<String>,
    /// Lines scrolled back in the terminal.
    term_scroll: usize,
    /// Set by the terminal when its screen changes.
    dirty: Arc<AtomicBool>,
    /// Set when the layout changes and should be saved.
    changed: bool,
    drag: Option<Drag>,
    /// The panel a dragged title bar is over.
    target: Option<Panel>,
    area: Rect,
    rects: Vec<(Panel, Rect)>,
    /// Where the reader's text was last drawn, and its translation box.
    reader_page: Rect,
    reader_popup: Option<Rect>,
    /// The program the terminal runs instead of the user's shell.
    pub command: Option<(String, Vec<String>)>,
}

impl Work {
    pub fn new(saved: Saved) -> Self {
        let mut layout = saved.layout;
        // A saved layout must still name each panel once.
        if Panel::ALL.iter().any(|panel| !layout.slots.contains(panel)) {
            layout.slots = Panel::ALL;
        }
        let focus = saved
            .focus
            .filter(|panel| layout.is_open(*panel))
            .or_else(|| layout.visible().first().copied())
            .unwrap_or(Panel::Game);
        let dirty = Arc::new(AtomicBool::new(false));
        Self {
            layout,
            focus,
            reader: Reader::new(saved.reader, dirty.clone()),
            term: None,
            term_error: None,
            term_scroll: 0,
            dirty,
            changed: false,
            drag: None,
            target: None,
            area: Rect::default(),
            rects: Vec::new(),
            command: None,
            reader_page: Rect::default(),
            reader_popup: None,
        }
    }

    pub fn saved(&self, active: bool) -> Saved {
        Saved {
            active,
            layout: self.layout.clone(),
            focus: Some(self.focus),
            reader: self.reader.bookmarks(),
        }
    }

    /// Whether the terminal's screen changed since the last call.
    pub fn take_dirty(&self) -> bool {
        self.dirty.swap(false, Ordering::AcqRel)
    }

    /// Whether the layout changed since the last call, so it should be saved.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    /// The program running in the terminal panel, if any.
    pub fn terminal(&self) -> Option<&Pty> {
        self.term.as_ref()
    }

    /// Opens `panel` if it is closed, and focuses it.
    pub fn show(&mut self, panel: Panel) {
        if !self.layout.is_open(panel) {
            self.layout.open[panel.index()] = true;
            self.changed = true;
        }
        self.focus = panel;
    }

    /// Closes `panel`; focus moves to the next open panel. A program running
    /// in the terminal keeps running and is there again when it reopens.
    pub fn close(&mut self, panel: Panel) {
        if !self.layout.is_open(panel) {
            return;
        }
        self.layout.open[panel.index()] = false;
        self.changed = true;
        if self.focus == panel {
            let visible = self.layout.visible();
            if let Some(next) = visible.first() {
                self.focus = *next;
            }
        }
    }

    fn cycle_focus(&mut self) {
        let visible = self.layout.visible();
        if let Some(at) = visible.iter().position(|panel| *panel == self.focus) {
            self.focus = visible[(at + 1) % visible.len()];
        } else if let Some(first) = visible.first() {
            self.focus = *first;
        }
    }

    /// Moves the focused panel to the next open slot.
    fn rotate_focused(&mut self) {
        let visible = self.layout.visible();
        if let Some(at) = visible.iter().position(|panel| *panel == self.focus)
            && visible.len() > 1
        {
            self.layout
                .swap(self.focus, visible[(at + 1) % visible.len()]);
            self.changed = true;
        }
    }

    pub fn key(&mut self, key: KeyEvent) -> Outcome {
        if !matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat) {
            return Outcome::Ignored;
        }
        if key.modifiers == KeyModifiers::ALT {
            let step = i32::from(RESIZE_STEP);
            match key.code {
                KeyCode::Char('1') => self.show(Panel::Terminal),
                KeyCode::Char('2') => self.show(Panel::Reader),
                KeyCode::Char('3') => self.show(Panel::Game),
                KeyCode::Char('w' | 'W') => self.close(self.focus),
                KeyCode::Char('o' | 'O') => self.cycle_focus(),
                KeyCode::Char('s' | 'S') => self.rotate_focused(),
                KeyCode::Char('r' | 'R') => {
                    self.layout = Layout::default();
                    self.changed = true;
                }
                KeyCode::Char('q' | 'Q') => return Outcome::Leave,
                KeyCode::Char('x' | 'X') => return Outcome::Quit,
                KeyCode::Left | KeyCode::Right | KeyCode::Up | KeyCode::Down => {
                    match key.code {
                        KeyCode::Left => self.layout.resize_x(-step),
                        KeyCode::Right => self.layout.resize_x(step),
                        KeyCode::Up => self.layout.resize_y(-step),
                        _ => self.layout.resize_y(step),
                    }
                    self.changed = true;
                }
                _ => return self.focused_key(key),
            }
            return Outcome::Redraw;
        }
        self.focused_key(key)
    }

    fn focused_key(&mut self, key: KeyEvent) -> Outcome {
        if !self.layout.is_open(self.focus) {
            return Outcome::Ignored;
        }
        match self.focus {
            Panel::Game => Outcome::Game(GameInput::Key(key)),
            Panel::Reader => {
                self.reader.key(key);
                Outcome::Redraw
            }
            Panel::Terminal => self.terminal_key(key),
        }
    }

    fn terminal_key(&mut self, key: KeyEvent) -> Outcome {
        let running = self.term.as_ref().is_some_and(|term| !term.exited());
        if !running {
            if key.code == KeyCode::Enter && key.modifiers.is_empty() {
                self.term = None;
                self.term_error = None;
                self.term_scroll = 0;
                return Outcome::Redraw;
            }
            return Outcome::Ignored;
        }
        if key.modifiers == KeyModifiers::SHIFT {
            let page = self.term_page();
            match key.code {
                KeyCode::PageUp => return self.scroll_terminal(page as isize),
                KeyCode::PageDown => return self.scroll_terminal(-(page as isize)),
                _ => {}
            }
        }
        let term = self.term.as_mut().expect("checked running");
        let application = term
            .parser
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .screen()
            .application_cursor();
        let Some(bytes) = encode_key(key, application) else {
            return Outcome::Ignored;
        };
        self.term_scroll = 0;
        term.write(&bytes);
        Outcome::Redraw
    }

    fn term_page(&self) -> usize {
        self.term
            .as_ref()
            .map_or(1, |term| usize::from(term.size().0).max(2) - 1)
    }

    fn scroll_terminal(&mut self, delta: isize) -> Outcome {
        if self.term.is_none() {
            return Outcome::Ignored;
        }
        self.term_scroll = self
            .term_scroll
            .saturating_add_signed(delta)
            .min(pty::SCROLLBACK);
        Outcome::Redraw
    }

    /// Text pasted while the terminal or game has focus.
    pub fn paste(&mut self, text: &str) -> Outcome {
        if self.focus != Panel::Terminal || !self.layout.is_open(Panel::Terminal) {
            return Outcome::Ignored;
        }
        let Some(term) = self.term.as_mut().filter(|term| !term.exited()) else {
            return Outcome::Ignored;
        };
        let bracketed = term
            .parser
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .screen()
            .bracketed_paste();
        let mut bytes = Vec::new();
        if bracketed {
            bytes.extend_from_slice(b"\x1b[200~");
        }
        bytes.extend(text.replace("\r\n", "\r").replace('\n', "\r").bytes());
        if bracketed {
            bytes.extend_from_slice(b"\x1b[201~");
        }
        self.term_scroll = 0;
        term.write(&bytes);
        Outcome::Redraw
    }

    fn panel_at(&self, column: u16, row: u16) -> Option<(Panel, Rect)> {
        let position = Position::new(column, row);
        self.rects
            .iter()
            .copied()
            .find(|(_, rect)| rect.contains(position))
    }

    /// The reader's word under the mouse.
    fn reader_word(&self, column: u16, row: u16) -> Option<WordAt> {
        let page = self.reader_page;
        if page.is_empty() || row < page.y || row >= page.bottom() || column < page.x {
            return None;
        }
        let line = self.reader.top + usize::from(row - page.y);
        self.reader.word_at(line, usize::from(column - page.x))
    }

    /// Lays out the reader as drawn on `area`, for tests that use the mouse
    /// without drawing.
    pub fn place_reader(&mut self, page: Rect) {
        self.reader_page = page;
        self.reader
            .layout(usize::from(page.width), usize::from(page.height));
    }

    /// The panel areas as last drawn.
    pub fn rects(&self) -> &[(Panel, Rect)] {
        &self.rects
    }

    /// Lays the panels out in `area`, the screen without the status bar. Done
    /// on each draw; tests call it to place panels without drawing.
    pub fn arrange(&mut self, area: Rect) {
        self.area = area;
        self.rects = self.layout.rects(area);
    }

    fn on_vertical_border(&self, column: u16, row: u16) -> bool {
        if self.rects.len() < 2 || row < self.area.y || row >= self.area.bottom() {
            return false;
        }
        let border = self.rects[0].1.right();
        column + 1 == border || column == border
    }

    fn on_horizontal_border(&self, column: u16, row: u16) -> bool {
        if self.rects.len() < 3 {
            return false;
        }
        let top = self.rects[1].1;
        column >= top.x && column < top.right() && row + 1 == top.bottom()
    }

    pub fn mouse(&mut self, event: MouseEvent) -> Outcome {
        let (column, row) = (event.column, event.row);
        match event.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                let Some((panel, rect)) = self.panel_at(column, row) else {
                    return Outcome::Ignored;
                };
                if row == rect.y && close_button(rect).contains(Position::new(column, row)) {
                    self.close(panel);
                    return Outcome::Redraw;
                }
                if row == rect.y {
                    self.focus = panel;
                    self.drag = Some(Drag::Move(panel));
                    self.target = Some(panel);
                    return Outcome::Redraw;
                }
                if self.on_vertical_border(column, row) {
                    self.drag = Some(Drag::SplitX);
                    return Outcome::Redraw;
                }
                if self.on_horizontal_border(column, row) {
                    self.drag = Some(Drag::SplitY);
                    return Outcome::Redraw;
                }
                self.focus = panel;
                if panel == Panel::Terminal {
                    self.forward_mouse(event, rect);
                }
                if panel == Panel::Reader {
                    let position = Position::new(column, row);
                    if self
                        .reader_popup
                        .is_some_and(|popup| popup.contains(position))
                    {
                        return Outcome::Redraw;
                    }
                    match self.reader_word(column, row) {
                        Some(word) => {
                            self.reader.begin_selection(word);
                            self.drag = Some(Drag::Select);
                        }
                        None => self.reader.clear_selection(),
                    }
                }
                Outcome::Redraw
            }
            MouseEventKind::Drag(MouseButton::Left) => match self.drag {
                Some(Drag::SplitX) => {
                    let offset = column.saturating_sub(self.area.x).min(self.area.width);
                    self.layout.split_x = permille(offset, self.area.width);
                    self.changed = true;
                    Outcome::Redraw
                }
                Some(Drag::SplitY) => {
                    let offset = row.saturating_sub(self.area.y).min(self.area.height);
                    self.layout.split_y = permille(offset, self.area.height);
                    self.changed = true;
                    Outcome::Redraw
                }
                Some(Drag::Move(_)) => {
                    self.target = self.panel_at(column, row).map(|(panel, _)| panel);
                    Outcome::Redraw
                }
                Some(Drag::Select) => {
                    let page = self.reader_page;
                    // Dragging past the page scrolls it.
                    if row < page.y {
                        self.reader.scroll(-1);
                    } else if row >= page.bottom() {
                        self.reader.scroll(1);
                    }
                    let row = row.clamp(page.y, page.bottom().saturating_sub(1));
                    if let Some(word) = self.reader_word(column, row) {
                        self.reader.extend_selection(word);
                    }
                    Outcome::Redraw
                }
                None => {
                    if let Some((Panel::Terminal, rect)) = self.panel_at(column, row) {
                        self.forward_mouse(event, rect);
                    }
                    Outcome::Ignored
                }
            },
            MouseEventKind::Up(MouseButton::Left) => {
                let drag = self.drag.take();
                let target = self.target.take();
                match drag {
                    Some(Drag::Move(source)) => {
                        if let Some(target) = target.filter(|target| *target != source) {
                            self.layout.swap(source, target);
                            self.changed = true;
                        }
                        Outcome::Redraw
                    }
                    Some(Drag::Select) => {
                        self.reader.translate_selection();
                        Outcome::Redraw
                    }
                    Some(_) => Outcome::Redraw,
                    None => {
                        if let Some((Panel::Terminal, rect)) = self.panel_at(column, row) {
                            self.forward_mouse(event, rect);
                        }
                        Outcome::Ignored
                    }
                }
            }
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                let up = event.kind == MouseEventKind::ScrollUp;
                let Some((panel, rect)) = self.panel_at(column, row) else {
                    return Outcome::Ignored;
                };
                match panel {
                    Panel::Game => Outcome::Game(GameInput::Command(if up {
                        Command::ScrollUp
                    } else {
                        Command::ScrollDown
                    })),
                    Panel::Reader => {
                        let lines = WHEEL_LINES as isize;
                        self.reader.scroll(if up { -lines } else { lines });
                        Outcome::Redraw
                    }
                    Panel::Terminal => self.terminal_wheel(event, rect, up),
                }
            }
            _ => Outcome::Ignored,
        }
    }

    fn terminal_wheel(&mut self, event: MouseEvent, rect: Rect, up: bool) -> Outcome {
        let Some(term) = self.term.as_mut().filter(|term| !term.exited()) else {
            return Outcome::Ignored;
        };
        let (mouse, alternate, application) = {
            let parser = term.parser.lock().unwrap_or_else(|p| p.into_inner());
            let screen = parser.screen();
            (
                screen.mouse_protocol_mode() != vt100::MouseProtocolMode::None,
                screen.alternate_screen(),
                screen.application_cursor(),
            )
        };
        if mouse {
            self.forward_mouse(event, rect);
            return Outcome::Ignored;
        }
        if alternate {
            // Full-screen programs without mouse support get arrow keys.
            let code = if up { KeyCode::Up } else { KeyCode::Down };
            let key = encode_key(KeyEvent::new(code, KeyModifiers::NONE), application)
                .expect("arrows encode");
            for _ in 0..WHEEL_LINES {
                term.write(&key);
            }
            return Outcome::Ignored;
        }
        let lines = WHEEL_LINES as isize;
        self.scroll_terminal(if up { lines } else { -lines })
    }

    /// Passes a mouse event to a program in the terminal that asked for them.
    fn forward_mouse(&mut self, event: MouseEvent, rect: Rect) {
        let Some(term) = self.term.as_mut().filter(|term| !term.exited()) else {
            return;
        };
        let inner = Block::bordered().inner(rect);
        if !inner.contains(Position::new(event.column, event.row)) {
            return;
        }
        let (mode, encoding) = {
            let parser = term.parser.lock().unwrap_or_else(|p| p.into_inner());
            let screen = parser.screen();
            (
                screen.mouse_protocol_mode(),
                screen.mouse_protocol_encoding(),
            )
        };
        let column = event.column - inner.x;
        let row = event.row - inner.y;
        if let Some(bytes) = encode_mouse(event.kind, event.modifiers, column, row, mode, encoding)
        {
            term.write(&bytes);
        }
    }

    pub fn render(&mut self, frame: &mut Frame<'_>, app: &mut App) {
        let full = frame.area();
        if full.is_empty() {
            return;
        }
        let color = Theme::terminal_allows_color()
            && app.session().settings.appearance != crate::session::Appearance::Monochrome;
        let status_height = u16::from(full.height >= 3);
        let area = Rect {
            height: full.height - status_height,
            ..full
        };
        self.arrange(area);
        if self.rects.is_empty() {
            frame.render_widget(
                Paragraph::new(vec![
                    Line::from(""),
                    Line::from("  All panels are closed."),
                    Line::from(
                        "  Alt+1 Terminal   Alt+2 Reader   Alt+3 Arena   Alt+Q leave work mode",
                    ),
                ]),
                area,
            );
        }
        let rects = self.rects.clone();
        for (panel, rect) in rects {
            let focused = panel == self.focus;
            let dropping = matches!(self.drag, Some(Drag::Move(source)) if source != panel)
                && self.target == Some(panel);
            let mut border = Style::default();
            if dropping {
                border = border.add_modifier(Modifier::BOLD);
                if color {
                    border = border.fg(Color::Yellow);
                }
            } else if focused {
                border = border.add_modifier(Modifier::BOLD);
                if color {
                    border = border.fg(Color::Cyan);
                }
            } else if color {
                border = border.fg(Color::DarkGray);
            }
            let title = format!(" {} ", self.title(panel));
            let block = Block::bordered()
                .border_type(if focused {
                    BorderType::Thick
                } else {
                    BorderType::Plain
                })
                .border_style(border)
                .title(Line::from(Span::styled(title, border)))
                .title(Line::from(Span::styled("[x]", border)).right_aligned());
            let inner = block.inner(rect);
            frame.render_widget(Clear, rect);
            frame.render_widget(block, rect);
            if inner.is_empty() {
                continue;
            }
            match panel {
                Panel::Terminal => self.render_terminal(frame, inner, focused),
                Panel::Reader => self.render_reader(frame, inner, color),
                Panel::Game => crate::tui::render_area(frame, inner, app),
            }
        }
        if status_height > 0 {
            let bar = Rect {
                y: full.bottom() - 1,
                height: 1,
                ..full
            };
            frame.render_widget(Paragraph::new(self.status_line(color)), bar);
        }
    }

    fn title(&self, panel: Panel) -> String {
        match panel {
            Panel::Terminal => {
                let mut title = String::from("Terminal");
                if let Some(term) = &self.term {
                    let parser = term.parser.lock().unwrap_or_else(|p| p.into_inner());
                    let name = parser.screen().title().trim();
                    if !name.is_empty() {
                        title = format!("Terminal: {name}");
                    }
                }
                if self.term_scroll > 0 {
                    title.push_str(&format!(" [scrollback -{}]", self.term_scroll));
                }
                title
            }
            Panel::Reader => match self.reader.source {
                Source::News => "Reader: News".into(),
                Source::Stories => "Reader: Stories".into(),
            },
            Panel::Game => Panel::Game.name().into(),
        }
    }

    fn status_line(&self, color: bool) -> Line<'static> {
        let key = |text: &'static str| {
            let style = Style::default().add_modifier(Modifier::BOLD);
            Span::styled(text, if color { style.fg(Color::Cyan) } else { style })
        };
        let mut spans = vec![Span::styled(
            " WORK ",
            Style::default().add_modifier(Modifier::REVERSED | Modifier::BOLD),
        )];
        spans.push(Span::raw(" "));
        for (index, panel) in Panel::ALL.into_iter().enumerate() {
            spans.push(key(["Alt+1", "Alt+2", "Alt+3"][index]));
            let mut style = Style::default();
            if panel == self.focus && self.layout.is_open(panel) {
                style = style.add_modifier(Modifier::UNDERLINED);
            }
            if !self.layout.is_open(panel) {
                style = style.add_modifier(Modifier::DIM | Modifier::CROSSED_OUT);
            }
            spans.push(Span::raw(" "));
            spans.push(Span::styled(panel.name(), style));
            spans.push(Span::raw(" "));
        }
        for (shortcut, action) in [
            ("Alt+W", "close"),
            ("Alt+Q", "exit"),
            ("Alt+X", "quit"),
            ("Alt+O", "next"),
            ("Alt+S", "swap"),
            ("Alt+Arrows", "resize"),
            ("Alt+R", "reset"),
        ] {
            spans.push(key(shortcut));
            spans.push(Span::raw(format!(" {action} ")));
        }
        Line::from(spans)
    }

    fn render_terminal(&mut self, frame: &mut Frame<'_>, inner: Rect, focused: bool) {
        if self.term.is_none() && self.term_error.is_none() {
            let started = match &self.command {
                Some((program, args)) => {
                    let args: Vec<&str> = args.iter().map(String::as_str).collect();
                    Pty::spawn(
                        program,
                        &args,
                        inner.height,
                        inner.width,
                        self.dirty.clone(),
                    )
                }
                None => Pty::shell(inner.height, inner.width, self.dirty.clone()),
            };
            match started {
                Ok(term) => self.term = Some(term),
                Err(error) => self.term_error = Some(error.to_string()),
            }
        }
        if let Some(error) = &self.term_error {
            frame.render_widget(
                Paragraph::new(vec![
                    Line::from(format!("Could not start a shell: {error}")),
                    Line::from("Press Enter to try again."),
                ]),
                inner,
            );
            return;
        }
        let term = self.term.as_mut().expect("started above");
        term.resize(inner.height, inner.width);
        let exited = term.exited();
        let mut parser = term.parser.lock().unwrap_or_else(|p| p.into_inner());
        parser.set_scrollback(self.term_scroll);
        let screen = parser.screen();
        self.term_scroll = screen.scrollback();
        let buffer = frame.buffer_mut();
        for row in 0..inner.height {
            for column in 0..inner.width {
                let Some(cell) = screen.cell(row, column) else {
                    continue;
                };
                if cell.is_wide_continuation() {
                    continue;
                }
                let target = &mut buffer[(inner.x + column, inner.y + row)];
                let contents = cell.contents();
                target.set_symbol(if contents.is_empty() { " " } else { &contents });
                let mut style = Style::default()
                    .fg(convert_color(cell.fgcolor()))
                    .bg(convert_color(cell.bgcolor()));
                if cell.bold() {
                    style = style.add_modifier(Modifier::BOLD);
                }
                if cell.italic() {
                    style = style.add_modifier(Modifier::ITALIC);
                }
                if cell.underline() {
                    style = style.add_modifier(Modifier::UNDERLINED);
                }
                if cell.inverse() {
                    style = style.add_modifier(Modifier::REVERSED);
                }
                target.set_style(style);
            }
        }
        let cursor = screen.cursor_position();
        let hidden = screen.hide_cursor();
        drop(parser);
        if exited {
            let row = Rect {
                y: inner.bottom() - 1,
                height: 1,
                ..inner
            };
            frame.render_widget(Clear, row);
            frame.render_widget(
                Paragraph::new(Line::styled(
                    "[process exited - press Enter to start a new shell]",
                    Style::default().add_modifier(Modifier::REVERSED),
                )),
                row,
            );
        } else if focused
            && self.term_scroll == 0
            && !hidden
            && cursor.0 < inner.height
            && cursor.1 < inner.width
        {
            frame.set_cursor_position(Position::new(inner.x + cursor.1, inner.y + cursor.0));
        }
    }

    fn render_reader(&mut self, frame: &mut Frame<'_>, inner: Rect, color: bool) {
        self.reader.poll();
        let height = usize::from(inner.height);
        let bold = Style::default().add_modifier(Modifier::BOLD);
        let dim = Style::default().add_modifier(Modifier::DIM);

        // The tabs, and where the article is in its list.
        let mut tabs = vec![Span::raw(" ")];
        for (source, name) in [(Source::News, " News "), (Source::Stories, " Stories ")] {
            let style = if source == self.reader.source {
                Style::default().add_modifier(Modifier::REVERSED | Modifier::BOLD)
            } else {
                dim
            };
            tabs.push(Span::styled(name, style));
            tabs.push(Span::raw(" "));
        }
        let (index, count) = self.reader.position();
        if count > 0 {
            tabs.push(Span::styled(format!(" {}/{count}", index + 1), dim));
        }
        if self.reader.source == Source::News && self.reader.loading() {
            tabs.push(Span::styled("  updating...", dim));
        }
        frame.render_widget(
            Paragraph::new(Line::from(tabs)),
            Rect { height: 1, ..inner },
        );
        if height < 3 {
            return;
        }

        let text_height = height.saturating_sub(3).max(1);
        let text_width = usize::from(inner.width.saturating_sub(2)).clamp(8, reader::MAX_COLUMNS);
        let left =
            inner.x + 1 + (inner.width.saturating_sub(2) / 2).saturating_sub(text_width as u16 / 2);
        let page = Rect {
            x: left.min(inner.right().saturating_sub(1)),
            y: inner.y + 2,
            width: (text_width as u16).min(inner.right().saturating_sub(left)),
            height: text_height as u16,
        };
        self.reader.layout(text_width, text_height);
        if self.reader.article().is_none() {
            let message = match &self.reader.status {
                NewsStatus::Failed(error) => vec![
                    Line::styled("Could not get the news.", bold),
                    Line::from(error.clone()),
                    Line::from(""),
                    Line::from("Press r to try again, or Tab for stories."),
                ],
                NewsStatus::Ready => vec![Line::from("No news right now. Press r to check again.")],
                NewsStatus::Idle | NewsStatus::Loading => {
                    vec![Line::from("Fetching the latest news...")]
                }
            };
            frame.render_widget(
                Paragraph::new(message).wrap(ratatui::widgets::Wrap { trim: true }),
                page,
            );
        } else {
            let title = if color { bold.fg(Color::Cyan) } else { bold };
            let selected = if color {
                Style::default().bg(Color::Yellow).fg(Color::Black)
            } else {
                Style::default().add_modifier(Modifier::REVERSED)
            };
            let top = self.reader.top;
            let lines: Vec<Line> = self
                .reader
                .rows()
                .iter()
                .enumerate()
                .skip(top)
                .take(text_height)
                .map(|(index, row)| {
                    let style = match row.kind {
                        RowKind::Title => title,
                        RowKind::Meta => dim,
                        RowKind::Text => Style::default(),
                    };
                    match self.reader.selected_in(index) {
                        Some(range) => Line::from(vec![
                            Span::styled(row.text[..range.start].to_owned(), style),
                            Span::styled(row.text[range.clone()].to_owned(), style.patch(selected)),
                            Span::styled(row.text[range.end..].to_owned(), style),
                        ]),
                        None => Line::styled(row.text.clone(), style),
                    }
                })
                .collect();
            frame.render_widget(Paragraph::new(lines), page);
        }
        self.reader_page = page;
        self.reader_popup = self.render_translation(frame, page, color);

        let more = self.reader.top + text_height < self.reader.rows().len();
        let other = match self.reader.source {
            Source::News => "stories",
            Source::Stories => "news",
        };
        let refresh = match self.reader.source {
            Source::News => "refresh",
            Source::Stories => "random",
        };
        let footer = if self.reader.selecting {
            " Arrows move  Shift+Arrows extend  Enter translate  Esc done".to_owned()
        } else if self.reader.translation != TranslationState::Hidden {
            " Esc close  drag or click words to translate  n next  p previous".to_owned()
        } else {
            format!(
                " {}n next  p prev  v select  Tab {other}  r {refresh}",
                if more { "Space more  " } else { "" }
            )
        };
        let row = Rect {
            y: inner.bottom() - 1,
            height: 1,
            ..inner
        };
        frame.render_widget(Paragraph::new(Line::styled(footer, dim)), row);
    }

    /// Draws the translation of the selection over the bottom of the page,
    /// returning where it went.
    fn render_translation(&self, frame: &mut Frame<'_>, page: Rect, color: bool) -> Option<Rect> {
        let width = usize::from(page.width.saturating_sub(2)).max(4);
        let dim = Style::default().add_modifier(Modifier::DIM);
        let strong = if color {
            Style::default()
                .add_modifier(Modifier::BOLD)
                .fg(Color::Yellow)
        } else {
            Style::default().add_modifier(Modifier::BOLD)
        };
        let mut lines: Vec<Line> = Vec::new();
        let source = |text: &str, lines: &mut Vec<Line>| {
            let mut rows = reader::wrap(text, width);
            if rows.len() > 2 {
                rows.truncate(2);
                rows[1].push('…');
            }
            lines.extend(rows.into_iter().map(|row| Line::styled(row, dim)));
        };
        match &self.reader.translation {
            TranslationState::Hidden => return None,
            TranslationState::Loading(text) => {
                source(text, &mut lines);
                lines.push(Line::from("翻译中… Translating…"));
            }
            TranslationState::Failed(text, error) => {
                source(text, &mut lines);
                lines.push(Line::from("Could not translate. Press t to try again."));
                lines.extend(
                    reader::wrap(error, width)
                        .into_iter()
                        .map(|row| Line::styled(row, dim)),
                );
            }
            TranslationState::Ready(translation) => {
                let mut heading = translation.source.clone();
                if let Some(phonetic) = &translation.phonetic {
                    heading.push_str(&format!("  /{phonetic}/"));
                }
                source(&heading, &mut lines);
                lines.extend(
                    reader::wrap(&translation.text, width)
                        .into_iter()
                        .map(|row| Line::styled(row, strong)),
                );
                for (pos, terms) in translation.meanings.iter().take(4) {
                    let text = format!("{pos}: {}", terms.join("，"));
                    lines.extend(reader::wrap(&text, width).into_iter().map(Line::from));
                }
            }
        }
        let most = (page.height / 2).max(4);
        let height = (lines.len() as u16 + 2).min(most).min(page.height);
        if height < 3 {
            return None;
        }
        let area = Rect {
            y: page.bottom() - height,
            height,
            ..page
        };
        let border = if color { dim.fg(Color::Yellow) } else { dim };
        let block = Block::bordered()
            .border_style(border)
            .title(Line::from(Span::styled(" 中文 ", border)))
            .title(Line::from(Span::styled("Esc ", border)).right_aligned());
        let inner = block.inner(area);
        frame.render_widget(Clear, area);
        frame.render_widget(block, area);
        frame.render_widget(Paragraph::new(lines), inner);
        Some(area)
    }
}

/// The "[x]" in a panel's top border.
pub fn close_button(rect: Rect) -> Rect {
    Rect {
        x: rect.right().saturating_sub(4).max(rect.x),
        y: rect.y,
        width: 3.min(rect.width),
        height: 1.min(rect.height),
    }
}

fn convert_color(color: vt100::Color) -> Color {
    match color {
        vt100::Color::Default => Color::Reset,
        vt100::Color::Idx(index) => Color::Indexed(index),
        vt100::Color::Rgb(r, g, b) => Color::Rgb(r, g, b),
    }
}

/// The bytes a terminal sends for a key, or `None` for keys it does not send.
pub fn encode_key(key: KeyEvent, application_cursor: bool) -> Option<Vec<u8>> {
    let modifiers = key.modifiers;
    let ctrl = modifiers.contains(KeyModifiers::CONTROL);
    let alt = modifiers.contains(KeyModifiers::ALT);
    let shift = modifiers.contains(KeyModifiers::SHIFT);
    // The xterm modifier parameter: 1 + Shift 1 + Alt 2 + Ctrl 4.
    let parameter = 1 + u8::from(shift) + 2 * u8::from(alt) + 4 * u8::from(ctrl);
    let csi = |final_byte: char| -> Vec<u8> {
        if parameter > 1 {
            format!("\x1b[1;{parameter}{final_byte}").into_bytes()
        } else if application_cursor {
            format!("\x1bO{final_byte}").into_bytes()
        } else {
            format!("\x1b[{final_byte}").into_bytes()
        }
    };
    let tilde = |number: u8| -> Vec<u8> {
        if parameter > 1 {
            format!("\x1b[{number};{parameter}~").into_bytes()
        } else {
            format!("\x1b[{number}~").into_bytes()
        }
    };
    let mut bytes = match key.code {
        KeyCode::Char(ch) => {
            if ctrl {
                let control = match ch.to_ascii_lowercase() {
                    letter @ 'a'..='z' => letter as u8 - b'a' + 1,
                    '@' | ' ' | '2' => 0,
                    '[' | '3' => 0x1b,
                    '\\' | '4' => 0x1c,
                    ']' | '5' => 0x1d,
                    '^' | '6' => 0x1e,
                    '_' | '-' | '7' => 0x1f,
                    '?' | '8' => 0x7f,
                    _ => return None,
                };
                vec![control]
            } else {
                ch.to_string().into_bytes()
            }
        }
        KeyCode::Enter => vec![b'\r'],
        KeyCode::Tab => vec![b'\t'],
        KeyCode::BackTab => return Some(b"\x1b[Z".to_vec()),
        KeyCode::Backspace => vec![if ctrl { 0x08 } else { 0x7f }],
        KeyCode::Esc => vec![0x1b],
        KeyCode::Up => return Some(csi('A')),
        KeyCode::Down => return Some(csi('B')),
        KeyCode::Right => return Some(csi('C')),
        KeyCode::Left => return Some(csi('D')),
        KeyCode::Home => return Some(csi('H')),
        KeyCode::End => return Some(csi('F')),
        KeyCode::Insert => return Some(tilde(2)),
        KeyCode::Delete => return Some(tilde(3)),
        KeyCode::PageUp => return Some(tilde(5)),
        KeyCode::PageDown => return Some(tilde(6)),
        KeyCode::F(number @ 1..=4) => {
            let final_byte = (b'P' + number - 1) as char;
            return Some(if parameter > 1 {
                format!("\x1b[1;{parameter}{final_byte}").into_bytes()
            } else {
                format!("\x1bO{final_byte}").into_bytes()
            });
        }
        KeyCode::F(number @ 5..=12) => {
            let code = [15, 17, 18, 19, 20, 21, 23, 24][usize::from(number - 5)];
            return Some(tilde(code));
        }
        _ => return None,
    };
    if alt {
        bytes.insert(0, 0x1b);
    }
    Some(bytes)
}

/// The bytes a terminal sends for a mouse event at a zero-based cell, in the
/// mode and encoding the program asked for.
pub fn encode_mouse(
    kind: MouseEventKind,
    modifiers: KeyModifiers,
    column: u16,
    row: u16,
    mode: vt100::MouseProtocolMode,
    encoding: vt100::MouseProtocolEncoding,
) -> Option<Vec<u8>> {
    use vt100::MouseProtocolMode as Mode;
    let button_code = |button: MouseButton| match button {
        MouseButton::Left => 0,
        MouseButton::Middle => 1,
        MouseButton::Right => 2,
    };
    let (mut code, release) = match kind {
        MouseEventKind::Down(button) if mode != Mode::None => (button_code(button), false),
        MouseEventKind::Up(button) if !matches!(mode, Mode::None | Mode::Press) => {
            (button_code(button), true)
        }
        MouseEventKind::Drag(button) if matches!(mode, Mode::ButtonMotion | Mode::AnyMotion) => {
            (button_code(button) + 32, false)
        }
        MouseEventKind::Moved if mode == Mode::AnyMotion => (35, false),
        MouseEventKind::ScrollUp if mode != Mode::None => (64, false),
        MouseEventKind::ScrollDown if mode != Mode::None => (65, false),
        _ => return None,
    };
    if modifiers.contains(KeyModifiers::SHIFT) {
        code += 4;
    }
    if modifiers.contains(KeyModifiers::ALT) {
        code += 8;
    }
    if modifiers.contains(KeyModifiers::CONTROL) {
        code += 16;
    }
    Some(match encoding {
        vt100::MouseProtocolEncoding::Sgr => format!(
            "\x1b[<{code};{};{}{}",
            column + 1,
            row + 1,
            if release { 'm' } else { 'M' }
        )
        .into_bytes(),
        _ => {
            let code = if release { 3 + (code & !3) } else { code };
            let clamp = |value: u16| (value + 33).min(255) as u8;
            vec![0x1b, b'[', b'M', 32 + code, clamp(column), clamp(row)]
        }
    })
}
