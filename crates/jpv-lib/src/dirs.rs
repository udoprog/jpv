use std::io;
use std::path::{Path, PathBuf};

use because::Context;
use directories::ProjectDirs;
use terrarium_core::Filesystem;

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
    config: PathBuf,
    data: PathBuf,
    cache: PathBuf,
}

impl Dirs {
    /// Open directories for this project.
    pub fn open() -> Result<Dirs> {
        let dirs = ProjectDirs::from("se", "tedro", "jpv").context(Message::BaseDirectories)?;

        Ok(Dirs {
            config: dirs.config_dir().to_owned(),
            data: dirs.data_dir().to_owned(),
            cache: dirs.cache_dir().to_owned(),
        })
    }

    /// Use the `config`, `data` and `cache` directories inside of `root`.
    pub fn in_root<P>(root: P) -> Dirs
    where
        P: AsRef<Path>,
    {
        let root = root.as_ref();

        Dirs {
            config: root.join("config"),
            data: root.join("data"),
            cache: root.join("cache"),
        }
    }

    /// Get the configuration directory.
    pub fn config_dir(&self) -> &Path {
        &self.config
    }

    /// Get the path of the configuration file.
    pub fn config_path(&self) -> PathBuf {
        self.config.join("config.toml")
    }

    /// The path to an individual index.
    pub fn index_path(&self, name: &str) -> PathBuf {
        self.data.join(format!("{name}.index"))
    }

    /// Get the paths of all installed indexes.
    pub fn indexes(&self, fs: &Filesystem) -> Result<Vec<PathBuf>> {
        let mut indexes = Vec::new();

        let d = match fs.read_dir(&self.data) {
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

            if fs.is_file(&path) {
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
        self.cache.join(path)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use terrarium::{Filesystem, Memory};

    use super::Dirs;

    #[test]
    fn lists_index_files() {
        let memory = Memory::new();
        let fs = Filesystem::from(memory.clone());
        let dirs = Dirs::in_root(Path::new("/jpv"));
        assert!(dirs.indexes(&fs).unwrap().is_empty());

        memory.put(dirs.index_path("jmdict"), b"").unwrap();
        memory.put(dirs.data.join("other.txt"), b"").unwrap();
        fs.create_dir_all(dirs.index_path("directory")).unwrap();
        fs.symlink("jmdict.index", dirs.index_path("link")).unwrap();
        fs.symlink("missing", dirs.index_path("broken")).unwrap();

        let mut indexes = dirs.indexes(&fs).unwrap();
        indexes.sort();

        assert_eq!(
            indexes,
            [dirs.index_path("jmdict"), dirs.index_path("link")]
        );
    }
}
