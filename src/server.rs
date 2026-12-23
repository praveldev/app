//! Running the commands of an application: the server connected to it, and the client that calls them.

use std::{
    collections::{HashMap, hash_map::Entry},
    io,
    net::SocketAddr,
    sync::{Arc, Mutex, OnceLock, PoisonError},
    time::Duration,
};

use pravel::{
    App, AppError, ArgumentsHost, BoxFuture, ConnectedServer, Exception, GlobalEnhancers,
    HandlerRegistry, HttpAdapter, Module, NotFoundException, Pipeline, Reply, RunningServer,
    ServiceUnavailableException, ShutdownHandle, Value, default_exception_reply,
};
use tokio::{
    net::TcpListener,
    runtime::Handle,
    sync::{oneshot, watch},
    task::JoinHandle,
};

use crate::{
    args::{CallerWindow, CommandArgs, CommandBody},
    command::{CommandBinding, is_valid_name},
};

/// One compiled command.
struct Command {
    pipeline: Arc<Pipeline>,
    /// `Controller::method`, for the log.
    handler: String,
}

/// What the application gave when it was initialized.
struct Table {
    commands: HashMap<&'static str, Command>,
    /// The runtime of the application, which runs every command.
    runtime: Handle,
}

/// Whether commands are accepted.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// The init hooks have not run yet.
    Starting,
    /// Commands run.
    Open,
    /// Shutdown began: no new command, running ones may finish.
    Closed,
    /// The time for running commands is over.
    Abandoned,
}

/// The phase and the number of commands that run, changed together.
struct State {
    phase: Phase,
    running: usize,
}

/// What the server and the clients of one application share.
struct Shared {
    table: OnceLock<Table>,
    state: watch::Sender<State>,
    /// The shutdown timeout of the application; `None` waits for ever.
    timeout: Mutex<Option<Duration>>,
}

impl Shared {
    /// Creates the state of an application that is starting.
    fn new() -> Self {
        let (state, _) = watch::channel(State {
            phase: Phase::Starting,
            running: 0,
        });
        Self {
            table: OnceLock::new(),
            state,
            timeout: Mutex::new(None),
        }
    }

    /// Counts a new command, unless none is accepted now. The guard counts it out again.
    fn admit(self: &Arc<Self>) -> Option<Running> {
        let admitted = self.state.send_if_modified(|state| {
            let open = state.phase == Phase::Open;
            if open {
                state.running += 1;
            }
            open
        });
        admitted.then(|| Running(self.clone()))
    }

    /// Refuses new commands, waits for the running ones for the shutdown timeout, then gives them up.
    async fn drain(&self) {
        self.state.send_modify(|state| {
            if state.phase != Phase::Abandoned {
                state.phase = Phase::Closed;
            }
        });
        let limit = *self.timeout.lock().unwrap_or_else(PoisonError::into_inner);
        let mut state = self.state.subscribe();
        let idle = state.wait_for(|state| state.running == 0 || state.phase == Phase::Abandoned);
        let in_time = match limit {
            None => {
                let _ = idle.await;
                true
            }
            Some(limit) => tokio::time::timeout(limit, idle).await.is_ok(),
        };
        if !in_time {
            tracing::warn!("commands still run after the shutdown timeout; shutting down");
            self.state
                .send_modify(|state| state.phase = Phase::Abandoned);
        }
    }
}

/// One running command.
struct Running(Arc<Shared>);

impl Drop for Running {
    /// Counts the command out, also when it panicked.
    fn drop(&mut self) {
        self.0.state.send_modify(|state| {
            state.running = state.running.saturating_sub(1);
        });
    }
}

/// The server connected to an application: it takes the commands and follows the lifecycle.
struct Server {
    shared: Arc<Shared>,
    /// Told when commands are accepted. Dropped without a word when the application does not get that far.
    ready: Option<oneshot::Sender<()>>,
}

impl ConnectedServer for Server {
    /// Compiles every handler made with [`command`](crate::command). Fails with `InvalidHandler` for an invalid
    /// name or a name that is used twice.
    fn register(&mut self, handlers: &HandlerRegistry<'_>) -> Result<(), AppError> {
        let mut commands: HashMap<&'static str, Command> = HashMap::new();
        for handler in handlers.compile::<CommandBinding>(&GlobalEnhancers::default(), true)? {
            let name = handler.binding().0;
            if !is_valid_name(name) {
                let reason = format!(
                    "the command name `{name}` is not valid: use ASCII letters, digits, `_` and `-`, in parts joined by `.`"
                );
                return Err(AppError::invalid_handler(handler.name(), reason));
            }
            match commands.entry(name) {
                Entry::Occupied(first) => {
                    let reason = format!(
                        "the command `{name}` exists already, in `{}`: give one of them another name",
                        first.get().handler
                    );
                    return Err(AppError::invalid_handler(handler.name(), reason));
                }
                Entry::Vacant(free) => {
                    free.insert(Command {
                        pipeline: handler.pipeline().clone(),
                        handler: handler.name().to_owned(),
                    });
                }
            }
        }
        let runtime = Handle::try_current()
            .map_err(|_| AppError::Internal("commands need a Tokio runtime"))?;
        self.shared
            .table
            .set(Table { commands, runtime })
            .map_err(|_| AppError::Internal("the commands were registered twice"))
    }

