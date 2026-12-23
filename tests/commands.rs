//! Calls of commands without a window: the pipeline, names, arguments and answers.

use std::{
    net::{SocketAddr, TcpListener},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use pravel::{
    Reply, RouteBuilder, StatusCode, UnprocessableEntityException, ValidationPipe, prelude::*,
};
use pravel_app::{
    CallerWindow, CommandArgs, RunningApp, caller_window, command, command_bytes, command_field,
    command_payload,
};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    sync::Barrier,
};

/// What the probes of the order test saw.
static LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Adds a line to the log of the order test.
fn log(line: impl Into<String>) {
    LOG.lock().unwrap().push(line.into());
}

/// Returns the log so far and empties it.
fn take_log() -> Vec<String> {
    std::mem::take(&mut *LOG.lock().unwrap())
}

/// A guard, interceptor, pipe and filter that writes its level into the log.
struct Probe(&'static str);

impl CanActivate for Probe {
    /// Lets every call pass.
    async fn can_activate(&self, _ctx: &ExecutionContext) -> Result<bool> {
        log(format!("guard {}", self.0));
        Ok(true)
    }
}

impl Interceptor for Probe {
    /// Logs before and after the handler.
    async fn intercept(&self, _ctx: &ExecutionContext, next: CallHandler<'_>) -> Result<Reply> {
        log(format!("before {}", self.0));
        let reply = next.handle().await;
        log(format!("after {}", self.0));
        reply
    }
}

impl PipeTransform for Probe {
    type Output = Value;

    /// Passes the value on.
    async fn transform(&self, value: Value, _metadata: &pravel::ArgumentMetadata) -> Result<Value> {
        log(format!("pipe {}", self.0));
        Ok(value)
    }
}

impl ExceptionFilter for Probe {
    type Exception = Exception;

    /// Answers with its level.
    async fn catch(&self, _error: &Exception, _host: &ArgumentsHost) -> Result<Reply> {
        log(format!("filter {}", self.0));
        Ok(Reply::data(json!({ "filtered": self.0 })))
    }
}

/// Registers the probes of the `APP_*` level.
struct AppProbes;

impl Module for AppProbes {
    type Imports = ();

    /// Has no providers. Never fails.
    async fn create((): ()) -> Result<Self> {
        Ok(Self)
    }

    /// Adds the global components of a module (`APP_GUARD` and the like).
    fn configure(self: &Arc<Self>, module: &mut ModuleBuilder) {
        module
            .app_guard(Probe("app"))
            .app_interceptor(Probe("app"))
            .app_pipe(Probe("app"));
    }
}

/// A class served both over HTTP and as a command.
struct ProbeController;

impl Injectable for ProbeController {
    type Dependencies = ();

    /// Creates the class. Never fails.
    async fn inject((): ()) -> Result<Self> {
        Ok(Self)
    }
}

impl Controller for ProbeController {
    type Injectables = ();

    /// Declares one handler twice, with the same components.
    fn routes((): ()) -> ControllerBuilder<Self> {
        ControllerBuilder::new("")
            .use_guards(Probe("class"))
            .use_interceptors(Probe("class"))
            .use_pipes(Probe("class"))
            .route(
                command("probe.run")
                    .use_guards(Probe("method"))
                    .use_interceptors(Probe("method"))
                    .use_pipes(Probe("method"))
                    .use_filters(Probe("method"))
                    .params((command_field("v").pipe(Probe("argument")),))
                    .handler(Self::run),
            )
            .route(
                RouteBuilder::get("probe")
                    .use_guards(Probe("method"))
                    .use_interceptors(Probe("method"))
                    .use_pipes(Probe("method"))
                    .use_filters(Probe("method"))
                    .params((query("v").pipe(Probe("argument")),))
                    .handler(Self::run),
            )
    }
}

impl ProbeController {
    /// Fails, so that the filter is seen too.
    async fn run(self: Arc<Self>, _v: Value) -> Result<String> {
        log("handler");
        Err(ConflictException::new("taken").into())
    }
}

/// The application of the order test.
#[module(imports = [AppProbes], controllers = [ProbeController])]
struct ProbeModule;

/// Creates the application of the order test, with global components of `main` too.
async fn probe_app() -> App<ProbeModule, AxumAdapter> {
    let mut app = Factory::create::<ProbeModule>().await.unwrap();
    app.use_global_guards(Probe("global"))
        .use_global_interceptors(Probe("global"));
    app
}

/// Sends `GET path` and reads the whole answer.
async fn http_get(address: SocketAddr, path: &str) -> String {
    let mut stream = TcpStream::connect(address).await.unwrap();
    let request = format!("GET {path} HTTP/1.1\r\nhost: x\r\nconnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.unwrap();
    answer
}

/// Returns an address of this computer that was free a moment ago.
fn free_address() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap()
}

/// AP-R1, AP-R11: a command runs the same chain as a route, `APP_*` and `use_global_*` included.
#[tokio::test]
async fn a_command_runs_the_pipeline_of_a_route() {
    let address = free_address();
    let app = RunningApp::start_listening(probe_app().await, address)
        .await
        .unwrap();
    take_log();
    let answer = http_get(address, "/probe?v=1").await;
    assert!(answer.contains("filtered"), "{answer}");
    let over_http = take_log();
    let reply = app.client().invoke("probe.run", json!({ "v": "1" })).await;
    let over_command = take_log();
    // The filter inherits the status 409, so the promise rejects with its reply.
    assert_eq!(reply, Err(json!({ "filtered": "method" })));
    assert_eq!(over_command, over_http);
    let guards: Vec<_> = over_command
        .iter()
        .filter(|line| line.starts_with("guard"))
        .collect();
    assert_eq!(
        guards,
        ["guard app", "guard global", "guard class", "guard method"]
    );
    assert!(over_command.contains(&"handler".to_owned()));
    assert_eq!(over_command.last().unwrap(), "filter method");

    // AP-R14: an unknown command runs no global guard.
    let unknown = app.client().invoke("probe.none", json!({})).await;
    let body =
        json!({ "statusCode": 404, "message": "Cannot invoke probe.none", "error": "Not Found" });
    assert_eq!(unknown, Err(body));
    assert_eq!(take_log(), Vec::<String>::new());
    app.stop().await.unwrap();
}

/// A DTO with a rule.
#[derive(Deserialize)]
struct CreateCat {
    name: String,
}

impl Validate for CreateCat {
    /// Refuses an empty name.
    fn validate(&self) -> Vec<String> {
        match self.name.is_empty() {
            true => vec!["name must not be empty".to_owned()],
            false => Vec::new(),
        }
    }
}

/// Refuses a payload with `no`, and reads what a guard can read.
struct Gate;

impl CanActivate for Gate {
    /// Passes unless the payload says no.
    async fn can_activate(&self, ctx: &ExecutionContext) -> Result<bool> {
        let args = ctx.switch_to_custom::<CommandArgs>()?;
        assert_eq!(args.get_command(), "cats.gated");
        assert_eq!(args.get_window().label(), "test");
        assert!(args.get_bytes().is_none());
        assert_eq!(ctx.get_type(), pravel_app::APP);
        Ok(args.get_payload()["no"].is_null())
    }
}

/// A guard that wrongly expects HTTP.
struct WantsHttp;

impl CanActivate for WantsHttp {
    /// Fails, because a command has no request.
    async fn can_activate(&self, ctx: &ExecutionContext) -> Result<bool> {
        ctx.switch_to_http()?;
        Ok(true)
    }
}

/// How often the handler behind the guards ran.
static GATED: AtomicUsize = AtomicUsize::new(0);

/// A filter that answers with the status it is given.
struct Recovered;

impl ExceptionFilter for Recovered {
    type Exception = NotFoundException;

    /// Answers with 200.
    async fn catch(&self, _error: &NotFoundException, _host: &ArgumentsHost) -> Result<Reply> {
        Ok(Reply::data("recovered").with_status(StatusCode::OK))
    }
}

/// A filter that keeps the status of the exception.
struct Kept;

impl ExceptionFilter for Kept {
    type Exception = UnprocessableEntityException;

    /// Answers in its own words.
    async fn catch(&self, _: &UnprocessableEntityException, _: &ArgumentsHost) -> Result<Reply> {
        Ok(Reply::data("kept"))
    }
}

/// The handlers of the other tests, without a prefix or with `cats.`.
struct Cats {
    barrier: Barrier,
}

impl Injectable for Cats {
    type Dependencies = ();

    /// Creates the class with a barrier for two. Never fails.
    async fn inject((): ()) -> Result<Self> {
        Ok(Self {
            barrier: Barrier::new(2),
        })
    }
}

impl Controller for Cats {
    type Injectables = ();

    /// Declares the commands.
    fn routes((): ()) -> ControllerBuilder<Self> {
        ControllerBuilder::new("")
            .route(command("ping").handler(Self::ping))
            .route(
                command("cats.find")
                    .params((command_field("id").to::<u64>(),))
                    .handler(Self::find),
            )
            .route(
                command("cats.maybe")
                    .params((command_field("id").to::<Option<u64>>(),))
                    .handler(Self::maybe),
            )
            .route(
                command("cats.renamed")
                    .params((command_field("ownerId").pipe(ParseIntPipe),))
                    .handler(Self::renamed),
            )
            .route(
                command("cats.create")
                    .params((command_payload().pipe(ValidationPipe::<CreateCat>::new()),))
                    .handler(Self::create),
            )
            .route(
                command("files.save")
                    .params((command_bytes(),))
                    .handler(Self::save),
            )
            .route(
                command("window.label")
                    .params((caller_window(),))
                    .handler(Self::label),
            )
            .route(command("panic").handler(Self::panics))
            .route(command("meet").handler(Self::meet))
            .route(command("foreign").handler(Self::foreign))
            .route(command("custom").handler(Self::custom_body))
            .route(command("cats.gated").use_guards(Gate).handler(Self::gated))
            .route(command("http").use_guards(WantsHttp).handler(Self::gated))
            .route(
                command("recovered")
                    .use_filters(Recovered)
                    .handler(Self::missing),
            )
            .route(command("kept").use_filters(Kept).handler(Self::refused))
            .route(command("response").handler(Self::response))
    }
}

impl Cats {
    /// Returns nothing.
    async fn ping(self: Arc<Self>) -> Result<()> {
        Ok(())
    }

    /// Finds the first cat only.
    async fn find(self: Arc<Self>, id: u64) -> Result<String> {
        if id == 1 {
            Ok("Tom".into())
        } else {
            Err(NotFoundException::new("no such cat").into())
        }
    }

    /// Echoes the optional field.
    async fn maybe(self: Arc<Self>, id: Option<u64>) -> Result<Option<u64>> {
        Ok(id)
    }

    /// Echoes the renamed field.
    async fn renamed(self: Arc<Self>, owner: i64) -> Result<i64> {
        Ok(owner)
    }

    /// Echoes the name of the DTO.
    async fn create(self: Arc<Self>, dto: CreateCat) -> Result<String> {
        Ok(dto.name)
    }

    /// Returns the bytes reversed, as numbers.
    async fn save(self: Arc<Self>, mut data: Vec<u8>) -> Result<Vec<u8>> {
        data.reverse();
        Ok(data)
    }

    /// Returns the label of the caller.
    async fn label(self: Arc<Self>, window: CallerWindow) -> Result<String> {
        Ok(window.label().to_owned())
    }

    /// Panics.
    async fn panics(self: Arc<Self>) -> Result<()> {
        panic!("the handler broke")
    }

    /// Waits until a second call is here too.
    async fn meet(self: Arc<Self>) -> Result<()> {
        self.barrier.wait().await;
        Ok(())
    }

    /// Fails with an error that is not of HTTP.
    async fn foreign(self: Arc<Self>) -> Result<()> {
        Err(std::io::Error::other("password=hunter2").into())
    }

    /// Fails with a body of its own.
    async fn custom_body(self: Arc<Self>) -> Result<()> {
        Err(ConflictException::from_body(json!({ "taken": true })).into())
    }

    /// Counts its runs.
    async fn gated(self: Arc<Self>) -> Result<()> {
        GATED.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    /// Fails with 404.
    async fn missing(self: Arc<Self>) -> Result<()> {
        Err(NotFoundException::new("gone").into())
    }

    /// Fails with 422.
    async fn refused(self: Arc<Self>) -> Result<()> {
        Err(UnprocessableEntityException::new("no").into())
    }

    /// Answers with a complete HTTP response.
    async fn response(self: Arc<Self>) -> Result<Reply> {
        Ok(Reply::http(
            pravel::HttpResponse::new(pravel::Body::empty()),
        ))
    }
}

/// The application of the other tests.
#[module(controllers = [Cats])]
struct CatsModule;

/// Starts the application of the other tests.
async fn cats() -> RunningApp {
    let app = Factory::create::<CatsModule>().await.unwrap();
    RunningApp::start(app).await.unwrap()
}

/// Returns the status of a rejected call.
fn status(answer: std::result::Result<Value, Value>) -> u64 {
    answer.unwrap_err()["statusCode"].as_u64().unwrap()
}

/// AP-R2, AP-R5 to AP-R8: names with and without prefix, and where each argument comes from.
#[tokio::test]
async fn arguments_come_from_the_payload_the_bytes_and_the_window() {
    let app = cats().await;
    let client = app.client();
    let invoke = |name: &'static str, payload: Value| {
        let client = client.clone();
        async move { client.invoke(name, payload).await }
    };
    assert_eq!(invoke("ping", json!({})).await, Ok(Value::Null));
    assert_eq!(
        invoke("cats.find", json!({ "id": 1 })).await,
        Ok(json!("Tom"))
    );
    let missing = invoke("cats.find", json!({})).await.unwrap_err();
    assert_eq!(missing["statusCode"], 400);
    assert!(
        missing["message"].as_str().unwrap().starts_with("id"),
        "{missing}"
    );
    assert_eq!(status(invoke("cats.find", json!(7)).await), 400);
    assert_eq!(invoke("cats.maybe", json!({})).await, Ok(Value::Null));
    assert_eq!(invoke("cats.maybe", json!({ "id": 3 })).await, Ok(json!(3)));
    assert_eq!(
        invoke("cats.renamed", json!({ "ownerId": "5" })).await,
        Ok(json!(5))
    );
    assert_eq!(
        invoke("cats.create", json!({ "name": "Tom" })).await,
        Ok(json!("Tom"))
    );
    assert_eq!(
        status(invoke("cats.create", json!({ "name": "" })).await),
        400
    );
    assert_eq!(status(invoke("cats.create", json!({})).await), 400);
    assert_eq!(invoke("window.label", json!({})).await, Ok(json!("test")));

    assert_eq!(
        client.invoke_bytes("files.save", vec![1, 2]).await,
        Ok(json!([2, 1]))
    );
    assert_eq!(status(invoke("files.save", json!({})).await), 400);
    for name in ["cats.find", "cats.create"] {
        assert_eq!(
            status(client.invoke_bytes(name, vec![1]).await),
            400,
            "{name}"
        );
    }
    app.stop().await.unwrap();
}

/// AP-R10: a panic is a 500 for its caller only, and two commands run at the same time.
#[tokio::test]
async fn commands_run_in_tasks_of_their_own() {
    let app = cats().await;
    let client = app.client();
    let broken = client.invoke("panic", json!({})).await;
    assert_eq!(
        broken,
        Err(json!({ "statusCode": 500, "message": "Internal server error" }))
    );
    assert_eq!(client.invoke("ping", json!({})).await, Ok(Value::Null));
    let both = async {
        tokio::join!(
            client.invoke("meet", json!({})),
            client.invoke("meet", json!({}))
        )
    };
    let (first, second) = tokio::time::timeout(Duration::from_secs(5), both)
        .await
        .unwrap();
    assert!(first.is_ok() && second.is_ok());
    app.stop().await.unwrap();
}

/// AP-R11 to AP-R13, AP-R15, AP-R16, AP-R32: what a rejected promise carries.
#[tokio::test]
async fn errors_reject_with_the_body_of_http() {
    let app = cats().await;
    let client = app.client();
    let call = |name: &'static str| {
        let client = client.clone();
        async move { client.invoke(name, json!({})).await }
    };
    let found = client.invoke("cats.find", json!({ "id": 9 })).await;
    let body = json!({ "statusCode": 404, "message": "no such cat", "error": "Not Found" });
    assert_eq!(found, Err(body));
    assert_eq!(call("custom").await, Err(json!({ "taken": true })));
    let opaque = json!({ "statusCode": 500, "message": "Internal server error" });
    assert_eq!(call("foreign").await, Err(opaque.clone()));
    assert_eq!(call("response").await, Err(opaque));
    assert_eq!(call("recovered").await, Ok(json!("recovered")));
    assert_eq!(call("kept").await, Err(json!("kept")));
    assert_eq!(status(call("http").await), 500);
    assert_eq!(
        status(client.invoke("cats.gated", json!({ "no": 1 })).await),
        403
    );
    assert_eq!(GATED.load(Ordering::SeqCst), 0);
    assert!(client.invoke("cats.gated", json!({})).await.is_ok());
    app.stop().await.unwrap();
    assert_eq!(status(call("ping").await), 503);
}

