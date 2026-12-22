use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Instant, SystemTime};

use lib::api;
use parking_lot::Mutex;
use tracing::{Level, Subscriber};
use tracing_subscriber::fmt::format::{PrettyVisitor, Writer};

use crate::system::{self, Event};
use crate::web;

const LIMIT: usize = 100;

/// Rotating statically known index of the current thread.
static THREAD_INDEX: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static THREAD_INDEX_THREAD: Cell<Option<usize>> = const { Cell::new(None) };
}

pub fn new(system_events: system::SystemEvents) -> (Layer, Capture) {
    let threads = num_cpus::get();
    let mut log = Vec::with_capacity(threads);

    for _ in 0..threads.max(1) {
        log.push(Mutex::new(VecDeque::new()));
    }

    let inner = Arc::new(Inner {
        log,
        limit: LIMIT,
        start: Instant::now(),
        start_time: SystemTime::now(),
    });

    let layer = Layer {
        inner: inner.clone(),
        system_events,
    };

    let capturing = Capture { inner };
    (layer, capturing)
}

struct Inner {
    log: Vec<Mutex<VecDeque<api::OwnedLogEntry>>>,
    limit: usize,
    start: Instant,
    start_time: SystemTime,
}

impl Inner {
    fn timestamp(&self, instant: Instant) -> Option<u64> {
        let duration = instant.checked_duration_since(self.start)?;
        let timestamp = self.start_time.checked_add(duration)?;
        let timestamp = timestamp
            .duration_since(SystemTime::UNIX_EPOCH)
            .ok()?
            .as_millis();
        u64::try_from(timestamp).ok()
    }
}

/// Layer that performs the capturing.
pub struct Layer {
    inner: Arc<Inner>,
    system_events: system::SystemEvents,
}

impl Layer {
    fn emit(&self, entry: api::OwnedLogEntry) {
        self.system_events.send(Event::LogEntry(entry));
    }
}

/// Whether an event is sent to clients as it happens. Others are only part of
/// the log clients get when they connect.
///
/// Sending an event to a client logs more events, both here and in the
/// libraries doing it. If those were sent as well it would never end.
fn is_live(module: Option<&str>, level: Level) -> bool {
    if level <= Level::INFO {
        return true;
    }

    let Some(module) = module else {
        return false;
    };

    let own = module
        .strip_prefix(env!("CARGO_CRATE_NAME"))
        .is_some_and(|rest| rest.is_empty() || rest.starts_with("::"));

    own && module != web::WS_MODULE
}

impl<S> tracing_subscriber::Layer<S> for Layer
where
    S: Subscriber,
{
    fn on_event(
        &self,
        event: &tracing::Event<'_>,
        _ctx: tracing_subscriber::layer::Context<'_, S>,
    ) {
        let level = *event.metadata().level();
        let module = event.metadata().module_path();

        let mut text = String::with_capacity(32);
        let mut visitor = PrettyVisitor::new(Writer::new(&mut text), true);
        event.record(&mut visitor);

        let index = THREAD_INDEX_THREAD.with(|index| {
            if let Some(index) = index.get() {
                return index;
            }

            let new_index = THREAD_INDEX.fetch_add(1, Ordering::Relaxed);
            index.set(Some(new_index));
            new_index
        });

        let timestamp = Instant::now();

        let timestamp = self.inner.timestamp(timestamp).unwrap_or(u64::MIN);

        let entry = api::OwnedLogEntry {
            timestamp,
            target: module.unwrap_or("").to_owned(),
            level: to_level_string(level).to_owned(),
            text,
        };

        if is_live(module, level) {
            self.emit(entry.clone());
        }

        let Some(log) = index
            .checked_rem(self.inner.log.len())
            .and_then(|at| self.inner.log.get(at))
        else {
            return;
        };

        let mut log = log.lock();

        log.push_back(entry);

        if log.len() > self.inner.limit {
            log.pop_front();
        }
    }
}

/// Capturing handle.
#[derive(Clone)]
pub struct Capture {
    inner: Arc<Inner>,
}

impl Capture {
    pub(crate) fn read(&self) -> Vec<api::OwnedLogEntry> {
        let mut output = Vec::new();

        for log in &self.inner.log {
            log.lock().iter().for_each(|entry| {
                output.push(entry.clone());
            });
        }

        output.sort_by_key(|entry| entry.timestamp);
        output
    }
}

fn to_level_string(level: Level) -> &'static str {
    match level {
        Level::ERROR => "error",
        Level::WARN => "warn",
        Level::INFO => "info",
        Level::DEBUG => "debug",
        Level::TRACE => "trace",
    }
}

#[cfg(test)]
mod tests {
    use tracing::Level;

    use super::is_live;
    use crate::web;

    #[test]
    fn events_from_sending_are_not_live() {
        for level in [Level::DEBUG, Level::TRACE] {
            assert!(!is_live(Some(web::WS_MODULE), level));
            assert!(!is_live(Some("tungstenite::protocol"), level));
            assert!(!is_live(Some("jpv_other"), level));
            // Those of the `log` crate, which tungstenite uses.
            assert!(!is_live(None, level));
            assert!(is_live(Some("jpv"), level));
            assert!(is_live(Some("jpv::background"), level));
        }

        for level in [Level::ERROR, Level::WARN, Level::INFO] {
            assert!(is_live(Some(web::WS_MODULE), level));
            assert!(is_live(None, level));
        }
    }
}
