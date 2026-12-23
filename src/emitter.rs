//! Events from the application to its windows.

#[cfg(feature = "desktop")]
use std::sync::Arc;
use std::{
    error::Error,
    fmt,
    sync::{Mutex, PoisonError},
};

use pravel::Value;
use serde::Serialize;

#[cfg(feature = "desktop")]
use tauri::Emitter as _;

#[cfg(feature = "desktop")]
tokio::task_local! {
    /// The window of the application that is being created, for `WindowModule` (AP-R19). A task-local and not a
    /// global, so that two applications in one process do not meet.
    pub(crate) static WINDOW: Arc<WindowSlot>;
}

/// Where the handle of Tauri appears once the window exists, and disappears when the application ends.
#[cfg(feature = "desktop")]
#[derive(Default)]
pub(crate) struct WindowSlot(std::sync::RwLock<Option<tauri::AppHandle>>);

#[cfg(feature = "desktop")]
impl WindowSlot {
    /// Sets or takes away the handle.
    pub(crate) fn set(&self, handle: Option<tauri::AppHandle>) {
        *self.0.write().unwrap_or_else(PoisonError::into_inner) = handle;
    }

    /// Returns the handle, when there is a window.
    fn get(&self) -> Option<tauri::AppHandle> {
        self.0
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

/// Where the events of an emitter go.
enum Sink {
    /// There is no window: events are dropped.
    Detached,
    /// Kept for a test to read.
    Recording(Mutex<Vec<EmittedEvent>>),
    /// The windows of a desktop application.
    #[cfg(feature = "desktop")]
    Window(Arc<WindowSlot>),
}

/// Sends events to the page. Without a window it drops them.
///
/// The counterpart of `webContents.send(..)` of Electron. Provided by [`WindowModule`](crate::WindowModule).
pub struct WindowEmitter {
    sink: Sink,
}

impl WindowEmitter {
    /// Returns the emitter of the application that is being created: that of its window, or one without a window.
    pub(crate) fn current() -> Self {
        #[cfg(feature = "desktop")]
        if let Ok(slot) = WINDOW.try_with(Arc::clone) {
            return Self {
                sink: Sink::Window(slot),
            };
        }
        Self {
            sink: Sink::Detached,
        }
    }

    /// Creates an emitter that keeps its events for [`events`](Self::events), for tests. NestJS has no
    /// counterpart; a test there would mock `webContents`.
    pub fn recording() -> Self {
        Self {
            sink: Sink::Recording(Mutex::default()),
        }
    }

    /// Sends an event to every window (`webContents.send` to all). Fails when the name is invalid or the payload
    /// cannot be serialized, and when the window system refuses it.
    pub fn emit<T: Serialize>(&self, event: &str, payload: T) -> Result<(), EmitError> {
        self.send(None, event, payload)
    }

    /// Sends an event to the window with this label (`window.webContents.send`). Fails like [`emit`](Self::emit).
    /// An unknown label is not an error.
    pub fn emit_to<T: Serialize>(
        &self,
        label: &str,
        event: &str,
        payload: T,
    ) -> Result<(), EmitError> {
        self.send(Some(label), event, payload)
    }

    /// Returns the events so far; always empty unless made with [`recording`](Self::recording). NestJS has no
    /// counterpart.
    pub fn events(&self) -> Vec<EmittedEvent> {
        match &self.sink {
            Sink::Recording(events) => events
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone(),
            _ => Vec::new(),
        }
    }

    /// Returns the handle of Tauri once the window exists (the `BrowserWindow` of Electron, roughly).
    ///
    /// The getters of its windows, such as `title()`, ask the event loop and wait. They answer while the
    /// application stops; only when the system ended the loop without asking first (Cmd+Q on macOS, logoff) does
    /// the stop hold the main thread, and a getter then blocks until the time limit of the stop ends the process.
    #[cfg(feature = "desktop")]
    pub fn app_handle(&self) -> Option<tauri::AppHandle> {
        match &self.sink {
            Sink::Window(slot) => slot.get(),
            _ => None,
        }
    }

    /// Checks and serializes an event, then gives it to the sink. Fails like [`emit`](Self::emit).
    fn send<T: Serialize>(
        &self,
        label: Option<&str>,
        event: &str,
        payload: T,
    ) -> Result<(), EmitError> {
        if !is_valid_event(event) {
            return Err(EmitError::InvalidName(event.to_owned()));
        }
        let payload = serde_json::to_value(payload).map_err(EmitError::Payload)?;
        match &self.sink {
            Sink::Recording(events) => {
                let kept = EmittedEvent {
                    label: label.map(str::to_owned),
                    event: event.to_owned(),
                    payload,
                };
                let mut events = events.lock().unwrap_or_else(PoisonError::into_inner);
                events.push(kept);
                Ok(())
            }
            #[cfg(feature = "desktop")]
            Sink::Window(slot) => match slot.get() {
                Some(handle) => match label {
                    Some(label) => handle.emit_to(label, event, payload),
                    None => handle.emit(event, payload),
                }
                .map_err(EmitError::Window),
                None => dropped(event),
            },
            Sink::Detached => dropped(event),
        }
    }
}

/// Logs that an event went nowhere, because there is no window (AP-R18). Never fails.
fn dropped(event: &str) -> Result<(), EmitError> {
    tracing::debug!(event, "no window: the event is dropped");
    Ok(())
}

/// Says whether Tauri accepts `name` for an event (AP-R17).
fn is_valid_event(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '/' | ':' | '_'))
}

