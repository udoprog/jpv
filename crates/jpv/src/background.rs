use std::collections::{BTreeSet, HashMap};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::str::{self, Utf8Error};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::sync::{Mutex as StdMutex, MutexGuard, PoisonError};
#[cfg(feature = "reqwest")]
use std::time::Duration;
use std::time::Instant;

use because::Context;
use bytes::Bytes;
use flate2::read::GzDecoder;
use lib::config::{Config, IndexFormat};
use lib::database::{self, Database, Input};
use lib::reporter::Reporter;
use lib::token::Token;
use lib::{api, data, Dirs};
use rand::distr::{Alphanumeric, SampleString};
#[cfg(unix)]
use terrarium::unix::OpenOptionsExt;
use terrarium::{Filesystem, OpenOptions};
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
    #[message("Decompressing")]
    Decompressing,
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
    fs: Filesystem,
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
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        fs: Filesystem,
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
                fs,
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

    /// The filesystem everything but the indexes is read from.
    pub(crate) fn fs(&self) -> &Filesystem {
        &self.shared.fs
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
                let indexes = data::open_from_args(&shared.fs, &indexes, &shared.dirs)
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
        self.write_config(&config)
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

    async fn write_config(&self, config: &Config) -> Result<()> {
        let path = self.shared.dirs.config_path();

        let config =
            lib::toml::to_string_pretty(config).context(Message::SerializingConfiguration)?;

        write_atomic(&self.shared.fs, &path, config).await?;
        tracing::info!("Wrote new configuration to {}", path.display());
        Ok(())
    }

    /// Handle a background event.
    pub(crate) async fn handle_event(
        &self,
        event: BackgroundEvent,
        args: &Args,
        tasks: &mut Tasks,
        state: &State,
    ) {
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
                            let cancel = Cancel::default();

                            let result = cancellable(
                                &cancel,
                                shutdown,
                                build(
                                    &shared.fs,
                                    reporter.clone(),
                                    &cancel,
                                    &shared.dirs,
                                    &to_download,
                                    force,
                                ),
                            )
                            .await;

                            if cancel.is_set() {
                                tracing::info!("Cancelled building `{}`", to_download.name);
                                completion.set_cancelled();
                            } else if let Err(error) = result.context(Message::RebuildingDatabase) {
                                error.log();
                            }
                        }
                    });
                }

                if started {
                    if let Err(error) = self.publish(config, args, state).await {
                        error.log();
                    }
                }
            }
        }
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
    fs: &Filesystem,
    reporter: Arc<dyn Reporter>,
    cancel: &Cancel,
    dirs: &Dirs,
    download: &ToDownload,
    force: bool,
) -> Result<bool> {
    tokio::task::spawn_blocking({
        let fs = fs.clone();
        let path = download.index_path.clone();
        move || ensure_parent_dir(&fs, &path).map(drop)
    })
    .await
    .context(Message::BlockingTask)??;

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
        Err(error) => {
            tracing::warn!(
                "Rebuilding since exists, but could not open: {error}: {}",
                download.index_path.display()
            );
        }
    }

    let (path, data) = read_or_download(
        fs,
        &*reporter,
        cancel,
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
                fs,
                &*reporter,
                cancel,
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

    cancel.ensure_running()?;

    let buf = tokio::task::spawn_blocking({
        let reporter = reporter.clone();
        let shutdown = cancel.token.clone();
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

    cancel.ensure_running()?;

    // Replaced in one step, so that an interrupted save leaves the previous
    // index in place rather than a truncated one.
    write_atomic(fs, &download.index_path, buf.as_slice().to_vec())
        .await
        .with_context(|| Message::Path(download.index_path.to_path_buf()))?;

    tracing::info!(
        "Took {duration:?} to build index at {}",
        download.index_path.display()
    );

    reporter.instrument_end(0);
    Ok(true)
}

/// Tells a build to stop.
///
/// Blocking code polls the token, while async code can also wait for the signal
/// and so stop in the middle of something which makes no progress.
#[derive(Default)]
pub(crate) struct Cancel {
    token: Token,
    signal: watch::Sender<bool>,
}

impl Cancel {
    fn set(&self) {
        self.token.set();
        self.signal.send_replace(true);
    }

    fn is_set(&self) -> bool {
        self.token.is_set()
    }

    fn ensure_running(&self) -> Result<()> {
        if self.is_set() {
            return Err(Message::Cancelled.into());
        }

        Ok(())
    }

    #[cfg(feature = "reqwest")]
    async fn wait(&self) {
        // Only fails once the sender is gone, and it is borrowed here.
        let _ = self.signal.subscribe().wait_for(|set| *set).await;
    }
}

/// Drive `future`, setting `cancel` once `shutdown` is signalled so that the
/// future can wind down.
async fn cancellable<F>(cancel: &Cancel, shutdown: oneshot::Receiver<()>, future: F) -> F::Output
where
    F: std::future::Future,
{
    tokio::pin!(future);

    tokio::select! {
        output = &mut future => output,
        Ok(()) = shutdown => {
            cancel.set();
            future.await
        }
    }
}

async fn write_atomic<T>(fs: &Filesystem, path: &Path, data: T) -> Result<T>
where
    T: 'static + Send + AsRef<[u8]>,
{
    let fs = fs.clone();
    let path = path.to_owned();

    tokio::task::spawn_blocking(move || {
        let parent = ensure_parent_dir(&fs, &path)?;
        replace(&fs, parent, &path, data.as_ref())
            .with_context(|| Message::Writing(path.clone()))?;
        Ok(data)
    })
    .await
    .context(Message::BlockingTask)?
}

/// How many names to try for a temporary file.
const TEMPORARY_NAMES: usize = 1 << 16;

/// Write `data` to a temporary file in `parent`, which only its owner can
/// access, and rename it to `path`. It is removed if that fails.
fn replace(fs: &Filesystem, parent: &Path, path: &Path, data: &[u8]) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(0o600);

    for _ in 0..TEMPORARY_NAMES {
        let name = Alphanumeric.sample_string(&mut rand::rng(), 6);
        let temporary = parent.join(format!(".tmp{name}"));

        let mut file = match fs.open_with(&temporary, &options) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(at_path(e, &temporary)),
        };

        let result = file.write_all(data).map_err(|e| at_path(e, &temporary));
        // Closed first, since an open file can keep it from being renamed.
        drop(file);

        let result = result.and_then(|()| {
            fs.rename(&temporary, path).map_err(|e| {
                io::Error::new(e.kind(), format!("failed to persist temporary file: {e}"))
            })
        });

        if result.is_err() {
            let _ = fs.remove_file(&temporary);
        }

        return result;
    }

    Err(at_path(
        io::Error::new(
            io::ErrorKind::AlreadyExists,
            "too many temporary files exist",
        ),
        parent,
    ))
}

