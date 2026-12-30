//! The window: starts the application, hands the calls of the page to it, and stops it with the window.

use std::{
    io::IsTerminal,
    marker::PhantomData,
    net::SocketAddr,
    process::ExitCode,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

use pravel::{App, AppError, AxumAdapter, Factory, Module};
use tauri::{
    RESTART_EXIT_CODE, RunEvent, Runtime, async_runtime,
    ipc::{Invoke, InvokeBody, InvokeError},
    utils::config::{Config, WindowConfig},
};

use crate::{
    CallerWindow, CommandClient, RunningApp,
    args::CommandBody,
    emitter::{WINDOW, WindowSlot},
};

/// The label of the window the options are written over.
const MAIN: &str = "main";

/// The time running commands get after the window closed, unless set.
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(10);

/// What the whole stop may take beyond the shutdown timeout, for the hooks.
const HOOK_GRACE: Duration = Duration::from_secs(5);

/// What the builder says about the window `main`; `None` keeps what the configuration has.
#[derive(Default)]
struct WindowOptions {
    title: Option<String>,
    width: Option<f64>,
    height: Option<f64>,
    resizable: Option<bool>,
}

/// A change of the application before it starts.
type Configure<M> = Box<dyn FnOnce(&mut App<M, AxumAdapter>)>;

/// A change of the builder of Tauri.
type Customize = Box<dyn FnOnce(tauri::Builder<tauri::Wry>) -> tauri::Builder<tauri::Wry>>;

/// A desktop application, what `#[pravel_app::main]` builds: the root module `M` behind a window of Tauri.
///
/// The counterpart of `NestFactory.createApplicationContext` with a `BrowserWindow` of Electron.
pub struct DesktopApp<M> {
    context: tauri::Context,
    window: WindowOptions,
    configure: Vec<Configure<M>>,
    tauri: Vec<Customize>,
    listen: Option<SocketAddr>,
    shutdown_timeout: Duration,
    error_dialog: bool,
    module: PhantomData<fn() -> M>,
}

impl<M: Module> DesktopApp<M> {
    /// Starts from the configuration that `tauri::generate_context!()` read at compile time (`NestFactory.create`
    /// with `new BrowserWindow`).
    pub fn new(context: tauri::Context) -> Self {
        Self {
            context,
            window: WindowOptions::default(),
            configure: Vec::new(),
            tauri: Vec::new(),
            listen: None,
            shutdown_timeout: SHUTDOWN_TIMEOUT,
            error_dialog: true,
            module: PhantomData,
        }
    }

    /// Sets the text of the title bar (`new BrowserWindow({ title })`).
    #[must_use]
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.window.title = Some(title.into());
        self
    }

    /// Sets the width of the page in logical pixels (`new BrowserWindow({ width })`).
    #[must_use]
    pub fn width(mut self, width: f64) -> Self {
        self.window.width = Some(width);
        self
    }

    /// Sets the height of the page in logical pixels (`new BrowserWindow({ height })`).
    #[must_use]
    pub fn height(mut self, height: f64) -> Self {
        self.window.height = Some(height);
        self
    }

    /// Says whether the user can resize the window (`new BrowserWindow({ resizable })`).
    #[must_use]
    pub fn resizable(mut self, resizable: bool) -> Self {
        self.window.resizable = Some(resizable);
        self
    }

    /// Changes the application before it starts, for example with `use_global_pipes` (the lines of `main.ts`
    /// between `NestFactory.create` and `listen`). Called twice, both run in order.
    #[must_use]
    pub fn configure(mut self, f: impl FnOnce(&mut App<M, AxumAdapter>) + 'static) -> Self {
        self.configure.push(Box::new(f));
        self
    }

    /// Changes the builder of Tauri: plugins, menus, a tray icon, `setup`. An `invoke_handler` set here is
    /// replaced. Called twice, both run in order. NestJS has no counterpart; it is the escape hatch that
    /// `getHttpAdapter` is for HTTP.
    #[must_use]
    pub fn tauri(
        mut self,
        f: impl FnOnce(tauri::Builder<tauri::Wry>) -> tauri::Builder<tauri::Wry> + 'static,
    ) -> Self {
        self.tauri.push(Box::new(f));
        self
    }

    /// Serves the HTTP routes on this address too (`app.listen`). Any program on the computer can call them.
    #[must_use]
    pub fn listen(mut self, address: SocketAddr) -> Self {
        self.listen = Some(address);
        self
    }

    /// Sets how long running commands may take after the window closed; 10 seconds unless set. NestJS has no
    /// counterpart. It replaces a `set_shutdown_timeout` made in [`configure`](Self::configure).
    #[must_use]
    pub fn shutdown_timeout(mut self, timeout: Duration) -> Self {
        self.shutdown_timeout = timeout;
        self
    }

    /// Says whether a native dialog tells that the application could not start; it does unless set to `false`. It
    /// shows only when stderr is not a terminal, and it names no reason: that stays in stderr and the log. Turn it
    /// off for a kiosk, or for a service that starts the application again. On Linux a failure of Tauri's own
    /// `build`, such as a plugin that refuses to start, shows none: the dialog could not open any more. The
    /// counterpart of `dialog.showErrorBox` of Electron.
    #[must_use]
    pub fn error_dialog(mut self, shown: bool) -> Self {
        self.error_dialog = shown;
        self
    }

    /// Runs the application until its last window closes, on the runtime of Tauri (`bootstrap()`). Returns a
    /// failure when it cannot start or stop, and writes why to stderr and to the log. Otherwise returns the code
    /// given to `AppHandle::exit`, or success.
    ///
    /// Must be called from the main thread, outside any Tokio runtime. SIGINT and SIGTERM stop the application,
    /// also while it starts. The event loop goes on while the application stops, so that commands and hooks can
    /// still ask a window something; only when the system ends the loop without asking first (Cmd+Q on macOS,
    /// logoff) does the stop hold the main thread. A stop that takes longer than the shutdown timeout and 5 seconds
    /// ends the process with exit code 1; with [`listen`](Self::listen) the timeout counts twice, once for commands and
    /// once for HTTP requests.
    pub fn run(mut self) -> ExitCode {
        // This is an entry point of its own: a plain `fn main`, on the runtime of Tauri.
        pravel::__private::mark_started();
        let package = self.context.package_info().name.clone();
        apply_window(self.context.config_mut(), &self.window, &package);
        let windows = &self.context.config().app.windows;
        let title = windows.iter().find(|window| window.label == MAIN);
        let alert = Alert {
            enabled: self.error_dialog,
            title: title.map_or(package, |window| window.title.clone()),
        };
        let slot = Arc::new(WindowSlot::default());
        let (timeout, listen) = (self.shutdown_timeout, self.listen);
        let limit = stop_limit(timeout, listen.is_some());
        // Before the modules are created, so that no signal of the start is lost (AP-R26).
        let mut signals = match async_runtime::block_on(async { Signals::new() }) {
            Ok(signals) => signals,
            Err(error) => return alert.not_started(&error),
        };
        let start = start::<M>(self.configure, listen, timeout, &slot, &mut signals);
        let running = match async_runtime::block_on(start) {
            Ok(Some(running)) => running,
            // A signal ended the start; that is a stop as any other.
            Ok(None) => return ExitCode::SUCCESS,
            Err(error) => return alert.not_started(&error),
        };

        let mut builder = tauri::Builder::default();
        for customize in self.tauri {
            builder = customize(builder);
        }
        let built = builder
            .invoke_handler(invoke_handler(running.client()))
            .build(self.context);
        let window = match built {
            Ok(window) => window,
            Err(error) => {
                stop_here(running, limit);
                return alert.not_built(&error);
            }
        };

        slot.set(Some(window.handle().clone()));
        let closer = close_on(window.handle().clone(), signals, running.ended());
        let failed = Arc::new(AtomicBool::new(false));
        let mut window_loop = WindowLoop {
            running: Some(running),
            stopping: None,
            stopped: Arc::new(AtomicBool::new(false)),
            failed: failed.clone(),
            closer,
            slot,
            limit,
        };
        let code = window.run_return(move |handle, event| window_loop.on(handle, event));
        if failed.load(Ordering::SeqCst) {
            return ExitCode::FAILURE;
        }
        u8::try_from(code).map_or(ExitCode::FAILURE, ExitCode::from)
    }
}

