//! Real windows: a page calls commands, and the application stops with its window.
//!
//! This program has no test harness, because a window must live on the main thread. It runs itself once per
//! scenario and checks the output and the exit code. Without a display it says that the scenarios are ignored.
//! Every window closes by itself; a scenario that does not end is killed.

use std::{
    borrow::Cow,
    io::{BufRead, BufReader, Read},
    net::{SocketAddr, TcpListener},
    process::{Child, Command, ExitCode, Stdio},
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};

use pravel::{BoxFuture, ConnectedServer, HandlerRegistry, RunningServer, prelude::*};
use pravel_app::{
    CallerWindow, DesktopApp, WindowEmitter, WindowModule, caller_window, command, command_bytes,
    command_field,
};
use tauri::{
    Assets, Wry,
    test::{mock_context, noop_assets},
    utils::{
        acl::ExecutionContext as Origin,
        assets::{AssetKey, AssetsIter, CspHash},
    },
};

/// The variable that tells a run of this program which scenario it is.
const SCENARIO: &str = "PRAVEL_APP_SCENARIO";
/// The variable that carries the used address of the `port` scenario.
const ADDRESS: &str = "PRAVEL_APP_ADDRESS";

/// The page.
const PAGE: &str = r#"<!doctype html><meta charset="utf-8"><title>test</title>
<p>pravel-app test window. It closes by itself.</p><script src="app.js"></script>"#;

/// The script of the page.
const SCRIPT: &str = r#"
// What `window.__TAURI__` calls. The global API is added by `generate_context!`, which this program does not use.
const { invoke, transformCallback } = window.__TAURI_INTERNALS__;
const say = (text) => invoke("test.say", { text });
(async () => {
  const scenario = await invoke("test.scenario");
  if (scenario === "exit" || scenario === "hang") return invoke("test.exit");
  if (scenario === "title-exit") { invoke("test.title"); return invoke("test.exit"); }
  if (scenario === "title-close") {
    invoke("test.title");
    return invoke("plugin:window|close", { label: "main" });
  }
  if (scenario === "block") {
    // More calls than the runtime has workers; the first one also asks for the exit from a thread of its own.
    for (let i = 0; i < 8; i++) invoke("test.block");
    return;
  }
  if (scenario !== "use") return say("ready");
  let arrived;
  const created = new Promise((resolve) => { arrived = resolve; });
  await invoke("plugin:event|listen", {
    event: "cats:created",
    target: { kind: "Any" },
    handler: transformCallback((event) => arrived(event.payload)),
  });
  await say("find " + await invoke("cats.find", { id: 1 }));
  await invoke("cats.find", { id: 9 }).catch((e) => say(`missing ${e.statusCode} ${e.message}`));
  await invoke("cats.create", { name: "Felix" });
  await say("event " + await created);
  await say("bytes " + JSON.stringify(await invoke("files.reverse", new Uint8Array([1, 2, 3]))));
  await say("window " + await invoke("test.window"));
  await invoke("plugin:window|close", { label: "main" });
})().catch((error) => say("error " + JSON.stringify(error)));
"#;

/// The files of the page.
struct Page;

impl Assets<Wry> for Page {
    /// Returns a file of the page.
    fn get(&self, key: &AssetKey) -> Option<Cow<'_, [u8]>> {
        match key.as_ref() {
            "/index.html" => Some(Cow::Borrowed(PAGE.as_bytes())),
            "/app.js" => Some(Cow::Borrowed(SCRIPT.as_bytes())),
            _ => None,
        }
    }

    /// Lists nothing.
    fn iter(&self) -> Box<AssetsIter<'_>> {
        Box::new(std::iter::empty())
    }

    /// Has no inline scripts to allow.
    fn csp_hashes(&self, _html: &AssetKey) -> Box<dyn Iterator<Item = CspHash<'_>> + '_> {
        Box::new(std::iter::empty())
    }
}

/// Returns the scenario of this run.
fn scenario() -> String {
    std::env::var(SCENARIO).unwrap_or_default()
}

/// The commands of the page.
struct Commands {
    window: Arc<WindowEmitter>,
}

impl Injectable for Commands {
    type Dependencies = (Arc<WindowEmitter>,);

    /// Takes the emitter. Never fails.
    async fn inject((window,): (Arc<WindowEmitter>,)) -> Result<Self> {
        Ok(Self { window })
    }
}