/// Two commands with one name, in one class.
struct Twice;

impl Injectable for Twice {
    type Dependencies = ();

    /// Creates the class. Never fails.
    async fn inject((): ()) -> Result<Self> {
        Ok(Self)
    }
}

impl Controller for Twice {
    type Injectables = ();

    /// Declares a name that `Cats` has too.
    fn routes((): ()) -> ControllerBuilder<Self> {
        ControllerBuilder::new("").route(command("ping").handler(Self::again))
    }
}

impl Twice {
    /// Does nothing.
    async fn again(self: Arc<Self>) -> Result<()> {
        Ok(())
    }
}

/// A class with a name that is not allowed.
struct Spaced;

impl Injectable for Spaced {
    type Dependencies = ();

    /// Creates the class. Never fails.
    async fn inject((): ()) -> Result<Self> {
        Ok(Self)
    }
}

impl Controller for Spaced {
    type Injectables = ();

    /// Declares the invalid name.
    fn routes((): ()) -> ControllerBuilder<Self> {
        ControllerBuilder::new("").route(command("a b").handler(Self::run))
    }
}

impl Spaced {
    /// Does nothing.
    async fn run(self: Arc<Self>) -> Result<()> {
        Ok(())
    }
}

/// Declares one name in two classes.
#[module(controllers = [Cats, Twice])]
struct TwiceModule;

/// Declares an invalid name.
#[module(controllers = [Spaced])]
struct SpacedModule;

/// Returns why the application of `M` does not start.
async fn refusal<M: Module>() -> String {
    let app = Factory::create::<M>().await.unwrap();
    match RunningApp::start(app).await {
        Ok(_) => String::new(),
        Err(error) => error.to_string(),
    }
}

/// AP-R3, AP-R4: a duplicate and an invalid name stop the start (AP-X1, AP-X2).
#[tokio::test]
async fn wrong_names_stop_the_start() {
    let duplicate = refusal::<TwiceModule>().await;
    let expected =
        "the command `ping` exists already, in `Cats::ping`: give one of them another name";
    assert!(duplicate.contains(expected), "{duplicate}");
    assert!(duplicate.contains("Twice::again"), "{duplicate}");
    let invalid = refusal::<SpacedModule>().await;
    assert!(
        invalid.contains("the command name `a b` is not valid"),
        "{invalid}"
    );
}
