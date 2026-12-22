use tokio::sync::watch;

use crate::background::Background;

/// Capture cannot fail where it is not supported.
pub(crate) type Error = std::convert::Infallible;

/// Clipboard capture is not supported on this platform, or without the
/// `wayland` feature.
pub(crate) async fn run(_: watch::Receiver<bool>, _: Background) -> Result<(), Error> {
    tracing::debug!("Clipboard capture is not supported by this build");
    Ok(())
}
