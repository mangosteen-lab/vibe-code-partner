//! A shell in a pseudo-terminal, with its screen kept by a `vt100` parser.

use std::{
    io,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

/// Lines of history kept above the screen.
pub const SCROLLBACK: usize = 5000;

/// A child process attached to a pseudo-terminal.
pub struct Pty {
    pub parser: Arc<Mutex<vt100::Parser>>,
    exited: Arc<AtomicBool>,
    #[cfg(unix)]
    inner: unix::Inner,
    size: (u16, u16),
}

impl Pty {
    /// Starts `program` with `args` in a terminal of `rows` x `cols`. `dirty` is
    /// set whenever the screen changes or the process exits.
    pub fn spawn(
        program: &str,
        args: &[&str],
        rows: u16,
        cols: u16,
        dirty: Arc<AtomicBool>,
    ) -> io::Result<Self> {
        let rows = rows.max(1);
        let cols = cols.max(1);
        let parser = Arc::new(Mutex::new(vt100::Parser::new(rows, cols, SCROLLBACK)));
        let exited = Arc::new(AtomicBool::new(false));
        #[cfg(unix)]
        {
            let inner = unix::Inner::spawn(
                program,
                args,
                rows,
                cols,
                parser.clone(),
                exited.clone(),
                dirty,
            )?;
            Ok(Self {
                parser,
                exited,
                inner,
                size: (rows, cols),
            })
        }
        #[cfg(not(unix))]
        {
            let _ = (program, args, dirty);
            Err(io::Error::other(
                "the terminal panel needs a Unix pseudo-terminal",
            ))
        }
    }

    /// Starts the user's shell.
    pub fn shell(rows: u16, cols: u16, dirty: Arc<AtomicBool>) -> io::Result<Self> {
        let shell = std::env::var("SHELL")
            .ok()
            .filter(|shell| !shell.is_empty())
            .unwrap_or_else(|| "/bin/sh".into());
        Self::spawn(&shell, &[], rows, cols, dirty)
    }

    pub fn exited(&self) -> bool {
        self.exited.load(Ordering::Acquire)
    }

    /// Sends bytes to the process as typed input.
    pub fn write(&mut self, bytes: &[u8]) {
        #[cfg(unix)]
        self.inner.write(bytes);
        #[cfg(not(unix))]
        let _ = bytes;
    }

    pub fn size(&self) -> (u16, u16) {
        self.size
    }

    pub fn resize(&mut self, rows: u16, cols: u16) {
        let rows = rows.max(1);
        let cols = cols.max(1);
        if (rows, cols) == self.size {
            return;
        }
        self.size = (rows, cols);
        self.parser
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .set_size(rows, cols);
        #[cfg(unix)]
        self.inner.resize(rows, cols);
    }
}

/// Answers the terminal queries programs commonly send and wait for: the
/// cursor position report and device attributes. Returns the bytes to write
/// back, given the screen as it was when the query arrived.
pub fn answer(query: &[u8], screen: &vt100::Screen) -> Option<Vec<u8>> {
    match query {
        b"\x1b[6n" => {
            let (row, col) = screen.cursor_position();
            Some(format!("\x1b[{};{}R", row + 1, col + 1).into_bytes())
        }
        b"\x1b[c" | b"\x1b[0c" => Some(b"\x1b[?62;22c".to_vec()),
        b"\x1b[>c" | b"\x1b[>0c" => Some(b"\x1b[>1;10;0c".to_vec()),
        b"\x1b[5n" => Some(b"\x1b[0n".to_vec()),
        _ => None,
    }
}

const QUERIES: [&[u8]; 6] = [
    b"\x1b[6n",
    b"\x1b[c",
    b"\x1b[0c",
    b"\x1b[>c",
    b"\x1b[>0c",
    b"\x1b[5n",
];

/// Feeds output to the parser, collecting the answers to any queries in it.
pub fn feed(parser: &mut vt100::Parser, mut bytes: &[u8], replies: &mut Vec<u8>) {
    while let Some((at, query)) = find_query(bytes) {
        parser.process(&bytes[..at]);
        if let Some(reply) = answer(query, parser.screen()) {
            replies.extend(reply);
        }
        bytes = &bytes[at + query.len()..];
    }
    parser.process(bytes);
}

fn find_query(bytes: &[u8]) -> Option<(usize, &'static [u8])> {
    let mut start = 0;
    while let Some(offset) = bytes[start..].iter().position(|&b| b == 0x1b) {
        let at = start + offset;
        for query in QUERIES {
            if bytes[at..].starts_with(query) {
                return Some((at, query));
            }
        }
        start = at + 1;
    }
    None
}

#[cfg(unix)]
mod unix {
    use std::{
        fs::File,
        io::{self, Read, Write},
        os::{
            fd::{AsRawFd, FromRawFd, OwnedFd},
            unix::process::CommandExt,
        },
        process::{Child, Command, Stdio},
        sync::{
            Arc, Mutex,
            atomic::{AtomicBool, Ordering},
        },
        thread,
    };

    pub struct Inner {
        master: File,
        child: Child,
    }

    fn winsize(rows: u16, cols: u16) -> libc::winsize {
        libc::winsize {
            ws_row: rows,
            ws_col: cols,
            ws_xpixel: 0,
            ws_ypixel: 0,
        }
    }

    impl Inner {
        pub fn spawn(
            program: &str,
            args: &[&str],
            rows: u16,
            cols: u16,
            parser: Arc<Mutex<vt100::Parser>>,
            exited: Arc<AtomicBool>,
            dirty: Arc<AtomicBool>,
        ) -> io::Result<Self> {
            let mut master_fd = -1;
            let mut slave_fd = -1;
            let mut size = winsize(rows, cols);
            // SAFETY: openpty writes two descriptors it opens; the name and
            // termios pointers may be null.
            let result = unsafe {
                libc::openpty(
                    &mut master_fd,
                    &mut slave_fd,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    // A mutable pointer on macOS, a const one on Linux.
                    &raw mut size,
                )
            };
            if result != 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: both descriptors were just opened and are owned here.
            let master = unsafe { OwnedFd::from_raw_fd(master_fd) };
            let slave = unsafe { OwnedFd::from_raw_fd(slave_fd) };
            for fd in [master.as_raw_fd(), slave.as_raw_fd()] {
                // SAFETY: fcntl on descriptors owned above.
                unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) };
            }

            let mut command = Command::new(program);
            command
                .args(args)
                .env("TERM", "xterm-256color")
                .env_remove("COLUMNS")
                .env_remove("LINES")
                .stdin(Stdio::from(slave.try_clone()?))
                .stdout(Stdio::from(slave.try_clone()?))
                .stderr(Stdio::from(slave));
            // SAFETY: only async-signal-safe calls between fork and exec.
            unsafe {
                command.pre_exec(|| {
                    if libc::setsid() < 0 {
                        return Err(io::Error::last_os_error());
                    }
                    if libc::ioctl(0, libc::TIOCSCTTY as _, 0) < 0 {
                        return Err(io::Error::last_os_error());
                    }
                    Ok(())
                });
            }
            let child = command.spawn()?;
            // The parent's copies of the slave were moved into `command`,
            // which is dropped here so EOF reaches the reader on exit.
            drop(command);

            let master = File::from(master);
            let mut reader = master.try_clone()?;
            let mut replies = master.try_clone()?;
            thread::Builder::new()
                .name("pty-reader".into())
                .spawn(move || {
                    let mut buffer = [0u8; 16 * 1024];
                    let mut answers = Vec::new();
                    loop {
                        match reader.read(&mut buffer) {
                            Ok(0) => break,
                            Ok(count) => {
                                answers.clear();
                                {
                                    let mut parser =
                                        parser.lock().unwrap_or_else(|p| p.into_inner());
                                    super::feed(&mut parser, &buffer[..count], &mut answers);
                                }
                                if !answers.is_empty() {
                                    let _ = replies.write_all(&answers);
                                }
                                dirty.store(true, Ordering::Release);
                            }
                            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                            // EIO once the last process holding the slave exits.
                            Err(_) => break,
                        }
                    }
                    exited.store(true, Ordering::Release);
                    dirty.store(true, Ordering::Release);
                })?;
            Ok(Self { master, child })
        }

        pub fn write(&mut self, bytes: &[u8]) {
            let _ = self.master.write_all(bytes);
        }

        pub fn resize(&mut self, rows: u16, cols: u16) {
            let size = winsize(rows, cols);
            // SAFETY: TIOCSWINSZ reads a winsize from the pointer.
            unsafe { libc::ioctl(self.master.as_raw_fd(), libc::TIOCSWINSZ as _, &size) };
        }
    }

    impl Drop for Inner {
        fn drop(&mut self) {
            if let Ok(pid) = i32::try_from(self.child.id()) {
                // SAFETY: signals the session the child leads.
                unsafe { libc::kill(-pid, libc::SIGHUP) };
            }
            if let Ok(None) = self.child.try_wait() {
                let _ = self.child.kill();
            }
            let _ = self.child.wait();
        }
    }
}
