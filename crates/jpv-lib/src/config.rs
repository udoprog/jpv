use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::str::FromStr;

use because::Context;
use musli::{Decode, Encode};
use serde::{Deserialize, Serialize};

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
enum Message {
    #[message("Invalid index format")]
    InvalidIndexFormat,
    #[message("Reading {0}")]
    Reading(PathBuf),
    #[message("Parsing {0}")]
    Parsing(PathBuf),
}

#[derive(Debug, because::Source)]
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
                installing: false,
                description: Some(JMDICT_DESCRIPTION.to_owned()),
                help: Some(JMDICT_HELP.to_owned()),
            },
            IndexFormat::Jmnedict => ConfigIndex {
                format: self,
                url: JMNEDICT_URL.to_owned(),
                gloss_url: None,
                path: None,
                enabled,
                installing: false,
                description: Some(JMNEDICT_DESCRIPTION.to_owned()),
                help: Some(JMNEDICT_HELP.to_owned()),
            },
            IndexFormat::Kanjidic2 => ConfigIndex {
                format: self,
                url: KANJIDIC2_URL.to_owned(),
                gloss_url: None,
                path: None,
                enabled,
                installing: false,
                description: Some(KANJIDIC2_DESCRIPTION.to_owned()),
                help: Some(KANJIDIC2_HELP.to_owned()),
            },
            IndexFormat::Kradfile => ConfigIndex {
                format: self,
                url: KRADFILE_URL.to_owned(),
                gloss_url: None,
                path: None,
                enabled,
                installing: false,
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
    #[serde(default, skip_serializing_if = "is_false")]
    #[musli(default, skip_encoding_if = is_false)]
    pub installing: bool,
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
    pub fn load(dirs: &Dirs) -> Result<Self, Error> {
        let config_path = dirs.config_path();

        let mut config = if config_path.exists() {
            let data = fs::read_to_string(&config_path)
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

        index.enabled && !index.installing
    }

    /// Test if the given index is installing.
    pub fn is_installing(&self, id: &str) -> bool {
        let Some(index) = self.indexes.get(id) else {
            return false;
        };

        index.installing
    }

    /// Set installing.
    pub fn set_installing(&mut self, id: &str, installing: bool) {
        let Some(index) = self.indexes.get_mut(id) else {
            return;
        };

        index.installing = installing;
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
