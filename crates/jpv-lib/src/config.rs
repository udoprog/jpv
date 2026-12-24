use std::collections::BTreeMap;
use std::io;
use std::path::PathBuf;
use std::str::FromStr;

#[cfg(any(unix, windows))]
use because::Context;
use musli::{Decode, Encode};
use serde::{Deserialize, Serialize};
#[cfg(any(unix, windows))]
use terrarium_core::Filesystem;

#[cfg(any(unix, windows))]
use crate::Dirs;

const JMDICT_URL: &str = "http://ftp.edrdg.org/pub/Nihongo/JMdict_e_examp.gz";
const JMDICT_HELP: &str = "https://www.edrdg.org/wiki/index.php/JMdict-EDICT_Dictionary_Project";
const JMDICT_DESCRIPTION: &str = "JMDict (with examples)";
/// The multilingual JMdict, whose non-English glosses are merged into the
/// entries of [`JMDICT_URL`] (which has the examples but only English).
const JMDICT_GLOSS_URL: &str = "http://ftp.edrdg.org/pub/Nihongo/JMdict.gz";

const JMNEDICT_URL: &str = "http://ftp.edrdg.org/pub/Nihongo/JMnedict.xml.gz";
const JMNEDICT_HELP: &str =
    "https://www.edrdg.org/wiki/index.php/Main_Page#The_ENAMDICT/JMnedict_Project";
const JMNEDICT_DESCRIPTION: &str = "Names from JMnedict";

const KANJIDIC2_URL: &str = "http://ftp.edrdg.org/pub/Nihongo/kanjidic2.xml.gz";
const KANJIDIC2_HELP: &str = "https://www.edrdg.org/wiki/index.php/KANJIDIC_Project";
const KANJIDIC2_DESCRIPTION: &str = "Kanji from Kanjidic2";

const KRADFILE_URL: &str = "http://ftp.edrdg.org/pub/Nihongo/kradfile.gz";
const KRADFILE_HELP: &str = "https://www.edrdg.org/krad/kradinf.html";
const KRADFILE_DESCRIPTION: &str = "Radicals from KRADFILE";

/// Error raised when loading the configuration or parsing its values.
#[derive(because::Error)]
pub struct Error {
    message: Message,
    source: Option<Box<Source>>,
}

#[derive(because::Message)]
#[cfg_attr(
    not(any(unix, windows)),
    allow(dead_code, reason = "only used where there is a filesystem")
)]
enum Message {
    #[message("Invalid index format")]
    InvalidIndexFormat,
    #[message("Reading {0}")]
    Reading(PathBuf),
    #[message("Parsing {0}")]
    Parsing(PathBuf),
}

#[derive(Debug, because::Source)]
#[cfg_attr(
    not(any(unix, windows)),
    allow(dead_code, reason = "only used where there is a filesystem")
)]
enum Source {
    Io(io::Error),
    Toml(toml::de::Error),
}

#[derive(
    Debug,
    Default,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    Encode,
    Decode,
)]
#[serde(rename_all = "kebab-case")]
pub enum IndexFormat {
    #[default]
    Jmdict,
    Jmnedict,
    Kanjidic2,
    Kradfile,
}

impl IndexFormat {
    /// Get an iterator over all supported index formats.
    pub fn all() -> impl IntoIterator<Item = Self> {
        [
            Self::Jmdict,
            Self::Jmnedict,
            Self::Kanjidic2,
            Self::Kradfile,
        ]
    }