impl Controller for Commands {
    type Injectables = ();

    /// Declares the commands.
    fn routes((): ()) -> ControllerBuilder<Self> {
        ControllerBuilder::new("")
            .route(
                command("test.say")
                    .params((command_field("text").to::<String>(),))
                    .handler(Self::say),
            )
            .route(command("test.scenario").handler(Self::scenario))
            .route(command("test.exit").handler(Self::exit))
            .route(
                command("test.title")
                    .params((caller_window(),))
                    .handler(Self::title),
            )
            .route(command("test.block").handler(Self::block))
            .route(
                command("test.window")
                    .params((caller_window(),))
                    .handler(Self::window),
            )
            .route(
                command("cats.find")
                    .params((command_field("id").to::<u64>(),))
                    .handler(Self::find),
            )
            .route(
                command("cats.create")
                    .params((command_field("name").to::<String>(),))
                    .handler(Self::create),
            )
            .route(
                command("files.reverse")
                    .params((command_bytes(),))
                    .handler(Self::reverse),
            )
    }
}

impl Commands {
    /// Prints what the page saw.
    async fn say(self: Arc<Self>, text: String) -> Result<()> {
        println!("page: {text}");
        Ok(())
    }

    /// Tells the page what to do.
    async fn scenario(self: Arc<Self>) -> Result<String> {
        Ok(scenario())
    }

    /// Ends the application through the handle of Tauri.
    async fn exit(self: Arc<Self>) -> Result<()> {
        let handle = self.window.app_handle();
        handle
            .ok_or_else(|| InternalServerErrorException::new("no window"))?
            .exit(7);
        Ok(())
    }

    /// Asks the window its title once the stop has begun. A getter waits for the event loop.
    async fn title(self: Arc<Self>, window: CallerWindow) -> Result<()> {
        tokio::time::sleep(Duration::from_millis(500)).await;
        match window.webview().map(|webview| webview.window().title()) {
            Some(Ok(title)) => println!("title: {title}"),
            _ => println!("title: the window is gone"),
        }
        Ok(())
    }

    /// Blocks its worker. Asks for the exit from a thread of its own, which needs no worker.
    async fn block(self: Arc<Self>) -> Result<()> {
        static ASKED: std::sync::Once = std::sync::Once::new();
        let handle = self.window.app_handle();
        ASKED.call_once(|| {
            thread::spawn(move || {
                thread::sleep(Duration::from_millis(500));
                if let Some(handle) = handle {
                    println!("exit asked");
                    handle.exit(0);
                }
            });
        });
        thread::sleep(Duration::from_secs(25));
        Ok(())
    }

    /// Says which window called, and whether its webview is there.
    async fn window(self: Arc<Self>, window: CallerWindow) -> Result<String> {
        Ok(format!("{} {}", window.label(), window.webview().is_some()))
    }

    /// Finds the first cat only.
    async fn find(self: Arc<Self>, id: u64) -> Result<String> {
        if id == 1 {
            Ok("Tom".into())
        } else {
            Err(NotFoundException::new("no such cat").into())
        }
    }

    /// Tells every window about the new cat.
    async fn create(self: Arc<Self>, name: String) -> Result<()> {
        self.window.emit("cats:created", name)?;
        Ok(())
    }

    /// Reverses the bytes.
    async fn reverse(self: Arc<Self>, mut data: Vec<u8>) -> Result<Vec<u8>> {
        data.reverse();
        Ok(data)
    }
}

/// Prints the hooks, and misbehaves as the scenario says.
struct Hooks;

impl Module for Hooks {
    type Imports = ();

    /// Has no providers. Never fails; blocks its thread in the `blocked-create` scenario.
    async fn create((): ()) -> Result<Self> {
        if scenario() == "blocked-create" {
            println!("module: create");
            thread::sleep(Duration::from_secs(25));
        }
        Ok(Self)
    }

    /// Schedules the hooks.
    fn configure(self: &Arc<Self>, module: &mut ModuleBuilder) {
        module.on_module_init(self);
        module.on_module_destroy(self);
        module.on_application_shutdown(self);
    }
}

