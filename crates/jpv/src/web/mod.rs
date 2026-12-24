#[cfg(feature = "bundle")]
#[path = "bundle.rs"]
mod r#impl;

#[cfg(not(feature = "bundle"))]
#[path = "api.rs"]
mod r#impl;

mod files;
mod origin;
mod ws;

mod json;

use self::json::Json;
pub(crate) use self::r#impl::{BIND, PORT};
pub(crate) use self::ws::MODULE as WS_MODULE;

use std::cmp::Reverse;
use std::collections::BTreeSet;
use std::future::Future;
use std::io;
use std::net::SocketAddr;
use std::num::TryFromIntError;
use std::path::PathBuf;

use axum::body::Body;
use axum::extract::{Path, Query};
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{middleware, Extension, Router};
use because::Context;
use lib::api;
use lib::config::Config;
use lib::database;
use musli::Encode;
use serde::Serialize;
use tokio::net::TcpListener;
use tower_http::cors::{AllowOrigin, CorsLayer};

use self::origin::Origins;

use crate::background::{Background, Install};
use crate::system;

pub(crate) type Result<T, E = Error> = std::result::Result<T, E>;

/// How many of the best phrases, names and characters a search returns each.
const SEARCH_LIMIT: usize = 1000;

/// Error raised while serving the web interface.
#[derive(because::Error)]
pub(crate) struct Error {
    #[error(boxed)]
    message: Box<Message>,
    source: Option<Box<Source>>,
}

#[derive(because::Message)]
pub(crate) enum Message {
    #[message("Reading the listening address")]
    LocalAddress,
    #[message("Serving HTTP")]
    Serving,
    #[message("Missing entry by id `{0}`")]
    MissingEntry(u32),
    #[message("Missing kanji by literal `{0}`")]
    MissingKanji(String),
    #[message("Failed to update configuration")]
    UpdatingConfiguration,
    #[message("Looking up entry `{0}`")]
    LookingUpEntry(u32),
    #[message("Looking up kanji `{0}`")]
    LookingUpKanji(String),
    #[message("Searching `{0}`")]
    Searching(String),
    #[message("Analyzing `{0}`")]
    Analyzing(String),
    #[message("Reading installed indexes")]
    ReadingInstalled,
    #[message("Sending message")]
    Sending,
    #[message("Receiving message")]
    Receiving,
    #[message("Encoding message")]
    Encoding,
    #[message("Decoding request")]
    Decoding,
    #[message("No such kanji")]
    NoSuchKanji,
    #[message("Unsupported request kind {0}")]
    UnsupportedRequest(String),
    #[message("Listing directory")]
    ListingDirectory,
    #[message("No home directory")]
    NoHomeDirectory,
    #[message("{0}: {1}")]
    PathIo(PathBuf, io::Error),
    #[message("{0}: No such directory")]
    NoSuchDirectory(PathBuf),
    #[message("{0}: Path is not valid UTF-8")]
    NotUtf8(PathBuf),
}

#[derive(Debug, because::Source)]
pub(crate) enum Source {
    Io(io::Error),
    Axum(axum::Error),
    Musli(musli::storage::Error),
    Database(database::Error),
    TryFromInt(TryFromIntError),
    Join(tokio::task::JoinError),
    Background(crate::background::Error),
}

pub(crate) fn setup(
    listener: TcpListener,
    background: Background,
    system_events: system::SystemEvents,
) -> Result<impl Future<Output = Result<()>>> {
    let local_port = listener.local_addr().context(Message::LocalAddress)?.port();
    let origins = Origins::new([local_port].into_iter().chain(PORT));

    let app = self::r#impl::router()
        .layer(middleware::from_fn_with_state(
            origins.clone(),
            origin::guard,
        ))
        .layer(Extension(origins))
        .layer(Extension(background))
        .layer(Extension(system_events));

    let service = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    );

    Ok(async move {
        service.await.context(Message::Serving)?;
        Ok(())
    })
}

