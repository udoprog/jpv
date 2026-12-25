//! [<img alt="github" src="https://img.shields.io/badge/github-udoprog/jpv-8da0cb?style=for-the-badge&logo=github" height="20">](https://github.com/udoprog/jpv)
//! [<img alt="docs.rs" src="https://img.shields.io/badge/docs.rs-jpv-66c2a5?style=for-the-badge&logoColor=white&logo=data:image/svg+xml;base64,PHN2ZyByb2xlPSJpbWciIHhtbG5zPSJodHRwOi8vd3d3LnczLm9yZy8yMDAwL3N2ZyIgdmlld0JveD0iMCAwIDUxMiA1MTIiPjxwYXRoIGZpbGw9IiNmNWY1ZjUiIGQ9Ik00ODguNiAyNTAuMkwzOTIgMjE0VjEwNS41YzAtMTUtOS4zLTI4LjQtMjMuNC0zMy43bC0xMDAtMzcuNWMtOC4xLTMuMS0xNy4xLTMuMS0yNS4zIDBsLTEwMCAzNy41Yy0xNC4xIDUuMy0yMy40IDE4LjctMjMuNCAzMy43VjIxNGwtOTYuNiAzNi4yQzkuMyAyNTUuNSAwIDI2OC45IDAgMjgzLjlWMzk0YzAgMTMuNiA3LjcgMjYuMSAxOS45IDMyLjJsMTAwIDUwYzEwLjEgNS4xIDIyLjEgNS4xIDMyLjIgMGwxMDMuOS01MiAxMDMuOSA1MmMxMC4xIDUuMSAyMi4xIDUuMSAzMi4yIDBsMTAwLTUwYzEyLjItNi4xIDE5LjktMTguNiAxOS45LTMyLjJWMjgzLjljMC0xNS05LjMtMjguNC0yMy40LTMzLjd6TTM1OCAyMTQuOGwtODUgMzEuOXYtNjguMmw4NS0zN3Y3My4zek0xNTQgMTA0LjFsMTAyLTM4LjIgMTAyIDM4LjJ2LjZsLTEwMiA0MS40LTEwMi00MS40di0uNnptODQgMjkxLjFsLTg1IDQyLjV2LTc5LjFsODUtMzguOHY3NS40em0wLTExMmwtMTAyIDQxLjQtMTAyLTQxLjR2LS42bDEwMi0zOC4yIDEwMiAzOC4ydi42em0yNDAgMTEybC04NSA0Mi41di03OS4xbDg1LTM4Ljh2NzUuNHptMC0xMTJsLTEwMiA0MS40LTEwMi00MS40di0uNmwxMDItMzguMiAxMDIgMzguMnYuNnoiPjwvcGF0aD48L3N2Zz4K" height="20">](https://docs.rs/jpv)
//! [<img alt="chat on discord" src="https://img.shields.io/discord/558644981137670144.svg?logo=discord&style=flat-square" height="20">](https://discord.gg/v5AeNkT)
//!
//! <a href="https://github.com/udoprog/jpv">
//! <img height="128" width="128" alt="Japanese Dictionary by John-John Tedro" src="https://github.com/udoprog/jpv/blob/main/gfx/logo.png?raw=true" />
//! </a>
//!
//! A Japanese dictionary that runs locally on your own machine. jpv downloads
//! the [JMdict] and [Kanjidic] dictionaries into a local index and opens a web
//! interface in your browser, so lookups work offline and stay on your
//! computer.
//!
//! * Search in Japanese (kanji, kana, or romaji) or English, with wildcards.
//! * Paste a conjugated word and jpv finds its dictionary form and breaks down
//!   how it was conjugated.
//! * Kanji details: readings, meanings, stroke counts, and radicals.
//! * Clipboard capture looks up copied text and reads Japanese from screenshots
//!   with [Tesseract] (OCR), with a GNOME extension and a KDE Plasma widget to
//!   control it on Linux.
//! * Works fully offline once the dictionary is built, and starts quickly from
//!   the prebuilt local index.
//! * Light and dark themes, and an interface in English or Japanese.
//!
//! <table>
//! <tr>
//! <td valign="top">
//!   <img alt="Searching for English text" src="https://github.com/udoprog/jpv/blob/main/gfx/feature-english.png?raw=true" />
//!   <div style="font-size: 0.8em;">Search Japanese words and phrases, or look up words by English meaning.</div>
//! </td>
//! <td valign="top">
//!   <img alt="Conjugation analysis" src="https://github.com/udoprog/jpv/blob/main/gfx/feature-conjugate.png?raw=true" />
//!   <div style="font-size: 0.8em;">Conjugation analysis: trace a conjugated word back to its dictionary form.</div>
//! </td>
//! </tr>
//! <tr>
//! <td valign="top">
//!   <img alt="Reading Japanese text from a copied screenshot" src="https://github.com/udoprog/jpv/blob/main/gfx/feature-ocr.png?raw=true" />
//!   <div style="font-size: 0.8em;">Read Japanese text from copied screenshots via the clipboard.</div>
//! </td>
//! <td valign="top">
//!   <img alt="Wildcard searching" src="https://github.com/udoprog/jpv/blob/main/gfx/feature-wildcard.png?raw=true" />
//!   <div style="font-size: 0.8em;">Use wildcards to match partial words or readings.</div>
//! </td>
//! </tr>
//! </table>
//!
//! [JMdict]: https://www.edrdg.org/jmdict/j_jmdict.html
//! [Kanjidic]: https://www.edrdg.org/wiki/index.php/KANJIDIC_Project
//! [Tesseract]: https://github.com/tesseract-ocr/tesseract
//!
//! <br>
//!
//! ## Install
//!
//! On Linux (x86_64) and macOS (Apple silicon):
//!
//! ```sh
//! curl -fsSL https://udoprog.github.io/jpv/install.sh | sh
//! ```
//!
//! This installs the latest prebuilt `jpv` binary into `~/.local/bin`. Set
//! `JPV_INSTALL_DIR` to choose another folder, or set `JPV_VERSION` to a
//! specific release tag. Screenshot text recognition (OCR) works automatically
//! when Tesseract and its Japanese language data are installed. `jpv update`
//! later replaces the binary with the latest release.
//!
//! On Linux, `jpv install` then adds a desktop entry, D-Bus activation, the
//! GNOME extension and the KDE Plasma widget for your user, under
//! `~/.local/share`. `jpv uninstall` removes them again.
//!
//! * **Fedora:** the RPM from the [releases] includes OCR, the desktop entry, and
//!   GNOME and KDE Plasma integration.
//! * **Windows:** use the MSI from the [releases].
//!
//! [releases]: https://github.com/udoprog/jpv/releases
//!
//! <br>
//!
//! ## Getting started
//!
//! Build the dictionary once. This downloads the dictionary sources and indexes
//! them:
//!
//! ```sh
//! jpv build
//! ```
//!
//! Then start the local dictionary service and open it in your browser:
//!
//! ```sh
//! jpv service
//! ```
//!
//! On Linux, after running `jpv install` (or installing the Fedora RPM), you
//! can also run `jpv service --background` to launch it via D-Bus activation.
//!
//! ![Good morning!](https://github.com/udoprog/jpv/blob/main/gfx/splash.png?raw=true)
//!
//! Other commands are listed by `jpv --help`, among them:
//!
//! * `jpv cli <query>` searches from the command line.
//! * `jpv send-clipboard <text>` sends text to the running service for
//!   analysis (requires the `dbus` feature).
//!
//! Commands that talk to the service use D-Bus activation where available, so
//! the service is started when needed.
//!
//! <br>
//!
//! ## GNOME extension
//!
//! GNOME does not let applications watch the clipboard, so jpv ships a GNOME
//! Shell extension for it. Install it with `jpv install` (the Fedora RPM already
//! includes it), log out and back in, then enable it:
//!
//! ```sh
//! gnome-extensions enable jpv@tedro.se
//! ```
//!
//! Or enable it in the extensions manager:
//!
//! ![Gnome extension](https://github.com/udoprog/jpv/blob/main/gfx/gnome-extension.png?raw=true)
//!
//! Clipboard capture is off until you turn it on from the extension's panel item:
//!
//! <table>
//! <tr>
//! <td valign="top">
//!   <img alt="Extension button" src="https://github.com/udoprog/jpv/blob/main/gfx/gnome-clipboard-capture.png?raw=true" />
//!   <div style="font-size: 0.8em;">Extension button.</div>
//! </td>
//! <td valign="top">
//!   <img alt="Clipboard capture enabled" src="https://github.com/udoprog/jpv/blob/main/gfx/gnome-clipboard-capture-enabled.png?raw=true" />
//!   <div style="font-size: 0.8em;">Clipboard capture enabled.</div>
//! </td>
//! </tr>
//! </table>
//!
//! > **Note:** the icon is red while clipboard capture is on. Only enable it while
//! > you use it: nothing but your local system stops another application from
//! > pretending to be the dictionary and reading the clipboard.
//!
//! Capture is governed by the `capture-clipboard-enabled` setting, whose schema is
//! in the extension's directory (under `/usr/share` instead of `~/.local/share`
//! with the Fedora RPM):
//!
//! ```sh
//! SCHEMAS=~/.local/share/gnome-shell/extensions/jpv@tedro.se/schemas
//! gsettings --schemadir $SCHEMAS get se.tedro.japanese-dictionary.plugins capture-clipboard-enabled
//! gsettings --schemadir $SCHEMAS set se.tedro.japanese-dictionary.plugins capture-clipboard-enabled true
//! ```
//!
//! <br>
//!
//! ## KDE Plasma widget
//!
//! On KDE Plasma the service captures the clipboard itself (see below), and jpv
//! ships a Plasma 6 widget to control it. Install it with `jpv install` (the
//! Fedora RPM already includes it), then add "Japanese Dictionary" to a panel
//! through "Add or Manage Widgets…". Its popup opens the dictionary and has a
//! "Capture clipboard" switch, and its icon turns red while capture is on.
//!
//! <br>
//!
//! ## Clipboard capture on other Wayland desktops
//!
//! Built with the `wayland` feature, the service watches the clipboard itself on
//! compositors that support the `ext-data-control-v1` or `zwlr-data-control-v1`
//! protocols, such as KDE Plasma and wlroots-based ones. Elsewhere it stays idle.
//! Capture is off until the `capture-clipboard` setting is turned on in jpv's
//! `config.toml`:
//!
//! ```toml
//! capture-clipboard = true
//! ```
//!
//! With the `dbus` feature it can also be toggled while the service runs, and the
//! setting is saved:
//!
//! ```sh
//! busctl --user call se.tedro.JapaneseDictionary /se/tedro/JapaneseDictionary se.tedro.JapaneseDictionary SetCaptureClipboard b true
//! busctl --user call se.tedro.JapaneseDictionary /se/tedro/JapaneseDictionary se.tedro.JapaneseDictionary GetCaptureClipboard
//! ```
//!
//! The same caution as for the GNOME extension applies: only enable it while you
//! use it.
//!
//! <br>
//!
//! ## Browser extension
//!
//! The extension for Firefox and Chrome looks up the text you point at while
//! holding Shift, on any page, in the running service. It is built from source,
//! see [its README][extension].
//!
//! [extension]: https://github.com/udoprog/jpv/blob/main/extension/README.md
//!
//! <br>
//!
//! ## Features
//!
//! * `memmap` (default, Unix only) loads the database through memory maps.
//! * `reqwest` (default) lets `jpv build` download the dictionary sources.
//! * `bundle` embeds the web interface in the binary. Release builds use it.
//! * `dbus` lets the service talk over D-Bus, for D-Bus activation, the GNOME
//!   extension and the KDE Plasma widget.
//! * `gnome` enables GNOME desktop integration: `dbus`, plus `gio` to open the
//!   browser.
//! * `wayland` (Linux) lets the service capture the clipboard by itself on
//!   Wayland compositors with data-control, such as KDE Plasma.
//! * `cli` (Windows) builds `jpv` as a console application instead of a GUI one.
//!
//! OCR through tesseract is loaded at runtime when tesseract is installed, and
//! turned off otherwise.
//!
//! <br>
//!
//! ## Building from source
//!
//! The web interface is built with [trug] for the `wasm32` target:
//!
//! ```sh
//! cargo install trug
//! rustup target add wasm32-unknown-unknown
//! ```
//!
//! On Fedora, install the build dependencies, and for OCR tesseract with its
//! Japanese language data:
//!
//! ```sh
//! sudo dnf install git gcc
//! sudo dnf install tesseract tesseract-langpack-jpn
//! ```
//!
//! The `gnome` feature also needs `glib2-devel`.
//!
//! On macOS, install tesseract for OCR with Homebrew. Its Japanese language data
//! is in `tesseract-lang`:
//!
//! ```sh
//! brew install tesseract tesseract-lang
//! ```
//!
//! On Windows, install tesseract from [UB-Mannheim/tesseract], with "Japanese"
//! and "Japanese (vertical)" under `Additional language data`:
//!
//! ![Additional language data](https://github.com/udoprog/jpv/blob/main/gfx/tesseract-ocr-japanese.png?raw=true)
//!
//! Then build the interface and run jpv from the project directory, adding
//! `gnome` and `wayland` on Linux for desktop integration:
//!
//! ```sh
//! trug build --release
//! cargo run --features bundle,gnome,wayland
//! ```
//!
//! Or install it:
//!
//! ```sh
//! cargo install --path crates/jpv --features bundle,gnome,wayland
//! ```
//!
//! To build and install an RPM for Fedora, run [tools/fedora-install], or by
//! hand:
//!
//! ```sh
//! trug build --release
//! cargo build --release -p jpv --features bundle,gnome,wayland
//! cargo install cargo-generate-rpm
//! cargo generate-rpm -p crates/jpv
//! sudo dnf install target/generate-rpm/jpv-*.rpm
//! ```
//!
//! The RPM installs a desktop entry that starts the dictionary service in the
//! background. Run `jpv build` before first use.
//!
//! ![Desktop entry](https://github.com/udoprog/jpv/blob/main/gfx/desktop.png?raw=true)
//!
//! [trug]: https://github.com/udoprog/trug
//! [UB-Mannheim/tesseract]: https://github.com/UB-Mannheim/tesseract/wiki
//! [tools/fedora-install]: https://github.com/udoprog/jpv/blob/main/tools/fedora-install

