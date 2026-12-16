use std::future::Future;
use std::pin::{pin, Pin};

use async_fuse::Fuse;
use because::Context;
use tokio::sync::futures::Notified;
use tokio_dbus::org_freedesktop_dbus::{NameFlag, NameReply};
use tokio_dbus::{
    ty, BodyBuf, Buffers, Connection, Flags, Message as DbusMessage, MessageKind, ObjectPath,
    SendBuf, Serial, Signature,
};

use crate::background::Background;
use crate::command::service::ServiceArgs;
use crate::open_uri;
use crate::system::{Event, SendClipboardData, Setup, Start, StartError, SystemEvents};

type Result<T, E = Error> = std::result::Result<T, E>;

/// Error raised by the D-Bus integration.
#[derive(because::Error)]
pub(crate) struct Error {
    #[error(boxed)]
    message: Box<Message>,
    source: Option<Box<Source>>,
}

#[derive(because::Message)]
enum Message {
    #[message("Connecting to D-Bus")]
    Connecting,
    #[message("Receiving D-Bus message")]
    Receiving,
    #[message("Sending D-Bus message")]
    Sending,
    #[message("Encoding D-Bus message")]
    Encoding,
    #[message("Decoding D-Bus message")]
    Decoding,
    #[message("Requesting name {0}")]
    RequestingName(&'static str),
    #[message("D-Bus error: {0}")]
    Remote(String),
    #[message("Missing interface")]
    MissingInterface,
    #[message("Bad path: {0}")]
    BadPath(String),
    #[message("Unknown method: {0}")]
    UnknownMethod(String),
    #[message("Expected a boolean, got {0}")]
    ExpectedBoolean(String),
    #[message("Bad boolean: {0}")]
    BadBoolean(u32),
    #[message("Unsupported: {interface}.{member}")]
    Unsupported { interface: String, member: String },
}

#[derive(Debug, because::Source)]
enum Source {
    Dbus(tokio_dbus::Error),
}

const NAME: &str = "se.tedro.JapaneseDictionary";
const PATH: &ObjectPath = ObjectPath::new_const(b"/se/tedro/JapaneseDictionary");

async fn connect(system: bool) -> Result<(Connection, Buffers)> {
    let mut c = if system {
        Connection::system_bus()
    } else {
        Connection::session_bus()
    }
    .context(Message::Connecting)?;

    let mut buf = Buffers::new();
    c.connect(&mut buf).await.context(Message::Connecting)?;

    let serial = buf.hello().context(Message::Connecting)?;
    wait_reply(&mut c, &mut buf, serial).await?;

    Ok((c, buf))
}

async fn wait_reply(c: &mut Connection, buf: &mut Buffers, serial: Serial) -> Result<()> {
    loop {
        c.wait(buf).await.context(Message::Receiving)?;

        let message = buf.recv.last_message().context(Message::Receiving)?;

        match message.kind() {
            MessageKind::MethodReturn { reply_serial } if reply_serial == serial => {
                return Ok(());
            }
            MessageKind::Error {
                error_name,
                reply_serial,
            } if reply_serial == serial => {
                return Err(Message::Remote(error_name.to_owned()).into());
            }
            _ => {}
        }
    }
}

pub(crate) async fn send_clipboard(ty: Option<&str>, data: &[u8]) -> Result<()> {
    let (mut c, mut buf) = connect(false).await?;

    let mimetype = ty.unwrap_or("text/plain");

    buf.body.clear();
    buf.body
        .arguments((mimetype, data))
        .context(Message::Encoding)?;

    let m = buf
        .send
        .method_call(PATH, "SendClipboardData")
        .with_interface(NAME)
        .with_destination(NAME)
        .with_body(&buf.body)
        .with_flags(Flags::NO_REPLY_EXPECTED);

    buf.send.write_message(m).context(Message::Sending)?;

    c.flush(&mut buf).await.context(Message::Sending)?;
    Ok(())
}

pub(crate) async fn shutdown() -> Result<()> {
    let (mut c, mut buf) = connect(false).await?;

    let m = buf
        .send
        .method_call(PATH, "Shutdown")
        .with_interface(NAME)
        .with_destination(NAME)
        .with_flags(Flags::NO_REPLY_EXPECTED);

    buf.send.write_message(m).context(Message::Sending)?;
    c.flush(&mut buf).await.context(Message::Sending)?;
    Ok(())
}

/// Request port from D-Bus service. This will cause the service to activate if
/// it isn't already.
async fn get_port(c: &mut Connection, buf: &mut Buffers) -> Result<u16> {
    let m = buf
        .send
        .method_call(PATH, "GetPort")
        .with_interface(NAME)
        .with_destination(NAME);

    let serial = buf.send.write_message(m).context(Message::Sending)?;
    wait_reply(c, buf, serial).await?;

    let message = buf.recv.last_message().context(Message::Receiving)?;
    message.body().load::<u16>().context(Message::Decoding)
}

pub(crate) async fn setup(service_args: &ServiceArgs) -> Result<Setup> {
    if service_args.dbus_disable {
        return Ok(Setup::Start(None));
    }

    tracing::debug!("Connecting to D-Bus");

    let (mut c, mut buf) = connect(service_args.dbus_system).await?;

    // Rely on D-Bus activation to start the background service.
    if service_args.background {
        return Ok(Setup::Port(get_port(&mut c, &mut buf).await?));
    }

    tracing::debug!("Requesting name");

    let serial = buf
        .request_name(NAME, NameFlag::DO_NOT_QUEUE)
        .context(Message::RequestingName(NAME))?;
    wait_reply(&mut c, &mut buf, serial).await?;
    let reply = buf
        .recv
        .last_message()
        .context(Message::Receiving)?
        .body()
        .load::<NameReply>()
        .context(Message::Decoding)?;

    match reply {
        NameReply::PRIMARY_OWNER => {}
        NameReply::EXISTS => {
            return Ok(Setup::Port(get_port(&mut c, &mut buf).await?));
        }
        reply => {
            tracing::info!(?reply, "Could not acquire name");
            return Ok(Setup::Busy);
        }
    }

    Ok(Setup::Start(Some(Box::new(DbusStart { c, buf }))))
}

struct DbusStart {
    c: Connection,
    buf: Buffers,
}

impl Start for DbusStart {
    fn start<'a>(
        &'a mut self,
        port: u16,
        shutdown: Notified<'a>,
        system_events: &'a SystemEvents,
        background: &'a Background,
    ) -> Pin<Box<dyn Future<Output = Result<(), StartError>> + 'a>> {
        Box::pin(async move {
            let mut shutdown = pin!(Fuse::new(shutdown));
            let mut state = State {
                port,
                system_events,
                background,
            };

            loop {
                tokio::select! {
                    result = self.c.wait(&mut self.buf) => {
                        result.context(Message::Receiving)?;

                        let message = self.buf.recv.last_message().context(Message::Receiving)?;

                        tracing::trace!(?message);

                        if let MessageKind::MethodCall { path, member } = message.kind() {
                            self.buf.body.clear();

                            let (ret, action) = match handle_method_call(&mut state, path, member, &message, &mut self.buf.body, &mut self.buf.send) {
                                Ok((m, action)) => (m, action),
                                Err(error) => {
                                    tracing::error!("{error:#}");
                                    self.buf.body.clear();
                                    self.buf.body.store(format!("{error:#}")).context(Message::Encoding)?;
                                    let m = message.error("se.tedro.JapaneseDictionary.Error", self.buf.send.next_serial()).with_body(&self.buf.body);
                                    (m, None)
                                }
                            };

                            tracing::trace!(?ret);
                            self.buf.send.write_message(ret).context(Message::Sending)?;

                            if let Some(action) = action {
                                match action {
                                    Action::Shutdown => {
                                        self.c.flush(&mut self.buf).await.context(Message::Sending)?;
                                        return Ok(());
                                    }
                                    Action::SetCaptureClipboard(capture) => {
                                        // The reply goes out once this is
                                        // done, so a failure to save is only
                                        // logged.
                                        if let Err(error) = background.set_capture_clipboard(capture).await {
                                            tracing::error!("Setting clipboard capture: {error:#}");
                                        }
                                    }
                                }
                            }
                        }
                    }
                    _ = shutdown.as_mut() => {
                        return Ok(());
                    }
                };
            }
        })
    }
}