fn common_routes(router: Router) -> Router {
    router
        .route("/api/version", get(version).layer(public()))
        .route("/api/config", get(config).post(update_config))
        .route("/api/rebuild", post(rebuild))
        .route("/api/analyze", get(analyze).layer(public()))
        .route("/api/search", get(search).layer(public()))
        .route("/api/entry/{sequence}", get(entry).layer(public()))
        .route("/api/kanji/{literal}", get(kanji).layer(public()))
        .route("/ws", get(ws::entry))
}

/// Lets any site read a read-only endpoint, such as the browser extension
/// does from the pages it runs in.
fn public() -> CorsLayer {
    CorsLayer::new()
        .allow_origin(AllowOrigin::any())
        .allow_methods([Method::GET, Method::HEAD])
}

type RequestResult<T> = std::result::Result<T, RequestError>;

struct RequestError {
    error: Error,
    status: Option<StatusCode>,
}

impl RequestError {
    fn not_found(message: Message) -> Self {
        Self {
            error: Error::from(message),
            status: Some(StatusCode::NOT_FOUND),
        }
    }
}

impl From<Error> for RequestError {
    #[inline]
    fn from(error: Error) -> Self {
        Self {
            error,
            status: None,
        }
    }
}

async fn entry(
    Path(sequence): Path<u32>,
    Extension(bg): Extension<Background>,
) -> RequestResult<Json<api::OwnedEntryResponse>> {
    let db = bg.database();

    let Some(entry) = db
        .sequence_to_entry(sequence)
        .context(Message::LookingUpEntry(sequence))?
    else {
        return Err(RequestError::not_found(Message::MissingEntry(sequence)));
    };

    Ok(Json(api::OwnedEntryResponse {
        entry: lib::to_owned(entry),
    }))
}

async fn kanji(
    Path(literal): Path<String>,
    Extension(bg): Extension<Background>,
) -> RequestResult<Json<api::OwnedKanjiResponse>> {
    let Some(kanji) = handle_kanji(&bg.database(), &literal)? else {
        return Err(RequestError::not_found(Message::MissingKanji(literal)));
    };

    Ok(Json(kanji))
}

fn handle_kanji(db: &database::Database, literal: &str) -> Result<Option<api::OwnedKanjiResponse>> {
    let Some(entry) = db
        .literal_to_kanji(literal)
        .with_context(|| Message::LookingUpKanji(literal.to_owned()))?
    else {
        return Ok(None);
    };

    let radicals = db
        .literal_to_radicals(literal)
        .with_context(|| Message::LookingUpKanji(literal.to_owned()))?
        .map(|e| e.radicals)
        .unwrap_or_default();

    let mut radicals_without_entry = Vec::new();

    for &radical in &radicals {
        let entry = db
            .literal_to_kanji(radical)
            .with_context(|| Message::LookingUpKanji(radical.to_owned()))?;

        if entry.is_none() {
            radicals_without_entry.push(radical.to_owned());
        }
    }

    Ok(Some(api::OwnedKanjiResponse {
        kanji: lib::to_owned(entry),
        radicals: lib::to_owned(radicals),
        radicals_without_entry,
    }))
}

async fn search(
    Query(request): Query<api::SearchRequest>,
    Extension(bg): Extension<Background>,
) -> RequestResult<Json<api::OwnedSearchResponse>> {
    Ok(Json(handle_search_request(&bg, request).await?))
}

async fn handle_search_request(
    bg: &Background,
    request: api::SearchRequest,
) -> Result<api::OwnedSearchResponse> {
    let db = bg.database();
    let q = request.q.clone();

    // Broad searches read much of the database.
    tokio::task::spawn_blocking(move || search_database(&db, &request))
        .await
        .with_context(|| Message::Searching(q))?
}