    /// Get the identifier of an index format.
    pub fn id(&self) -> &'static str {
        match self {
            Self::Jmdict => "jmdict",
            Self::Jmnedict => "jmnedict",
            Self::Kanjidic2 => "kanjidic2",
            Self::Kradfile => "kradfile",
        }
    }

    /// Get a human readable short description of the format.
    pub fn description(&self) -> &'static str {
        match self {
            Self::Jmdict => "JMDict",
            Self::Jmnedict => "Names from JMnedict",
            Self::Kanjidic2 => "Kanji from Kanjidic2",
            Self::Kradfile => "Radicals from KRADFILE",
        }
    }

    /// Generate a default index configuration for the given format.
    pub fn default_config(self, enabled: bool) -> ConfigIndex {
        match self {
            IndexFormat::Jmdict => ConfigIndex {
                format: self,
                url: JMDICT_URL.to_owned(),
                gloss_url: Some(JMDICT_GLOSS_URL.to_owned()),
                path: None,
                enabled,
                description: Some(JMDICT_DESCRIPTION.to_owned()),
                help: Some(JMDICT_HELP.to_owned()),
            },
            IndexFormat::Jmnedict => ConfigIndex {
                format: self,
                url: JMNEDICT_URL.to_owned(),
                gloss_url: None,
                path: None,
                enabled,
                description: Some(JMNEDICT_DESCRIPTION.to_owned()),
                help: Some(JMNEDICT_HELP.to_owned()),
            },
            IndexFormat::Kanjidic2 => ConfigIndex {
                format: self,
                url: KANJIDIC2_URL.to_owned(),
                gloss_url: None,
                path: None,
                enabled,
                description: Some(KANJIDIC2_DESCRIPTION.to_owned()),
                help: Some(KANJIDIC2_HELP.to_owned()),
            },
            IndexFormat::Kradfile => ConfigIndex {
                format: self,
                url: KRADFILE_URL.to_owned(),
                gloss_url: None,
                path: None,
                enabled,
                description: Some(KRADFILE_DESCRIPTION.to_owned()),
                help: Some(KRADFILE_HELP.to_owned()),
            },
        }
    }
}

impl FromStr for IndexFormat {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "jmdict" => Ok(Self::Jmdict),
            "jmnedict" => Ok(Self::Jmnedict),
            "kanjidic2" => Ok(Self::Kanjidic2),
            "kradfile" => Ok(Self::Kradfile),
            _ => Err(Error::from(Message::InvalidIndexFormat)),
        }
    }
}

/// An index.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Encode, Decode)]
#[musli(mode = Text, name_all = "kebab-case")]
pub struct ConfigIndex {
    pub format: IndexFormat,
    pub url: String,
    /// For `jmdict` indexes: the url of a multilingual JMdict whose
    /// non-English glosses are merged into the entries from `url`. An empty
    /// string disables it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[musli(default, skip_encoding_if = Option::is_none)]
    pub gloss_url: Option<String>,
    /// A local source file on the service's machine, used instead of
    /// downloading `url`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[musli(default, skip_encoding_if = Option::is_none)]
    pub path: Option<String>,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[musli(default, skip_encoding_if = Option::is_none)]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[musli(default, skip_encoding_if = Option::is_none)]
    pub help: Option<String>,
}

impl ConfigIndex {
    /// The multilingual gloss source to merge in, if any.
    pub fn gloss_url(&self) -> Option<&str> {
        if self.format != IndexFormat::Jmdict {
            return None;
        }

        self.gloss_url.as_deref().filter(|url| !url.is_empty())
    }

    /// The local source file to use instead of downloading, if any.
    pub fn path(&self) -> Option<&str> {
        self.path.as_deref().filter(|path| !path.is_empty())
    }
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// A configuration used for the application.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Encode, Decode)]
#[musli(mode = Text, name_all = "kebab-case")]
pub struct Config {
    /// Indexes by identifier, both enabled and disabled.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[musli(default, skip_encoding_if = BTreeMap::is_empty)]
    pub indexes: BTreeMap<String, ConfigIndex>,
    /// Whether OCR support is enabled or not.
    #[serde(default = "default_ocr")]
    pub ocr: bool,
    /// Whether the service captures the clipboard by itself, where the
    /// desktop supports it.
    #[serde(
        default,
        rename = "capture-clipboard",
        skip_serializing_if = "is_false"
    )]
    #[musli(default, skip_encoding_if = is_false)]
    pub capture_clipboard: bool,
}

