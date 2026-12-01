use std::{
    env,
    fs::{self, File, OpenOptions},
    io::{self, BufReader, BufWriter, Write},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::session::Session;

const VERSION: u8 = 2;

#[derive(Deserialize, Serialize)]
struct Save<T> {
    version: u8,
    #[serde(flatten)]
    session: T,
}

/// The program's name, which names its save directory.
pub const APP: &str = "vbcparter";
/// The save directory's name before the program was renamed.
const EARLIER_NAME: &str = "doudizhu";

pub struct Store {
    file: PathBuf,
    _lock: File,
}

impl Store {
    pub fn open(directory: &Path) -> io::Result<Self> {
        fs::create_dir_all(directory)?;
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(directory.join("game.lock"))?;
        lock.try_lock().map_err(|error| match error {
            fs::TryLockError::WouldBlock => {
                io::Error::new(io::ErrorKind::WouldBlock, "Game is already open")
            }
            fs::TryLockError::Error(error) => error,
        })?;
        Ok(Self {
            file: directory.join("game.json"),
            _lock: lock,
        })
    }

    /// The save directory.
    pub fn directory(&self) -> &Path {
        self.file.parent().expect("a store file has a parent")
    }

    /// The save directory: `$VBCPARTER_STATE_DIR`, or `vbcparter` in the
    /// system's state directory. Saves left by the program's earlier name
    /// move there the first time.
    pub fn default_directory() -> io::Result<PathBuf> {
        if let Some(path) = env::var_os("VBCPARTER_STATE_DIR").filter(|path| !path.is_empty()) {
            return Ok(PathBuf::from(path));
        }
        let root = if let Some(path) = env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
        {
            path
        } else if let Some(path) = env::var_os("LOCALAPPDATA").filter(|path| !path.is_empty()) {
            PathBuf::from(path)
        } else {
            env::home_dir()
                .ok_or_else(|| io::Error::other("No home directory"))?
                .join(".local/state")
        };
        Ok(Self::directory_in(&root))
    }

    /// The save directory in the state directory `root`, after moving saves
    /// there from the program's earlier name if there are no new ones yet.
    pub fn directory_in(root: &Path) -> PathBuf {
        let directory = root.join(APP);
        let earlier = root.join(EARLIER_NAME);
        if !directory.exists() && earlier.is_dir() {
            let _ = fs::rename(&earlier, &directory);
        }
        directory
    }

    pub fn load(&self) -> io::Result<Option<Session>> {
        let file = match File::open(&self.file) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        let mut save: Save<Session> = serde_json::from_reader(BufReader::new(file))?;
        if !matches!(save.version, 1 | VERSION) || !save.session.valid() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid or unsupported save",
            ));
        }
        save.session.record_result();
        Ok(Some(save.session))
    }

    /// Writes an exported session to the `exports` folder beside the save.
    pub fn export(&self, name: &str, contents: &str) -> io::Result<PathBuf> {
        let directory = self
            .file
            .parent()
            .expect("a store file has a parent")
            .join("exports");
        fs::create_dir_all(&directory)?;
        let path = directory.join(name);
        fs::write(&path, contents)?;
        Ok(path)
    }

    pub fn save(&self, session: &Session) -> io::Result<()> {
        let directory = self.file.parent().expect("a store file has a parent");
        let mut file = tempfile::NamedTempFile::new_in(directory)?;
        {
            let mut writer = BufWriter::new(file.as_file_mut());
            serde_json::to_writer(
                &mut writer,
                &Save {
                    version: VERSION,
                    session,
                },
            )?;
            writer.flush()?;
        }
        file.as_file().sync_all()?;
        file.persist(&self.file)?;
        // The replacement has committed. Directory sync is best effort so an
        // error here cannot send the caller back to the previous move.
        #[cfg(unix)]
        let _ = File::open(directory).and_then(|dir| dir.sync_all());
        Ok(())
    }
}
