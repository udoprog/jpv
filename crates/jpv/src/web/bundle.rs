use std::borrow::Cow;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use axum::http::{header, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;

use self::embed::Asset;

pub(crate) static BIND: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 44714);
pub(crate) static PORT: Option<u16> = None;

pub(crate) fn router() -> Router {
    let router = Router::new().route("/", get(index_handler));

    let router = super::common_routes(router);

    router
        .route("/{*file}", get(static_handler))
        .fallback(index_handler)
}

async fn index_handler() -> impl IntoResponse {
    StaticFile(Cow::Borrowed("index.html"))
}

async fn static_handler(uri: Uri) -> impl IntoResponse {
    StaticFile(Cow::Owned(uri.path().trim_start_matches('/').to_string()))
}

#[allow(
    clippy::disallowed_methods,
    reason = "without optimizations the derived code reads the files from the disk"
)]
mod embed {
    #[derive(rust_embed::RustEmbed)]
    #[folder = "../web/dist"]
    pub(super) struct Asset;
}

pub struct StaticFile(Cow<'static, str>);

impl IntoResponse for StaticFile {
    fn into_response(self) -> Response {
        match Asset::get(self.0.as_ref()) {
            Some(content) => {
                let mime = mime_guess::from_path(self.0.as_ref()).first_or_octet_stream();
                ([(header::CONTENT_TYPE, mime.as_ref())], content.data).into_response()
            }
            None => (StatusCode::NOT_FOUND, "404 Not Found").into_response(),
        }
    }
}
