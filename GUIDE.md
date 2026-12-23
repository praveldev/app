# Desktop applications

This page shows an application with a window in TypeScript, then the same thing with `pravel-app`. NestJS has no counterpart, so the TypeScript is what you would write with NestJS inside Electron: `ipcMain` and `ipcRenderer`.

`pravel-app` runs a pravel application in a desktop window, on [Tauri 2](https://v2.tauri.app). Tauri draws the page with the web view of the system, not with a bundled Chromium, and there is no Node.js: your TypeScript service becomes a Rust provider, and the page stays HTML and JavaScript.

**State:** tried on Linux only. Windows and macOS have never been tried. Mobile is not available. The crate is not on crates.io.

- [A command](#a-command)
- [Install](#install)
- [Commands](#commands)
- [Parameters and payload](#parameters-and-payload)
- [Errors in the page](#errors-in-the-page)
- [Events](#events)
- [Guards and roles without headers](#guards-and-roles-without-headers)
- [The window, `configure` and `tauri`](#the-window-configure-and-tauri)
- [`listen`](#listen)
- [Testing without a window](#testing-without-a-window)
- [The files of Tauri](#the-files-of-tauri)
- [Start and build](#start-and-build)
- [Lifecycle](#lifecycle)
- [Security](#security)
- [Differences from NestJS](#differences-from-nestjs)
- [Not supported yet](#not-supported-yet)

## A command

Electron, next to a NestJS application:

```ts
// main.ts
const app = await NestFactory.createApplicationContext(AppModule);
ipcMain.handle('cats.find', (_event, { id }) => app.get(CatsService).find(id));
await new BrowserWindow({ title: 'Cats', width: 1024, height: 768 }).loadFile('ui/index.html');

// the page, through a preload script
await ipcRenderer.invoke('cats.find', { id: 1 });
```

pravel. A call of the page is a handler like any other:

```rust
use pravel::prelude::*;
use pravel_app::commands;

/// Knows the cats.
#[injectable]
pub struct CatsService;

impl CatsService {
    /// Returns the name of a cat. Fails when there is none with this id.
    pub fn find(&self, id: u64) -> Result<String> {
        if id != 1 {
            return Err(NotFoundException::new("no such cat").into());
        }
        Ok("Tom".into())
    }
}

/// Called by the page. It is listed in `controllers`, like a controller.
#[commands("cats")]
impl CatsCommands {
    fn constructor(cats: CatsService);

    /// Answers `invoke("cats.find", { id })`.
    #[command("find")]
    pub async fn find(id: u64) -> Result<String> {
        self.cats.find(id)
    }
}

/// The root module.
#[module(controllers = [CatsCommands], providers = [CatsService])]
pub struct AppModule;
```

The same without `#[commands]`:

```rust
use pravel::prelude::*;
use pravel_app::{command, command_field};

/// Knows the cats.
#[injectable]
pub struct CatsService;

/// Called by the page.
pub struct CatsCommands {
    cats: Arc<CatsService>,
}

impl Injectable for CatsCommands {
    type Dependencies = (Arc<CatsService>,);

    /// Takes the service. Never fails.
    async fn inject((cats,): Self::Dependencies) -> Result<Self> {
        Ok(Self { cats })
    }
}

impl Controller for CatsCommands {
    type Injectables = ();

    /// Declares the commands, with their full names.
    fn routes((): ()) -> ControllerBuilder<Self> {
        ControllerBuilder::new("").route(
            command("cats.find")
                .params((command_field("id").to::<u64>(),))
                .handler(Self::find),
        )
    }
}

impl CatsCommands {
    /// Answers `invoke("cats.find", { id })`.
    async fn find(self: Arc<Self>, id: u64) -> Result<String> {
        if id != 1 {
            return Err(NotFoundException::new("no such cat").into());
        }
        Ok("Tom".into())
    }
}

/// The root module.
#[module(controllers = [CatsCommands], providers = [CatsService, CatsCommands])]
pub struct AppModule;
```

`src/main.rs` opens the window. The two blocks below need `tauri.conf.json` next to them, so they are not run as tests:

```rust,ignore
/// Installs the logger. The window opens after the body of this function.
#[pravel_app::main(module = AppModule, title = "Cats", desktop(width = 1024, height = 768))]
fn main() {
    tracing_subscriber::fmt().init();
}
```

and without the macro:

```rust,ignore
/// Runs the application in a window.
fn main() -> std::process::ExitCode {
    tracing_subscriber::fmt().init();
    pravel_app::DesktopApp::<AppModule>::new(tauri::generate_context!())
        .title("Cats")
        .width(1024.0)
        .height(768.0)
        .run()
}
```

The page, `ui/app.js`:

```javascript
const { invoke } = window.__TAURI__.core;
const name = await invoke("cats.find", { id: 1 });          // "Tom"
await invoke("cats.find", { id: 9 }).catch(e => e.message); // "no such cat"
```

## Install

In a project made with `pravel new`:

```bash
pravel add app
```

It adds `pravel-app`, `tauri` and `tauri-build`, the feature `desktop` and a `[[bin]]` that needs it. It writes `build.rs`, `tauri.conf.json`, `capabilities/default.json`, two icons, `ui/index.html`, `ui/app.js`, `src/app_commands.rs` with the command `app.hello`, and a line in `.gitignore`. `src/main.rs` is replaced only when it is the file that `pravel new` wrote; otherwise the command prints what to write. It asks Cargo to resolve the project with the changes, and puts every file back when Cargo refuses. No file of yours is overwritten, and running it again adds only what is missing. When your `Cargo.toml` has `[features]` or a `[[bin]]` already, it prints the lines to add.

Afterwards, change `identifier` in `tauri.conf.json`: it starts as `com.example.<package>`.

**Today `pravel add app` needs two things**, because neither the crate nor a CLI that knows `app` is published:

- a `pravel` command built from a checkout of pravel that has it (`cargo install --locked --path <checkout>/crates/cli`); `pravel-cli` 0.1.0 from crates.io does not,
- a folder with the repository of `pravel-app`, given with `--path`: `pravel add app --path ../app`.

`pravel-app` takes pravel from Git, and one application must not mix pravel from Git and from crates.io. Before `add`, write:

```toml
[dependencies]
pravel = { git = "https://github.com/praveldev/pravel", version = "=0.1.0" }

[dev-dependencies]
pravel-testing = { git = "https://github.com/praveldev/pravel", version = "=0.1.0" }
```

You need Rust 1.100 or newer. On Linux, Tauri needs system libraries, WebKitGTK among them: install what [its list of prerequisites](https://v2.tauri.app/start/prerequisites/) names for your distribution before the first build. Without them the build fails in a crate of GTK or WebKit.

## Commands

A class with commands is a controller. `#[commands("cats")]` gives it a prefix, `#[command("find")]` names a method, and the page calls `cats.find`. `#[commands]` without a prefix leaves only the name of the method's attribute. A name consists of parts joined by `.`, each of ASCII letters, digits, `_` and `-`. A name used twice in one class does not compile; in two classes, the application does not start.

The constructor, the attributes of a controller and the module are those you know: `fn constructor(..);`, `#[use_guards]`, `#[use_pipes]`, `#[use_interceptors]`, `#[use_filters]`, `#[set_metadata]`, `#[apply]`, and the `APP_*` providers. Commands run at the same time, each in a task of its own: a panic in one is a 500 for its caller and leaves the others alone.

A command that the page calls but no class declares rejects with 404, `Cannot invoke <name>`.

A controller that serves HTTP and commands keeps `#[controller]`, and names its commands in full:

```rust
use pravel::prelude::*;
use pravel_app::{command, command_field};

/// Answers over HTTP and in the window.
#[controller("cats")]
impl CatsController {
    /// Answers `GET /cats/:id`.
    #[get(":id")]
    pub async fn over_http(id: u64) -> Result<u64> {
        Ok(id)
    }

    /// Answers `invoke("cats.find", { id })`.
    #[route(command("cats.find"))]
    pub async fn in_window(#[custom(command_field("id").to::<u64>())] id: u64) -> Result<u64> {
        Ok(id)
    }
}
```

`#[commands]` refuses the attributes of HTTP routes, message patterns and gateways.

## Parameters and payload

The second argument of `invoke` is the payload. In `#[commands]`:

| Parameter | What it gets | NestJS counterpart |
|---|---|---|
| `id: u64` | The field `id` of the payload | `@Payload('id')` |
| `#[payload] dto: Dto` | The whole payload | `@Payload()` |
| `#[payload("ownerId")] owner: u64` | The field `ownerId` | `@Payload('ownerId')` |
| `#[payload("id", ParseIntPipe)] id: i64` | A field through a pipe | `@Payload('id', ParseIntPipe)` |
| `window: CallerWindow` | The window that called | `event.sender` |
| `#[custom(command_bytes())] data: Vec<u8>` | A `Uint8Array` sent in place of an object | |
| `#[context] ctx: ExecutionContext` | The context | |

- The name of a field is the name of the parameter as you wrote it. `owner_id` reads `owner_id`, not `ownerId`.
- A missing field is `null`: an `Option` is then `None`, and another type answers 400 and names the field.
- A type with `impl Validate` is validated. A broken rule answers 400 before the handler runs.
- Bytes where JSON is expected, or JSON where bytes are expected, answers 400.
- A command takes at most 8 parameters.

```rust
use pravel::prelude::*;
use pravel_app::{CallerWindow, command_bytes, commands};
use serde::Deserialize;

/// What the page sends to create a cat.
#[derive(Deserialize)]
pub struct CreateCat {
    pub name: String,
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

/// Called by the page.
#[commands("cats")]
impl CatsCommands {
    /// `invoke("cats.create", { name: "Tom" })`.
    #[command("create")]
    pub async fn create(#[payload] dto: CreateCat) -> String {
        dto.name
    }

    /// `invoke("cats.rename", { ownerId: 1, catId: "7" })`.
    #[command("rename")]
    pub async fn rename(
        #[payload("ownerId")] owner: u64,
        #[payload("catId", ParseIntPipe)] cat: i64,
    ) -> (u64, i64) {
        (owner, cat)
    }

    /// `invoke("cats.photo", new Uint8Array(..))`; says which window sent how many bytes.
    #[command("photo")]
    pub async fn photo(#[custom(command_bytes())] data: Vec<u8>, window: CallerWindow) -> String {
        format!("{}: {}", window.label(), data.len())
    }
}
```

Without macros the same sources are `command_payload().to::<CreateCat>()` (or `.pipe(ValidationPipe::<CreateCat>::new())` to validate), `command_field("catId").pipe(ParseIntPipe)`, `command_bytes()` and `caller_window()`, given to `params`.

## Errors in the page

The promise of `invoke` resolves with what the handler returns, as JSON (`()` is `null`). It rejects with the **body** pravel would send over HTTP:

| What happens | `error` in the page |
|---|---|
| The handler returns `Err(NotFoundException::new("no such cat").into())` | `{ statusCode: 404, message: "no such cat", error: "Not Found" }` |
| A guard returns `Ok(false)` | `statusCode` 403 |
| Another error, for example from `?` on a library error | `{ statusCode: 500, message: "Internal server error" }`; the text is only in the log |
| An unknown command | `statusCode` 404, `Cannot invoke <name>` |
| The application is starting or stopping | `statusCode` 503 |
| The reply cannot be JSON (a whole HTTP response, a stream) | `statusCode` 500, and the log names the handler |

So `error.statusCode` is what to test. There is no `Error` object and no stack trace.

Exception filters work. A filter reads the call with `host.switch_to_custom::<CommandArgs>()`. Its reply rejects the promise when its status, taken from the exception unless the filter sets one, is 400 or more, and resolves it otherwise:

```rust
use pravel::prelude::*;
use pravel_app::{CommandArgs, commands};

/// Adds the name of the command to a 404.
#[injectable]
impl ExceptionFilter for NotFoundFilter {
    type Exception = NotFoundException;

    /// Answers with the name of the command; the promise still rejects, with 404.
    async fn catch(&self, _error: &NotFoundException, host: &ArgumentsHost) -> Result<Reply> {
        let command = host.switch_to_custom::<CommandArgs>()?.get_command().to_owned();
        Ok(Reply::data(format!("nothing found by {command}")))
    }
}

/// Called by the page.
#[commands("cats")]
#[use_filters(NotFoundFilter)]
impl CatsCommands {
    /// Always fails.
    #[command("find")]
    pub async fn find() -> Result<String> {
        Err(NotFoundException::new("no such cat").into())
    }
}
```

## Events

`webContents.send` is `WindowEmitter`. A module that uses it imports `WindowModule`:

```ts
window.webContents.send('cats:created', cat);
```

```rust
use pravel::prelude::*;
use pravel_app::{CallerWindow, WindowEmitter, WindowModule, commands};

/// Called by the page.
#[commands("cats")]
impl CatsCommands {
    fn constructor(window: WindowEmitter);

    /// Tells every window about the new cat, and the caller that it was saved.
    #[command("create")]
    pub async fn create(name: String, caller: CallerWindow) -> Result<()> {
        self.window.emit("cats:created", &name)?;
        self.window.emit_to(caller.label(), "cats:saved", &name)?;
        Ok(())
    }
}

/// The root module.
#[module(imports = [WindowModule], controllers = [CatsCommands])]
pub struct AppModule;
```

```javascript
const { listen } = window.__TAURI__.event;
const unlisten = await listen("cats:created", (event) => console.log(event.payload));
```

- An event name has letters, digits, `-`, `/`, `:` and `_`. Tauri forbids `.`, so events use `:` where commands use `.`. `emit` fails with `EmitError::InvalidName` otherwise, also in tests.
- Listen before you call the command that sends the event: an event is not kept for a listener that comes later.
- Before the window exists, after it closed, and in an application without a window, a valid event is dropped, with a `debug` log. An unknown label in `emit_to` is not an error.
- Do not use `emit_to` to hide data from another window of your application.
- Without `WindowModule`, the class does not compile.

With the feature `desktop`, `WindowEmitter::app_handle` gives the `AppHandle` of Tauri once the window exists, and `CallerWindow::webview` the web view of the caller. Both are `None` in a test. Code that uses them needs `#[cfg(feature = "desktop")]`, or the tests without the feature do not compile.

## Guards and roles without headers

Guards run for commands, so roles work as elsewhere. But a command has **no headers and no cookies**: there is no `Authorization` header to read. A guard that calls `ctx.switch_to_http()` in a command gets an error, which the page receives as a 500. It does not let the caller in.

In a desktop application, who is signed in is usually state of the application itself. Keep it in a provider:

```rust
use std::sync::{Mutex, PoisonError};

use pravel::prelude::*;
use pravel_app::commands;

/// Key of the metadata that names the role a command needs.
pub static ROLE: MetadataKey<String> = MetadataKey::new("role");

/// Who is signed in. There is one user of a desktop application at a time.
pub struct Session {
    role: Mutex<Option<String>>,
}

#[injectable]
impl Session {
    /// Starts with nobody signed in.
    pub fn new() -> Self {
        Self { role: Mutex::new(None) }
    }

    /// Returns the role of the user.
    pub fn role(&self) -> Option<String> {
        self.role.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Remembers the role of the user.
    pub fn sign_in(&self, role: &str) {
        *self.role.lock().unwrap_or_else(PoisonError::into_inner) = Some(role.to_owned());
    }
}

/// Lets a command run when the user has the role it asks for.
#[injectable]
impl CanActivate for RoleGuard {
    fn constructor(reflector: Reflector, session: Session);

    /// Allows the call when no role is required or the user has it.
    async fn can_activate(ctx: &ExecutionContext) -> Result<bool> {
        let needed = self
            .reflector
            .get_all_and_override(&ROLE, &[ctx.get_handler(), ctx.get_class()]);
        Ok(match needed {
            Some(needed) => self.session.role().as_ref() == Some(&needed),
            None => true,
        })
    }
}

/// Called by the page.
#[commands("cats")]
#[use_guards(RoleGuard)]
impl CatsCommands {
    fn constructor(session: Session);

    /// Signs the administrator in. A real application compares a hash, see `pravel-auth`.
    #[command("sign_in")]
    pub async fn sign_in(password: String) -> Result<()> {
        if password != "change me" {
            return Err(UnauthorizedException::new("wrong password").into());
        }
        self.session.sign_in("admin");
        Ok(())
    }

    /// Only for the administrator: rejects with 403 otherwise.
    #[command("delete")]
    #[set_metadata(ROLE, "admin".to_owned())]
    pub async fn delete(id: u64) -> u64 {
        id
    }
}

/// The root module.
#[module(controllers = [CatsCommands], providers = [Session])]
pub struct AppModule;
```

A guard that serves routes and commands asks `ctx.get_type()`, which is `pravel_app::APP` for a command. The guard, interceptor or filter reads the call with `switch_to_custom::<CommandArgs>()`: `get_command`, `get_payload`, `get_bytes` and `get_window`.

The signed-in user above is shared by every window, and by HTTP requests when you use `listen`. Do not let a route trust it.

## The window, `configure` and `tauri`

| Option of `#[pravel_app::main]` | Method of `DesktopApp` | Meaning |
|---|---|---|
| `module = AppModule` | `DesktopApp::<AppModule>::new(..)` | The root module; required |
| `title = "Cats"` | `title` | The title bar. Without it: the title of `tauri.conf.json`, else `productName`, else the package name |
| `desktop(width = 1024, height = 768, resizable = false)` | `width`, `height`, `resizable` | Logical pixels; each is optional |
| `configure = f` | `configure` | Changes the `App` before it starts |
| `tauri = f` | `tauri` | Changes the builder of Tauri |
| `listen = "127.0.0.1:3000"` | `listen` | Serves the HTTP routes too |
| `error_dialog = false` | `error_dialog` | No dialog when the application cannot start |
| | `shutdown_timeout` | The time running commands get at the end; 10 seconds unless set |

The options are written over the window `main` of `tauri.conf.json`, or a window `main` is added. Other windows of the file stay.

`configure` is for what stands in `main.ts` between `NestFactory.create` and `listen`, such as global pipes. `tauri` is the escape hatch, as `getHttpAdapter()` is for HTTP: plugins, menus, a tray icon, `setup`. It runs before the settings of `pravel-app`, which replace an `invoke_handler` you set there. Called twice, both run.

```rust
use pravel::prelude::*;
use pravel_app::DesktopApp;

/// The root module.
#[module()]
pub struct AppModule;

/// Returns the application with global pipes and a `setup` of Tauri.
fn options(app: DesktopApp<AppModule>) -> DesktopApp<AppModule> {
    app.configure(|app| {
        app.use_global_pipes(TrimStrings);
    })
    .tauri(|builder| {
        builder.setup(|_app| {
            println!("the window system is ready");
            Ok(())
        })
    })
}

/// A pipe that leaves the value as it is, to keep the example short.
pub struct TrimStrings;

impl PipeTransform for TrimStrings {
    type Output = Value;

    /// Passes the value on.
    async fn transform(&self, value: Value, _metadata: &ArgumentMetadata) -> Result<Value> {
        Ok(value)
    }
}
```

With the macro, the same are `configure = |app| { .. }` and `tauri = |builder| builder.plugin(..)`, or the names of functions. A plugin of Tauri needs its crate as a dependency of your application and, for calls from the page, its permission in a capability.

## `listen`

Without `listen`, the HTTP routes of the application are **not served**, and one warning says so. `listen` serves them on a complete address, next to the window:

```rust,ignore
#[pravel_app::main(module = AppModule, listen = "127.0.0.1:3000")]
fn main() {}
```

**Any program on the computer can call these routes**, and so can any web page open in a browser on it, as far as the browser allows. The window gives no protection: protect the routes with guards as on a server. An address such as `0.0.0.0` opens them to the network. A port that is taken stops the start before any init hook runs.

The page calls commands and does not need `listen`. The CSP of the template does not let it `fetch` the routes.

## Testing without a window

Without the feature `desktop` the crate has no Tauri and needs no system library. `RunningApp::start` runs the init hooks and accepts commands, and `CommandClient::invoke` calls them as the page would, failing with the body the page would receive.

```rust
use std::sync::Arc;

use pravel::prelude::*;
use pravel_app::{RunningApp, WindowEmitter, WindowModule, commands};
use pravel_testing::Test;
use serde_json::json;

/// Called by the page.
#[commands("cats")]
impl CatsCommands {
    fn constructor(window: WindowEmitter);

    /// Tells every window about the new cat.
    #[command("create")]
    pub async fn create(name: String) -> Result<String> {
        self.window.emit("cats:created", &name)?;
        Ok(name)
    }
}

/// The root module.
#[module(imports = [WindowModule], controllers = [CatsCommands])]
pub struct AppModule;

/// Calls a command, reads the event and stops the application.
#[pravel::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let module = Test::create_testing_module::<AppModule>()
        .override_provider::<WindowEmitter>()
        .use_value(Arc::new(WindowEmitter::recording()))
        .compile()
        .await?;
    let emitter = module.get::<WindowEmitter>()?;
    let app = RunningApp::start(module.create_application()).await?;
    let answer = app.client().invoke("cats.create", json!({ "name": "Tom" })).await;
    assert_eq!(answer, Ok(json!("Tom")));
    assert_eq!(emitter.events()[0].event, "cats:created");
    app.stop().await?;
    Ok(())
}
```

Run it with `cargo test --no-default-features`. The application made by `pravel add app` then builds its library and tests, and leaves out the binary. `invoke_bytes` sends bytes. Every call without a window has the label `test`. Call `stop` at the end: an application that is only dropped keeps running. These tests do not check the permissions of Tauri or the JavaScript of the page.

## The files of Tauri

`pravel add app` writes them. They stay, because Tauri reads them without running your program, so no macro can supply them.

| File | What belongs in it |
|---|---|
| `tauri.conf.json` | `identifier`, `productName`, `version`, `app.security.csp`, `app.withGlobalTauri`, further windows, `build.frontendDist` and `build.devUrl`, and `bundle` with its icons |
| `capabilities/*.json` | What the pages may use of Tauri, per window |
| `permissions/*.toml` | Only to allow a remote page: see [Security](#security) |
| `build.rs` | Calls `tauri_build::build()` when the feature `desktop` is on |

`app.withGlobalTauri` gives the page `window.__TAURI__`, which the examples here use without a build step. A capability names its windows: a second window needs its label in one, or it cannot listen to events.

```rust,ignore
/// Rebuilds when the page changes, and reads the configuration of the window when the feature `desktop` is on.
fn main() {
    println!("cargo:rerun-if-changed=ui");
    if std::env::var_os("CARGO_FEATURE_DESKTOP").is_some() {
        tauri_build::build();
    }
}
```

The first line matters: without it, a new file in `ui/` does not rebuild the program.

The `[features]` of `Cargo.toml` are `default = ["desktop"]` and `desktop = ["pravel-app/desktop", "dep:tauri"]`. `tauri` and `tauri-build` are dependencies of your application, not only of `pravel-app`, because the code that Tauri generates names them.

## Start and build

| Command | What it does |
|---|---|
| `pravel start` | `cargo run`. With `build.devUrl` set, `cargo tauri dev`, which starts the server of your page |
| `pravel start --watch` | Also restarts when the page, `tauri.conf.json`, `capabilities/` or `permissions/` change |
| `pravel build` | `cargo build`: a program, no installer |
| `pravel build desktop` | `cargo tauri build`: a release build with installers, and prints where they are |
| `pravel test` | As before |

These are the commands of a `pravel` built from a checkout, see [Install](#install). `build desktop`, and `start` with `devUrl`, need the tool of Tauri 2:

```bash
cargo install tauri-cli --version "^2" --locked
```

`pravel build --release` with `devUrl` set warns that the program would load its page from that address: use `build desktop`. Build each installer on the system it is for. Only Linux has been tried.

On Windows a release build of the template has no console (`windows_subsystem = "windows"` in `src/main.rs`), so of a failure at start the user sees only the [dialog](#lifecycle). This has not been tried.

## Lifecycle

The order at the start is: `Factory::create`, `configure`, bind of `listen`, init hooks, commands accepted, window. The page never loads before the application is ready. Everything runs on the Tokio runtime of Tauri; do not start your own, and do not call `run` inside one.

- **A failed start**: when a module or an init hook fails, or the port of `listen` is taken, no window opens, `the application could not start: <error>` goes to stderr and to the log, and the exit code is 1. When stderr is not a terminal, as after a click on the icon, a dialog says `<title> could not start.`; the reason is not in it, because it may hold a password or an address. `error_dialog = false` turns the dialog off, for a kiosk or a service that starts the application again. A window or a `setup` of yours that fails makes Tauri panic, without a dialog. On Linux a plugin of Tauri that refuses to start shows none either.
- **The end**: when the last window closes, or your code calls `exit` on the `AppHandle`, no new command is accepted. Running commands get `shutdown_timeout` (10 seconds), with `listen` open HTTP requests get it once more after them, then `on_module_destroy`, `before_application_shutdown` and `on_application_shutdown` run. The event loop goes on meanwhile, so a command or a hook can still ask a window something. Then the process ends with the code given to `exit`, and with 1 when a hook or the HTTP server failed.
- **An end without a question**: Cmd+Q on macOS and logoff can end the loop without asking first. The stop then holds the main thread, and a call that asks a window something, such as a getter of the web view, blocks until the time limit ends the process. Neither has been tried.
- **A limit on hooks**, which the core does not have: the whole stop may take `shutdown_timeout` plus 5 seconds. With `listen` the timeout counts twice, because open HTTP requests are waited for after the commands. Then an error is logged and the process ends with exit code 1.
- **Signals**: SIGINT and SIGTERM close the windows and take the same path, also while the application starts: the start is then given up, no window opens, and the same time limit applies. On Windows, only Ctrl+C is handled.
- **A second start** of the program opens a second window in a process of its own. `tauri-plugin-single-instance`, added with `tauri = ..`, changes that.

## Security

- The pages of the application (its files, or `devUrl` during development) may call **every command**. Anything that runs script in your page may too: keep the CSP, load no script from elsewhere, and do not put text of users into the page as HTML.
- A page from another address may call **none**. Tauri refuses it before pravel sees the call.
- A command has no headers or cookies. Guards decide, from state the application holds.
- Payloads are never logged. An error that is not an `HttpException` reaches the page without its text.
- The template sets the CSP `default-src 'self'; connect-src ipc: http://ipc.localhost`, and a capability with `core:default` for the window `main`. So the script of the page is a file, never inline.
- [`listen`](#listen) opens the HTTP routes to every program on the computer.

### A remote page

To let a page of another address call a command, you write two files. This is a decision to see in review, so there is no option for it in the macro. First the permission, `permissions/cats.toml`, which names commands:

```toml
[[permission]]
identifier = "cats"
commands.allow = ["cats.find"]
```

Then a capability, `capabilities/remote.json`, which names the pages:

```json
{
  "identifier": "remote",
  "windows": ["main"],
  "remote": { "urls": ["https://example.com"] },
  "permissions": ["cats"]
}
```

**As soon as a permission file exists, Tauri asks every page for a permission, the pages of your application too.** Your own page then loses every command that no permission of its capability names. Write a permission for them as well, and add it to `capabilities/default.json`:

```toml
[[permission]]
identifier = "local"
commands.allow = ["cats.find", "cats.create"]
```

```json
{ "identifier": "default", "windows": ["main"], "permissions": ["core:default", "local"] }
```

A command you add later needs its line, or the page is refused.

The tests of the crate check this rule with the permission resolved in the mock runtime of Tauri; it has not been tried with a built application and a real remote page. A remote page that is allowed is as trusted as that server: it gets the commands you named, and nothing checks who it is beyond its address.

## Differences from NestJS

NestJS has no desktop package; these are the differences from NestJS over HTTP and from Electron.

- Handlers return `Result` instead of throwing, and providers live in `Arc`.
- A constructor is written only for other fields or async setup, and is then an explicit `new`; `fn constructor(..);` lists dependencies.
- A custom parameter decorator is a `ParamSource` written as `#[custom(..)]`.
- There is no preload script and no Node.js in the page.
- A call has no request: no headers, cookies, status on success, or `@Res()`.
- A parameter without an attribute is the field of the same name, not the whole payload.
- Events use `:` in their names; commands use `.`.
- Middleware belongs to HTTP and does not run for commands.

## Not supported yet

- Windows and macOS have never been tried. Linux is the only system it ran on.
- Mobile: `mobile(..)` in the macro and `pravel build mobile` say that it is not available.
- The crate is not on crates.io, and `pravel-cli` 0.1.0 does not know `app`.
- Answers as bytes, channels, streams and server-sent events to the page, and the headers of `invoke`.
- Generated TypeScript types, and conversion of `camelCase` names.
- Wrappers for menus, tray, dialogs, updater, splash screen and single instance: use the plugins of Tauri through `tauri = ..`.
