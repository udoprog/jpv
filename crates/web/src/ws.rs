use std::cell::{Cell, RefCell};
use std::marker::PhantomData;
use std::mem::take;
use std::rc::Rc;

use because::Context as _;
use gloo_timers::callback::Timeout;
use lib::api;
use musli::reader::SliceReader;
use slab::Slab;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;
use web_sys::js_sys::{ArrayBuffer, Uint8Array};
use web_sys::{window, BinaryType, CloseEvent, Event, MessageEvent, WebSocket};
use yew::{Callback, Component, Context};

use crate::error::{Error, Message, Result};

const INITIAL_TIMEOUT: u32 = 250;
const MAX_TIMEOUT: u32 = 16000;

pub enum Msg {
    Reconnect,
    Open,
    Close(CloseEvent),
    Message(MessageEvent),
    Error(Event),
    ClientRequest((api::OwnedClientRequestEnvelope, Vec<u8>)),
}

#[derive(Debug, Clone, Copy)]
struct Opened {
    at: Option<f64>,
}

pub struct Service<C> {
    shared: Rc<Shared>,
    socket: Option<WebSocket>,
    opened: Option<Opened>,
    buffer: Vec<(api::OwnedClientRequestEnvelope, Vec<u8>)>,
    /// Requests sent over the current socket which have not been answered,
    /// as `(index, serial)`. They are failed if the socket closes.
    in_flight: Vec<(usize, u32)>,
    output: Vec<u8>,
    timeout: u32,
    on_open: Closure<dyn Fn()>,
    on_close: Closure<dyn Fn(CloseEvent)>,
    on_message: Closure<dyn Fn(MessageEvent)>,
    on_error: Closure<dyn Fn(Event)>,
    _timeout: Option<Timeout>,
    _marker: PhantomData<C>,
}

