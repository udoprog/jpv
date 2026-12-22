use std::collections::{BTreeSet, HashMap};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::str::{self, Utf8Error};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::sync::{Mutex as StdMutex, MutexGuard, PoisonError};
use std::time::Instant;

use because::Context;
use flate2::read::GzDecoder;
use lib::config::{Config, IndexFormat};
use lib::database::{self, Database, Input};
use lib::reporter::Reporter;
use lib::token::Token;
use lib::{api, data, Dirs};
use tempfile::{NamedTempFile, PersistError};
use tokio::fs;
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::{oneshot, watch};
use tokio::task::JoinError;

use crate::clipboard::{self, Content, Prepared};
use crate::reporter::EventsReporter;
use crate::system::{self, SystemEvents};
use crate::tasks::{CompletedTask, TaskCompletion, TaskName, Tasks};
use crate::Args;

pub(crate) type Result<T, E = Error> = std::result::Result<T, E>;

/// Error raised by the background service and the index builder.
#[derive(because::Error)]
pub(crate) struct Error {
    #[error(boxed)]
    message: Box<Message>,
    source: Option<Box<Source>>,
}

impl Error {
    /// Log the error and each of its causes.
    fn log(&self) {
        tracing::error!("{self}");

        let mut source = std::error::Error::source(self);

        while let Some(error) = source {
            tracing::error!("Caused by: {error}");
            source = error.source();
        }
    }
}

#[derive(because::Message)]
pub(crate) enum Message {
    #[message("Opening database files")]
    OpeningDatabaseFiles,
    #[message("Opening the database")]
    OpeningDatabase,
    #[message("The service is shutting down")]
    ShuttingDown,
    #[message("Saving configuration to disk")]
    SavingConfigurationToDisk,
    #[message("Serializing configuration")]
    SerializingConfiguration,
    #[message("Writing {0}")]
    Writing(PathBuf),
    #[message("Running blocking task")]
    BlockingTask,
    #[message("Re-building database")]
    RebuildingDatabase,
    #[message("Re-opening database")]
    ReopeningDatabase,
    #[message("Opening {0}")]
    OpeningIndex(PathBuf),
    #[message("Reading dictionary")]
    ReadingDictionary,
    #[message("Reading multilingual glosses")]
    ReadingGlosses,
    #[message("Decoding dictionary")]
    DecodingDictionary,
    #[message("Decoding multilingual glosses")]
    DecodingGlosses,
    #[message("Building `{0}`")]
    BuildingIndex(String),
    #[message("{0}")]
    Path(PathBuf),
    #[message("Task cancelled")]
    Cancelled,
    #[message("Reading {0}")]
    Reading(PathBuf),
    #[message("Url doesn't have a trailing component: {0}")]
    UrlMissingName(String),
    #[message("Downloading {url} to {path}")]
    Downloading { url: String, path: PathBuf },
    #[cfg(not(feature = "reqwest"))]
    #[message("Downloading is not supported")]
    DownloadingUnsupported,
    #[cfg(feature = "reqwest")]
    #[message("Building HTTP client")]
    BuildingClient,
    #[cfg(feature = "reqwest")]
    #[message("Building request")]
    BuildingRequest,
    #[cfg(feature = "reqwest")]
    #[message("Sending request")]
    SendingRequest,
    #[cfg(feature = "reqwest")]
    #[message("Reading response")]
    ReadingResponse,
    #[message("Missing parent directory for {0}")]
    MissingParent(PathBuf),
    #[message("Creating {0}")]
    Creating(PathBuf),
    #[message("Unexpected task queue end")]
    TaskQueueEnded,
}

#[derive(Debug, because::Source)]
pub(crate) enum Source {
    Io(io::Error),
    Persist(PersistError),
    Join(JoinError),
    Utf8(Utf8Error),
    Toml(lib::toml::ser::Error),
    Data(data::Error),
    Database(database::Error),
    #[cfg(feature = "reqwest")]
    Reqwest(reqwest::Error),
    Error(Error),
}

#[derive(Default)]
pub(crate) struct BackgroundTasks {
    pub(crate) progress: HashMap<TaskName, system::TaskProgress>,
}

/// The configuration and the database opened for it.
struct Current {
    config: Config,
    database: Database,
}

/// State owned by the event loop, which is the only one to change it.
///
/// Everything else reads what was last published through [`Background`], and
/// asks for changes by sending a [`BackgroundEvent`]. The integrations polled
/// beside the event loop make no progress while it handles an event, so it must
/// never wait for something they could hold, such as a shared lock.
pub(crate) struct State {
    current: watch::Sender<Current>,
}

/// Configuration to install.
#[derive(Default)]
pub struct Install {
    /// Limit configurations to the specified indexes.
    pub(crate) filter: Option<Vec<String>>,
    /// Force configuration.
    pub(crate) force: bool,
}

