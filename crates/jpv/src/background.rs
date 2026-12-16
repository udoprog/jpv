use std::collections::HashMap;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::str::{self, Utf8Error};
use std::sync::atomic::{AtomicBool, Ordering};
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
use tokio::sync::{oneshot, watch, Mutex, RwLock};
use tokio::task::JoinError;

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
    #[cfg(all(unix, feature = "dbus"))]
    #[message("Failed to save the configuration")]
    SavingConfiguration,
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

pub(crate) struct Mutable {
    config: Config,
    database: Database,
}

impl Mutable {
    /// Re-open the underlying database.
    pub(crate) fn reopen_database(&mut self, indexes: &[PathBuf], dirs: &Dirs) -> Result<()> {
        let indexes = data::open_from_args(indexes, dirs).context(Message::OpeningDatabaseFiles)?;
        let db = lib::database::Database::open(indexes, &self.config)
            .context(Message::OpeningDatabase)?;
        self.database = db;
        Ok(())
    }
}

/// Configuration to install.
#[derive(Default)]
pub struct Install {
    /// Limit configurations to the specified indexes.
    pub(crate) filter: Option<Vec<String>>,
    /// Force configuration.
    pub(crate) force: bool,
}

/// Events emitted by modifying the background service.
pub enum BackgroundEvent {
    /// Save configuration file.
    SaveConfig(Config, oneshot::Sender<()>),
    /// Force a database rebuild.
    Install(Install),
    /// Cancel the task with the given id.
    Cancel(String),
}

struct Shared {
    dirs: Dirs,
    tesseract: Option<Mutex<tesseract::Tesseract>>,
    ocr: AtomicBool,
    /// Whether the clipboard is captured.
    capture_clipboard: watch::Sender<bool>,
}