impl OnModuleInit for Hooks {
    /// Fails in the `init-fail` scenario.
    async fn on_module_init(&self) -> Result<()> {
        println!("hook: init");
        match scenario().as_str() {
            "init-fail" | "dialog-init-fail" | "dialog-blocked" => {
                return Err(std::io::Error::other("no database").into());
            }
            "slow-init" => tokio::time::sleep(Duration::from_secs(25)).await,
            "blocked-init" => thread::sleep(Duration::from_secs(25)),
            _ => {}
        }
        Ok(())
    }
}

impl OnModuleDestroy for Hooks {
    /// Never ends in the `hang` scenario.
    async fn on_module_destroy(&self) -> Result<()> {
        println!("hook: destroy");
        if scenario() == "hang" {
            std::future::pending::<()>().await;
        }
        Ok(())
    }
}

impl OnApplicationShutdown for Hooks {
    /// Prints its name.
    async fn on_application_shutdown(&self, _: Option<ShutdownSignal>) -> Result<()> {
        println!("hook: shutdown");
        if scenario() == "dialog-blocked" {
            // As many as the workers: nothing of the runtime runs once these have started.
            for _ in 0..2 {
                tokio::spawn(async { thread::sleep(Duration::from_secs(25)) });
            }
        }
        Ok(())
    }
}

/// The application.
#[module(imports = [WindowModule, Hooks], controllers = [Commands], providers = [Commands])]
struct AppModule;

/// A server of the application that ends with an error shortly after its start.
struct Failing;

impl ConnectedServer for Failing {
    /// Takes no handler.
    fn register(&mut self, _handlers: &HandlerRegistry<'_>) -> std::result::Result<(), AppError> {
        Ok(())
    }

    /// Serves for a moment, then fails.
    fn start(
        self: Box<Self>,
        _shutdown: BoxFuture<'static, ()>,
    ) -> BoxFuture<'static, std::result::Result<RunningServer, AppError>> {
        Box::pin(async {
            let running: RunningServer = Box::pin(async {
                tokio::time::sleep(Duration::from_secs(1)).await;
                Err(std::io::Error::other("the broker is gone"))
            });
            Ok(running)
        })
    }
}

/// Runs one scenario in a window.
fn application() -> ExitCode {
    // No window may outlive the test, whatever happens to it.
    thread::spawn(|| {
        thread::sleep(Duration::from_secs(30));
        std::process::exit(3);
    });
    let mut context = mock_context::<Wry, _>(noop_assets());
    context.set_assets(Box::new(Page));
    let config = context.config_mut();
    config.identifier = "dev.pravel.app.test".to_owned();
    // What a capability with `core:default` gives an application.
    for name in ["plugin:event|listen", "plugin:window|close"] {
        context
            .runtime_authority_mut()
            .__allow_command(name.to_owned(), Origin::Local);
    }
    let mut app = DesktopApp::<AppModule>::new(context)
        .title("pravel-app test")
        .width(360.0)
        .height(160.0)
        // Stderr is captured here, so a failed start would wait for someone to close the dialog.
        .error_dialog(scenario().starts_with("dialog-"))
        .shutdown_timeout(match scenario().starts_with("title") {
            true => Duration::from_secs(3),
            false => Duration::from_millis(300),
        })
        .configure(|_| println!("configure: first"))
        .configure(|app| {
            println!("configure: second");
            if scenario() == "server-error" {
                app.connect(Failing);
            }
        })
        .tauri(|builder| {
            let builder = match scenario() == "dialog-build" {
                true => builder.plugin(
                    tauri::plugin::Builder::<Wry>::new("failing")
                        .setup(|_, _| Err("the plugin refused".into()))
                        .build(),
                ),
                false => builder,
            };
            builder.setup(|_| {
                println!("setup: ran");
                Ok(())
            })
        });
    if let Some(address) = std::env::var(ADDRESS)
        .ok()
        .and_then(|a| a.parse::<SocketAddr>().ok())
    {
        app = app.listen(address);
    }
    app.run()
}

/// What one run of the application left.
struct Run {
    code: Option<i32>,
    output: Vec<String>,
    errors: String,
    took: Duration,
    /// Whether the process still ran two seconds after the line that asked for SIGTERM.
    waited: bool,
}

impl Run {
    /// Says whether a line was printed.
    fn printed(&self, line: &str) -> bool {
        self.output.iter().any(|printed| printed == line)
    }
}

/// Kills the process of a scenario that is left running, so that no window or dialog stays on the screen.
struct Killed(Child);