fn search_database(
    db: &database::Database,
    request: &api::SearchRequest,
) -> Result<api::OwnedSearchResponse> {
    let search = db
        .search_best(&request.q, SEARCH_LIMIT)
        .with_context(|| Message::Searching(request.q.clone()))?;

    let total = |total: usize, len: usize| (total > len).then_some(total);
    let total_phrases = total(search.total_phrases, search.phrases.len());
    let total_names = total(search.total_names, search.names.len());
    let total_characters = total(search.total_characters, search.characters.len());

    let mut phrases = Vec::new();
    let mut names = Vec::new();

    let lang = request.lang.as_deref().unwrap_or("eng");

    for (key, mut phrase) in search.phrases {
        phrase.retain_lang(lang);

        phrases.push(api::OwnedSearchPhrase {
            key,
            phrase: lib::to_owned(phrase),
        });
    }

    for (key, name) in search.names {
        names.push(api::OwnedSearchName {
            key,
            name: lib::to_owned(name),
        });
    }

    Ok(api::OwnedSearchResponse {
        phrases,
        names,
        characters: lib::to_owned(search.characters),
        total_phrases,
        total_names,
        total_characters,
    })
}

#[derive(Encode)]
#[musli(mode = Text, name_all = "kebab-case")]
struct VersionResponse {
    version: &'static str,
}

/// Get the current service version.
async fn version() -> RequestResult<Json<VersionResponse>> {
    Ok(Json(VersionResponse {
        version: crate::VERSION,
    }))
}

/// The configuration as it is saved, which can be posted back unchanged.
#[derive(Serialize)]
struct ConfigResponse {
    #[serde(flatten)]
    config: Config,
    /// Indexes being built.
    installing: BTreeSet<String>,
}

/// Read the current service configuration.
async fn config(Extension(bg): Extension<Background>) -> axum::Json<ConfigResponse> {
    axum::Json(ConfigResponse {
        config: bg.config(),
        installing: bg.installing(),
    })
}

/// Update the current service configuration.
async fn update_config(
    Extension(bg): Extension<Background>,
    axum::Json(config): axum::Json<Config>,
) -> RequestResult<Json<api::Empty>> {
    bg.update_config(config)
        .await
        .context(Message::UpdatingConfiguration)?;

    Ok(Json(api::Empty))
}

/// Trigger a rebuild of the database.
async fn rebuild(Extension(bg): Extension<Background>) -> RequestResult<Json<api::Empty>> {
    bg.install(Install::default());
    Ok(Json(api::Empty))
}

/// Perform text analysis.
async fn analyze(
    Query(request): Query<api::AnalyzeRequest>,
    Extension(bg): Extension<Background>,
) -> RequestResult<Json<api::OwnedAnalyzeResponse>> {
    Ok(Json(handle_analyze_request(&bg, request).await?))
}

async fn handle_analyze_request(
    bg: &Background,
    request: api::AnalyzeRequest,
) -> Result<api::OwnedAnalyzeResponse> {
    let mut data = Vec::new();

    let db = bg.database();

    let analysis = db
        .analyze(&request.q, request.start)
        .with_context(|| Message::Analyzing(request.q.clone()))?;

    for (key, string) in analysis {
        data.push(api::OwnedAnalyzeEntry {
            key,
            string: string.to_owned(),
        });
    }

    data.sort_by_key(|entry| Reverse((entry.string.len(), entry.key)));
    Ok(api::OwnedAnalyzeResponse { data })
}

impl IntoResponse for RequestError {
    fn into_response(self) -> Response {
        tracing::error!("{:#}", self.error);
        let bytes = format!("{:#}", self.error).into_bytes();
        let mut response = Response::new(Body::from(bytes));
        *response.status_mut() = self.status.unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        response
    }
}

#[cfg(test)]
#[allow(
    clippy::disallowed_methods,
    reason = "indexes are opened from the disk"
)]
mod tests {
    use std::net::SocketAddr;
    use std::path::Path;

