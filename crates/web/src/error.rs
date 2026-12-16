use std::error::Error as _;

use phrasebook::Phrases;
use wasm_bindgen::JsValue;

/// Result type in use.
pub type Result<T, E = Error> = core::result::Result<T, E>;

/// Errors raised in this application.
#[derive(because::Error)]
pub struct Error {
    message: Message,
    source: Option<Box<Source>>,
}

/// What was being done, or the condition hit when there is no underlying cause.
#[derive(because::Message)]
pub(crate) enum Message {
    #[message("Socket is not connected")]
    NotConnected,
    #[message("Connection to the service was lost before it answered")]
    ConnectionLost,
    /// An error sent by the service.
    #[message("{0}")]
    Service(String),
    #[message("no window")]
    NoWindow,
    #[message("Reading the port of the page")]
    ReadingPort,
    #[message("Opening the socket")]
    OpeningSocket,
    #[message("Closing the socket")]
    ClosingSocket,
    #[message("Encoding request")]
    EncodingRequest,
    #[message("Sending request")]
    SendingRequest,
    #[message("Decoding response")]
    DecodingResponse,
    #[message("Parsing clipboard JSON")]
    ParsingClipboard,
    #[message("Decoding clipboard text")]
    DecodingClipboard,
    #[message("Posting to the parent window")]
    PostingToParent,
}

#[derive(Debug, because::Source)]
enum Source {
    #[source(debug)]
    Js(JsValue),
    Json(serde_json::Error),
    Storage(musli::storage::Error),
    Utf8(std::str::Utf8Error),
}

impl Error {
    /// The text of the underlying cause, or of the message if there is none.
    pub(crate) fn cause_text(&self) -> String {
        match self.source() {
            Some(source) => source.to_string(),
            None => self.message.to_string(),
        }
    }

    /// The error as the UI shows it, in the current language when it is one
    /// the UI words itself. Others, such as those the service sends, are
    /// shown as written.
    pub(crate) fn describe(&self, phrases: &Phrases) -> String {
        match self.message {
            Message::NotConnected => phrases.text("error-not-connected").to_string(),
            Message::ConnectionLost => phrases.text("error-connection-lost").to_string(),
            _ => self.cause_text(),
        }
    }
}
