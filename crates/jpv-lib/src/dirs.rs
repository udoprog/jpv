use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use because::Context;
use directories::ProjectDirs;

type Result<T, E = Error> = core::result::Result<T, E>;

/// Error raised while locating the project directories.
#[derive(because::Error)]
pub struct Error {
    message: Message,
    source: Option<Box<Source>>,
}

#[derive(because::Message)]
enum Message {
    #[message("Could not figure out base directories")]
    BaseDirectories,
    #[message("Could not read data directory")]
    ReadDataDirectory,
}

#[derive(Debug, because::Source)]
enum Source {
    Io(io::Error),
}

/// Directories helper.
pub struct Dirs {
    project_dirs: ProjectDirs,
}

impl Dirs {
    /// Open directories for this project.
    pub fn open() -> Result<Dirs> {
        Ok(Dirs {
            project_dirs: directories::ProjectDirs::from("se", "tedro", "jpv")
                .context(Message::BaseDirectories)?,
        })
    }

    /// Get the configuration directory.
    pub fn config_dir(&self) -> &Path {
        self.project_dirs.config_dir()
    }

    /// Get the path of the configuration file.
    pub fn config_path(&self) -> PathBuf {
        self.project_dirs.config_dir().join("config.toml")
    }

    /// The path to an individual index.
    pub fn index_path(&self, name: &str) -> PathBuf {
        self.project_dirs.data_dir().join(format!("{name}.index"))
    }

    /// Get the paths of all installed indexes.
    pub fn indexes(&self) -> Result<Vec<PathBuf>> {
        let mut indexes = Vec::new();

        let d = match fs::read_dir(self.project_dirs.data_dir()) {
            Ok(d) => d,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Ok(indexes);
            }
            Err(e) => {
                return Err(e).context(Message::ReadDataDirectory);
            }
        };

        for e in d {
            let e = e.context(Message::ReadDataDirectory)?;
            let path = e.path();

            if path.extension() != Some("index".as_ref()) {
                continue;
            }

            if path.is_file() {
                indexes.push(path);
            }
        }

        Ok(indexes)
    }

    /// Construct a path inside of the cache directory.
    pub fn cache_dir<P>(&self, path: P) -> PathBuf
    where
        P: AsRef<Path>,
    {
        self.project_dirs.cache_dir().join(path)
    }
}