    use axum::body::to_bytes;
    use axum::response::IntoResponse;
    use axum::Extension;
    use futures_util::{SinkExt, StreamExt};
    use lib::api::{self, Request, SearchRequest};
    use lib::config::Config;
    use lib::database::{build, Database, Input, Location};
    use lib::reporter::EmptyReporter;
    use lib::token::Token;
    use musli::reader::SliceReader;
    use terrarium::Memory;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};
    use tokio_tungstenite::tungstenite::Message;

    use crate::background::tests::service;
    use crate::background::Background;
    use crate::system::SystemEvents;
    use crate::tasks::{TaskName, Tasks};

    #[tokio::test]
    async fn config_can_be_posted_back() {
        let mut config = Config {
            capture_clipboard: true,
            ..Config::default()
        };
        config.indexes.get_mut("jmdict").unwrap().path = Some("/JMdict_e.gz".to_owned());

        let (background, _state, _receiver) =
            service(Memory::new().into(), Path::new("/jpv"), config.clone());

        let mut tasks = Tasks::new();
        let (_shutdown, completion) = tasks.unique_task(TaskName::Build("jmdict".into())).unwrap();
        background.start_task(&completion, 1);

        let response = super::config(Extension(background)).await.into_response();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();

        let value = serde_json::from_slice::<serde_json::Value>(&body).unwrap();
        assert_eq!(value["installing"], serde_json::json!(["jmdict"]));
        assert_eq!(value["indexes"]["jmdict"]["format"], "jmdict");

        let axum::Json(posted) = axum::Json::<Config>::from_bytes(&body).unwrap();
        assert_eq!(posted, config);
    }

    /// Serve on a free port, returning its address.
    async fn serve(background: Background) -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = super::setup(listener, background, SystemEvents::new()).unwrap();
        tokio::spawn(async move { server.await.unwrap() });
        addr
    }

    /// The status line of the response to a request.
    async fn status(addr: SocketAddr, method: &str, path: &str, headers: &str) -> String {
        let mut stream = TcpStream::connect(addr).await.unwrap();
        let request = format!("{method} {path} HTTP/1.1\r\n{headers}Connection: close\r\n\r\n");
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut response = Vec::new();
        stream.read_to_end(&mut response).await.unwrap();
        let response = String::from_utf8(response).unwrap();
        response.lines().next().unwrap().to_owned()
    }

    #[tokio::test]
    async fn host_is_checked_on_every_route() {
        const OK: &str = "HTTP/1.1 200 OK";
        const FORBIDDEN: &str = "HTTP/1.1 403 Forbidden";

        let (background, _state, _receiver) =
            service(Memory::new().into(), Path::new("/jpv"), Config::default());
        let addr = serve(background).await;
        let port = addr.port();

        for path in ["/api/config", "/api/version", "/api/search?q=a", "/", "/ws"] {
            for method in ["GET", "HEAD", "OPTIONS"] {
                let host = format!("Host: evil.example:{port}\r\n");
                assert_eq!(status(addr, method, path, &host).await, FORBIDDEN);
            }
        }

        for host in ["127.0.0.1", "localhost", "[::1]"] {
            let host = format!("Host: {host}:{port}\r\n");
            assert_eq!(status(addr, "GET", "/api/config", &host).await, OK);

            // From the browser extension, and the pages it runs in.
            for origin in ["moz-extension://a", "https://example.com"] {
                let headers = format!("{host}Origin: {origin}\r\n");
                assert_eq!(status(addr, "HEAD", "/api/version", &headers).await, OK);
                assert_eq!(status(addr, "GET", "/api/search?q=a", &headers).await, OK);
                assert_eq!(
                    status(addr, "POST", "/api/rebuild", &headers).await,
                    FORBIDDEN
                );
            }
        }
    }

    #[tokio::test]
    async fn failed_request_keeps_the_connection() {
        let (background, _state, _receiver) =
            service(Memory::new().into(), Path::new("/jpv"), Config::default());
        let addr = serve(background).await;

        let stream = TcpStream::connect(addr).await.unwrap();
        let (mut socket, _) = tokio_tungstenite::client_async(format!("ws://{addr}/ws"), stream)
            .await
            .unwrap();

        for (serial, kind) in [(1, "unknown"), (2, api::GetConfig::KIND)] {
            let mut message = Vec::new();
            let request = api::ClientRequestEnvelope {
                index: 0,
                serial,
                kind,
            };
            musli::storage::to_writer(&mut message, &request).unwrap();

            if kind == "unknown" {
                message.extend_from_slice(b"body");
            } else {
                musli::storage::to_writer(&mut message, &api::GetConfig).unwrap();
            }

            socket.send(Message::Binary(message.into())).await.unwrap();
        }

        let mut responses = Vec::new();

        while responses.len() < 2 {
            let Message::Binary(message) = socket.next().await.unwrap().unwrap() else {
                panic!("expected a binary message");
            };

            let mut reader = SliceReader::new(&message);

            if let api::ClientEvent::ClientResponse(response) =
                musli::storage::decode(&mut reader).unwrap()
            {
                responses.push((response.serial, response.error.map(str::to_owned)));
            }
        }

        let unsupported = "Unsupported request kind unknown".to_owned();
        assert_eq!(responses, [(1, Some(unsupported)), (2, None)]);
    }

    #[test]
    fn broad_search_is_limited() {
        let mut jmdict = String::from("<JMdict>");

        for n in 0..=super::SEARCH_LIMIT {
            jmdict.push_str(&format!(
                "<entry><ent_seq>{n}</ent_seq><r_ele><reb>あ</reb></r_ele>\
                <sense><gloss>thing{n}</gloss></sense></entry>"
            ));
        }

        jmdict.push_str("</JMdict>");

        let input = Input::Jmdict {
            jmdict: &jmdict,
            glosses: None,
        };
        let buf = build(&EmptyReporter, &Token::default(), "jmdict", input).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("jmdict.index");
        std::fs::write(&path, buf.as_slice()).unwrap();
        let data = lib::data::open(&path).unwrap();
        let db = Database::open([(data, Location::Path(path.into()))], &Config::default()).unwrap();

        let search = |q: &str| {
            let request = SearchRequest {
                q: q.to_owned(),
                lang: None,
            };
            super::search_database(&db, &request).unwrap()
        };

        let all = search("*");
        assert_eq!(all.phrases.len(), super::SEARCH_LIMIT);
        assert_eq!(all.total_phrases, Some(super::SEARCH_LIMIT + 1));
        assert_eq!((all.total_names, all.total_characters), (None, None));

        let one = search("thing1000");
        assert_eq!(one.phrases.len(), 1);
        assert_eq!(one.total_phrases, None);
    }

    #[test]
    fn radicals_without_entry_are_named() {
        let kanjidic = "<kanjidic2>\
            <character><literal>万</literal></character>\
            <character><literal>一</literal></character>\
            </kanjidic2>";
        // `万 : 一 ノ` in EUC-JP.
        let kradfile = b"\xcb\xfc : \xb0\xec \xa5\xce\n";

        let dir = tempfile::tempdir().unwrap();

        let indexes = [
            ("kanjidic2", Input::Kanjidic2(kanjidic)),
            ("kradfile", Input::Kradfile(kradfile)),
        ]
        .map(|(name, input)| {
            let buf = build(&EmptyReporter, &Token::default(), name, input).unwrap();
            let path = dir.path().join(name);
            std::fs::write(&path, buf.as_slice()).unwrap();
            let data = lib::data::open(&path).unwrap();
            (data, Location::Path(path.into()))
        });

        let db = Database::open(indexes, &Config::default()).unwrap();

        let response = super::handle_kanji(&db, "万").unwrap().unwrap();
        assert_eq!(response.radicals, ["一", "ノ"]);
        assert_eq!(response.radicals_without_entry, ["ノ"]);

        assert!(super::handle_kanji(&db, "ノ").unwrap().is_none());
    }
}
