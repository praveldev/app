//! What a command gets: its payload, its bytes and the window that called.

use pravel::{
    ArgumentMetadata, BadRequestException, DeserializePipe, ExecutionContext, Identity,
    ParamSource, ParamType, PipeTransform, Result, RoutePipes, Value,
};
use serde::de::DeserializeOwned;

use crate::APP;

/// What the page sent in place of the arguments of a command.
pub(crate) enum CommandBody {
    /// The usual payload.
    Json(Value),
    /// Bytes, as a `Uint8Array` is sent.
    Bytes(Vec<u8>),
}

/// The arguments of a command, read with `host.switch_to_custom::<CommandArgs>()`, for guards, interceptors and
/// filters.
///
/// The counterpart of `switchToRpc()` of NestJS, for a call of a window.
pub struct CommandArgs {
    command: String,
    payload: Value,
    bytes: Option<Vec<u8>>,
    window: CallerWindow,
}

impl CommandArgs {
    /// Describes one call of the command `command`.
    pub(crate) fn new(command: &str, body: CommandBody, window: CallerWindow) -> Self {
        let (payload, bytes) = match body {
            CommandBody::Json(payload) => (payload, None),
            CommandBody::Bytes(bytes) => (Value::Null, Some(bytes)),
        };
        Self {
            command: command.to_owned(),
            payload,
            bytes,
            window,
        }
    }

    /// Returns the name of the command (`getPattern`).
    pub fn get_command(&self) -> &str {
        &self.command
    }

    /// Returns the payload; `null` when the page sent bytes (`getData`).
    pub fn get_payload(&self) -> &Value {
        &self.payload
    }

    /// Returns the bytes, when the page sent bytes. NestJS has no counterpart.
    pub fn get_bytes(&self) -> Option<&[u8]> {
        self.bytes.as_deref()
    }

    /// Returns the window that sent the command (`getClient`).
    pub fn get_window(&self) -> &CallerWindow {
        &self.window
    }

    /// Returns the payload of a command that expects JSON. Fails with 400 when the page sent bytes.
    fn json(&self) -> Result<&Value> {
        match self.bytes {
            Some(_) => {
                Err(BadRequestException::new("this command takes JSON, and got bytes").into())
            }
            None => Ok(&self.payload),
        }
    }
}

/// The window that sent a command.
///
/// The counterpart of `event.sender` of Electron.
#[derive(Clone)]
pub struct CallerWindow {
    label: String,
    #[cfg(feature = "desktop")]
    webview: Option<tauri::Webview>,
}

impl CallerWindow {
    /// Describes a call that no window sent, as from a test.
    pub(crate) fn detached() -> Self {
        Self {
            label: "test".to_owned(),
            #[cfg(feature = "desktop")]
            webview: None,
        }
    }

    /// Describes the webview that sent a call. The webview itself is kept only for the runtime of a real window.
    #[cfg(feature = "desktop")]
    pub(crate) fn of<R: tauri::Runtime>(webview: &tauri::Webview<R>) -> Self {
        let real: &dyn std::any::Any = webview;
        Self {
            label: webview.label().to_owned(),
            webview: real.downcast_ref::<tauri::Webview>().cloned(),
        }
    }

    /// Returns the label of the window; `test` for a call without a window. NestJS has no counterpart.
    pub fn label(&self) -> &str {
        &self.label
    }

    /// Returns the webview of Tauri, or `None` for a call without a window. NestJS has no counterpart.
    ///
    /// Its getters, such as `window().title()`, ask the event loop and wait. They answer while the application
    /// stops; only when the system ended the loop without asking first (Cmd+Q on macOS, logoff) does the stop hold
    /// the main thread, and a getter then blocks until the time limit of the stop ends the process.
    #[cfg(feature = "desktop")]
    pub fn webview(&self) -> Option<&tauri::Webview> {
        self.webview.as_ref()
    }
}

/// Two pipes run one after the other, as `@Body('id', A, B)` does in NestJS.
pub struct Then<P, Q> {
    first: P,
    second: Q,
}

impl<P: PipeTransform<Value>, Q: PipeTransform<P::Output>> PipeTransform for Then<P, Q> {
    type Output = Q::Output;

    /// Runs the first pipe, then the second on its result. Fails with the first error.
    async fn transform(&self, value: Value, metadata: &ArgumentMetadata) -> Result<Q::Output> {
        let value = self.first.transform(value, metadata).await?;
        self.second.transform(value, metadata).await
    }
}

