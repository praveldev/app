//! Tests of the window part that need no window: the mock runtime of Tauri and the editing of the configuration.

use std::{
    collections::BTreeMap,
    sync::atomic::{AtomicUsize, Ordering},
};

use pravel::{Controller, ControllerBuilder, Injectable, Result, module};
use serde_json::{Value, json};
use tauri::{
    WebviewWindow, WebviewWindowBuilder,
    ipc::{CallbackFn, RuntimeAuthority},
    test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets},
    utils::{
        acl::{APP_ACL_KEY, capability::Capability, manifest::Manifest, resolved::Resolved},
        platform::Target,
    },
    webview::InvokeRequest,
};

use super::*;
use crate::{caller_window, command, command_bytes, command_field};

/// How often `cats.find` ran.
static FOUND: AtomicUsize = AtomicUsize::new(0);
/// Keeps the tests that count `FOUND` from running together.
static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The commands of these tests.
struct Cats;

impl Injectable for Cats {
    type Dependencies = ();

    /// Creates the class. Never fails.
    async fn inject((): ()) -> Result<Self> {
        Ok(Self)
    }
}

impl Controller for Cats {
    type Injectables = ();

    /// Declares the commands.
    fn routes((): ()) -> ControllerBuilder<Self> {
        ControllerBuilder::new("")
            .route(
                command("cats.find")
                    .params((command_field("id").to::<u64>(),))
                    .handler(Self::find),
            )
            .route(command("cats.other").handler(Self::other))
            .route(
                command("cats.window")
                    .params((caller_window(),))
                    .handler(Self::window),
            )
            .route(
                command("cats.bytes")
                    .params((command_bytes(),))
                    .handler(Self::bytes),
            )
    }
}

impl Cats {
    /// Counts the call and echoes the id.
    async fn find(self: Arc<Self>, id: u64) -> Result<u64> {
        FOUND.fetch_add(1, Ordering::SeqCst);
        Ok(id)
    }

    /// Returns nothing.
    async fn other(self: Arc<Self>) -> Result<()> {
        Ok(())
    }

    /// Says which window called.
    async fn window(self: Arc<Self>, window: CallerWindow) -> Result<String> {
        assert!(window.webview().is_none(), "the mock has no real webview");
        Ok(window.label().to_owned())
    }

    /// Returns how many bytes came.
    async fn bytes(self: Arc<Self>, data: Vec<u8>) -> Result<usize> {
        Ok(data.len())
    }
}

/// The application of these tests.
#[module(controllers = [Cats])]
struct CatsModule;

/// A window of the mock runtime, wired to a running application.
struct Mock {
    _app: tauri::App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
}

impl Mock {
    /// Starts the application behind a mock window. `authority` replaces the permissions of Tauri when given.
    fn new(authority: Option<RuntimeAuthority>) -> Self {
        let running = async_runtime::block_on(async {
            RunningApp::start(Factory::create::<CatsModule>().await?).await
        })
        .unwrap();
        let mut context = mock_context(noop_assets());
        if let Some(authority) = authority {
            *context.runtime_authority_mut() = authority;
        }
        let app = mock_builder()
            .invoke_handler(invoke_handler(running.client()))
            .build(context)
            .unwrap();
        let window = WebviewWindowBuilder::new(&app, MAIN, Default::default())
            .build()
            .unwrap();
        // The application lives as long as the test process.
        std::mem::forget(running);
        Self { _app: app, window }
    }