    /// Remembers how long running commands may take at the end.
    fn set_shutdown_timeout(&mut self, timeout: Option<Duration>) {
        *self
            .shared
            .timeout
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = timeout;
    }

    /// Accepts commands, which the init hooks have run for, until the shutdown.
    fn start(
        self: Box<Self>,
        shutdown: BoxFuture<'static, ()>,
    ) -> BoxFuture<'static, Result<RunningServer, AppError>> {
        Box::pin(async move {
            let Self { shared, ready } = *self;
            shared.state.send_modify(|state| {
                if state.phase == Phase::Starting {
                    state.phase = Phase::Open;
                }
            });
            if let Some(ready) = ready {
                // Nobody listens when the start was given up.
                let _ = ready.send(());
            }
            let running: RunningServer = Box::pin(async move {
                shutdown.await;
                shared.drain().await;
                Ok(())
            });
            Ok(running)
        })
    }
}

/// An application whose commands can be called: behind a window, or in a test without one.
///
/// The counterpart of an application made with `NestFactory.createApplicationContext` behind `ipcMain` of
/// Electron. End it with [`stop`](Self::stop): an application that is only dropped keeps running.
pub struct RunningApp {
    shared: Arc<Shared>,
    shutdown: ShutdownHandle,
    serving: JoinHandle<Result<(), AppError>>,
    /// Holds `Some(failed)` once the application has ended.
    #[cfg(feature = "desktop")]
    ended: watch::Receiver<Option<bool>>,
}

impl RunningApp {
    /// Runs the init hooks and accepts commands (`app.init()`). Fails when a handler or a hook does, after the
    /// shutdown hooks. HTTP routes are not served.
    ///
    /// The application must not have been initialized before. Needs a Tokio runtime.
    pub async fn start<M: Module, A: HttpAdapter>(app: App<M, A>) -> Result<Self, AppError> {
        let never = std::future::pending::<()>();
        Self::launch(app, None, never).await?.ok_or(INTERRUPTED)
    }

    /// Like [`start`](Self::start), and serves HTTP on `address` (`app.listen()`). Fails also when the address
    /// cannot be bound, before any init hook runs.
    pub async fn start_listening<M: Module, A: HttpAdapter>(
        app: App<M, A>,
        address: SocketAddr,
    ) -> Result<Self, AppError> {
        let listener = Self::bind(address).await?;
        let never = std::future::pending::<()>();
        Self::launch(app, Some(listener), never)
            .await?
            .ok_or(INTERRUPTED)
    }

    /// Binds the address of `listen`. Fails when it cannot be bound.
    pub(crate) async fn bind(address: SocketAddr) -> Result<TcpListener, AppError> {
        TcpListener::bind(address).await.map_err(|error| {
            let text = format!("cannot listen on {address}: {error}");
            AppError::Io(io::Error::new(error.kind(), text))
        })
    }

    /// Connects the command server, runs the application in a task and waits until commands are accepted.
    ///
    /// When `interrupt` resolves first, the start is given up: the core runs the hooks of an interrupted `init`,
    /// and the result is `None`. What `interrupt` resolved to is held until then. Without a listener, HTTP routes
    /// are not served and a warning says so (AP-R28). Fails as [`start`](Self::start) does.
    pub(crate) async fn launch<M: Module, A: HttpAdapter, G>(
        mut app: App<M, A>,
        listener: Option<TcpListener>,
        interrupt: impl Future<Output = G>,
    ) -> Result<Option<Self>, AppError> {
        if listener.is_none() {
            app.on_routes(|routes| {
                if !routes.is_empty() {
                    tracing::warn!(
                        "the application has HTTP routes, which are not served: give `listen` an address to serve them"
                    );
                }
                Ok(())
            });
        }
        let shared = Arc::new(Shared::new());
        let (ready, is_ready) = oneshot::channel();
        app.connect(Server {
            shared: shared.clone(),
            ready: Some(ready),
        });
        let shutdown = app.shutdown_handle();
        let (end, ended) = watch::channel(None);
        #[cfg(not(feature = "desktop"))]
        drop(ended);
        let serving = tokio::spawn(async move {
            let result = match listener {
                Some(listener) => app.listen(listener).await,
                None => app.serve_connected().await,
            };
            end.send_replace(Some(result.is_err()));
            result
        });
        let ready = tokio::select! {
            biased;
            held = interrupt => {
                shutdown.shutdown();
                let ended = joined(serving.await);
                drop(held);
                ended?;
                return Ok(None);
            }
            ready = is_ready => ready,
        };
        if ready.is_err() {
            // The application failed, or it dropped the server because it was initialized already.
            shutdown.shutdown();
            joined(serving.await)?;
            return Err(AppError::Internal(
                "the application stopped before it accepted commands; was it initialized before?",
            ));
        }
        Ok(Some(Self {
            shared,
            shutdown,
            serving,
            #[cfg(feature = "desktop")]
            ended,
        }))
    }

