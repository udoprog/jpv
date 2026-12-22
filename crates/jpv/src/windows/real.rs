use std::future::Future;
use std::pin::{pin, Pin};

use async_fuse::Fuse;
use because::Context;
use tokio::sync::futures::Notified;
use winctx::event::{ClipboardEvent, Event, MouseButton};

use crate::background::Background;
use crate::clipboard::{decode_bitmap, Content};
use crate::open_uri;
use crate::system::{Setup, Start, StartError};
use crate::VERSION;

type Result<T, E = Error> = std::result::Result<T, E>;

/// Error raised by the Windows integration.
#[derive(because::Error)]
pub(crate) struct Error {
    message: Message,
    source: Option<Box<Source>>,
}

#[derive(because::Message)]
enum Message {
    #[message("Acquiring the instance mutex")]
    AcquiringMutex,
    #[message("Building the window")]
    BuildingWindow,
    #[message("Running the event loop")]
    EventLoop,
}

#[derive(Debug, because::Source)]
enum Source {
    Winctx(winctx::Error),
}

const ICON: &[u8] = include_bytes!("../../res/jpv22.ico");
const NAME: &str = "se.tedro.JapaneseDictionary";

/// Setup system integration.
pub(crate) fn setup() -> Result<Setup> {
    let Some(mutex) = winctx::NamedMutex::create_acquired(NAME).context(Message::AcquiringMutex)?
    else {
        return Ok(Setup::Busy);
    };

    Ok(Setup::Start(Some(Box::new(Windows { _mutex: mutex }))))
}

struct Windows {
    _mutex: winctx::NamedMutex,
}

impl Start for Windows {
    fn start<'a>(
        &'a mut self,
        port: u16,
        shutdown: Notified<'a>,
        background: &'a Background,
    ) -> Pin<Box<dyn Future<Output = Result<(), StartError>> + 'a>> {
        Box::pin(async move {
            let mut shutdown = pin!(Fuse::new(shutdown));
            let mut window = winctx::CreateWindow::new(NAME).clipboard_events(true);

            let icon = window.icons().insert_buffer(ICON, 22, 22);

            let area = window.new_area().icon(icon);
            let menu = area.popup_menu();

            let open = menu
                .push_entry(format_args!("Japanese Dictionary ({VERSION})"))
                .id();
            let exit = menu.push_entry("Quit").id();

            let (sender, mut event_loop) = window.build().await.context(Message::BuildingWindow)?;

            loop {
                tokio::select! {
                    _ = shutdown.as_mut() => {
                        sender.shutdown();
                    },
                    event = event_loop.tick() => {
                        match event.context(Message::EventLoop)? {
                            Event::Clipboard { event, .. } => match event {
                                ClipboardEvent::BitMap(bitmap) => match decode_bitmap(&bitmap) {
                                    Ok(image) => background.send_clipboard(Content::Image(image)),
                                    Err(error) => tracing::warn!(?error, "Failed to load clipboard image"),
                                },
                                ClipboardEvent::Text(text) => {
                                    background.send_clipboard(Content::Text(text));
                                }
                                _ => {}
                            },
                            Event::MenuItemClicked { item_id, .. } => {
                                if item_id == open {
                                    let address = format!("http://localhost:{port}");
                                    open_uri::open(&address);
                                }

                                if item_id == exit {
                                    sender.shutdown();
                                }
                            },
                            Event::IconClicked { event, .. } => {
                                if event.buttons.test(MouseButton::Left) {
                                    let address = format!("http://localhost:{port}");
                                    open_uri::open(&address);
                                }
                            },
                            Event::Shutdown { .. } => {
                                break;
                            },
                            _ => {}
                        }
                    },
                }
            }

            Ok(())
        })
    }
}