struct State<'a> {
    port: u16,
    system_events: &'a SystemEvents,
    background: &'a Background,
}

enum Action {
    Shutdown,
    SetCaptureClipboard(bool),
}

/// Handle a method call.
fn handle_method_call<'a>(
    state: &mut State,
    path: &'a ObjectPath,
    member: &'a str,
    msg: &DbusMessage<'a>,
    body: &'a mut BodyBuf,
    send: &mut SendBuf,
) -> Result<(DbusMessage<'a>, Option<Action>)> {
    let interface = msg.interface().context(Message::MissingInterface)?;

    if path != PATH {
        return Err(Message::BadPath(path.to_string()).into());
    };

    let m = match interface {
        "org.freedesktop.Application" => match member {
            "Activate" => {
                let address = format!("http://localhost:{}", state.port);
                open_uri::open(&address);
                (msg.method_return(send.next_serial()), None)
            }
            method => return Err(Message::UnknownMethod(method.to_owned()).into()),
        },
        "se.tedro.JapaneseDictionary" => match member {
            "GetPort" => {
                body.store(state.port).context(Message::Encoding)?;
                (msg.method_return(send.next_serial()).with_body(body), None)
            }
            "SendClipboardData" => {
                let mut body = msg.body();
                let mimetype = body.read::<str>().context(Message::Decoding)?;
                let data = body.read::<[u8]>().context(Message::Decoding)?;

                tracing::trace!(?mimetype, len = data.len());

                state
                    .system_events
                    .send(Event::SendClipboardData(SendClipboardData {
                        mimetype: mimetype.to_owned(),
                        data: data.to_vec(),
                    }));

                (msg.method_return(send.next_serial()), None)
            }
            "SetCaptureClipboard" => {
                let mut body = msg.body();

                if body.signature() != Signature::BOOLEAN {
                    return Err(Message::ExpectedBoolean(format!("{:?}", body.signature())).into());
                }

                // D-Bus booleans are sent as a u32 that is 0 or 1.
                let capture = match body.load::<u32>().context(Message::Decoding)? {
                    0 => false,
                    1 => true,
                    value => return Err(Message::BadBoolean(value).into()),
                };
                (
                    msg.method_return(send.next_serial()),
                    Some(Action::SetCaptureClipboard(capture)),
                )
            }
            "GetCaptureClipboard" => {
                body.store(state.background.capture_clipboard())
                    .context(Message::Encoding)?;
                (msg.method_return(send.next_serial()).with_body(body), None)
            }
            "Shutdown" => (
                msg.method_return(send.next_serial()),
                Some(Action::Shutdown),
            ),
            method => return Err(Message::UnknownMethod(method.to_owned()).into()),
        },
        "org.freedesktop.DBus.Properties" => match member {
            "GetAll" => {
                let _ = msg.body().read::<str>().context(Message::Decoding)?;
                body.store_array::<(ty::Str, ty::Variant)>()
                    .context(Message::Encoding)?
                    .finish();
                (msg.method_return(send.next_serial()).with_body(body), None)
            }
            _ => return Err(unsupported(interface, member)),
        },
        _ => return Err(unsupported(interface, member)),
    };

    Ok(m)
}

fn unsupported(interface: &str, member: &str) -> Error {
    Error::from(Message::Unsupported {
        interface: interface.to_owned(),
        member: member.to_owned(),
    })
}
