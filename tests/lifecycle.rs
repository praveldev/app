//! Starting and stopping without a window, and the events of the emitter.

use std::{
    net::TcpListener,
    sync::{Arc, Mutex},
    time::Duration,
};

use pravel::prelude::*;
use pravel_app::{
    EmitError, EmittedEvent, RunningApp, WindowEmitter, WindowModule, command, command_field,
};
use pravel_testing::Test;
use serde_json::{Value, json};
use tokio::sync::Notify;

/// What one application did, in order, and the switches of its test.
#[derive(Default)]
struct Journal {
    lines: Mutex<Vec<&'static str>>,
    started: Notify,
    release: Notify,
}

impl Journal {
    /// Adds a line.
    fn write(&self, line: &'static str) {
        self.lines.lock().unwrap().push(line);
    }

    /// Returns the lines so far.
    fn read(&self) -> Vec<&'static str> {
        self.lines.lock().unwrap().clone()
    }
}

tokio::task_local! {
    /// The journal of the test that creates the application, and whether its init hook fails.
    static SETUP: (Arc<Journal>, bool);
}

/// A class with every hook and a slow command.
struct Worker {
    journal: Arc<Journal>,
}

impl Injectable for Worker {
    type Dependencies = ();

    /// Takes the journal of the test. Never fails.
    async fn inject((): ()) -> Result<Self> {
        let (journal, _) = SETUP.with(Clone::clone);
        Ok(Self { journal })
    }
}

impl Controller for Worker {
    type Injectables = ();

    /// Declares the slow command.
    fn routes((): ()) -> ControllerBuilder<Self> {
        ControllerBuilder::new("").route(command("work").handler(Self::work))
    }
}

impl Worker {
    /// Waits until the test releases it.
    async fn work(self: Arc<Self>) -> Result<()> {
        self.journal.started.notify_one();
        self.journal.release.notified().await;
        self.journal.write("command done");
        Ok(())
    }
}

/// Writes the hooks of the application into the journal.
struct WorkerModule {
    journal: Arc<Journal>,
    fail: bool,
}

impl Module for WorkerModule {
    type Imports = ();

    /// Takes the journal of the test. Never fails.
    async fn create((): ()) -> Result<Self> {
        let (journal, fail) = SETUP.with(Clone::clone);
        Ok(Self { journal, fail })
    }

    /// Schedules the hooks.
    fn configure(self: &Arc<Self>, module: &mut ModuleBuilder) {
        module.on_module_init(self);
        module.on_module_destroy(self);
        module.before_application_shutdown(self);
        module.on_application_shutdown(self);
    }
}

impl OnModuleInit for WorkerModule {
    /// Fails when the test says so.
    async fn on_module_init(&self) -> Result<()> {
        self.journal.write("init");
        if self.fail {
            return Err(std::io::Error::other("no database").into());
        }
        Ok(())
    }
}

impl OnModuleDestroy for WorkerModule {
    /// Writes its name.
    async fn on_module_destroy(&self) -> Result<()> {
        self.journal.write("destroy");
        Ok(())
    }
}

impl BeforeApplicationShutdown for WorkerModule {
    /// Writes its name.
    async fn before_application_shutdown(&self, _: Option<ShutdownSignal>) -> Result<()> {
        self.journal.write("before shutdown");
        Ok(())
    }
}

impl OnApplicationShutdown for WorkerModule {
    /// Writes its name.
    async fn on_application_shutdown(&self, _: Option<ShutdownSignal>) -> Result<()> {
        self.journal.write("shutdown");
        Ok(())
    }
}

/// The application of the lifecycle tests.
#[module(imports = [WorkerModule], controllers = [Worker])]
struct LifecycleModule;

/// Creates the application with `journal`.
async fn lifecycle(journal: &Arc<Journal>, fail: bool) -> App<LifecycleModule, AxumAdapter> {
    SETUP
        .scope(
            (journal.clone(), fail),
            Factory::create::<LifecycleModule>(),
        )
        .await
        .unwrap()
}

