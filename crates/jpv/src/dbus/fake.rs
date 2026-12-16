use crate::command::service::ServiceArgs;
use crate::system::Setup;

/// Error raised where D-Bus is not supported.
#[derive(because::Error)]
pub(crate) struct Error {
    message: Message,
}

#[derive(because::Message)]
enum Message {
    #[message("Sending the clipboard is not supported")]
    SendClipboardUnsupported,
}

pub(crate) async fn send_clipboard(_: Option<&str>, _: &[u8]) -> Result<(), Error> {
    Err(Message::SendClipboardUnsupported.into())
}

pub(crate) async fn setup(_: &ServiceArgs) -> Result<Setup, Error> {
    Ok(Setup::Start(None))
}

pub(crate) async fn shutdown() -> Result<(), Error> {
    Ok(())
}