impl<C> Service<C>
where
    C: Component,
    C::Message: From<Msg> + From<Error>,
{
    pub(crate) fn new(ctx: &Context<C>) -> (Self, Handle) {
        let shared = Rc::new(Shared {
            serial: Cell::new(0),
            state: Cell::new(State::Connecting),
            onmessage: ctx.link().callback(Msg::ClientRequest),
            requests: RefCell::new(Slab::new()),
            broadcasts: RefCell::new(Slab::new()),
            state_changes: RefCell::new(Slab::new()),
        });

        let on_open = {
            let link = ctx.link().clone();

            let cb: Box<dyn Fn()> = Box::new(move || {
                link.send_message(Msg::Open);
            });

            Closure::wrap(cb)
        };

        let on_close = {
            let link = ctx.link().clone();

            let cb: Box<dyn Fn(CloseEvent)> = Box::new(move |e: CloseEvent| {
                link.send_message(Msg::Close(e));
            });

            Closure::wrap(cb)
        };

        let on_message = {
            let link = ctx.link().clone();

            let cb: Box<dyn Fn(MessageEvent)> = Box::new(move |e: MessageEvent| {
                link.send_message(Msg::Message(e));
            });

            Closure::wrap(cb)
        };

        let on_error = {
            let link = ctx.link().clone();

            let cb: Box<dyn Fn(Event)> = Box::new(move |e: Event| {
                link.send_message(Msg::Error(e));
            });

            Closure::wrap(cb)
        };

        let this = Self {
            shared: shared.clone(),
            socket: None,
            opened: None,
            buffer: Vec::new(),
            in_flight: Vec::new(),
            output: Vec::new(),
            timeout: INITIAL_TIMEOUT,
            on_open,
            on_close,
            on_message,
            on_error,
            _timeout: None,
            _marker: PhantomData,
        };

        let handle = Handle { shared };

        (this, handle)
    }

    /// Send a client request, failing it through its callback if it could
    /// not be sent.
    fn send_request(&mut self, message: api::OwnedClientRequestEnvelope, body: Vec<u8>) {
        let (index, serial) = (message.index, message.serial);

        match self.send_message(message, body) {
            Ok(()) => {
                self.in_flight.push((index, serial));
            }
            Err(error) => {
                self.shared.fail(index, serial, error);
            }
        }
    }

    /// Send a client message.
    fn send_message(
        &mut self,
        message: api::OwnedClientRequestEnvelope,
        body: Vec<u8>,
    ) -> Result<()> {
        let Some(socket) = &self.socket else {
            return Err(Error::from(Message::NotConnected));
        };

        self.output.clear();
        musli::storage::to_writer(&mut self.output, &message).context(Message::EncodingRequest)?;
        self.output.extend(body.as_slice());
        socket
            .send_with_u8_array(&self.output)
            .context(Message::SendingRequest)?;
        self.output.clear();
        Ok(())
    }

    /// Fail every request which was sent over the socket but never answered.
    ///
    /// They are not re-sent on reconnect, since not every request is
    /// idempotent (`update-config`, `install-all`).
    fn fail_in_flight(&mut self) {
        for (index, serial) in take(&mut self.in_flight) {
            self.shared
                .fail(index, serial, Error::from(Message::ConnectionLost));
        }
    }

    fn set_open(&mut self) {
        log::trace!("Set open");
        self.opened = Some(Opened { at: now() });
        self.emit_state_change(State::Open);
    }

    fn is_open_for_a_while(&self) -> bool {
        let Some(opened) = self.opened else {
            return false;
        };

        let Some(at) = opened.at else {
            return false;
        };

        let Some(now) = now() else {
            return false;
        };

        (now - at) >= 250.0
    }

    fn set_closed(&mut self, ctx: &Context<C>)
    where
        C::Message: From<Error>,
    {
        log::trace!(
            "Set closed timeout={}, opened={:?}",
            self.timeout,
            self.opened
        );

        if !self.is_open_for_a_while() {
            if self.timeout < MAX_TIMEOUT {
                self.timeout *= 2;
            }
        } else {
            self.timeout = INITIAL_TIMEOUT;
        }

        self.opened = None;
        self.fail_in_flight();
        self.reconnect(ctx);
        self.emit_state_change(State::Closed);
    }

    fn emit_state_change(&mut self, state: State) {
        if self.shared.state.replace(state) != state {
            let callbacks = self.shared.state_changes.borrow();

            for (_, callback) in callbacks.iter() {
                callback.emit(state);
            }
        }
    }

    pub(crate) fn update(&mut self, ctx: &Context<C>, message: Msg) {
        match message {
            Msg::Reconnect => {
                if let Err(error) = self.connect(ctx) {
                    ctx.link().send_message(error);
                }
            }
            Msg::Open => {
                log::trace!("Open");
                self.set_open();

                let buffer = take(&mut self.buffer);

                for (message, body) in buffer {
                    if self.shared.is_pending(message.index, message.serial) {
                        self.send_request(message, body);
                    }
                }
            }
            Msg::Close(e) => {
                log::trace!("Close: {} ({})", e.code(), e.reason());
                self.set_closed(ctx);
            }
            Msg::Message(e) => {
                let Ok(array_buffer) = e.data().dyn_into::<ArrayBuffer>() else {
                    return;
                };

                let buffer = Uint8Array::new(&array_buffer).to_vec();
                let mut reader = SliceReader::new(&buffer);

                let event: api::ClientEvent<'_> = match musli::storage::decode(&mut reader) {
                    Ok(event) => event,
                    Err(error) => {
                        log::error!("{}", error);
                        return;
                    }
                };

                log::trace!("Got client event: {}", event_kind(&event));

                match event {
                    api::ClientEvent::Broadcast(event) => {
                        let broadcasts = self.shared.broadcasts.borrow();

                        let mut it = broadcasts.iter();

                        let last = it.next_back();

                        for (_, callback) in it {
                            callback.emit(borrowme::to_owned(&event.kind));
                        }

                        if let Some((_, callback)) = last {
                            callback.emit(borrowme::to_owned(event.kind));
                        }
                    }
                    api::ClientEvent::ClientResponse(response) => {
                        log::trace!(
                            "Got response: index={}, serial={}",
                            response.index,
                            response.serial
                        );

                        self.in_flight.retain(|&(index, serial)| {
                            index != response.index || serial != response.serial
                        });

                        let requests = self.shared.requests.borrow();

                        let Some(pending) = requests.get(response.index) else {
                            return;
                        };

                        if pending.serial == response.serial {
                            if let Some(error) = response.error {
                                pending
                                    .callback
                                    .emit(Err(Error::from(Message::Service(error.to_string()))));
                            } else {
                                let at = buffer.len().saturating_sub(reader.remaining());
                                pending.callback.emit(Ok((buffer, at)));
                            }
                        }
                    }
                }
            }
            Msg::Error(e) => {
                // The `error` event of a WebSocket is a plain `Event`
                // without a message; the browser logs the details itself.
                log::error!("WebSocket error ({})", e.type_());
                self.set_closed(ctx);
            }
            Msg::ClientRequest((request, body)) => {
                if self.opened.is_none() {
                    let shared = &self.shared;
                    self.buffer
                        .retain(|(r, _)| shared.is_pending(r.index, r.serial));
                    self.buffer.push((request, body));
                    return;
                }

                self.send_request(request, body);
            }
        }
    }

    pub(crate) fn reconnect(&mut self, ctx: &Context<C>)
    where
        C::Message: From<Error>,
    {
        if let Some(old) = self.socket.take() {
            detach(&old);

            if let Err(error) = old.close().context(Message::ClosingSocket) {
                ctx.link().send_message(error);
            }
        }

        let link = ctx.link().clone();

        self._timeout = Some(Timeout::new(self.timeout, move || {
            link.send_message(Msg::Reconnect);
        }));
    }

    /// Attempt to establish a connection.
    pub(crate) fn connect(&mut self, ctx: &Context<C>) -> Result<()> {
        let window = window().context(Message::NoWindow)?;
        let port = window.location().port().context(Message::ReadingPort)?;
        let url = format!("ws://127.0.0.1:{port}/ws");

        let ws = match WebSocket::new(&url) {
            Ok(ws) => ws,
            Err(error) => {
                let link = ctx.link().clone();

                self._timeout = Some(Timeout::new(1000, move || {
                    link.send_message(Msg::Reconnect);
                }));

                self.emit_state_change(State::Closed);
                return Err(error).context(Message::OpeningSocket);
            }
        };

        ws.set_binary_type(BinaryType::Arraybuffer);
        ws.set_onopen(Some(self.on_open.as_ref().unchecked_ref()));
        ws.set_onclose(Some(self.on_close.as_ref().unchecked_ref()));
        ws.set_onmessage(Some(self.on_message.as_ref().unchecked_ref()));
        ws.set_onerror(Some(self.on_error.as_ref().unchecked_ref()));

        if let Some(old) = self.socket.replace(ws) {
            detach(&old);
            old.close().context(Message::ClosingSocket)?;
        }

        Ok(())
    }
}