fn at_path(error: io::Error, path: &Path) -> io::Error {
    io::Error::new(error.kind(), format!("{error} at path {path:?}"))
}

async fn read_or_download(
    fs: &Filesystem,
    reporter: &dyn Reporter,
    cancel: &Cancel,
    path: Option<&Path>,
    dirs: &Dirs,
    url: &str,
    force: bool,
) -> Result<(PathBuf, Vec<u8>)> {
    if let Some(path) = path {
        let (len, data) = read_gzip(fs, path).await?;
        reporter.instrument_end(len);
        return Ok((path.to_owned(), data));
    }

    let Some((_, name)) = url.rsplit_once('/') else {
        return Err(Message::UrlMissingName(url.to_owned()).into());
    };

    let hash = crate::hash::hash(url);
    let path = dirs.cache_dir(format!("{hash:08x}-{name}"));

    if !force && fs.is_file(&path) {
        match read_gzip(fs, &path).await {
            Ok((len, data)) => {
                reporter.instrument_end(len);
                return Ok((path, data));
            }
            Err(error) => {
                tracing::warn!("Downloading again, since the cached file is unusable: {error:#}");
            }
        }
    }

    tracing::info!("Downloading {url} to {}", path.display());

    let (len, data) = async {
        let bytes = Bytes::from(download(reporter, cancel, url).await?);
        // Decompressed before it is cached, so that something which is not a
        // dictionary is never read back.
        let data = gunzip(bytes.clone()).await?;
        cancel.ensure_running()?;
        let bytes = write_atomic(fs, &path, bytes).await?;
        Ok::<_, Error>((bytes.len(), data))
    }
    .await
    .with_context(|| Message::Downloading {
        url: url.to_owned(),
        path: path.clone(),
    })?;

    reporter.instrument_end(len);
    Ok((path, data))
}