#[derive(Clone)]
pub struct Background {
    shared: Arc<Shared>,
    channel: UnboundedSender<BackgroundEvent>,
    system_events: SystemEvents,
    mutable: Arc<RwLock<Mutable>>,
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
    ) -> Result<Self> {
        let tesseract = tesseract.map(Mutex::new);

        Ok(Self {
            shared: Arc::new(Shared {
                dirs,
                tesseract,
                ocr: AtomicBool::new(config.ocr),
                capture_clipboard: watch::Sender::new(config.capture_clipboard),
            }),
            channel,
            system_events,
            mutable: Arc::new(RwLock::new(Mutable { config, database })),
            tasks: Arc::new(StdMutex::new(BackgroundTasks::default())),
            log,
        })
    }

    /// Get tesseract API handle.
    pub(crate) fn tesseract(&self) -> Option<&Mutex<tesseract::Tesseract>> {
        if !self.shared.ocr.load(Ordering::SeqCst) {
            return None;
        }

        self.shared.tesseract.as_ref()
    }

    /// Get the current log backfill.
    pub(crate) fn log(&self) -> Vec<api::OwnedLogEntry> {
        self.log.read()
    }

    /// Update the configuration on behalf of the web UI.
    ///
    /// The web UI has no control for `capture_clipboard`, so a config it sends
    /// back may carry a stale value. Keep the current one, which can be changed
    /// over D-Bus.
    pub(crate) async fn update_config_from_web(&self, mut config: Config) -> Option<Config> {
        config.capture_clipboard = *self.shared.capture_clipboard.borrow();
        self.update_config(config).await
    }

    /// Update current configuration.
    pub(crate) async fn update_config(&self, mut config: Config) -> Option<Config> {
        let (sender, receiver) = oneshot::channel();

        // Complement missing index formats.
        for format in IndexFormat::all() {
            if !config.indexes.contains_key(format.id()) {
                config
                    .indexes
                    .insert(format.id().to_string(), format.default_config(false));
            }
        }

        let _ = self
            .channel
            .send(BackgroundEvent::SaveConfig(config.clone(), sender));

        if receiver.await.is_err() {
            return None;
        }

        self.shared.ocr.store(config.ocr, Ordering::SeqCst);
        self.shared
            .capture_clipboard
            .send_replace(config.capture_clipboard);
        self.mutable.write().await.config = config.clone();
        self.system_events.send(system::Event::Refresh);
        Some(config)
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
        self.shared.capture_clipboard.send_replace(capture);

        let mut config = self.config().await;

        if config.capture_clipboard == capture {
            return Ok(());
        }

        config.capture_clipboard = capture;

        if self.update_config(config).await.is_none() {
            return Err(Message::SavingConfiguration.into());
        }

        tracing::info!(capture, "Clipboard capture changed");
        Ok(())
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

    fn lock_tasks(&self) -> MutexGuard<'_, BackgroundTasks> {
        self.tasks.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Access current configuration.
    pub(crate) async fn config(&self) -> Config {
        self.mutable.read().await.config.clone()
    }

    /// Access the database currently in use.
    pub(crate) async fn database(&self) -> Database {
        self.mutable.read().await.database.clone()
    }

    /// Mark the given task as completed.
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

    /// Mark the given task as completed.
    pub(crate) fn complete_task(&self, completed: CompletedTask) {
        let Some(name) = completed.name() else {
            return;
        };

        let Some(task) = self.lock_tasks().progress.remove(name) else {
            return;
        };

        self.system_events
            .send(system::Event::TaskCompleted(system::TaskCompleted {
                id: task.id,
                name: task.name,
                cancelled: completed.cancelled(),
            }));
    }

    /// Handle a background event.
    pub(crate) async fn handle_event(
        &self,
        event: BackgroundEvent,
        args: &Args,
        tasks: &mut Tasks,
    ) -> Result<()> {
        macro_rules! report {
            ($($result:expr),* $(,)?) => {{
                $(
                    if let Err(error) = $result {
                        error.log();
                    }
                )*
            }};
        }

        match event {
            BackgroundEvent::SaveConfig(config, callback) => {
                let path = self.shared.dirs.config_path();

                let config_dir = self.shared.dirs.config_dir().to_owned();
                let new_config = config.clone();

                let task = async {
                    ensure_parent_dir(&path).await?;

                    tokio::task::spawn_blocking(move || {
                        let config = lib::toml::to_string_pretty(&config)
                            .context(Message::SerializingConfiguration)?;

                        let mut tempfile = NamedTempFile::new_in(&config_dir)
                            .with_context(|| Message::Writing(path.clone()))?;
                        std::io::copy(&mut config.as_bytes(), &mut tempfile)
                            .with_context(|| Message::Writing(path.clone()))?;
                        tempfile
                            .persist(&path)
                            .with_context(|| Message::Writing(path.clone()))?;
                        tracing::info!("Wrote new configuration to {}", path.display());
                        Ok::<_, Error>(())
                    })
                    .await
                    .context(Message::BlockingTask)?
                };

                let task1 = task.await.context(Message::SavingConfigurationToDisk);

                let mut mutable = self.mutable.write().await;
                mutable.config = new_config;
                let task2 = mutable
                    .reopen_database(&args.index[..], &self.shared.dirs)
                    .context(Message::ReopeningDatabase);

                report!(task1, task2);
                let _ = callback.send(());
            }
            BackgroundEvent::Cancel(id) => {
                if tasks.cancel(&id) {
                    tracing::info!("Cancelling task {id}");
                } else {
                    tracing::warn!("No running task {id} to cancel");
                }
            }
            BackgroundEvent::Install(install_all) => {
                let config = self.config().await;

                let to_download = config_to_download(
                    &config,
                    &self.shared.dirs,
                    Default::default(),
                    install_all.filter.as_deref(),
                );

                let force = install_all.force;

                let mut installing = Vec::new();

                for to_download in to_download {
                    let Some((shutdown, completion)) =
                        tasks.unique_task(TaskName::Build(to_download.name.clone()))
                    else {
                        return Ok(());
                    };

                    installing.push(to_download.name.clone());

                    // Downloading and collecting glosses are two more steps.
                    let steps = if to_download.glosses.is_some() { 8 } else { 6 };
                    self.start_task(&completion, steps);

                    let mutable = self.mutable.clone();
                    let index = args.index.clone();

                    let reporter = Arc::new(EventsReporter {
                        tasks: self.tasks.clone(),
                        system_events: self.system_events.clone(),
                        name: completion.name().cloned(),
                    });

                    tokio::spawn({
                        let shared = self.shared.clone();
                        let system_events = self.system_events.clone();

                        async move {
                            // Capture the completion handler so that it is dropped with the task.
                            let mut completion = completion;
                            let token = Token::default();

                            let task1 = cancellable(
                                &token,
                                shutdown,
                                build(reporter.clone(), &token, &shared.dirs, &to_download, force),
                            )
                            .await;

                            let task1 = if token.is_set() {
                                tracing::info!("Cancelled building `{}`", to_download.name);
                                completion.set_cancelled();
                                Ok(false)
                            } else {
                                task1.context(Message::RebuildingDatabase)
                            };

                            let mut mutable = mutable.write().await;
                            mutable.config.set_installing(&to_download.name, false);
                            let task2 = mutable
                                .reopen_database(&index[..], &shared.dirs)
                                .context(Message::ReopeningDatabase);

                            report!(task1, task2);
                            system_events.send(system::Event::Refresh);
                        }
                    });
                }

                if !installing.is_empty() {
                    let mut mutable = self.mutable.write().await;

                    for id in installing {
                        mutable.config.set_installing(&id, true);
                    }

                    mutable
                        .reopen_database(&args.index[..], &self.shared.dirs)
                        .context(Message::ReopeningDatabase)?;

                    self.system_events.send(system::Event::Refresh);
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
/// named indexes are included whether enabled or not, since the config page
/// requests an install of an index before the configuration enabling it has
/// been saved.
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

    // SAFETY: We are the only ones calling this function now.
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
mod tests {
    use std::io::Write;
    use std::path::Path;
    use std::sync::Arc;

    use flate2::write::GzEncoder;
    use flate2::Compression;
    use lib::config::{Config, IndexFormat};
    use lib::reporter::EmptyReporter;
    use lib::token::Token;
    use lib::Dirs;

    use super::{build, config_to_download, DownloadOverrides, ToDownload};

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
}