impl Drop for Killed {
    /// Kills and reaps; a process that has ended is left alone.
    fn drop(&mut self) {
        // It may have ended already.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Runs a scenario in a process of its own. Sends SIGTERM when the line `terminate` is printed.
fn run(name: &str, address: Option<SocketAddr>, terminate: Option<&str>) -> std::io::Result<Run> {
    run_in(name, address, terminate, &[])
}

/// Like [`run`], with variables of the environment set or, for `None`, removed. For a scenario `dialog-..`,
/// SIGTERM is sent two seconds after the line, when the dialog has had time to open.
fn run_in(
    name: &str,
    address: Option<SocketAddr>,
    terminate: Option<&str>,
    environment: &[(&str, Option<&str>)],
) -> std::io::Result<Run> {
    let started = Instant::now();
    let mut command = Command::new(std::env::current_exe()?);
    command
        .env(SCENARIO, name)
        // So that the `block` scenario can block every worker.
        .env("TOKIO_WORKER_THREADS", "2")
        .env_remove(ADDRESS)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(address) = address {
        command.env(ADDRESS, address.to_string());
    }
    for (variable, value) in environment {
        match value {
            Some(value) => command.env(variable, value),
            None => command.env_remove(variable),
        };
    }
    let mut killed = Killed(command.spawn()?);
    let child = &mut killed.0;
    let mut waited = false;
    let (lines, printed) = mpsc::channel();
    if let Some(stdout) = child.stdout.take() {
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if lines.send(line).is_err() {
                    break;
                }
            }
        });
    }
    let errors = child.stderr.take().map(|mut stderr| {
        thread::spawn(move || {
            let mut text = String::new();
            // What could be read is enough for the message of a failure.
            let _ = stderr.read_to_string(&mut text);
            text
        })
    });
    let mut output = Vec::new();
    let deadline = started + Duration::from_secs(40);
    loop {
        match printed.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(line) => {
                if terminate == Some(line.as_str()) {
                    if name.starts_with("dialog-") {
                        thread::sleep(Duration::from_secs(2));
                        waited = child.try_wait()?.is_none();
                    }
                    Command::new("kill")
                        .args(["-TERM", &child.id().to_string()])
                        .status()?;
                }
                output.push(line);
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                child.kill()?;
                break;
            }
        }
    }
    let code = child.wait()?.code();
    let errors = errors.and_then(|reader| reader.join().ok());
    Ok(Run {
        code,
        output,
        errors: errors.unwrap_or_default(),
        took: started.elapsed(),
        waited,
    })
}

/// Says whether the stop hooks ran.
fn hooks_ran(run: &Run) -> bool {
    run.printed("hook: destroy") && run.printed("hook: shutdown")
}

/// The hooks of a stop that went well.
fn stopped(run: &Run) -> bool {
    run.code == Some(0) && hooks_ran(run)
}

/// AP-R11, AP-R17, AP-R22, AP-R24, AP-R34: a page uses the application, then closes its window.
fn use_and_close() -> std::io::Result<(Run, bool)> {
    let run = run("use", None, None)?;
    let expected = [
        "configure: first",
        "configure: second",
        "setup: ran",
        "page: find Tom",
        "page: missing 404 no such cat",
        "page: event Felix",
        "page: bytes [3,2,1]",
        "page: window main true",
    ];
    let passed = stopped(&run) && expected.iter().all(|line| run.printed(line));
    Ok((run, passed))
}

/// AP-R24: an exit asked from a command runs the hooks too, and keeps its code.
fn exit_from_a_command() -> std::io::Result<(Run, bool)> {
    let run = run("exit", None, None)?;
    let passed = run.code == Some(7) && hooks_ran(&run);
    Ok((run, passed))
}

/// AP-R26: SIGTERM closes the window and runs the hooks.
fn sigterm() -> std::io::Result<(Run, bool)> {
    let run = run("wait", None, Some("page: ready"))?;
    let passed = stopped(&run);
    Ok((run, passed))
}

/// AP-R25: a hook that never ends is given up after the shutdown timeout and 5 seconds.
fn hanging_hook() -> std::io::Result<(Run, bool)> {
    let run = run("hang", None, None)?;
    let passed = run.code == Some(1)
        && run.errors.contains("did not stop within")
        && run.took >= Duration::from_secs(5);
    Ok((run, passed))
}