#![cfg_attr(all(not(feature = "cli"), windows), windows_subsystem = "windows")]

mod background;
mod clipboard;
mod command;
mod dbus;
mod hash;
mod log;
mod open_uri;
mod reporter;
mod system;
mod tasks;
mod web;
mod windows;

#[allow(unused)]
static VERSION: &str = include_str!(concat!(env!("OUT_DIR"), "/version.txt"));
#[allow(unused)]
static USER_AGENT: &str = include_str!(concat!(env!("OUT_DIR"), "/user_agent.txt"));

use std::path::PathBuf;
use std::process::ExitCode;

use because::Context;
use clap::Parser;
use clap::Subcommand;
use lib::config::Config;
use lib::Dirs;
use terrarium::Filesystem;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::EnvFilter;

#[derive(Subcommand)]
enum Command {
    /// Run as a service (default).
    Service(command::service::ServiceArgs),
    /// Perform a cli lookup.
    Cli(command::cli::CliArgs),
    /// Send clipboard to the service.
    SendClipboard(command::send_clipboard::SendClipboardArgs),
    /// Build the dictionary database. This must be performed before the cli or service can be used.
    Build(command::build::BuildArgs),
    /// Install the desktop entry, D-Bus service, GNOME extension and KDE Plasma widget for the current user (Linux).
    Install(command::install::InstallArgs),
    /// Remove what `jpv install` installed.
    Uninstall(command::install::UninstallArgs),
    /// Replace this binary with the latest release, for installs made by the install script.
    Update(command::update::UpdateArgs),
}