/// Remove our handlers from a socket we are discarding, so that its late
/// `close` or `error` events are not taken for the current socket's.
fn detach(ws: &WebSocket) {
    ws.set_onopen(None);
    ws.set_onclose(None);
    ws.set_onmessage(None);
    ws.set_onerror(None);
}

/// The kind of an event, for logging it without what it carries.
fn event_kind(event: &api::ClientEvent<'_>) -> &'static str {
    match event {
        api::ClientEvent::Broadcast(broadcast) => match &broadcast.kind {
            api::BroadcastKind::SendClipboardData(..) => "send-clipboard-data",
            api::BroadcastKind::LogBackFill(..) => "log-back-fill",
            api::BroadcastKind::LogEntry(..) => "log-entry",
            api::BroadcastKind::TaskProgress(..) => "task-progress",
            api::BroadcastKind::TaskCompleted(..) => "task-completed",
            api::BroadcastKind::TaskList(..) => "task-list",
            api::BroadcastKind::Refresh => "refresh",
        },
        api::ClientEvent::ClientResponse(..) => "client-response",
    }
}

fn now() -> Option<f64> {
    Some(window()?.performance()?.now())
}

/// The handle for a pending request. Dropping this handle cancels the request.
#[derive(Default)]
pub struct Request {
    inner: Option<(Rc<Shared>, usize)>,
}

impl Request {
    /// An empty request handler.
    pub fn empty() -> Self {
        Self::default()
    }
}

impl Drop for Request {
    #[inline]
    fn drop(&mut self) {
        if let Some((shared, index)) = self.inner.take() {
            shared.requests.borrow_mut().try_remove(index);
        }
    }
}

/// The handle for a pending request. Dropping this handle cancels the request.
pub struct Listener {
    index: usize,
    shared: Rc<Shared>,
}

impl Drop for Listener {
    #[inline]
    fn drop(&mut self) {
        self.shared.broadcasts.borrow_mut().try_remove(self.index);
    }
}

/// The handle for state change listening. Dropping this handle cancels the request.
pub struct StateListener {
    index: usize,
    shared: Rc<Shared>,
}

impl Drop for StateListener {
    #[inline]
    fn drop(&mut self) {
        self.shared
            .state_changes
            .borrow_mut()
            .try_remove(self.index);
    }
}

struct Pending {
    serial: u32,
    callback: Callback<Result<(Vec<u8>, usize)>>,
}

/// The state of the connection.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub(crate) enum State {
    /// The first attempt to connect has not succeeded or failed yet.
    Connecting,
    /// The connection is open.
    Open,
    /// The connection is closed.
    Closed,
}

