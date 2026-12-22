use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use axum::Router;

pub(crate) static BIND: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 44714);
pub(crate) static PORT: Option<u16> = Some(8080);

pub(crate) fn router() -> Router {
    super::common_routes(Router::new())
}
