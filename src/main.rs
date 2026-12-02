use std::{
    io::{self, Stdout},
    time::{Duration, Instant},
};

use crossterm::{
    cursor::{Hide, Show},
    event::{
        self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
        Event, KeyCode, KeyEvent, KeyEventKind,
    },
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ratatui::{Terminal, backend::CrosstermBackend};
use vbcparter::{
    game::Game,
    input::{App, Command, Effect, decode, decode_text},
    persistence::Store,
    session::Session,
    tui,
    work::{GameInput, Outcome, Saved, Work},
};

struct Screen {
    terminal: Terminal<CrosstermBackend<Stdout>>,
    active: bool,
    /// Whether mouse and paste events are captured, as work mode needs.
    mouse: bool,
}

impl Screen {
    fn open(mouse: bool) -> io::Result<Self> {
        let mut screen = Self {
            terminal: Terminal::new(CrosstermBackend::new(io::stdout()))?,
            active: false,
            mouse,
        };
        screen.enter()?;
        Ok(screen)
    }

    fn enter(&mut self) -> io::Result<()> {
        enable_raw_mode()?;
        self.active = true;
        execute!(self.terminal.backend_mut(), EnterAlternateScreen, Hide)?;
        if self.mouse {
            execute!(
                self.terminal.backend_mut(),
                EnableMouseCapture,
                EnableBracketedPaste
            )?;
        }
        self.terminal.clear()
    }

    fn set_mouse(&mut self, mouse: bool) -> io::Result<()> {
        if mouse == self.mouse {
            return Ok(());
        }
        self.mouse = mouse;
        if mouse {
            execute!(
                self.terminal.backend_mut(),
                EnableMouseCapture,
                EnableBracketedPaste
            )
        } else {
            execute!(
                self.terminal.backend_mut(),
                DisableMouseCapture,
                DisableBracketedPaste
            )
        }
    }

    fn leave(&mut self) -> io::Result<()> {
        if !self.active {
            return Ok(());
        }
        if self.mouse {
            let _ = execute!(
                self.terminal.backend_mut(),
                DisableMouseCapture,
                DisableBracketedPaste
            );
        }
        let screen = execute!(self.terminal.backend_mut(), Show, LeaveAlternateScreen);
        let raw = disable_raw_mode();
        self.active = screen.is_err() || raw.is_err();
        screen.and(raw)
    }

    #[cfg(unix)]
    fn suspend(&mut self) -> io::Result<()> {
        self.leave()?;
        // SIGTSTP may be ignored in an orphaned process group. SIGSTOP
        // reliably suspends after the original terminal settings are back.
        signal_hook::low_level::raise(signal_hook::consts::SIGSTOP)?;
        self.enter()
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        let _ = self.leave();
    }
}

#[cfg(unix)]
#[derive(Default)]
struct Signals {
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    exit: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

#[cfg(unix)]
impl Signals {
    fn register() -> io::Result<Self> {
        use signal_hook::{consts::*, flag};
        let signals = Self::default();
        flag::register(SIGTSTP, signals.stop.clone())?;
        // SIGHUP keeps its default action (terminate). After a hangup, crossterm 0.28's
        // event source spins forever on EOF inside poll(), so a flag would never be seen.
        // Every move is already saved, and there is no terminal left to restore.
        for signal in [SIGTERM, SIGINT] {
            flag::register(signal, signals.exit.clone())?;
        }
        Ok(signals)
    }
}

/// What a key or command for the game asks of the main loop.
enum Next {
    Continue,
    Quit,
}

fn game_input(
    app: &mut App,
    input: GameInput,
    rng: &mut impl rand::Rng,
    store: &Store,
    screen: &mut Screen,
) -> io::Result<Next> {
    let mut save = |session: &Session| store.save(session);
    let command = match input {
        GameInput::Command(command) => command,
        GameInput::Key(key) if app.editing.is_some() => {
            if let Some(text) = decode_text(key) {
                app.edit_text(text, &mut save);
            }
            return Ok(Next::Continue);
        }
        GameInput::Key(key) => match decode(key) {
            Some(command) => command,
            None => return Ok(Next::Continue),
        },
    };
    app.today = vbcparter::day::today();
    match app.handle(command, rng, &mut save) {
        Effect::Quit => return Ok(Next::Quit),
        Effect::Continue => {}
        Effect::Export { name, contents } => {
            let result = store.export(&name, &contents);
            app.exported(result);
        }
        Effect::Suspend => {
            #[cfg(unix)]
            screen.suspend()?;
            #[cfg(not(unix))]
            {
                let _ = screen;
                app.message = vbcparter::presentation::label::SUSPEND_UNAVAILABLE.into();
            }
        }
    }
    Ok(Next::Continue)
}

fn is_work_key(key: &KeyEvent) -> bool {
    key.code == KeyCode::F(6) && key.modifiers.is_empty() && matches!(key.kind, KeyEventKind::Press)
}

/// Alt+X saves and quits from anywhere, as Ctrl+Q does on the game.
fn is_quit_key(key: &KeyEvent) -> bool {
    matches!(key.code, KeyCode::Char('x' | 'X'))
        && key.modifiers == crossterm::event::KeyModifiers::ALT
        && matches!(key.kind, KeyEventKind::Press)
}

fn run() -> io::Result<()> {
    let store = Store::open(&Store::default_directory()?)?;
    let mut rng = rand::thread_rng();
    let mut session = match store.load()? {
        Some(session) => session,
        None => {
            let session = Session::from(Game::new(&mut rng));
            store.save(&session)?;
            session
        }
    };
    // A new day resets the scores now if the saved deal has not started, and
    // the roster brings back players whose ban is over and fills any seat.
    let today = vbcparter::day::today();
    session.refresh_day(today);
    let notes = session.refresh_players(today, &mut rng);
    store.save(&session)?;
    let mut app = App::new(session);
    app.message = notes.join(". ");

    let work_file = store.directory().join("work.json");
    let saved = Saved::load(&work_file);
    let mut work_active = saved.active || std::env::args().skip(1).any(|arg| arg == "--work");
    let mut work = Work::new(saved);
    let save_work = |work: &Work, active: bool| {
        let _ = work.saved(active).store(&work_file);
    };

    #[cfg(unix)]
    let signals = Signals::register()?;
    let mut screen = Screen::open(work_active)?;
    let mut redraw = true;
    let mut retry_ai = true;
    // When the AI to move plays, after thinking it over.
    let mut ai_due: Option<Instant>;
    // The thinking countdown last drawn.
    let mut shown_left: Option<u64> = None;
    loop {
        #[cfg(unix)]
        {
            use std::sync::atomic::Ordering::Relaxed;
            if signals.exit.load(Relaxed) {
                break;
            }
            if signals.stop.swap(false, Relaxed) {
                screen.suspend()?;
                redraw = true;
            }
        }
        if retry_ai && app.has_ai_turn() {
            let now = Instant::now();
            ai_due = app.ai_due(now, &mut rng);
            if ai_due.is_some_and(|due| now >= due) {
                redraw = true;
                let mut save = |session: &Session| store.save(session);
                if !app.advance_ai(&mut rng, &mut save) {
                    retry_ai = false;
                }
                continue;
            }
            // The thinking countdown shows whole seconds.
            let left = app.thinking_left(now);
            if left != shown_left {
                shown_left = left;
                redraw = true;
            }
        } else {
            ai_due = None;
            shown_left = None;
        }
        if work_active && work.take_dirty() {
            redraw = true;
        }
        if redraw {
            if work_active {
                screen.terminal.draw(|frame| work.render(frame, &mut app))?;
            } else {
                screen.terminal.draw(|frame| tui::render(frame, &mut app))?;
            }
            redraw = false;
        }
        if work.take_changed() {
            save_work(&work, work_active);
        }
        // Wake briefly to dispatch Unix signals, to show terminal output in
        // work mode, and to end a thinking pause.
        let mut timeout = Duration::from_millis(if work_active { 25 } else { 200 });
        if let Some(due) = ai_due {
            timeout = timeout.min(due.saturating_duration_since(Instant::now()));
        }
        match event::poll(timeout) {
            Ok(true) => {}
            Ok(false) => continue,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        }
        let input = match event::read() {
            Ok(Event::Key(key)) if work_active => match work.key(key) {
                Outcome::Game(input) => Some(input),
                Outcome::Leave => {
                    work_active = false;
                    screen.set_mouse(false)?;
                    save_work(&work, false);
                    screen.terminal.clear()?;
                    redraw = true;
                    None
                }
                Outcome::Redraw => {
                    redraw = true;
                    None
                }
                Outcome::Quit => Some(GameInput::Command(Command::Quit)),
                Outcome::Ignored => None,
            },
            Ok(Event::Key(key)) if is_work_key(&key) && app.editing.is_none() => {
                work_active = true;
                screen.set_mouse(true)?;
                save_work(&work, true);
                screen.terminal.clear()?;
                redraw = true;
                None
            }
            Ok(Event::Key(key)) if is_quit_key(&key) => Some(GameInput::Command(Command::Quit)),
            Ok(Event::Key(key)) => Some(GameInput::Key(key)),
            Ok(Event::Mouse(mouse)) if work_active => match work.mouse(mouse) {
                Outcome::Game(input) => Some(input),
                Outcome::Redraw => {
                    redraw = true;
                    None
                }
                Outcome::Ignored | Outcome::Leave | Outcome::Quit => None,
            },
            Ok(Event::Paste(text)) if work_active => {
                if work.paste(&text) == Outcome::Redraw {
                    redraw = true;
                }
                None
            }
            Ok(Event::Resize(_, _)) => {
                redraw = true;
                None
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
            _ => None,
        };
        if let Some(input) = input {
            redraw = true;
            retry_ai = true;
            if let Next::Quit = game_input(&mut app, input, &mut rng, &store, &mut screen)? {
                break;
            }
        }
    }
    save_work(&work, work_active);
    // Ends the terminal's programs before the screen is restored.
    drop(work);
    screen.leave()
}

const HELP: &str = "\
vbcparter: Dou Dizhu, with a work mode of terminal, reader and game side by side.

Usage: vbcparter [--work]

Options:
  --work         Start in work mode (F6 switches at any time)
  -V, --version  Print the version
  -h, --help     Print this help

Saves go to $VBCPARTER_STATE_DIR, or $XDG_STATE_HOME/vbcparter, or ~/.local/state/vbcparter.";

fn main() -> std::process::ExitCode {
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "-V" | "--version" => {
                println!("vbcparter {}", env!("CARGO_PKG_VERSION"));
                return std::process::ExitCode::SUCCESS;
            }
            "-h" | "--help" => {
                println!("{HELP}");
                return std::process::ExitCode::SUCCESS;
            }
            "--work" => {}
            other => {
                eprintln!("vbcparter: unknown option {other}\n\n{HELP}");
                return std::process::ExitCode::FAILURE;
            }
        }
    }
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("vbcparter: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}