#[derive(Parser)]
struct Args {
    /// Specify paths to indexes to use.
    #[arg(long, value_name = "index")]
    index: Vec<PathBuf>,
    /// Command to run, by default this runs the service.
    #[command(subcommand)]
    command: Option<Command>,
}

#[tokio::main]
async fn main() -> ExitCode {
    let args = match Args::try_parse() {
        Ok(args) => args,
        Err(error) => error.exit(),
    };

    match run(args).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            error.report();
            ExitCode::FAILURE
        }
    }
}

async fn run(args: Args) -> command::Result<()> {
    use tracing_subscriber::Layer;

    use self::command::Message;

    let directive = match &args.command {
        // Logging is not desired for CLI tool by default.
        Some(Command::Cli(..)) => None,
        _ => Some("jpv=info"),
    };

    let mut filter = EnvFilter::builder();

    if let Some(directive) = directive {
        filter =
            filter.with_default_directive(directive.parse().context(Message::ParsingLogFilter)?);
    }

    let filter = filter.from_env_lossy();

    let system_events = system::SystemEvents::new();

    let (capturing_layer, log) = log::new(system_events.clone());

    let layer = tracing_subscriber::Registry::default();
    let layer = tracing_subscriber::fmt::layer().with_subscriber(layer);
    let layer = capturing_layer.with_subscriber(layer);
    let layer = filter.with_subscriber(layer);
    layer.try_init().context(Message::SettingUpLogging)?;

    #[allow(clippy::disallowed_types, reason = "everything else is given this one")]
    let fs = Filesystem::from(terrarium::Real::new());
    let dirs = Dirs::open().context(Message::LocatingDirectories)?;

    let config = Config::load(&fs, &dirs).context(Message::LoadingConfiguration)?;

    match &args.command {
        None => {
            let service_args = Default::default();
            self::command::service::run(&args, &service_args, fs, dirs, config, system_events, log)
                .await?;
        }
        Some(Command::Service(service_args)) => {
            self::command::service::run(&args, service_args, fs, dirs, config, system_events, log)
                .await?;
        }
        Some(Command::Cli(cli_args)) => {
            self::command::cli::run(&args, cli_args, &fs, &dirs, config).await?;
        }
        Some(Command::SendClipboard(send_clipboard_args)) => {
            self::command::send_clipboard::run(send_clipboard_args).await?;
        }
        Some(Command::Build(build_args)) => {
            self::command::build::run(&args, build_args, &fs, &dirs, config).await?;
        }
        Some(Command::Install(install_args)) => {
            self::command::install::install(install_args, &fs)?;
        }
        Some(Command::Uninstall(uninstall_args)) => {
            self::command::install::uninstall(uninstall_args, &fs)?;
        }
        Some(Command::Update(update_args)) => {
            self::command::update::run(update_args).await?;
        }
    }

    Ok(())
}