/// What the event loop keeps to stop the application.
struct WindowLoop {
    /// Taken when the stop begins.
    running: Option<RunningApp>,
    /// The task of a stop that runs while the loop goes on.
    stopping: Option<async_runtime::JoinHandle<()>>,
    /// Set by that task when it is done: from then on the loop may end.
    stopped: Arc<AtomicBool>,
    /// Set when the stop went wrong.
    failed: Arc<AtomicBool>,
    /// The task of [`close_on`].
    closer: async_runtime::JoinHandle<()>,
    slot: Arc<WindowSlot>,
    limit: Duration,
}

impl WindowLoop {
    /// Stops the application when the loop is about to end (AP-R24).
    fn on(&mut self, handle: &tauri::AppHandle, event: RunEvent) {
        match event {
            // A restart cannot be prevented; it is left to `Exit`.
            RunEvent::ExitRequested { code, api, .. } if code != Some(RESTART_EXIT_CODE) => {
                if self.stopped.load(Ordering::SeqCst) {
                    return;
                }
                // Also a second request while the application still stops: it must not cut the stop short.
                api.prevent_exit();
                let Some(running) = self.begin() else {
                    return;
                };
                let deadline = Deadline::start(self.limit);
                let (failed, stopped) = (self.failed.clone(), self.stopped.clone());
                let (handle, slot) = (handle.clone(), self.slot.clone());
                self.stopping = Some(async_runtime::spawn(async move {
                    if !stop(running).await {
                        failed.store(true, Ordering::SeqCst);
                    }
                    drop(deadline);
                    slot.set(None);
                    stopped.store(true, Ordering::SeqCst);
                    handle.exit(code.unwrap_or(0));
                }));
            }
            RunEvent::Exit => {
                if let Some(running) = self.begin() {
                    // Nobody asked first: this is the last point, on the main thread.
                    if !stop_here(running, self.limit) {
                        self.failed.store(true, Ordering::SeqCst);
                    }
                } else if let Some(stopping) = self.stopping.take() {
                    // The loop ends although the stop still runs; its limit still counts.
                    if async_runtime::block_on(stopping).is_err() {
                        self.failed.store(true, Ordering::SeqCst);
                    }
                }
                self.slot.set(None);
            }
            _ => {}
        }
    }

