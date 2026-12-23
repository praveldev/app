//! What the application writes to the log. A file of its own, because the subscriber is that of the process.

use std::{
    io::Write,
    sync::{Arc, Mutex, OnceLock},
};

use pravel::{RouteBuilder, prelude::*};
use pravel_app::{RunningApp, command, command_field};
use serde_json::json;
use tracing_subscriber::fmt::writer::BoxMakeWriter;

/// What the payloads carry and no log line may show.
const SECRET: &str = "hunter2-do-not-log";

/// Everything logged so far.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl Write for Log {
    /// Keeps the bytes.
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    /// Has nothing to flush.
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Log {
    /// Returns the text so far.
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
    }
}

/// Returns the log of this process, which records every level from the first call on.
fn log() -> &'static Log {
    static LOG: OnceLock<Log> = OnceLock::new();
    LOG.get_or_init(|| {
        let log = Log::default();
        let writer = log.clone();
        tracing_subscriber::fmt()
            .with_max_level(tracing::Level::TRACE)
            .with_writer(BoxMakeWriter::new(move || writer.clone()))
            .init();
        log
    })
}

/// Keeps the two tests from writing into the log at once.
static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// A class with commands only.
struct Secrets;

impl Injectable for Secrets {
    type Dependencies = ();

    /// Creates the class. Never fails.
    async fn inject((): ()) -> Result<Self> {
        Ok(Self)
    }
}

impl Controller for Secrets {
    type Injectables = ();

    /// Declares the commands.
    fn routes((): ()) -> ControllerBuilder<Self> {
        ControllerBuilder::new("")
            .route(
                command("keep")
                    .params((command_field("password").to::<String>(),))
                    .handler(Self::keep),
            )
            .route(
                command("count")
                    .params((command_field("password").to::<u64>(),))
                    .handler(Self::count),
            )
            .route(command("broken").handler(Self::broken))
    }
}

impl Secrets {
    /// Takes the password and drops it.
    async fn keep(self: Arc<Self>, _password: String) -> Result<()> {
        Ok(())
    }

    /// Takes a number.
    async fn count(self: Arc<Self>, _number: u64) -> Result<()> {
        Ok(())
    }

    /// Fails with an error that is logged, so that the test knows the log works.
    async fn broken(self: Arc<Self>) -> Result<()> {
        Err(std::io::Error::other("the disk is full").into())
    }
}

/// The application with commands only.
#[module(controllers = [Secrets])]
struct SecretsModule;

/// A class with an HTTP route.
struct Pages;

impl Injectable for Pages {
    type Dependencies = ();

    /// Creates the class. Never fails.
    async fn inject((): ()) -> Result<Self> {
        Ok(Self)
    }
}

impl Controller for Pages {
    type Injectables = ();

    /// Declares two routes.
    fn routes((): ()) -> ControllerBuilder<Self> {
        ControllerBuilder::new("pages")
            .route(RouteBuilder::get("one").handler(Self::page))
            .route(RouteBuilder::get("two").handler(Self::page))
    }
}

impl Pages {
    /// Returns nothing.
    async fn page(self: Arc<Self>) -> Result<()> {
        Ok(())
    }
}

/// The application with routes.
#[module(controllers = [Pages])]
struct PagesModule;

/// AP-R33: no payload appears in a log line, at any level.
#[tokio::test]
async fn payloads_are_never_logged() {
    let _turn = TURN.lock().await;
    let log = log();
    let app = Factory::create::<SecretsModule>().await.unwrap();
    let app = RunningApp::start(app).await.unwrap();
    let client = app.client();
    let payload = json!({ "password": SECRET });
    assert!(client.invoke("keep", payload.clone()).await.is_ok());
    let refused = client.invoke("count", payload.clone()).await;
    assert_eq!(refused.unwrap_err()["statusCode"], 400);
    assert!(client.invoke("broken", payload.clone()).await.is_err());
    assert!(client.invoke("unknown", payload.clone()).await.is_err());
    let bytes = client
        .invoke_bytes("keep", SECRET.as_bytes().to_vec())
        .await;
    assert!(bytes.is_err());
    app.stop().await.unwrap();
    assert!(client.invoke("keep", payload).await.is_err());
    let text = log.text();
    assert!(text.contains("the disk is full"), "{text}");
    assert!(!text.contains(SECRET), "{text}");
    let as_bytes = format!("{:?}", SECRET.as_bytes());
    assert!(!text.contains(as_bytes.trim_matches(['[', ']'])), "{text}");
}

/// AP-R28: routes that are not served are said once, and not when they are served.
#[tokio::test]
async fn unserved_routes_give_one_warning() {
    let _turn = TURN.lock().await;
    let log = log();
    let warnings = || log.text().matches("which are not served").count();
    let before = warnings();
    let address = "127.0.0.1:0".parse().unwrap();
    let app = Factory::create::<PagesModule>().await.unwrap();
    let served = RunningApp::start_listening(app, address).await.unwrap();
    served.stop().await.unwrap();
    assert_eq!(warnings(), before);
    let app = Factory::create::<PagesModule>().await.unwrap();
    let app = RunningApp::start(app).await.unwrap();
    assert_eq!(warnings(), before + 1);
    app.stop().await.unwrap();
}