    /// Returns a client that calls the commands. Cloning is cheap. NestJS has no counterpart.
    pub fn client(&self) -> CommandClient {
        CommandClient(self.shared.clone())
    }

    /// Stops accepting commands, waits for those that run, then runs the shutdown hooks (`app.close()`). Fails
    /// when a hook does, or when a server of the application ended with an error.
    pub async fn stop(self) -> Result<(), AppError> {
        self.shared.drain().await;
        self.shutdown.shutdown();
        joined(self.serving.await)
    }

    /// Resolves when the application has ended by itself, with `true` when it failed.
    #[cfg(feature = "desktop")]
    pub(crate) fn ended(&self) -> impl Future<Output = bool> + Send + use<> {
        let mut ended = self.ended.clone();
        async move {
            match ended.wait_for(Option::is_some).await {
                Ok(failed) => failed.unwrap_or(true),
                // The task is gone without a result: it panicked.
                Err(_) => true,
            }
        }
    }
}

/// The error for a start that was given up although nothing could give it up.
const INTERRUPTED: AppError = AppError::Internal("the start was interrupted");

/// Returns the result of the task that ran the application. Fails also when the task itself failed.
fn joined(result: Result<Result<(), AppError>, tokio::task::JoinError>) -> Result<(), AppError> {
    result.map_err(|error| AppError::Io(io::Error::other(error)))?
}

/// Calls the commands of a running application.
///
/// The counterpart of `ipcRenderer.invoke` of Electron, for tests and for code next to the window.
#[derive(Clone)]
pub struct CommandClient(Arc<Shared>);

impl CommandClient {
    /// Calls a command as `invoke(name, payload)` does in the page. Fails with the body the page would receive.
    pub async fn invoke(&self, name: &str, payload: Value) -> Result<Value, Value> {
        self.call(name, CommandBody::Json(payload), CallerWindow::detached())
            .await
    }

    /// Calls a command with bytes in place of JSON. Fails like [`invoke`](Self::invoke).
    pub async fn invoke_bytes(&self, name: &str, bytes: Vec<u8>) -> Result<Value, Value> {
        self.call(name, CommandBody::Bytes(bytes), CallerWindow::detached())
            .await
    }

    /// Runs the command `name` in a task of its own. Fails with the error body: 503 when no command is accepted,
    /// 404 for an unknown name, and what the pipeline answers otherwise.
    pub(crate) async fn call(
        &self,
        name: &str,
        body: CommandBody,
        window: CallerWindow,
    ) -> Result<Value, Value> {
        let unavailable = || {
            rejection(ServiceUnavailableException::new("the application is not available").into())
        };
        let running = self.0.admit().ok_or_else(unavailable)?;
        let table = self.0.table.get().ok_or_else(unavailable)?;
        let Some(command) = table.commands.get(name) else {
            let message = format!("Cannot invoke {name}");
            return Err(rejection(NotFoundException::new(message).into()));
        };
        let pipeline = command.pipeline.clone();
        let host = ArgumentsHost::custom("app", CommandArgs::new(name, body, window));
        let task = table.runtime.spawn(async move {
            let _running = running;
            pipeline.dispatch(host).await
        });
        match task.await {
            Ok(Ok(reply)) => outcome(reply, &command.handler),
            Ok(Err(exception)) => Err(rejection(exception)),
            Err(_) => {
                tracing::error!(
                    handler = command.handler,
                    "the handler of a command panicked"
                );
                Err(internal_error())
            }
        }
    }
}

/// Turns the reply of a handler or a filter into the answer of the promise: a status of 400 or more rejects
/// (AP-R13). Fails with 500 for a reply that has no JSON form (AP-R16).
fn outcome(reply: Reply, handler: &str) -> Result<Value, Value> {
    let failed = reply
        .status()
        .is_some_and(|status| status.is_client_error() || status.is_server_error());
    match reply.into_value() {
        Ok(value) if failed => Err(value),
        Ok(value) => Ok(value),
        Err(error) => {
            tracing::error!(handler, "the reply of a command cannot be sent: {error}");
            Err(internal_error())
        }
    }
}

/// Returns the body of a failure whose details stay in the log, as pravel answers an unknown error over HTTP.
fn internal_error() -> Value {
    serde_json::json!({ "statusCode": 500, "message": "Internal server error" })
}

/// Returns the body pravel would send over HTTP for `exception` (AP-R11). An error that is not an
/// `HttpException` is logged and answered without its text.
fn rejection(exception: Exception) -> Value {
    default_exception_reply(&exception)
        .into_value()
        .unwrap_or_else(|error| {
            tracing::error!("the body of an error cannot be sent: {error}");
            internal_error()
        })
}