/// AP-R22, AP-R24: the init hooks run first, and `stop` waits for a running command before the shutdown hooks.
#[tokio::test]
async fn stop_waits_for_commands_then_runs_the_hooks() {
    let journal = Arc::new(Journal::default());
    let app = RunningApp::start(lifecycle(&journal, false).await)
        .await
        .unwrap();
    assert_eq!(journal.read(), ["init"]);
    let client = app.client();
    let call = tokio::spawn(async move { client.invoke("work", json!({})).await });
    journal.started.notified().await;
    let late = app.client();
    let stopping = tokio::spawn(app.stop());
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(journal.read(), ["init"], "a hook ran while a command did");
    let refused = late.invoke("work", json!({})).await.unwrap_err();
    assert_eq!(refused["statusCode"], 503);
    journal.release.notify_one();
    stopping.await.unwrap().unwrap();
    assert_eq!(call.await.unwrap(), Ok(Value::Null));
    assert_eq!(
        journal.read(),
        [
            "init",
            "command done",
            "destroy",
            "before shutdown",
            "shutdown"
        ]
    );
}

/// AP-R24: a command that outlives the shutdown timeout does not hold back the hooks.
#[tokio::test]
async fn a_command_has_the_shutdown_timeout_only() {
    let journal = Arc::new(Journal::default());
    let mut app = lifecycle(&journal, false).await;
    app.set_shutdown_timeout(Some(Duration::from_millis(100)));
    let app = RunningApp::start(app).await.unwrap();
    let client = app.client();
    let call = tokio::spawn(async move { client.invoke("work", json!({})).await });
    journal.started.notified().await;
    tokio::time::timeout(Duration::from_secs(5), app.stop())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        journal.read(),
        ["init", "destroy", "before shutdown", "shutdown"]
    );
    journal.release.notify_one();
    call.await.unwrap().unwrap();
}

/// AP-R22: a used port fails before any init hook.
#[tokio::test]
async fn a_used_port_fails_before_the_hooks() {
    let taken = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = taken.local_addr().unwrap();
    let journal = Arc::new(Journal::default());
    let app = lifecycle(&journal, false).await;
    let error = RunningApp::start_listening(app, address)
        .await
        .err()
        .unwrap();
    assert!(error.to_string().contains("cannot listen on"), "{error}");
    assert_eq!(journal.read(), Vec::<&str>::new());
}

/// A failing init hook makes `start` fail, after the shutdown hooks.
#[tokio::test]
async fn a_failing_init_hook_fails_the_start() {
    let journal = Arc::new(Journal::default());
    let app = lifecycle(&journal, true).await;
    let error = RunningApp::start(app).await.err().unwrap();
    assert!(error.to_string().contains("no database"), "{error}");
    let lines = journal.read();
    assert!(lines.contains(&"shutdown"), "{lines:?}");
}

/// An application that was initialized before cannot be started.
#[tokio::test]
async fn an_initialized_application_is_refused() {
    let journal = Arc::new(Journal::default());
    let mut app = lifecycle(&journal, false).await;
    app.init().await.unwrap();
    let start = tokio::time::timeout(Duration::from_secs(5), RunningApp::start(app));
    let error = start.await.unwrap().err().unwrap();
    assert!(error.to_string().contains("initialized before"), "{error}");
}

/// Sends events.
struct News {
    window: Arc<WindowEmitter>,
}

impl Injectable for News {
    type Dependencies = (Arc<WindowEmitter>,);

    /// Takes the emitter. Never fails.
    async fn inject((window,): (Arc<WindowEmitter>,)) -> Result<Self> {
        Ok(Self { window })
    }
}

impl Controller for News {
    type Injectables = ();

    /// Declares the command that sends.
    fn routes((): ()) -> ControllerBuilder<Self> {
        ControllerBuilder::new("").route(
            command("news.send")
                .params((command_field("event").to::<String>(),))
                .handler(Self::send),
        )
    }
}

impl News {
    /// Sends the event to all, then to one window. Fails with 500 for an invalid name.
    async fn send(self: Arc<Self>, event: String) -> Result<()> {
        self.window.emit(&event, 1)?;
        self.window.emit_to("main", &event, "two")?;
        Ok(())
    }
}