/// Where the event loop sends the outcome of an event.
type Reply<T> = oneshot::Sender<Result<T>>;

/// Events emitted by modifying the background service.
pub(crate) enum BackgroundEvent {
    /// Update the configuration on behalf of the web UI, replying with the one
    /// now in use.
    UpdateConfig(Config, Reply<Config>),
    /// Turn clipboard capture on or off and save it in the configuration.
    #[cfg(all(unix, feature = "dbus"))]
    SetCaptureClipboard(bool, Reply<()>),
    /// Force a database rebuild.
    Install(Install),
    /// Cancel the task with the given id.
    Cancel(String),
}

struct Shared {
    dirs: Dirs,
    tesseract: Option<StdMutex<tesseract::Tesseract>>,
    ocr: AtomicBool,
    /// Counts clipboards, to tell whether one has been replaced.
    clipboard: AtomicU64,
    /// Whether the clipboard is captured.
    capture_clipboard: watch::Sender<bool>,
}

#[derive(Clone)]
pub struct Background {
    shared: Arc<Shared>,
    channel: UnboundedSender<BackgroundEvent>,
    system_events: SystemEvents,
    current: watch::Receiver<Current>,
    tasks: Arc<StdMutex<BackgroundTasks>>,
    log: crate::log::Capture,
}

impl Background {
    pub(crate) fn new(
        dirs: Dirs,
        channel: UnboundedSender<BackgroundEvent>,
        config: Config,
        database: Database,
        system_events: SystemEvents,
        tesseract: Option<tesseract::Tesseract>,
        log: crate::log::Capture,
    ) -> (Self, State) {
        let tesseract = tesseract.map(StdMutex::new);

        let ocr = AtomicBool::new(config.ocr);
        let capture_clipboard = watch::Sender::new(config.capture_clipboard);
        let (sender, current) = watch::channel(Current { config, database });

        let background = Self {
            shared: Arc::new(Shared {
                dirs,
                tesseract,
                ocr,
                clipboard: AtomicU64::new(0),
                capture_clipboard,
            }),
            channel,
            system_events,
            current,
            tasks: Arc::new(StdMutex::new(BackgroundTasks::default())),
            log,
        };

        (background, State { current: sender })
    }

    /// Get tesseract API handle.
    pub(crate) fn tesseract(&self) -> Option<&StdMutex<tesseract::Tesseract>> {
        if !self.shared.ocr.load(Ordering::SeqCst) {
            return None;
        }

        self.shared.tesseract.as_ref()
    }