    /// Takes the application, to stop it, unless that has begun. Ends the task of [`close_on`] first, so that it
    /// cannot replace the exit code once the application has ended.
    fn begin(&mut self) -> Option<RunningApp> {
        let running = self.running.take()?;
        self.closer.abort();
        Some(running)
    }
}

/// Creates the modules, applies the changes of the builder and runs the init hooks. Returns `None` when a signal
/// ended the start: what had started is stopped within the limit of a stop. Fails as `RunningApp::start` and
/// `start_listening` do.
async fn start<M: Module>(
    configure: Vec<Configure<M>>,
    listen: Option<SocketAddr>,
    timeout: Duration,
    slot: &Arc<WindowSlot>,
    signals: &mut Signals,
) -> Result<Option<RunningApp>, AppError> {
    // A task of its own, so that a provider that blocks its thread while it is created does not hold back signals.
    let creating = async_runtime::spawn(WINDOW.scope(slot.clone(), Factory::create::<M>()));
    let mut app = tokio::select! {
        biased;
        // No hook has run yet, so there is nothing to stop: the process ends with the task unfinished.
        () = signals.next() => return Ok(None),
        app = creating => app.map_err(|error| AppError::Io(std::io::Error::other(error)))??,
    };
    for change in configure {
        change(&mut app);
    }
    app.set_shutdown_timeout(Some(timeout));
    let listener = match listen {
        Some(address) => Some(RunningApp::bind(address).await?),
        None => None,
    };
    let limit = stop_limit(timeout, listen.is_some());
    let interrupt = async {
        signals.next().await;
        Deadline::start(limit)
    };
    RunningApp::launch(app, listener, interrupt).await
}

/// Returns what the whole stop may take. With HTTP the shutdown timeout counts twice: the core waits for open requests
/// only after the commands are done, and the hooks must still get their time.
fn stop_limit(timeout: Duration, serves_http: bool) -> Duration {
    let waiting = if serves_http {
        timeout.saturating_mul(2)
    } else {
        timeout
    };
    waiting.saturating_add(HOOK_GRACE)
}

/// The limit of a stop (AP-R25), kept by a thread of its own: it runs out also when every worker of the runtime is
/// blocked. Dropping it in time disarms it.
struct Deadline {
    _disarm: mpsc::Sender<()>,
}

impl Deadline {
    /// Ends the process with exit code 1 unless the result is dropped within `limit`.
    fn start(limit: Duration) -> Self {
        let (disarm, armed) = mpsc::channel::<()>();
        let clock = thread::Builder::new()
            .name("pravel-app-deadline".to_owned())
            .spawn(move || {
                if armed.recv_timeout(limit) == Err(mpsc::RecvTimeoutError::Timeout) {
                    tracing::error!(
                        "the application did not stop within {limit:?}; ending the process"
                    );
                    eprintln!("the application did not stop within {limit:?}; ending the process");
                    std::process::exit(1);
                }
            });
        if let Err(error) = clock {
            tracing::error!("the stop has no time limit, because no thread could start: {error}");
        }
        Self { _disarm: disarm }
    }
}

/// How a failed start is told.
struct Alert {
    /// Whether the dialog is wanted.
    enabled: bool,
    /// The title of the window `main`.
    title: String,
}

impl Alert {
    /// Reports a failure before the window (AP-R23), shows the dialog when nobody reads stderr (AP-R36), and
    /// returns the exit code for it. What had started must be stopped before (AP-R38).
    fn not_started(&self, error: &dyn std::fmt::Display) -> ExitCode {
        self.report(error, false)
    }