struct Shared {
    serial: Cell<u32>,
    state: Cell<State>,
    onmessage: Callback<(api::OwnedClientRequestEnvelope, Vec<u8>)>,
    requests: RefCell<Slab<Pending>>,
    broadcasts: RefCell<Slab<Callback<api::OwnedBroadcastKind>>>,
    state_changes: RefCell<Slab<Callback<State>>>,
}

#[derive(Clone)]
pub(crate) struct Handle {
    shared: Rc<Shared>,
}

impl Shared {
    /// Whether the request at `index` is still waited for.
    fn is_pending(&self, index: usize, serial: u32) -> bool {
        self.requests
            .borrow()
            .get(index)
            .is_some_and(|pending| pending.serial == serial)
    }

    /// Fail the request at `index` with `error`, unless it has since been
    /// dropped or its slot reused by another request.
    fn fail(&self, index: usize, serial: u32, error: Error) {
        let callback = {
            let requests = self.requests.borrow();

            match requests.get(index) {
                Some(pending) if pending.serial == serial => pending.callback.clone(),
                _ => return,
            }
        };

        callback.emit(Err(error));
    }
}

impl Handle {
    pub(crate) fn request<T>(&self, request: T, callback: Callback<Result<T::Response>>) -> Request
    where
        T: api::Request,
    {
        let body = match musli::storage::to_vec(&request).context(Message::EncodingRequest) {
            Ok(body) => body,
            Err(error) => {
                callback.emit(Err(error));
                return Request::default();
            }
        };

        let mut requests = self.shared.requests.borrow_mut();
        let serial = self.shared.serial.get();
        self.shared.serial.set(serial.wrapping_add(1));

        let pending = Pending {
            serial,
            callback: Callback::from(move |body: Result<(Vec<u8>, usize)>| {
                let (body, at) = match body {
                    Ok(body) => body,
                    Err(error) => {
                        callback.emit(Err(error));
                        return;
                    }
                };

                let Some(body) = body.get(at..) else {
                    callback.emit(Err(Error::from(Message::DecodingResponse)));
                    return;
                };

                match musli::storage::from_slice(body).context(Message::DecodingResponse) {
                    Ok(payload) => {
                        callback.emit(Ok(payload));
                    }
                    Err(error) => {
                        callback.emit(Err(error));
                    }
                }
            }),
        };

        let index = requests.insert(pending);
        drop(requests);

        self.shared.onmessage.emit((
            api::OwnedClientRequestEnvelope {
                index,
                serial,
                kind: T::KIND.to_string(),
            },
            body,
        ));

        Request {
            inner: Some((self.shared.clone(), index)),
        }
    }

    pub(crate) fn listen<C>(&self, ctx: &Context<C>) -> Listener
    where
        C: Component,
        C::Message: From<api::OwnedBroadcastKind>,
    {
        let mut broadcasts = self.shared.broadcasts.borrow_mut();
        let index = broadcasts.insert(ctx.link().callback(C::Message::from));

        Listener {
            index,
            shared: self.shared.clone(),
        }
    }

    /// The current state of the connection.
    pub(crate) fn state(&self) -> State {
        self.shared.state.get()
    }

    /// Listen for state changes.
    pub(crate) fn state_changes<C>(&self, ctx: &Context<C>) -> StateListener
    where
        C: Component,
        C::Message: From<State>,
    {
        let mut state = self.shared.state_changes.borrow_mut();
        let index = state.insert(ctx.link().callback(C::Message::from));

        StateListener {
            index,
            shared: self.shared.clone(),
        }
    }
}

impl PartialEq for Handle {
    #[inline]
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropped_request_is_not_pending() {
        let shared = Rc::new(Shared {
            serial: Cell::new(0),
            state: Cell::new(State::Connecting),
            onmessage: Callback::noop(),
            requests: RefCell::new(Slab::new()),
            broadcasts: RefCell::new(Slab::new()),
            state_changes: RefCell::new(Slab::new()),
        });

        let handle = Handle {
            shared: shared.clone(),
        };

        let first = handle.request(api::GetConfig, Callback::noop());
        assert!(shared.is_pending(0, 0));

        drop(first);
        assert!(!shared.is_pending(0, 0));

        // The next request reuses the slot of the dropped one.
        let _second = handle.request(api::GetConfig, Callback::noop());
        assert!(!shared.is_pending(0, 0));
        assert!(shared.is_pending(0, 1));
    }
}