    /// Broadcast the content of a clipboard.
    ///
    /// Text in images is recognized in the background, and is dropped if the
    /// clipboard is replaced in the meantime.
    #[cfg_attr(
        not(any(
            windows,
            all(unix, feature = "dbus"),
            all(target_os = "linux", feature = "wayland")
        )),
        allow(dead_code)
    )]
    pub(crate) fn send_clipboard(&self, content: Content) {
        let id = self
            .shared
            .clipboard
            .fetch_add(1, Ordering::SeqCst)
            .wrapping_add(1);

        let image = match clipboard::prepare(content) {
            Prepared::Ready(clipboard) => {
                self.system_events.send(system::Event::Clipboard(clipboard));
                return;
            }
            Prepared::Image(image) => image,
            Prepared::Unsupported => return,
        };

        if self.tesseract().is_none() {
            return;
        }

        let this = self.clone();

        tokio::task::spawn_blocking(move || {
            let is_current = || this.shared.clipboard.load(Ordering::SeqCst) == id;

            let Some(tesseract) = this.tesseract() else {
                return;
            };

            // Held while decoding, so that images which are replaced while
            // waiting are never decoded.
            let mut tesseract = tesseract.lock().unwrap_or_else(PoisonError::into_inner);

            if !is_current() {
                return;
            }

            let clipboard = clipboard::recognize(image, |data, width, height, bytes_per_pixel| {
                tesseract
                    .image_to_text(data, width, height, bytes_per_pixel)
                    .map(|text| text.to_owned())
            });

            if let Some(clipboard) = clipboard.filter(|_| is_current()) {
                this.system_events.send(system::Event::Clipboard(clipboard));
            }
        });
    }

    /// Get the current log backfill.
    pub(crate) fn log(&self) -> Vec<api::OwnedLogEntry> {
        self.log.read()
    }

    /// Update the configuration on behalf of the web UI, returning the one now
    /// in use.
    pub(crate) async fn update_config(&self, config: Config) -> Result<Config> {
        self.request(|reply| BackgroundEvent::UpdateConfig(config, reply))
            .await
    }

    /// Send an event to the event loop and wait for its reply.
    async fn request<T>(&self, event: impl FnOnce(Reply<T>) -> BackgroundEvent) -> Result<T> {
        let (sender, receiver) = oneshot::channel();
        let _ = self.channel.send(event(sender));
        receiver.await.ok().context(Message::ShuttingDown)?
    }

    /// Whether the clipboard is captured.
    #[cfg(all(unix, feature = "dbus"))]
    pub(crate) fn capture_clipboard(&self) -> bool {
        *self.shared.capture_clipboard.borrow()
    }

    /// Watch whether the clipboard is captured.
    pub(crate) fn watch_capture_clipboard(&self) -> watch::Receiver<bool> {
        self.shared.capture_clipboard.subscribe()
    }

    /// Turn clipboard capture on or off and save it in the configuration.
    #[cfg(all(unix, feature = "dbus"))]
    pub(crate) async fn set_capture_clipboard(&self, capture: bool) -> Result<()> {
        self.request(|reply| BackgroundEvent::SetCaptureClipboard(capture, reply))
            .await
    }

    /// Trigger a custom installation.
    pub(crate) fn install(&self, install_all: Install) {
        let _ = self.channel.send(BackgroundEvent::Install(install_all));
    }

    /// Cancel the running task with the given id.
    pub(crate) fn cancel_task(&self, id: String) {
        let _ = self.channel.send(BackgroundEvent::Cancel(id));
    }

    /// Progress of every running task.
    pub(crate) fn running_tasks(&self) -> Vec<system::TaskProgress> {
        self.lock_tasks().progress.values().cloned().collect()
    }

    /// Identifiers of the indexes being built.
    pub(crate) fn installing(&self) -> BTreeSet<String> {
        self.lock_tasks()
            .progress
            .keys()
            .map(|TaskName::Build(id)| id.clone())
            .collect()
    }

    fn lock_tasks(&self) -> MutexGuard<'_, BackgroundTasks> {
        self.tasks.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Access current configuration.
    pub(crate) fn config(&self) -> Config {
        self.current.borrow().config.clone()
    }

    /// Access the database currently in use.
    pub(crate) fn database(&self) -> Database {
        self.current.borrow().database.clone()
    }

    /// Mark the given task as started.
    pub(crate) fn start_task(&self, completed: &TaskCompletion, steps: usize) {
        let Some(name) = completed.name() else {
            return;
        };

        let mut inner = self.lock_tasks();

        inner.progress.insert(
            name.clone(),
            system::TaskProgress {
                id: name.id().into(),
                name: name.to_string().into(),
                value: 0,
                total: None,
                text: String::new(),
                step: 0,
                steps,
            },
        );
    }

    /// Mark the given task as completed, and start using what it built.
    pub(crate) async fn complete_task(&self, completed: CompletedTask, args: &Args, state: &State) {
        let Some(name) = completed.name() else {
            return;
        };

        // Removed first, since what is being built is left out of the database.
        let task = self.lock_tasks().progress.remove(name);

        if let Err(error) = self.publish(self.config(), args, state).await {
            error.log();
        }

        let Some(task) = task else {
            return;
        };

        self.system_events
            .send(system::Event::TaskCompleted(system::TaskCompleted {
                id: task.id,
                name: task.name,
                cancelled: completed.cancelled(),
            }));
    }

    /// Publish `config` and the database opened for it, without the indexes
    /// which are being built. If that fails to open, the previous database
    /// stays in use.
    async fn publish(&self, config: Config, args: &Args, state: &State) -> Result<()> {
        let opened = tokio::task::spawn_blocking({
            let shared = self.shared.clone();
            let indexes = args.index.clone();
            let mut config = config.clone();

            for id in self.installing() {
                if let Some(index) = config.indexes.get_mut(&id) {
                    index.enabled = false;
                }
            }

            move || {
                let indexes = data::open_from_args(&indexes, &shared.dirs)
                    .context(Message::OpeningDatabaseFiles)?;
                Database::open(indexes, &config).context(Message::OpeningDatabase)
            }
        })
        .await
        .context(Message::BlockingTask)
        .and_then(|result| result)
        .context(Message::ReopeningDatabase);

        let (database, result) = match opened {
            Ok(database) => (database, Ok(())),
            Err(error) => (self.database(), Err(error)),
        };

        state.current.send_replace(Current { config, database });
        self.system_events.send(system::Event::Refresh);
        result
    }

    /// Save `config` and start using it. If it cannot be saved, the previous
    /// one stays in use.
    async fn save_config(&self, config: Config, args: &Args, state: &State) -> Result<()> {
        self.write_config(config.clone())
            .await
            .context(Message::SavingConfigurationToDisk)?;

        self.shared.ocr.store(config.ocr, Ordering::SeqCst);
        self.shared
            .capture_clipboard
            .send_replace(config.capture_clipboard);

        if let Err(error) = self.publish(config, args, state).await {
            error.log();
        }

        Ok(())
    }

    async fn write_config(&self, config: Config) -> Result<()> {
        let path = self.shared.dirs.config_path();
        let config_dir = self.shared.dirs.config_dir().to_owned();

        ensure_parent_dir(&path).await?;

        tokio::task::spawn_blocking(move || {
            let config =
                lib::toml::to_string_pretty(&config).context(Message::SerializingConfiguration)?;

            let mut tempfile = NamedTempFile::new_in(&config_dir)
                .with_context(|| Message::Writing(path.clone()))?;
            std::io::copy(&mut config.as_bytes(), &mut tempfile)
                .with_context(|| Message::Writing(path.clone()))?;
            tempfile
                .persist(&path)
                .with_context(|| Message::Writing(path.clone()))?;
            tracing::info!("Wrote new configuration to {}", path.display());
            Ok(())
        })
        .await
        .context(Message::BlockingTask)?
    }

    /// Handle a background event.
    pub(crate) async fn handle_event(
        &self,
        event: BackgroundEvent,
        args: &Args,
        tasks: &mut Tasks,
        state: &State,
    ) -> Result<()> {
        match event {
            BackgroundEvent::UpdateConfig(mut config, reply) => {
                // Complement missing index formats.
                for format in IndexFormat::all() {
                    if !config.indexes.contains_key(format.id()) {
                        config
                            .indexes
                            .insert(format.id().to_string(), format.default_config(false));
                    }
                }

                // The web UI has no control for this, so what it sends back
                // may be stale. It can be changed over D-Bus.
                config.capture_clipboard = self.config().capture_clipboard;

                let result = self.save_config(config.clone(), args, state).await;
                let _ = reply.send(result.map(|()| config));
            }
            #[cfg(all(unix, feature = "dbus"))]
            BackgroundEvent::SetCaptureClipboard(capture, reply) => {
                let mut config = self.config();
                let mut result = Ok(());

                if config.capture_clipboard != capture {
                    config.capture_clipboard = capture;
                    result = self.save_config(config, args, state).await;

                    if result.is_ok() {
                        tracing::info!(capture, "Clipboard capture changed");
                    }
                }

                let _ = reply.send(result);
            }
            BackgroundEvent::Cancel(id) => {
                if tasks.cancel(&id) {
                    tracing::info!("Cancelling task {id}");
                } else {
                    tracing::warn!("No running task {id} to cancel");
                }
            }
            BackgroundEvent::Install(install_all) => {
                let config = self.config();

                let to_download = config_to_download(
                    &config,
                    &self.shared.dirs,
                    Default::default(),
                    install_all.filter.as_deref(),
                );

                let force = install_all.force;

                let mut started = false;

                for to_download in to_download {
                    let Some((shutdown, completion)) =
                        tasks.unique_task(TaskName::Build(to_download.name.clone()))
                    else {
                        continue;
                    };

                    started = true;

                    // Downloading and collecting glosses are two more steps.
                    let steps = if to_download.glosses.is_some() { 8 } else { 6 };
                    self.start_task(&completion, steps);

                    let reporter = Arc::new(EventsReporter {
                        tasks: self.tasks.clone(),
                        system_events: self.system_events.clone(),
                        name: completion.name().cloned(),
                    });

                    tokio::spawn({
                        let shared = self.shared.clone();

                        async move {
                            // Capture the completion handler so that it is dropped with the task.
                            let mut completion = completion;
                            let token = Token::default();

                            let result = cancellable(
                                &token,
                                shutdown,
                                build(reporter.clone(), &token, &shared.dirs, &to_download, force),
                            )
                            .await;

                            if token.is_set() {
                                tracing::info!("Cancelled building `{}`", to_download.name);
                                completion.set_cancelled();
                            } else if let Err(error) = result.context(Message::RebuildingDatabase) {
                                error.log();
                            }
                        }
                    });
                }

                if started {
                    self.publish(config, args, state).await?;
                }
            }
        }

        Ok(())
    }
}