    /// Like [`not_started`](Self::not_started), for a failure of `build`, after which Tauri has started the window
    /// system.
    fn not_built(&self, error: &dyn std::fmt::Display) -> ExitCode {
        self.report(error, true)
    }

    /// Writes the failure to the log and to stderr, then tries the dialog.
    fn report(&self, error: &dyn std::fmt::Display, started: bool) -> ExitCode {
        tracing::error!("the application could not start: {error}");
        eprintln!("the application could not start: {error}");
        let is_terminal = std::io::stderr().is_terminal();
        dialog::tell(self.enabled, is_terminal, started, &self.title);
        ExitCode::FAILURE
    }
}

/// Stops the application, and returns `false` when a hook or a server failed.
async fn stop(running: RunningApp) -> bool {
    let Err(error) = running.stop().await else {
        return true;
    };
    tracing::error!("the application did not stop cleanly: {error}");
    eprintln!("the application did not stop cleanly: {error}");
    false
}

/// Stops the application on this thread, within `limit`, and returns what [`stop`] does.
fn stop_here(running: RunningApp, limit: Duration) -> bool {
    let _deadline = Deadline::start(limit);
    async_runtime::block_on(stop(running))
}

/// Closes the windows when the process is asked to end, or when the application ended by itself (AP-R26).
fn close_on(
    handle: tauri::AppHandle,
    mut signals: Signals,
    ended: impl Future<Output = bool> + Send + 'static,
) -> async_runtime::JoinHandle<()> {
    async_runtime::spawn(async move {
        let code = tokio::select! {
            () = signals.next() => 0,
            failed = ended => i32::from(failed),
        };
        handle.exit(code);
    })
}

/// SIGINT and SIGTERM.
#[cfg(unix)]
struct Signals {
    interrupt: tokio::signal::unix::Signal,
    terminate: tokio::signal::unix::Signal,
}

#[cfg(unix)]
impl Signals {
    /// Replaces the default action of both signals. Fails when the system refuses. Needs a Tokio runtime.
    fn new() -> std::io::Result<Self> {
        use tokio::signal::unix::{SignalKind, signal};
        Ok(Self {
            interrupt: signal(SignalKind::interrupt())?,
            terminate: signal(SignalKind::terminate())?,
        })
    }

    /// Resolves on the first of the signals.
    async fn next(&mut self) {
        tokio::select! {
            _ = self.interrupt.recv() => {}
            _ = self.terminate.recv() => {}
        }
    }
}

/// Ctrl+C, where there are no Unix signals.
#[cfg(not(unix))]
struct Signals(tokio::signal::windows::CtrlC);

#[cfg(not(unix))]
impl Signals {
    /// Replaces the default action of Ctrl+C. Fails when the system refuses. Needs a Tokio runtime.
    fn new() -> std::io::Result<Self> {
        tokio::signal::windows::ctrl_c().map(Self)
    }

    /// Resolves on Ctrl+C.
    async fn next(&mut self) {
        self.0.recv().await;
    }
}

/// Hands every call of a page to the application, under the name the page used.
fn invoke_handler<R: Runtime>(
    client: CommandClient,
) -> impl Fn(Invoke<R>) -> bool + Send + Sync + 'static {
    move |invoke| {
        let client = client.clone();
        let name = invoke.message.command().to_owned();
        let window = CallerWindow::of(invoke.message.webview_ref());
        let body = match invoke.message.payload() {
            InvokeBody::Json(value) => CommandBody::Json(value.clone()),
            InvokeBody::Raw(bytes) => CommandBody::Bytes(bytes.clone()),
        };
        invoke.resolver.respond_async(async move {
            client.call(&name, body, window).await.map_err(InvokeError)
        });
        true
    }
}

/// Writes the options over the window `main` of the configuration, or adds that window (AP-R35). `package` is the
/// title of last resort.
fn apply_window(config: &mut Config, options: &WindowOptions, package: &str) {
    let name = config.product_name.clone();
    let name = name.unwrap_or_else(|| package.to_owned());
    let windows = &mut config.app.windows;
    if !windows.iter().any(|window| window.label == MAIN) {
        windows.push(WindowConfig {
            label: MAIN.to_owned(),
            ..WindowConfig::default()
        });
    }
    let unnamed = WindowConfig::default().title;
    for window in windows.iter_mut().filter(|window| window.label == MAIN) {
        match &options.title {
            Some(title) => window.title.clone_from(title),
            // The file cannot say "no title": Tauri fills in its own.
            None if window.title == unnamed => window.title.clone_from(&name),
            None => {}
        }
        window.width = options.width.unwrap_or(window.width);
        window.height = options.height.unwrap_or(window.height);
        window.resizable = options.resizable.unwrap_or(window.resizable);
    }
}

#[path = "dialog.rs"]
mod dialog;

#[cfg(test)]
#[path = "desktop_tests.rs"]
mod tests;