/// An event kept by a recording emitter. NestJS has no counterpart.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct EmittedEvent {
    /// The label it was sent to; `None` for every window.
    pub label: Option<String>,
    /// The name of the event.
    pub event: String,
    /// What it carried.
    pub payload: Value,
}

/// Why an event was not sent. It is an [`Error`], so `?` turns it into a 500 in a handler.
///
/// NestJS has no counterpart.
#[derive(Debug)]
#[non_exhaustive]
pub enum EmitError {
    /// The name is empty or has a character other than a letter, a digit, `-`, `/`, `:` and `_`.
    InvalidName(String),
    /// The payload cannot be serialized.
    Payload(serde_json::Error),
    /// The window system refused it.
    #[cfg(feature = "desktop")]
    Window(tauri::Error),
}

impl fmt::Display for EmitError {
    /// Says what went wrong, without the payload.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidName(name) => write!(
                f,
                "the event name `{name}` is not valid: use letters, digits, `-`, `/`, `:` and `_`"
            ),
            Self::Payload(_) => f.write_str("the payload of the event cannot be serialized"),
            #[cfg(feature = "desktop")]
            Self::Window(_) => f.write_str("the window system refused the event"),
        }
    }
}

impl Error for EmitError {
    /// Returns the error of the serializer or of the window system.
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::InvalidName(_) => None,
            Self::Payload(error) => Some(error),
            #[cfg(feature = "desktop")]
            Self::Window(error) => Some(error),
        }
    }
}

#[cfg(all(test, feature = "desktop"))]
mod tests {
    use pravel::{Export, Module};

    use super::*;
    use crate::WindowModule;

    /// Creates the module as the application of the window `slot` does, and returns where its emitter sends.
    async fn slot_of_a_new_emitter(slot: Arc<WindowSlot>) -> Option<Arc<WindowSlot>> {
        let module = WINDOW.scope(slot, WindowModule::create(())).await.ok()?;
        let emitter: Arc<WindowEmitter> = module.export();
        match &emitter.sink {
            Sink::Window(slot) => Some(slot.clone()),
            _ => None,
        }
    }

    /// AP-R19: two applications in one process get the window of their own, and one outside a window gets none.
    #[tokio::test]
    async fn each_application_gets_its_own_window() {
        let (first, second) = (
            Arc::new(WindowSlot::default()),
            Arc::new(WindowSlot::default()),
        );
        let (one, two) = tokio::join!(
            slot_of_a_new_emitter(first.clone()),
            slot_of_a_new_emitter(second.clone()),
        );
        assert!(Arc::ptr_eq(&one.unwrap(), &first));
        assert!(Arc::ptr_eq(&two.unwrap(), &second));
        let outside = WindowModule::create(()).await.unwrap();
        let emitter: Arc<WindowEmitter> = outside.export();
        assert!(matches!(emitter.sink, Sink::Detached));
    }
}