/// AP-R23: a failing init hook opens no window.
fn failing_init_hook() -> std::io::Result<(Run, bool)> {
    let run = run("init-fail", None, None)?;
    let passed = run.code == Some(1)
        && run.errors.contains("the application could not start: ")
        && run.errors.contains("no database")
        && !run.printed("setup: ran");
    Ok((run, passed))
}

/// AP-R22, AP-R23: a used port stops the start before any init hook.
fn used_port() -> std::io::Result<(Run, bool)> {
    let taken = TcpListener::bind("127.0.0.1:0")?;
    let run = run("wait", Some(taken.local_addr()?), None)?;
    let passed = run.code == Some(1)
        && run.errors.contains("cannot listen on")
        && !run.printed("hook: init")
        && !run.printed("setup: ran");
    Ok((run, passed))
}

/// AP-R24: while the application stops, a window still answers a command.
fn title_while_exiting() -> std::io::Result<(Run, bool)> {
    let run = run("title-exit", None, None)?;
    let passed = run.code == Some(7)
        && hooks_ran(&run)
        && run.printed("title: pravel-app test")
        && run.took < Duration::from_secs(5);
    Ok((run, passed))
}

/// AP-R24: a command that asks a closing window something is not left waiting.
fn title_while_closing() -> std::io::Result<(Run, bool)> {
    let run = run("title-close", None, None)?;
    let passed = stopped(&run)
        && run.output.iter().any(|line| line.starts_with("title: "))
        && run.took < Duration::from_secs(5);
    Ok((run, passed))
}

/// AP-R25: the limit runs out also when every worker of the runtime is blocked.
fn blocked_runtime() -> std::io::Result<(Run, bool)> {
    let run = run("block", None, None)?;
    let passed = run.code == Some(1)
        && run.printed("exit asked")
        && run.errors.contains("did not stop within")
        && run.took >= Duration::from_secs(5)
        && run.took < Duration::from_secs(15);
    Ok((run, passed))
}

/// AP-R26: a server that ends with an error closes the window, and the exit code is 1.
fn failing_server() -> std::io::Result<(Run, bool)> {
    let run = run("server-error", None, None)?;
    let passed =
        run.code == Some(1) && hooks_ran(&run) && run.errors.contains("the broker is gone");
    Ok((run, passed))
}

/// AP-R26: a signal during the start gives it up; no window opens.
fn signal_during_start() -> std::io::Result<(Run, bool)> {
    let run = run("slow-init", None, Some("hook: init"))?;
    let passed = run.code == Some(0)
        && run.printed("hook: shutdown")
        && !run.printed("setup: ran")
        && run.took < Duration::from_secs(10);
    Ok((run, passed))
}

/// AP-R25, AP-R26: a start that a signal cannot interrupt is given up after the limit.
fn signal_during_a_blocked_start() -> std::io::Result<(Run, bool)> {
    let run = run("blocked-init", None, Some("hook: init"))?;
    let passed = run.code == Some(1)
        && run.errors.contains("did not stop within")
        && !run.printed("setup: ran")
        && run.took < Duration::from_secs(15);
    Ok((run, passed))
}

/// AP-R26: a signal ends the start also while a provider blocks its thread in `create`.
fn signal_during_a_blocked_create() -> std::io::Result<(Run, bool)> {
    let run = run("blocked-create", None, Some("module: create"))?;
    let passed =
        run.code == Some(0) && !run.printed("hook: init") && run.took < Duration::from_secs(10);
    Ok((run, passed))
}

/// AP-R36, AP-R38: with the dialog open the process waits, what had started is stopped before, and SIGTERM ends
/// it with a failure.
fn dialog_until_sigterm(name: &str) -> std::io::Result<(Run, bool)> {
    let run = run(name, None, Some("hook: shutdown"))?;
    let passed = run.waited
        && run.code == Some(1)
        && run.errors.contains("the application could not start: ")
        && run.took < Duration::from_secs(10);
    Ok((run, passed))
}

/// The dialog after a failing init hook, before GTK has started.
fn dialog_after_a_failing_hook() -> std::io::Result<(Run, bool)> {
    dialog_until_sigterm("dialog-init-fail")
}

/// On Linux, a failing `build` of Tauri has started GTK on the main thread, so no dialog could open there: the
/// application ends at once and does not wait for one.
fn no_dialog_after_a_failing_build() -> std::io::Result<(Run, bool)> {
    let run = run("dialog-build", None, None)?;
    let passed = run.code == Some(1)
        && hooks_ran(&run)
        && run.errors.contains("the plugin refused")
        && run.took < Duration::from_secs(5);
    Ok((run, passed))
}