    /// Calls a command as a page at `url` does.
    fn call(&self, url: &str, name: &str, body: InvokeBody) -> std::result::Result<Value, Value> {
        let request = InvokeRequest {
            cmd: name.to_owned(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: url.parse().unwrap(),
            body,
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_owned(),
        };
        get_ipc_response(&self.window, request).map(|body| body.deserialize().unwrap())
    }

    /// Calls `cats.find` from `url`.
    fn find(&self, url: &str) -> std::result::Result<Value, Value> {
        self.call(url, "cats.find", InvokeBody::Json(json!({ "id": 4 })))
    }
}

/// The page of the application itself.
const LOCAL: &str = if cfg!(windows) {
    "http://tauri.localhost"
} else {
    "tauri://localhost"
};

/// A page of somebody else.
const REMOTE: &str = "https://example.com";

/// The calls of a page reach the handlers, with their bytes and window, and errors carry the body of HTTP.
#[test]
fn a_page_of_the_application_calls_commands() {
    let _turn = TURN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mock = Mock::new(None);
    assert_eq!(mock.find(LOCAL), Ok(json!(4)));
    let window = mock.call(LOCAL, "cats.window", InvokeBody::Json(json!({})));
    assert_eq!(window, Ok(json!(MAIN)));
    let bytes = mock.call(LOCAL, "cats.bytes", InvokeBody::Raw(vec![1, 2, 3]));
    assert_eq!(bytes, Ok(json!(3)));
    let unknown = mock.call(LOCAL, "cats.none", InvokeBody::Json(json!({})));
    assert_eq!(unknown.unwrap_err()["statusCode"], 404);
}

/// AP-R29: a page from another address is refused by Tauri, and the handler does not run.
#[test]
fn a_remote_page_calls_nothing() {
    let _turn = TURN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mock = Mock::new(None);
    let before = FOUND.load(Ordering::SeqCst);
    let refused = mock.find(REMOTE).unwrap_err();
    assert!(refused.to_string().contains("not allowed"), "{refused}");
    assert_eq!(FOUND.load(Ordering::SeqCst), before);
}

/// Resolves the permission and capability that AP-R30 has the user write, as the build of an application does.
fn remote_authority() -> RuntimeAuthority {
    // `permissions/cats.toml`.
    let manifest: Manifest = serde_json::from_value(json!({
        "default_permission": null,
        "permissions": { "cats": { "identifier": "cats", "commands": { "allow": ["cats.find"] } } },
        "permission_sets": {},
        "global_scope_schema": null,
    }))
    .unwrap();
    let capability: Capability = serde_json::from_value(json!({
        "identifier": "remote",
        "windows": ["main"],
        "remote": { "urls": [REMOTE] },
        "permissions": ["cats"],
    }))
    .unwrap();
    let acl = BTreeMap::from([(APP_ACL_KEY.to_owned(), manifest)]);
    let capabilities = BTreeMap::from([("remote".to_owned(), capability)]);
    let resolved = Resolved::resolve(&acl, capabilities, Target::current()).unwrap();
    RuntimeAuthority::new(acl, resolved)
}

/// AP-R30: with the files, the remote page may call what they name and nothing else.
#[test]
fn a_capability_allows_a_remote_page_one_command() {
    let _turn = TURN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mock = Mock::new(Some(remote_authority()));
    assert_eq!(mock.find(REMOTE), Ok(json!(4)));
    let body = InvokeBody::Json(json!({}));
    assert!(mock.call(REMOTE, "cats.other", body.clone()).is_err());
    // Once such a file exists, the pages of the application need a permission too.
    assert!(mock.call(LOCAL, "cats.other", body).is_err());
}

/// Returns a window of a configuration file.
fn window(label: &str, title: Option<&str>) -> WindowConfig {
    let mut window = WindowConfig {
        label: label.to_owned(),
        width: 500.0,
        ..WindowConfig::default()
    };
    if let Some(title) = title {
        title.clone_into(&mut window.title);
    }
    window
}

/// AP-R35: the options go over the window `main`, and the other windows stay.
#[test]
fn options_are_written_over_the_window_main() {
    let mut config = Config::default();
    config.app.windows = vec![window(MAIN, Some("From the file")), window("help", None)];
    let options = WindowOptions {
        title: Some("Cats".to_owned()),
        height: Some(300.0),
        resizable: Some(false),
        width: None,
    };
    apply_window(&mut config, &options, "package");
    let [main, help] = config.app.windows.as_slice() else {
        panic!("two windows expected");
    };
    assert_eq!(main.title, "Cats");
    assert_eq!((main.width, main.height), (500.0, 300.0));
    assert!(!main.resizable);
    assert_eq!(help, &window("help", None));
}

/// AP-R35: without a window `main` one is added, and the title falls back.
#[test]
fn a_window_main_is_added_and_named() {
    let mut config = Config::default();
    config.app.windows = vec![window("help", None)];
    apply_window(&mut config, &WindowOptions::default(), "package");
    let labels: Vec<_> = config
        .app
        .windows
        .iter()
        .map(|w| w.label.as_str())
        .collect();
    assert_eq!(labels, ["help", MAIN]);
    assert_eq!(config.app.windows.last().unwrap().title, "package");

    let mut config = Config {
        product_name: Some("Product".to_owned()),
        ..Config::default()
    };
    apply_window(&mut config, &WindowOptions::default(), "package");
    assert_eq!(config.app.windows.first().unwrap().title, "Product");

    let mut config = Config::default();
    config.app.windows = vec![window(MAIN, Some("From the file"))];
    apply_window(&mut config, &WindowOptions::default(), "package");
    assert_eq!(config.app.windows.first().unwrap().title, "From the file");
}

/// The hooks keep their time when commands and HTTP requests both use up the shutdown timeout.
#[test]
fn the_limit_leaves_time_for_the_hooks() {
    let timeout = Duration::from_secs(10);
    assert_eq!(stop_limit(timeout, false), Duration::from_secs(15));
    assert_eq!(stop_limit(timeout, true), Duration::from_secs(25));
}
