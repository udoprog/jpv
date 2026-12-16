use tokio::sync::watch;

use crate::system::SystemEvents;

/// Capture cannot fail where it is not supported.
pub(crate) type Error = std::convert::Infallible;

/// Clipboard capture is not supported on this platform, or without the
/// `wayland` feature.
pub(crate) async fn run(_: watch::Receiver<bool>, _: SystemEvents) -> Result<(), Error> {
    tracing::debug!("Clipboard capture is not supported by this build");
    Ok(())
}