/// Read a gzip file, returning its size on disk and its decompressed content.
async fn read_gzip(fs: &Filesystem, path: &Path) -> Result<(usize, Vec<u8>)> {
    let bytes = tokio::task::spawn_blocking({
        let fs = fs.clone();
        let path = path.to_owned();
        move || fs.read(&path).context(Message::Reading(path))
    })
    .await
    .context(Message::BlockingTask)??;
    let len = bytes.len();
    let data = gunzip(bytes.into())
        .await
        .with_context(|| Message::Path(path.to_owned()))?;
    Ok((len, data))
}

async fn gunzip(bytes: Bytes) -> Result<Vec<u8>> {
    tokio::task::spawn_blocking(move || {
        let mut data = Vec::new();
        GzDecoder::new(&bytes[..])
            .read_to_end(&mut data)
            .context(Message::Decompressing)?;
        Ok(data)
    })
    .await
    .context(Message::BlockingTask)?
}

#[cfg(not(feature = "reqwest"))]
async fn download(_: &dyn Reporter, _: &Cancel, _: &str) -> Result<Vec<u8>> {
    Err(Message::DownloadingUnsupported.into())
}

/// Download `url`, giving up as soon as `cancel` is set.
#[cfg(feature = "reqwest")]
async fn download(reporter: &dyn Reporter, cancel: &Cancel, url: &str) -> Result<Vec<u8>> {
    tokio::select! {
        result = fetch(reporter, url, Timeouts::default()) => result,
        () = cancel.wait() => Err(Message::Cancelled.into()),
    }
}

#[cfg(feature = "reqwest")]
struct Timeouts {
    connect: Duration,
    /// The longest to wait without receiving anything.
    read: Duration,
}

#[cfg(feature = "reqwest")]
impl Default for Timeouts {
    fn default() -> Self {
        Self {
            connect: Duration::from_secs(30),
            read: Duration::from_secs(60),
        }
    }
}

#[cfg(feature = "reqwest")]
async fn fetch(reporter: &dyn Reporter, url: &str, timeouts: Timeouts) -> Result<Vec<u8>> {
    use reqwest::{Method, Response};

    let client = reqwest::ClientBuilder::new()
        .connect_timeout(timeouts.connect)
        .read_timeout(timeouts.read)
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
        .and_then(Response::error_for_status)
        .context(Message::SendingRequest)?;

    let total = response
        .content_length()
        .map(|n| usize::try_from(n).unwrap_or(usize::MAX));

    let mut data = Vec::new();

    reporter.instrument_start(module_path!(), &format!("Downloading {url}"), total);

    while let Some(chunk) = response.chunk().await.context(Message::ReadingResponse)? {
        data.extend_from_slice(chunk.as_ref());
        reporter.instrument_progress(chunk.as_ref().len());
    }

    Ok(data)
}

fn ensure_parent_dir<'a>(fs: &Filesystem, path: &'a Path) -> Result<&'a Path> {
    let Some(parent) = path.parent() else {
        return Err(Message::MissingParent(path.to_owned()).into());
    };

    let is_dir = match fs.metadata(parent) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Ok(metadata) if !metadata.is_dir() => false,
        _ => true,
    };

    if !is_dir {
        fs.create_dir_all(parent)
            .with_context(|| Message::Creating(parent.to_owned()))?;
    }

    Ok(parent)
}

#[cfg(test)]
#[allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "indexes are opened from the disk"
)]
pub(crate) mod tests {
    use std::io::Write;
    use std::path::Path;
    use std::sync::Arc;

    use flate2::write::GzEncoder;
    use flate2::Compression;
    use lib::config::{Config, IndexFormat};
    use lib::database::Database;
    use lib::reporter::EmptyReporter;
    use lib::Dirs;
    use terrarium::{Filesystem, Memory};
    use tokio::sync::mpsc::UnboundedReceiver;

    use super::{
        build, config_to_download, Background, BackgroundEvent, Cancel, DownloadOverrides, Install,
        State, ToDownload,
    };
    use crate::system::SystemEvents;
    use crate::tasks::Tasks;
    use crate::Args;