/// AP-R36, on macOS: the dialog also opens after a failing `build` of Tauri.
fn dialog_after_a_failing_build() -> std::io::Result<(Run, bool)> {
    let (run, passed) = dialog_until_sigterm("dialog-build")?;
    let passed = passed && run.errors.contains("the plugin refused");
    Ok((run, passed))
}

/// AP-R38: SIGTERM ends the dialog also when every worker of the runtime is blocked.
fn dialog_with_a_blocked_runtime() -> std::io::Result<(Run, bool)> {
    dialog_until_sigterm("dialog-blocked")
}

/// AP-R37, on Linux: without a display, or with one that nobody serves, the application ends at once.
fn dialog_without_a_display() -> std::io::Result<(Run, bool)> {
    let none = [("DISPLAY", None), ("WAYLAND_DISPLAY", None)];
    let dead = [("DISPLAY", Some(":64000")), ("WAYLAND_DISPLAY", None)];
    let mut last = run_in("dialog-init-fail", None, None, &none)?;
    if last.code == Some(1) && last.took < Duration::from_secs(5) {
        last = run_in("dialog-init-fail", None, None, &dead)?;
    }
    let passed = last.code == Some(1) && last.took < Duration::from_secs(5);
    Ok((last, passed))
}

/// Says whether a window can be opened.
fn has_display() -> bool {
    !cfg!(target_os = "linux")
        || ["DISPLAY", "WAYLAND_DISPLAY"]
            .iter()
            .any(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty()))
}

/// One scenario of the list.
type Scenario = (&'static str, fn() -> std::io::Result<(Run, bool)>);

/// Runs the application when a scenario is set, and all scenarios otherwise.
fn main() -> ExitCode {
    if !scenario().is_empty() {
        return application();
    }
    let mut scenarios: Vec<Scenario> = vec![
        ("use_and_close", use_and_close),
        ("exit_from_a_command", exit_from_a_command),
        ("hanging_hook", hanging_hook),
        ("failing_init_hook", failing_init_hook),
        ("used_port", used_port),
        ("title_while_exiting", title_while_exiting),
        ("title_while_closing", title_while_closing),
        ("blocked_runtime", blocked_runtime),
        ("failing_server", failing_server),
    ];
    // Elsewhere the dialog opens in both, and waits for someone to close it.
    if cfg!(all(unix, not(target_os = "macos"))) {
        scenarios.push(("dialog_without_a_display", dialog_without_a_display));
        scenarios.push((
            "no_dialog_after_a_failing_build",
            no_dialog_after_a_failing_build,
        ));
    }
    if cfg!(target_os = "macos") {
        scenarios.push(("dialog_after_a_failing_build", dialog_after_a_failing_build));
    }
    if cfg!(unix) {
        scenarios.push(("sigterm", sigterm));
        scenarios.push(("signal_during_start", signal_during_start));
        scenarios.push((
            "signal_during_a_blocked_start",
            signal_during_a_blocked_start,
        ));
        scenarios.push((
            "signal_during_a_blocked_create",
            signal_during_a_blocked_create,
        ));
        scenarios.push(("dialog_after_a_failing_hook", dialog_after_a_failing_hook));
        scenarios.push((
            "dialog_with_a_blocked_runtime",
            dialog_with_a_blocked_runtime,
        ));
    }
    let (total, mut passed, mut failed) = (scenarios.len(), 0, 0);
    if !has_display() {
        println!("test result: ok. 0 passed; 0 failed; {total} ignored (no display)");
        return ExitCode::SUCCESS;
    }
    for (name, check) in scenarios {
        match check() {
            Ok((_, true)) => {
                passed += 1;
                println!("test window::{name} ... ok");
            }
            Ok((run, false)) => {
                failed += 1;
                println!(
                    "test window::{name} ... FAILED\nexit code: {:?}\nstdout: {:#?}\nstderr:\n{}",
                    run.code, run.output, run.errors
                );
            }
            Err(error) => {
                failed += 1;
                println!("test window::{name} ... FAILED\n{error}");
            }
        }
    }
    let verdict = if failed == 0 { "ok" } else { "FAILED" };
    println!("test result: {verdict}. {passed} passed; {failed} failed; 0 ignored");
    if failed == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