fn default_ocr() -> bool {
    true
}

impl Config {
    /// Load the configuration, or the default one if there is none.
    #[cfg(any(unix, windows))]
    pub fn load(fs: &Filesystem, dirs: &Dirs) -> Result<Self, Error> {
        let config_path = dirs.config_path();

        let mut config = if fs.exists(&config_path) {
            let data = fs
                .read_to_string(&config_path)
                .with_context(|| Message::Reading(config_path.clone()))?;
            toml::from_str(&data).with_context(|| Message::Parsing(config_path.clone()))?
        } else {
            Self::default()
        };

        // Configurations saved before gloss urls existed get the default
        // one, as long as they still use the default JMdict source.
        for index in config.indexes.values_mut() {
            if index.format == IndexFormat::Jmdict
                && index.url == JMDICT_URL
                && index.gloss_url.is_none()
            {
                index.gloss_url = Some(JMDICT_GLOSS_URL.to_owned());
            }
        }

        for format in IndexFormat::all() {
            if !config.indexes.contains_key(format.id()) {
                config
                    .indexes
                    .insert(format.id().to_owned(), format.default_config(false));
            }
        }

        Ok(config)
    }

    /// Toggle the specified index kind.
    pub fn toggle(&mut self, id: &str) {
        if let Some(index) = self.indexes.get_mut(id) {
            index.enabled = !index.enabled;
        }
    }

    /// Test if the given index is enabled.
    pub fn is_enabled(&self, id: &str) -> bool {
        let Some(index) = self.indexes.get(id) else {
            return false;
        };

        index.enabled
    }
}

impl Default for Config {
    fn default() -> Self {
        let mut indexes = BTreeMap::new();

        for format in IndexFormat::all() {
            indexes.insert(format.id().to_owned(), format.default_config(true));
        }

        Self {
            indexes,
            ocr: true,
            capture_clipboard: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error as _;
    use std::io::ErrorKind;
    use std::path::Path;

    use terrarium::{Filesystem, Memory};

    use super::{Config, IndexFormat};
    use crate::Dirs;

    #[test]
    fn loads_what_is_saved() {
        let memory = Memory::new();
        let fs = Filesystem::from(memory.clone());
        let dirs = Dirs::in_root(Path::new("/jpv"));
        assert_eq!(Config::load(&fs, &dirs).unwrap(), Config::default());

        memory.put(dirs.config_path(), b"ocr = false").unwrap();
        let config = Config::load(&fs, &dirs).unwrap();
        assert!(!config.ocr);
        assert!(!config.is_enabled("jmdict"));
        assert!(config.indexes.contains_key("jmdict"));

        memory.put(dirs.config_path(), b"ocr = ").unwrap();
        let error = Config::load(&fs, &dirs).unwrap_err();
        assert!(error.to_string().starts_with("Parsing "), "{error}");
    }

    #[test]
    fn unreadable_is_an_error() {
        let memory = Memory::new();
        let fs = Filesystem::from(memory.clone());
        let dirs = Dirs::in_root(Path::new("/jpv"));
        memory.put(dirs.config_path(), b"").unwrap();

        let _ = memory.fail_reads(0, 1, ErrorKind::PermissionDenied);
        let error = Config::load(&fs, &dirs).unwrap_err();
        assert!(error.to_string().starts_with("Reading "), "{error}");
        assert!(error.source().is_some());
    }

    #[test]
    fn ignores_saved_installing() {
        let config = toml::from_str::<Config>(
            r#"
            [indexes.kradfile]
            format = "kradfile"
            url = "http://example.com/kradfile.gz"
            enabled = true
            installing = true
            "#,
        )
        .unwrap();

        assert!(config.is_enabled("kradfile"));
        assert_eq!(config.indexes["kradfile"].format, IndexFormat::Kradfile);
        assert!(!toml::to_string(&config).unwrap().contains("installing"));
    }
}