/// Path and url to download.
pub struct ToDownload {
    pub name: String,
    pub url: String,
    pub index_path: Box<Path>,
    pub path: Option<Box<Path>>,
    pub format: IndexFormat,
    /// Multilingual JMdict to merge non-English glosses from.
    pub glosses: Option<GlossSource>,
}

/// Path and url of a multilingual JMdict.
pub struct GlossSource {
    pub url: String,
    pub path: Option<Box<Path>>,
}

/// Suffix of the download override id for an index's gloss source, as in
/// `--path jmdict.glosses=JMdict.gz`.
const GLOSSES_SUFFIX: &str = ".glosses";

/// Download override paths.
#[derive(Default)]
pub struct DownloadOverrides<'a> {
    overrides: HashMap<&'a str, &'a Path>,
}

impl<'a> DownloadOverrides<'a> {
    /// Insert a download override.
    pub fn insert<P>(&mut self, id: &'a str, path: &'a P)
    where
        P: ?Sized + AsRef<Path>,
    {
        self.overrides.insert(id, path.as_ref());
    }

    /// Get an individual override.
    fn get(&self, id: &str) -> Option<&'a Path> {
        self.overrides.get(id).copied()
    }
}

/// Convert configuration into indexes that should be downloaded and built.
///
/// Without a `filter` only enabled indexes are included. With one, exactly the
/// named indexes are included whether enabled or not, since the config page can
/// request an install of a disabled index.
pub fn config_to_download(
    config: &Config,
    dirs: &Dirs,
    overrides: DownloadOverrides<'_>,
    filter: Option<&[String]>,
) -> Vec<ToDownload> {
    let mut downloads = Vec::new();

    for (id, index) in &config.indexes {
        let included = match filter {
            Some(filter) => filter.contains(id),
            None => index.enabled,
        };

        if !included {
            continue;
        }

        let path = overrides
            .get(id.as_str())
            .or_else(|| index.path().map(Path::new))
            .map(|p| p.into());

        let glosses = index.gloss_url().map(|url| GlossSource {
            url: url.to_owned(),
            path: overrides
                .get(&format!("{id}{GLOSSES_SUFFIX}"))
                .map(|p| p.into()),
        });

        downloads.push(ToDownload {
            name: id.into(),
            url: index.url.clone(),
            index_path: dirs.index_path(id).into(),
            path,
            format: index.format,
            glosses,
        });
    }

    downloads
}