    /// Building and opening an index needs the disk, since it is memory mapped.
    fn real() -> Filesystem {
        Filesystem::from(terrarium::Real::new())
    }

    fn kradfile_gz() -> Vec<u8> {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
        encoder.write_all(b"# empty\n").unwrap();
        encoder.finish().unwrap()
    }

    fn kradfile(dir: &Path) -> ToDownload {
        let source = dir.join("kradfile.gz");
        std::fs::write(&source, kradfile_gz()).unwrap();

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
            &real(),
            Arc::new(EmptyReporter),
            &Cancel::default(),
            &dirs,
            &download,
            false
        )
        .await
        .unwrap());
        let built = std::fs::read(&download.index_path).unwrap();

        let cancel = Cancel::default();
        cancel.set();

        assert!(build(
            &real(),
            Arc::new(EmptyReporter),
            &cancel,
            &dirs,
            &download,
            true
        )
        .await
        .is_err());
        assert_eq!(std::fs::read(&download.index_path).unwrap(), built);

        let parent = download.index_path.parent().unwrap();
        assert_eq!(std::fs::read_dir(parent).unwrap().count(), 1);
    }

    #[tokio::test]
    async fn rebuilds_unreadable_index() {
        let dir = tempfile::tempdir().unwrap();
        let dirs = Dirs::in_root(dir.path());
        let download = kradfile(dir.path());

        let cancel = Cancel::default();

        let fs = real();
        let build = || {
            build(
                &fs,
                Arc::new(EmptyReporter),
                &cancel,
                &dirs,
                &download,
                false,
            )
        };

        assert!(build().await.unwrap());
        let built = std::fs::read(&download.index_path).unwrap();

        // Empty, and with a name which is not UTF-8.
        let mut renamed = built.clone();
        let at = renamed
            .windows(8)
            .position(|w| w == b"kradfile")
            .expect("name");
        renamed[at] = 0xff;

        for damaged in [Vec::new(), renamed] {
            std::fs::write(&download.index_path, damaged).unwrap();
            assert!(build().await.unwrap());
            assert_eq!(std::fs::read(&download.index_path).unwrap(), built);
        }

        assert!(!build().await.unwrap());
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

    /// A service with its directories in `dir` of `fs`, whose events are left to the
    /// caller to handle.
    pub(crate) fn service(
        fs: Filesystem,
        dir: &Path,
        config: Config,
    ) -> (Background, State, UnboundedReceiver<BackgroundEvent>) {
        let database = Database::open([], &config).unwrap();
        let system_events = SystemEvents::new();
        let (_, log) = crate::log::new(system_events.clone());
        let (channel, receiver) = tokio::sync::mpsc::unbounded_channel();

        let (background, state) = Background::new(
            fs,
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
        let (background, state, mut receiver) = service(real(), dir.path(), config.clone());
        let mut tasks = Tasks::new();

        background.install(Install::default());
        let event = receiver.recv().await.unwrap();
        background
            .handle_event(event, &ARGS, &mut tasks, &state)
            .await;

        config.ocr = false;

        let (saved, ()) = tokio::join!(background.update_config(config), async {
            let event = receiver.recv().await.unwrap();
            background
                .handle_event(event, &ARGS, &mut tasks, &state)
                .await;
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

        let loaded = Config::load(&real(), &dirs).unwrap();
        assert!(loaded.is_enabled("kradfile"));
        assert_eq!(loaded, saved);

        let completed = tasks.wait().await.unwrap();
        background.complete_task(completed, &ARGS, &state).await;

        assert!(background.installing().is_empty());
        assert_eq!(background.config(), saved);
    }

    /// The names of what is in `dir`.
    fn names_in(fs: &Filesystem, dir: &Path) -> Vec<String> {
        fs.read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect()
    }

    #[tokio::test]
    async fn interrupted_save_keeps_the_old_configuration() {
        let memory = Memory::new();
        let fs = Filesystem::from(memory.clone());
        let root = Path::new("/jpv");
        let dirs = Dirs::in_root(root);

        let old = config();
        let (background, state, _receiver) = service(fs.clone(), root, old.clone());
        background
            .save_config(old.clone(), &ARGS, &state)
            .await
            .unwrap();

        let mut new = old.clone();
        new.ocr = false;

        // Fail each change made to the filesystem in turn, until none is left.
        let mut failures = 0;

        loop {
            let _ = memory.fail(failures, 1);

            let Err(error) = background.save_config(new.clone(), &ARGS, &state).await else {
                break;
            };

            assert_eq!(error.to_string(), "Saving configuration to disk");
            assert_eq!(background.config(), old);
            assert_eq!(Config::load(&fs, &dirs).unwrap(), old);
            assert_eq!(names_in(&fs, dirs.config_dir()), ["config.toml"]);
            failures += 1;
            assert!(failures < 10, "saving should succeed at some point");
        }

        // Creating, writing and renaming the temporary file.
        assert!(failures >= 3, "{failures}");
        let _ = memory.fail(0, 0);
        assert_eq!(background.config(), new);
        assert_eq!(Config::load(&fs, &dirs).unwrap(), new);
        assert_eq!(names_in(&fs, dirs.config_dir()), ["config.toml"]);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn saved_configuration_is_private() {
        use terrarium::unix::PermissionsExt;

        let fs = Filesystem::from(Memory::new());
        let root = Path::new("/jpv");
        let (background, state, _receiver) = service(fs.clone(), root, config());
        background
            .save_config(config(), &ARGS, &state)
            .await
            .unwrap();

        let metadata = fs.metadata(Dirs::in_root(root).config_path()).unwrap();
        assert_eq!(metadata.permissions().mode() & 0o777, 0o600);
    }

    #[tokio::test]
    async fn failed_save_is_reported() {
        let memory = Memory::new();
        // Nothing can be written inside of a file, not even by root.
        memory.put("/jpv/config", b"").unwrap();

        let config = config();
        let (background, state, mut receiver) =
            service(memory.into(), Path::new("/jpv"), config.clone());
        let mut tasks = Tasks::new();

        let mut changed = config.clone();
        changed.ocr = false;

        let (result, ()) = tokio::join!(background.update_config(changed), async {
            let event = receiver.recv().await.unwrap();
            background
                .handle_event(event, &ARGS, &mut tasks, &state)
                .await;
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
                    .await;
            });

            assert!(result.is_err());
            assert!(!background.capture_clipboard());
            assert_eq!(background.config(), config);
        }
    }

    #[tokio::test]
    async fn build_with_nothing_to_do_is_not_left_installing() {
        let dir = tempfile::tempdir().unwrap();
        let config = kradfile_config(dir.path());
        let (background, state, mut receiver) = service(real(), dir.path(), config);
        let mut tasks = Tasks::new();

        // The second one finds the index of the first.
        for _ in 0..2 {
            background.install(Install::default());
            let event = receiver.recv().await.unwrap();
            background
                .handle_event(event, &ARGS, &mut tasks, &state)
                .await;
            assert!(background.installing().contains("kradfile"));

            let completed = tasks.wait().await.unwrap();
            background.complete_task(completed, &ARGS, &state).await;
            assert!(background.installing().is_empty());
        }
    }

    #[tokio::test]
    async fn failed_reopen_does_not_stop_the_service() {
        let dir = tempfile::tempdir().unwrap();
        // Indexes cannot be listed in a file.
        std::fs::write(dir.path().join("data"), b"").unwrap();

        let config = kradfile_config(dir.path());
        let (background, state, mut receiver) = service(real(), dir.path(), config.clone());
        let mut tasks = Tasks::new();

        assert!(background
            .publish(config.clone(), &ARGS, &state)
            .await
            .is_err());

        background.install(Install::default());
        let event = receiver.recv().await.unwrap();
        background
            .handle_event(event, &ARGS, &mut tasks, &state)
            .await;

        let completed = tasks.wait().await.unwrap();
        background.complete_task(completed, &ARGS, &state).await;
        assert!(background.installing().is_empty());
        assert_eq!(background.config(), config);
    }

    #[cfg(feature = "reqwest")]
    mod download {
        use std::future::{pending, Future};
        use std::time::Duration;

        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        use tokio::net::TcpListener;
        use tokio::sync::mpsc;

        use super::super::{fetch, Timeouts};
        use super::*;

        enum Answer {
            Unavailable,
            Body(Vec<u8>),
            /// Send part of the body and go quiet.
            Stall,
            /// Never answer the request.
            Silence,
        }

        /// Give one answer to each connection, and refuse any beyond that.
        ///
        /// Returns the URL to download, and a channel which is sent to once
        /// each answer has been given.
        async fn serve<const N: usize>(
            answers: [Answer; N],
        ) -> (String, mpsc::UnboundedReceiver<()>) {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}/kradfile.gz", listener.local_addr().unwrap());
            let (sender, answered) = mpsc::unbounded_channel();

            tokio::spawn(async move {
                let mut open = Vec::new();

                for answer in answers {
                    let (stream, _) = listener.accept().await.unwrap();
                    let mut stream = BufReader::new(stream);
                    let mut line = String::new();

                    while stream.read_line(&mut line).await.unwrap() > 2 {
                        line.clear();
                    }

                    let (status, len, body) = match answer {
                        Answer::Unavailable => {
                            ("503 Service Unavailable", 4, Some(b"busy".to_vec()))
                        }
                        Answer::Body(body) => ("200 OK", body.len(), Some(body)),
                        Answer::Stall => ("200 OK", 1000, Some(b"hello".to_vec())),
                        Answer::Silence => ("", 0, None),
                    };

                    if let Some(body) = body {
                        let head = format!(
                            "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {len}\r\n\r\n"
                        );
                        stream.write_all(head.as_bytes()).await.unwrap();
                        stream.write_all(&body).await.unwrap();
                        stream.flush().await.unwrap();
                    }

                    open.push(stream);
                    let _ = sender.send(());
                }

                drop(listener);
                pending::<()>().await;
            });

            (url, answered)
        }

        /// Fail rather than hang, well before the real timeouts.
        async fn soon<F>(future: F) -> F::Output
        where
            F: Future,
        {
            tokio::time::timeout(Duration::from_secs(20), future)
                .await
                .expect("should not hang")
        }

        async fn try_build(dir: &Path, url: &str) -> super::super::Result<bool> {
            let download = ToDownload {
                url: url.to_owned(),
                path: None,
                ..kradfile(dir)
            };

            soon(build(
                &real(),
                Arc::new(EmptyReporter),
                &Cancel::default(),
                &Dirs::in_root(dir),
                &download,
                false,
            ))
            .await
        }

        fn cached(dir: &Path) -> Vec<Vec<u8>> {
            let Ok(entries) = std::fs::read_dir(dir.join("cache")) else {
                return Vec::new();
            };

            entries
                .map(|entry| std::fs::read(entry.unwrap().path()).unwrap())
                .collect()
        }

        fn url_config(dir: &Path, url: &str) -> Config {
            let mut config = kradfile_config(dir);
            let index = config.indexes.get_mut("kradfile").unwrap();
            index.url = url.to_owned();
            index.path = None;
            config
        }

        #[tokio::test]
        async fn error_page_is_not_cached() {
            let dir = tempfile::tempdir().unwrap();
            let (url, _answered) = serve([Answer::Unavailable, Answer::Body(kradfile_gz())]).await;

            let error = try_build(dir.path(), &url).await.unwrap_err();
            let error = format!("{error:#}");
            assert!(error.contains("503"), "{error}");
            assert!(cached(dir.path()).is_empty());

            assert!(try_build(dir.path(), &url).await.unwrap());
            assert_eq!(cached(dir.path()), [kradfile_gz()]);
        }

        #[tokio::test]
        async fn only_gzip_is_cached() {
            let dir = tempfile::tempdir().unwrap();
            let page = b"<html></html>".to_vec();
            let mut truncated = kradfile_gz();
            truncated.pop();

            let (url, _answered) = serve([
                Answer::Body(page),
                Answer::Body(truncated),
                Answer::Body(Vec::new()),
            ])
            .await;

            for _ in 0..3 {
                assert!(try_build(dir.path(), &url).await.is_err());
                assert!(cached(dir.path()).is_empty());
            }
        }

        #[tokio::test]
        async fn unusable_cached_file_is_replaced() {
            let dir = tempfile::tempdir().unwrap();
            let (url, _answered) = serve([Answer::Body(kradfile_gz())]).await;

            let hash = crate::hash::hash(&url);
            let path = Dirs::in_root(dir.path()).cache_dir(format!("{hash:08x}-kradfile.gz"));
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, b"busy").unwrap();

            assert!(try_build(dir.path(), &url).await.unwrap());
            assert_eq!(cached(dir.path()), [kradfile_gz()]);

            // Nothing answers any more, so this reads the cached file.
            std::fs::remove_file(kradfile(dir.path()).index_path).unwrap();
            assert!(try_build(dir.path(), &url).await.unwrap());
        }

        #[tokio::test]
        async fn quiet_server_times_out() {
            let (url, _answered) = serve([Answer::Stall, Answer::Silence]).await;

            for _ in 0..2 {
                let timeouts = Timeouts {
                    read: Duration::from_millis(100),
                    ..Timeouts::default()
                };

                let error = soon(fetch(&EmptyReporter, &url, timeouts))
                    .await
                    .unwrap_err();
                let error = format!("{error:#}");
                assert!(error.contains("timed out"), "{error}");
            }
        }

        #[tokio::test]
        async fn stalled_download_is_cancelled() {
            for answer in [Answer::Stall, Answer::Silence] {
                let dir = tempfile::tempdir().unwrap();
                let (url, mut answered) = serve([answer]).await;
                let config = url_config(dir.path(), &url);
                let (background, state, mut receiver) = service(real(), dir.path(), config);
                let mut tasks = Tasks::new();

                background.install(Install::default());
                let event = receiver.recv().await.unwrap();
                background
                    .handle_event(event, &ARGS, &mut tasks, &state)
                    .await;
                soon(answered.recv()).await.unwrap();

                background.cancel_task("build:kradfile".to_owned());
                let event = receiver.recv().await.unwrap();
                background
                    .handle_event(event, &ARGS, &mut tasks, &state)
                    .await;

                let completed = soon(tasks.wait()).await.unwrap();
                assert!(completed.cancelled());
                assert!(cached(dir.path()).is_empty());
            }
        }

        #[tokio::test]
        async fn stalled_download_does_not_block_shutdown() {
            let dir = tempfile::tempdir().unwrap();
            let (url, mut answered) = serve([Answer::Stall]).await;
            let config = url_config(dir.path(), &url);
            let (background, state, mut receiver) = service(real(), dir.path(), config);
            let mut tasks = Tasks::new();

            background.install(Install::default());
            let event = receiver.recv().await.unwrap();
            background
                .handle_event(event, &ARGS, &mut tasks, &state)
                .await;
            soon(answered.recv()).await.unwrap();

            soon(tasks.finish()).await;
        }

        #[tokio::test]
        async fn rebuild_all_skips_what_is_running() {
            let dir = tempfile::tempdir().unwrap();
            let (url, _answered) = serve([Answer::Stall]).await;

            let mut config = url_config(dir.path(), &url);
            let local = kradfile_config(dir.path()).indexes["kradfile"].clone();
            config.indexes.insert("a0".to_owned(), local.clone());
            config.indexes.insert("z9".to_owned(), local);

            let (background, state, mut receiver) = service(real(), dir.path(), config);
            let mut tasks = Tasks::new();

            for filter in [Some(vec!["kradfile".to_owned()]), None] {
                background.install(Install {
                    filter,
                    force: true,
                });
                let event = receiver.recv().await.unwrap();
                background
                    .handle_event(event, &ARGS, &mut tasks, &state)
                    .await;
            }

            assert_eq!(
                background.installing().into_iter().collect::<Vec<_>>(),
                ["a0", "kradfile", "z9"]
            );

            for _ in 0..2 {
                let completed = soon(tasks.wait()).await.unwrap();
                background.complete_task(completed, &ARGS, &state).await;
            }

            assert_eq!(
                background.installing().into_iter().collect::<Vec<_>>(),
                ["kradfile"]
            );

            soon(tasks.finish()).await;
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
        let (background, state, mut receiver) = service(real(), dir.path(), config.clone());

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
                        background.handle_event(event, &ARGS, &mut tasks, &state).await;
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
            Config::load(&real(), &Dirs::in_root(dir.path()))
                .unwrap()
                .capture_clipboard
        );
    }
}
