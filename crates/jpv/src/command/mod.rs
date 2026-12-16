pub mod build;
pub mod cli;
pub mod install;
pub mod send_clipboard;
pub mod service;
pub mod update;

use std::io;
use std::net::{AddrParseError, SocketAddr};
use std::path::PathBuf;

use lib::{config, data, database, dirs};

pub(crate) type Result<T, E = Error> = std::result::Result<T, E>;

/// Error raised by a command.
#[derive(because::Error)]
pub(crate) struct Error {
    #[error(boxed)]
    message: Box<Message>,
    source: Option<Box<Source>>,
}

impl Error {
    /// Print the error and each of its causes to stderr.
    pub(crate) fn report(&self) {
        eprintln!("Error: {self}");

        let mut causes = Vec::new();
        let mut source = std::error::Error::source(self);

        while let Some(error) = source {
            causes.push(error);
            source = error.source();
        }

        match causes.as_slice() {
            [] => {}
            [cause] => {
                eprintln!();
                eprintln!("Caused by:");
                eprintln!("    {cause}");
            }
            causes => {
                eprintln!();
                eprintln!("Caused by:");

                for (index, cause) in causes.iter().enumerate() {
                    eprintln!("    {index}: {cause}");
                }
            }
        }
    }
}

#[derive(because::Message)]
pub(crate) enum Message {
    #[message("Parsing the log filter")]
    ParsingLogFilter,
    #[message("Setting up logging")]
    SettingUpLogging,
    #[message("Locating project directories")]
    LocatingDirectories,
    #[message("Loading configuration")]
    LoadingConfiguration,
    #[message("Opening database files")]
    OpeningDatabaseFiles,
    #[message("Opening the database")]
    OpeningDatabase,
    #[message("Parsing the bind address `{0}`")]
    ParsingBind(String),
    #[message("Setting up D-Bus")]
    SettingUpDbus,
    #[message("Setting up the system integration")]
    SettingUpSystem,
    #[message("Binding to {0}")]
    Binding(SocketAddr),
    #[message("Reading the listening address")]
    LocalAddress,
    #[message("Starting the background service")]
    StartingBackground,
    #[message("Setting up the web server")]
    SettingUpWeb,
    #[message("Running the web server")]
    RunningWeb,
    #[message("Running the D-Bus integration")]
    RunningDbus,
    #[message("Running the system integration")]
    RunningSystem,
    #[message("Handling background event")]
    HandlingBackgroundEvent,
    #[message("Waiting for background tasks")]
    WaitingForTasks,
    #[message("Unsupported output format: {0}")]
    UnsupportedOutputFormat(String),
    #[message("Listing entries")]
    ListingEntries,
    #[message("Reading entry")]
    ReadingEntry,
    #[message("Looking up kanji `{0}`")]
    LookingUpKanji(String),
    #[message("Looking up sequence {0}")]
    LookingUpSequence(u32),
    #[message("Looking up `{0}`")]
    LookingUp(String),
    #[message("Filtering by part of speech")]
    FilteringByPos,
    #[message("Writing output")]
    WritingOutput,
    #[message("Encoding clipboard data")]
    EncodingClipboard,
    #[message("Sending clipboard to the service")]
    SendingClipboard,
    #[message("Bad override: {0}")]
    BadOverride(String),
    #[message("Building `{0}`")]
    Building(String),
    #[message("Shutting down the service")]
    ShuttingDownService,
    #[cfg(not(feature = "reqwest"))]
    #[message("jpv was built without the `reqwest` feature and cannot download updates")]
    UpdateUnsupported,
    #[cfg(feature = "reqwest")]
    #[message("Running the update")]
    RunningUpdate,
    #[cfg(feature = "reqwest")]
    #[message("Updating jpv")]
    Updating,
    #[cfg(feature = "reqwest")]
    #[message("{0} was installed by the MSI; install the new MSI from https://github.com/udoprog/jpv/releases instead")]
    UpdateManagedByMsi(PathBuf),
    #[cfg(feature = "reqwest")]
    #[message("{0} is managed by the system package manager; update jpv through it instead")]
    UpdateManagedBySystem(PathBuf),
    #[cfg(feature = "reqwest")]
    #[message("Cannot tell whether {latest} is newer than this build ({current}); pass --force to install it anyway")]
    UpdateIncomparable { latest: String, current: String },
    #[message("Running {0}")]
    Running(&'static str),
    #[message("{program} {args} exited with {status}: {output}")]
    ToolFailed {
        program: &'static str,
        args: String,
        status: std::process::ExitStatus,
        output: String,
    },
    #[message("Creating a staging directory")]
    CreatingStagingDirectory,
    #[message("Reading {0}")]
    Reading(PathBuf),
    #[message("Neither XDG_DATA_HOME nor HOME is set to an absolute path")]
    NoDataHome,
    #[message("Creating {0}")]
    Creating(PathBuf),
    #[message("Writing {0}")]
    Writing(PathBuf),
    #[message("Removing {0}")]
    Removing(PathBuf),
    #[message("Desktop integration is only supported on Linux")]
    UnsupportedPlatform,
    #[message("Finding the running binary")]
    FindingBinary,
    #[message("The path to jpv is not valid UTF-8: {0}")]
    BinaryNotUtf8(PathBuf),
}

#[derive(Debug, because::Source)]
pub(crate) enum Source {
    Io(io::Error),
    AddrParse(AddrParseError),
    FilterParse(tracing_subscriber::filter::ParseError),
    TryInit(tracing_subscriber::util::TryInitError),
    Json(serde_json::Error),
    Musli(musli::storage::Error),
    Join(tokio::task::JoinError),
    Dirs(dirs::Error),
    Config(config::Error),
    Data(data::Error),
    Database(database::Error),
    Background(crate::background::Error),
    Web(crate::web::Error),
    Dbus(crate::dbus::Error),
    Windows(crate::windows::Error),
    #[cfg(feature = "reqwest")]
    Reinstall(reinstallme::reinstall::Error),
}