/// The first importer of the emitter.
#[module(imports = [WindowModule], controllers = [News], providers = [News])]
struct NewsModule;

/// The application of the event tests.
#[module(imports = [NewsModule, WindowModule])]
struct EventsModule;

/// Starts an application whose emitter records, and returns the emitter too.
async fn recording() -> (RunningApp, Arc<WindowEmitter>) {
    let module = Test::create_testing_module::<EventsModule>()
        .override_provider::<WindowEmitter>()
        .use_value(Arc::new(WindowEmitter::recording()))
        .compile()
        .await
        .unwrap();
    let emitter = module.get::<WindowEmitter>().unwrap();
    let app = RunningApp::start(module.create_application())
        .await
        .unwrap();
    (app, emitter)
}

/// AP-R17, AP-R20: a test reads what was sent.
#[tokio::test]
async fn a_recording_emitter_keeps_the_events() {
    let (app, one) = recording().await;
    let send = app
        .client()
        .invoke("news.send", json!({ "event": "cats:created" }))
        .await;
    assert_eq!(send, Ok(Value::Null));
    let events = one.events();
    assert_eq!(events.len(), 2);
    assert_eq!(
        (events[0].label.as_deref(), &events[0].payload),
        (None, &json!(1))
    );
    assert_eq!(events[1].label.as_deref(), Some("main"));
    assert_eq!(events[1].event, "cats:created");

    let dotted = app
        .client()
        .invoke("news.send", json!({ "event": "cats.created" }))
        .await;
    assert_eq!(dotted.unwrap_err()["statusCode"], 500);
    assert!(matches!(
        one.emit("cats.created", 1),
        Err(EmitError::InvalidName(_))
    ));
    assert!(matches!(one.emit("", 1), Err(EmitError::InvalidName(_))));
    app.stop().await.unwrap();
}

/// One importer of the emitter.
struct First {
    window: Arc<WindowEmitter>,
}

impl Module for First {
    type Imports = (Arc<WindowModule>,);

    /// Takes the emitter of the import. Never fails.
    async fn create((module,): (Arc<WindowModule>,)) -> Result<Self> {
        Ok(Self {
            window: module.export(),
        })
    }
}

/// Another importer of the emitter.
struct Second {
    window: Arc<WindowEmitter>,
}

impl Module for Second {
    type Imports = (Arc<WindowModule>,);

    /// Takes the emitter of the import. Never fails.
    async fn create((module,): (Arc<WindowModule>,)) -> Result<Self> {
        Ok(Self {
            window: module.export(),
        })
    }
}

/// Imports both and refuses two emitters.
struct Both;

impl Module for Both {
    type Imports = (Arc<First>, Arc<Second>);

    /// Fails when the two importers got different emitters.
    async fn create((first, second): (Arc<First>, Arc<Second>)) -> Result<Self> {
        if !Arc::ptr_eq(&first.window, &second.window) {
            return Err(std::io::Error::other("two emitters").into());
        }
        Ok(Self)
    }
}

/// AP-R19: all importers share one emitter.
#[tokio::test]
async fn importers_share_one_emitter() {
    assert!(Factory::create::<Both>().await.is_ok());
}

/// AP-R18: without a window a valid event is dropped, and an invalid one is still an error.
#[tokio::test]
async fn an_emitter_without_a_window_drops_events() {
    let module = Test::create_testing_module::<EventsModule>()
        .compile()
        .await
        .unwrap();
    let emitter = module.get::<WindowEmitter>().unwrap();
    assert!(emitter.emit("cats:created", 1).is_ok());
    assert!(emitter.emit_to("nobody", "cats:created", 1).is_ok());
    assert!(matches!(
        emitter.emit("cats.created", 1),
        Err(EmitError::InvalidName(_))
    ));
    assert_eq!(emitter.events(), Vec::<EmittedEvent>::new());
    let unserializable = std::collections::HashMap::from([((1, 2), 3)]);
    assert!(matches!(
        emitter.emit("x", unserializable),
        Err(EmitError::Payload(_))
    ));
}