/// The payload of a command or one of its fields, followed by the pipes of the argument. Created by
/// [`command_payload`] and [`command_field`].
///
/// The counterpart of `@Body()` in NestJS, for a command.
pub struct CommandArg<P = Identity> {
    metadata: ArgumentMetadata,
    pipe: P,
}

/// Reads the whole payload. The route-level pipes apply. Answers 400 when the page sent bytes.
///
/// The counterpart of `@Body()` (`@Payload()`) in NestJS.
pub fn command_payload() -> CommandArg {
    CommandArg {
        metadata: ArgumentMetadata::new(ParamType::Body, None),
        pipe: Identity,
    }
}

/// Reads one field of the payload; `null` when it is missing or the payload is not an object. Answers 400 when
/// the page sent bytes.
///
/// The counterpart of `@Body('id')` in NestJS.
pub fn command_field(name: &'static str) -> CommandArg {
    CommandArg {
        metadata: ArgumentMetadata::new(ParamType::Body, Some(name.into())),
        pipe: Identity,
    }
}

impl<P: PipeTransform<Value>> CommandArg<P> {
    /// Appends a pipe for this argument only (`@Body('id', ParseIntPipe)`).
    pub fn pipe<Q: PipeTransform<P::Output>>(self, pipe: Q) -> CommandArg<Then<P, Q>> {
        CommandArg {
            metadata: self.metadata,
            pipe: Then {
                first: self.pipe,
                second: pipe,
            },
        }
    }
}

impl<P: PipeTransform<Value, Output = Value>> CommandArg<P> {
    /// Decodes the value into `T`, like a DTO-typed argument with `ValidationPipe` and `transform` in NestJS.
    /// Answers 400 when it does not fit.
    pub fn to<T: DeserializeOwned + Send + 'static>(
        self,
    ) -> CommandArg<Then<P, DeserializePipe<T>>> {
        self.pipe(DeserializePipe::new())
    }
}

impl<P: PipeTransform<Value>> ParamSource for CommandArg<P> {
    type Output = P::Output;

    /// Reads the value, runs the route-level pipes, then those of the argument. Fails with 400 when the page sent
    /// bytes or a pipe refuses the value.
    async fn resolve(&self, ctx: &ExecutionContext, pipes: RoutePipes<'_>) -> Result<P::Output> {
        let payload = ctx.switch_to_custom::<CommandArgs>()?.json()?;
        let value = match self.metadata.data.as_deref() {
            None => payload.clone(),
            Some(name) => payload.get(name).cloned().unwrap_or_default(),
        };
        let value = pipes.apply(value, &self.metadata).await?;
        self.pipe.transform(value, &self.metadata).await
    }

    /// Reads the context of a command.
    fn context_type(&self) -> Option<pravel::ContextType> {
        Some(APP)
    }
}

/// The source behind [`command_bytes`].
struct BytesArg;

impl ParamSource for BytesArg {
    type Output = Vec<u8>;

    /// Returns the bytes. Fails with 400 when the page sent JSON.
    async fn resolve(&self, ctx: &ExecutionContext, _pipes: RoutePipes<'_>) -> Result<Vec<u8>> {
        let bytes = ctx.switch_to_custom::<CommandArgs>()?.get_bytes();
        bytes.map(<[u8]>::to_vec).ok_or_else(|| {
            BadRequestException::new("this command takes bytes, and got JSON").into()
        })
    }

    /// Reads the context of a command.
    fn context_type(&self) -> Option<pravel::ContextType> {
        Some(APP)
    }
}

/// Reads the bytes the page sent in place of JSON. No pipe applies. Answers 400 when it sent JSON.
///
/// The counterpart of `@Body()` on a route with a raw body parser in NestJS.
pub fn command_bytes() -> impl ParamSource<Output = Vec<u8>> {
    BytesArg
}

/// The source behind [`caller_window`].
struct WindowArg;

impl ParamSource for WindowArg {
    type Output = CallerWindow;

    /// Returns the window of the call. Fails outside a command.
    async fn resolve(
        &self,
        ctx: &ExecutionContext,
        _pipes: RoutePipes<'_>,
    ) -> Result<CallerWindow> {
        Ok(ctx.switch_to_custom::<CommandArgs>()?.get_window().clone())
    }

    /// Reads the context of a command.
    fn context_type(&self) -> Option<pravel::ContextType> {
        Some(APP)
    }
}

/// Passes the window that sent the command. No pipe applies.
///
/// The counterpart of `@ConnectedSocket()` in NestJS, for a call of a window.
pub fn caller_window() -> impl ParamSource<Output = CallerWindow> {
    WindowArg
}