/// Build the database in the background.
#[must_use = "Must check that the build completed before proceeding"]
pub(crate) async fn build(
    reporter: Arc<dyn Reporter>,
    shutdown: &Token,
    dirs: &Dirs,
    download: &ToDownload,
    force: bool,
) -> Result<bool> {
    ensure_parent_dir(&download.index_path).await?;

    let result = lib::data::open(&download.index_path);

    match result {
        Ok(data) => match database::Index::open(data) {
            Ok(..) => {
                if !force {
                    tracing::info!(
                        "Dictionary already exists at {}",
                        download.index_path.display()
                    );
                    return Ok(false);
                } else {
                    tracing::info!(
                        "Dictionary already exists at {} (forcing rebuild)",
                        download.index_path.display()
                    );
                }
            }
            Err(error) => {
                tracing::warn!(
                    "Rebuilding since exists, but could not open: {error}: {}",
                    download.index_path.display()
                );
            }
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => {
            return Err(e).context(Message::OpeningIndex(download.index_path.to_path_buf()));
        }
    }

    let (path, data) = read_or_download(
        &*reporter,
        shutdown,
        download.path.as_deref(),
        dirs,
        &download.url,
        force,
    )
    .await
    .context(Message::ReadingDictionary)?;

    tracing::info!("Loading `{}` from {}", download.name, path.display());

    let glosses = match &download.glosses {
        Some(glosses) => {
            let (path, data) = read_or_download(
                &*reporter,
                shutdown,
                glosses.path.as_deref(),
                dirs,
                &glosses.url,
                force,
            )
            .await
            .context(Message::ReadingGlosses)?;

            tracing::info!(
                "Merging glosses into `{}` from {}",
                download.name,
                path.display()
            );

            Some(data)
        }
        None => None,
    };

    let start = Instant::now();
    let kind = download.format;
    let name = download.name.clone();

    ensure_running(shutdown)?;

    let buf = tokio::task::spawn_blocking({
        let reporter = reporter.clone();
        let shutdown = shutdown.clone();
        move || {
            let utf8 = || str::from_utf8(&data[..]).context(Message::DecodingDictionary);

            let input = match kind {
                IndexFormat::Jmdict => Input::Jmdict {
                    jmdict: utf8()?,
                    glosses: glosses
                        .as_deref()
                        .map(str::from_utf8)
                        .transpose()
                        .context(Message::DecodingGlosses)?,
                },
                IndexFormat::Kanjidic2 => Input::Kanjidic2(utf8()?),
                IndexFormat::Jmnedict => Input::Jmnedict(utf8()?),
                IndexFormat::Kradfile => Input::Kradfile(&data[..]),
            };

            database::build(&*reporter, &shutdown, &name, input)
                .with_context(|| Message::BuildingIndex(name.clone()))
        }
    })
    .await
    .context(Message::BlockingTask)??;

    let duration = Instant::now().duration_since(start);

    reporter.instrument_start(
        module_path!(),
        &format_args!("Saving to {}", download.index_path.display()),
        None,
    );

    ensure_running(shutdown)?;

    // Replaced in one step, so that an interrupted save leaves the previous
    // index in place rather than a truncated one.
    write_atomic(&download.index_path, buf.as_slice().to_vec())
        .await
        .with_context(|| Message::Path(download.index_path.to_path_buf()))?;

    tracing::info!(
        "Took {duration:?} to build index at {}",
        download.index_path.display()
    );

    reporter.instrument_end(0);
    Ok(true)
}

/// Drive `future`, setting `token` once `shutdown` is signalled so that the
/// future can wind down.
async fn cancellable<F>(token: &Token, shutdown: oneshot::Receiver<()>, future: F) -> F::Output
where
    F: std::future::Future,
{
    tokio::pin!(future);

    tokio::select! {
        output = &mut future => output,
        Ok(()) = shutdown => {
            token.set();
            future.await
        }
    }
}

fn ensure_running(shutdown: &Token) -> Result<()> {
    if shutdown.is_set() {
        return Err(Message::Cancelled.into());
    }

    Ok(())
}

async fn write_atomic<T>(path: &Path, data: T) -> Result<T>
where
    T: 'static + Send + AsRef<[u8]>,
{
    let parent = ensure_parent_dir(path).await?.to_owned();
    let path = path.to_owned();

    tokio::task::spawn_blocking(move || {
        let mut file =
            NamedTempFile::new_in(parent).with_context(|| Message::Writing(path.clone()))?;
        std::io::Write::write_all(&mut file, data.as_ref())
            .with_context(|| Message::Writing(path.clone()))?;
        file.persist(&path)
            .with_context(|| Message::Writing(path.clone()))?;
        Ok(data)
    })
    .await
    .context(Message::BlockingTask)?
}

async fn read_or_download(
    reporter: &dyn Reporter,
    shutdown: &Token,
    path: Option<&Path>,
    dirs: &Dirs,
    url: &str,
    force: bool,
) -> Result<(PathBuf, Vec<u8>)> {
    let (path, bytes) = match path {
        Some(path) => {
            let bytes = fs::read(path)
                .await
                .with_context(|| Message::Reading(path.to_owned()))?;
            (path.to_owned(), bytes)
        }
        None => {
            let Some((_, name)) = url.rsplit_once('/') else {
                return Err(Message::UrlMissingName(url.to_owned()).into());
            };

            let hash = crate::hash::hash(url);
            let path = dirs.cache_dir(format!("{hash:08x}-{name}"));

            let bytes = if !path.is_file() || force {
                download(reporter, shutdown, url, &path)
                    .await
                    .with_context(|| Message::Downloading {
                        url: url.to_owned(),
                        path: path.clone(),
                    })?
            } else {
                fs::read(&path)
                    .await
                    .with_context(|| Message::Reading(path.clone()))?
            };

            (path, bytes)
        }
    };

    reporter.instrument_end(bytes.len());

    let mut input = GzDecoder::new(&bytes[..]);
    let mut bytes = Vec::new();
    input
        .read_to_end(&mut bytes)
        .with_context(|| Message::Path(path.clone()))?;
    Ok((path, bytes))
}

#[cfg(not(feature = "reqwest"))]
async fn download(_: &dyn Reporter, _: &Token, _: &str, _: &Path) -> Result<Vec<u8>> {
    Err(Message::DownloadingUnsupported.into())
}

#[cfg(feature = "reqwest")]
async fn download(
    reporter: &dyn Reporter,
    shutdown: &Token,
    url: &str,
    path: &Path,
) -> Result<Vec<u8>> {
    use reqwest::Method;

    tracing::info!("Downloading {url} to {}", path.display());

    let client = reqwest::ClientBuilder::new()
        .build()
        .context(Message::BuildingClient)?;

    let request = client
        .request(Method::GET, url)
        .header("User-Agent", crate::USER_AGENT)
        .build()
        .context(Message::BuildingRequest)?;

    let mut response = client
        .execute(request)
        .await
        .context(Message::SendingRequest)?;

    let total = response
        .content_length()
        .map(|n| usize::try_from(n).unwrap_or(usize::MAX));

    let mut data = Vec::new();

    reporter.instrument_start(module_path!(), &format!("Downloading {url}"), total);

    while let Some(chunk) = response.chunk().await.context(Message::ReadingResponse)? {
        ensure_running(shutdown)?;
        data.extend_from_slice(chunk.as_ref());
        reporter.instrument_progress(chunk.as_ref().len());
    }

    // Only a complete download is cached, so a cancelled one is fetched
    // again rather than read back truncated.
    write_atomic(path, data).await
}

async fn ensure_parent_dir(path: &Path) -> Result<&Path> {
    let Some(parent) = path.parent() else {
        return Err(Message::MissingParent(path.to_owned()).into());
    };

    let is_dir = match fs::metadata(parent).await {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Ok(metadata) if !metadata.is_dir() => false,
        _ => true,
    };

    if !is_dir {
        fs::create_dir_all(parent)
            .await
            .with_context(|| Message::Creating(parent.to_owned()))?;
    }

    Ok(parent)
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Write;
    use std::path::Path;
    use std::sync::Arc;

    use flate2::write::GzEncoder;
    use flate2::Compression;
    use lib::config::{Config, IndexFormat};
    use lib::database::Database;
    use lib::reporter::EmptyReporter;
    use lib::token::Token;
    use lib::Dirs;
    use tokio::sync::mpsc::UnboundedReceiver;

    use super::{
        build, config_to_download, Background, BackgroundEvent, DownloadOverrides, Install, State,
        ToDownload,
    };
    use crate::system::SystemEvents;
    use crate::tasks::Tasks;
    use crate::Args;

    fn kradfile(dir: &Path) -> ToDownload {
        let source = dir.join("kradfile.gz");
        let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
        encoder.write_all(b"# empty\n").unwrap();
        std::fs::write(&source, encoder.finish().unwrap()).unwrap();

        ToDownload {
            name: "kradfile".into(),
            url: String::new(),
            index_path: dir.join("index").join("kradfile.bin").into(),
            path: Some(source.into()),
            format: IndexFormat::Kradfile,
            glosses: None,
        }
    }

    #[tokio::test]
    async fn cancelled_build_keeps_existing_index() {
        let dir = tempfile::tempdir().unwrap();
        let dirs = Dirs::open().unwrap();
        let download = kradfile(dir.path());

        assert!(build(
            Arc::new(EmptyReporter),
            &Token::default(),
            &dirs,
            &download,
            false
        )
        .await
        .unwrap());
        let built = std::fs::read(&download.index_path).unwrap();

        let token = Token::default();
        token.set();

        assert!(
            build(Arc::new(EmptyReporter), &token, &dirs, &download, true)
                .await
                .is_err()
        );
        assert_eq!(std::fs::read(&download.index_path).unwrap(), built);

        let parent = download.index_path.parent().unwrap();
        assert_eq!(std::fs::read_dir(parent).unwrap().count(), 1);
    }

    fn config() -> Config {
        let mut config = Config::default();

        for format in IndexFormat::all() {
            config.indexes.insert(
                format.id().to_owned(),
                format.default_config(format == IndexFormat::Jmdict),
            );
        }

        config
    }

    fn names(config: &Config, filter: Option<&[String]>) -> Vec<String> {
        let dirs = Dirs::open().expect("dirs");
        config_to_download(config, &dirs, DownloadOverrides::default(), filter)
            .into_iter()
            .map(|d| d.name)
            .collect()
    }

    #[test]
    fn skips_disabled_without_filter() {
        assert_eq!(names(&config(), None), ["jmdict"]);
    }

    #[test]
    fn filter_includes_disabled() {
        let filter = ["kanjidic2".to_owned()];
        assert_eq!(names(&config(), Some(&filter)), ["kanjidic2"]);
    }

    #[test]
    fn local_path_unless_overridden() {
        let mut config = config();
        let jmdict = config.indexes.get_mut("jmdict").expect("jmdict");
        jmdict.path = Some("/local/JMdict_e.gz".to_owned());

        let dirs = Dirs::open().expect("dirs");
        let paths = |overrides| {
            config_to_download(&config, &dirs, overrides, None)
                .into_iter()
                .map(|d| d.path.map(|p| p.display().to_string()))
                .collect::<Vec<_>>()
        };

        assert_eq!(
            paths(DownloadOverrides::default()),
            [Some("/local/JMdict_e.gz".to_owned())]
        );

        let mut overrides = DownloadOverrides::default();
        overrides.insert("jmdict", "/cli/JMdict_e.gz");
        assert_eq!(paths(overrides), [Some("/cli/JMdict_e.gz".to_owned())]);
    }

    const ARGS: Args = Args {
        index: Vec::new(),
        command: None,
    };

    /// A service with its directories in `dir`, whose events are left to the
    /// caller to handle.
    pub(crate) fn service(
        dir: &Path,
        config: Config,
    ) -> (Background, State, UnboundedReceiver<BackgroundEvent>) {
        let database = Database::open([], &config).unwrap();
        let system_events = SystemEvents::new();
        let (_, log) = crate::log::new(system_events.clone());
        let (channel, receiver) = tokio::sync::mpsc::unbounded_channel();

        let (background, state) = Background::new(
            Dirs::in_root(dir),
            channel,
            config,
            database,
            system_events,
            None,
            log,
        );

        (background, state, receiver)
    }

    /// Only the kradfile, enabled and built from a local file.
    fn kradfile_config(dir: &Path) -> Config {
        let source = kradfile(dir).path.unwrap();
        let mut config = config();
        config.indexes.retain(|id, _| id == "kradfile");
        let index = config.indexes.get_mut("kradfile").unwrap();
        index.enabled = true;
        index.path = Some(source.to_str().unwrap().to_owned());
        config
    }

    #[tokio::test]
    async fn saving_while_installing_does_not_save_it() {
        let dir = tempfile::tempdir().unwrap();
        let dirs = Dirs::in_root(dir.path());
        let mut config = kradfile_config(dir.path());
        let (background, state, mut receiver) = service(dir.path(), config.clone());
        let mut tasks = Tasks::new();

        background.install(Install::default());
        let event = receiver.recv().await.unwrap();
        background
            .handle_event(event, &ARGS, &mut tasks, &state)
            .await
            .unwrap();

        config.ocr = false;

        let (saved, ()) = tokio::join!(background.update_config(config), async {
            let event = receiver.recv().await.unwrap();
            background
                .handle_event(event, &ARGS, &mut tasks, &state)
                .await
                .unwrap();
        });

        let saved = saved.unwrap();
        assert!(!saved.ocr);

        // The build is not over until its completion has been handled.
        assert_eq!(
            background.installing().into_iter().collect::<Vec<_>>(),
            ["kradfile"]
        );

        let text = std::fs::read_to_string(dirs.config_path()).unwrap();
        assert!(!text.contains("installing"), "{text}");

        let loaded = Config::load(&dirs).unwrap();
        assert!(loaded.is_enabled("kradfile"));
        assert_eq!(loaded, saved);

        let completed = tasks.wait().await.unwrap();
        background.complete_task(completed, &ARGS, &state).await;

        assert!(background.installing().is_empty());
        assert_eq!(background.config(), saved);
    }

    #[tokio::test]
    async fn failed_save_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        // Nothing can be written inside of a file, not even by root.
        std::fs::write(dir.path().join("config"), b"").unwrap();

        let config = kradfile_config(dir.path());
        let (background, state, mut receiver) = service(dir.path(), config.clone());
        let mut tasks = Tasks::new();

        let mut changed = config.clone();
        changed.ocr = false;

        let (result, ()) = tokio::join!(background.update_config(changed), async {
            let event = receiver.recv().await.unwrap();
            background
                .handle_event(event, &ARGS, &mut tasks, &state)
                .await
                .unwrap();
        });

        let error = result.unwrap_err().to_string();
        assert!(error.contains("Saving configuration to disk"), "{error}");
        assert_eq!(background.config(), config);

        #[cfg(all(unix, feature = "dbus"))]
        {
            let (result, ()) = tokio::join!(background.set_capture_clipboard(true), async {
                let event = receiver.recv().await.unwrap();
                background
                    .handle_event(event, &ARGS, &mut tasks, &state)
                    .await
                    .unwrap();
            });

            assert!(result.is_err());
            assert!(!background.capture_clipboard());
            assert_eq!(background.config(), config);
        }
    }

    /// The D-Bus integration is polled by the same `select!` as the events, so
    /// it makes no progress while one is being handled.
    #[cfg(all(unix, feature = "dbus"))]
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn capture_is_toggled_while_busy() {
        use std::pin::pin;
        use std::time::Duration;

        const TOGGLES: usize = 201;

        let dir = tempfile::tempdir().unwrap();
        let config = kradfile_config(dir.path());
        let (background, state, mut receiver) = service(dir.path(), config.clone());

        let mut clients = tokio::task::JoinSet::new();

        for _ in 0..3 {
            let background = background.clone();
            let config = config.clone();

            clients.spawn(async move {
                loop {
                    background.install(Install::default());
                    let _ = background.update_config(config.clone()).await;
                    background.database();
                }
            });
        }

        let run = async {
            let mut tasks = Tasks::new();

            let mut toggles = pin!(async {
                for n in 0..TOGGLES {
                    background.set_capture_clipboard(n % 2 == 0).await.unwrap();
                }
            });

            loop {
                tokio::select! {
                    _ = toggles.as_mut() => break,
                    Some(event) = receiver.recv() => {
                        background.handle_event(event, &ARGS, &mut tasks, &state).await.unwrap();
                    }
                    completed = tasks.wait() => {
                        background.complete_task(completed.unwrap(), &ARGS, &state).await;
                    }
                }
            }

            tasks.finish().await;
        };

        tokio::time::timeout(Duration::from_secs(60), run)
            .await
            .expect("the event loop should not hang");

        assert!(background.config().capture_clipboard);
        assert!(
            Config::load(&Dirs::in_root(dir.path()))
                .unwrap()
                .capture_clipboard
        );
    }
}
