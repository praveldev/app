---
name: pravel-app
description: "A desktop window (Tauri 2) for a Pravel (Rust) application, where the page calls handlers with guards and pipes. Use for desktop app, Tauri, Electron, ipcMain, ipcRenderer or `pravel add app`. No mobile."
---

# pravel-app

Tried on Linux only. Windows and macOS never tried. No mobile. Not on crates.io.

## Install

`pravel add app`, today with a CLI built from a checkout of pravel (`pravel-cli` 0.1.0 has no `app`) and `--path <folder of pravel-app>`. `pravel` and `pravel-testing` of the application must come from Git, as `pravel-app` takes them:

```toml
pravel = { git = "https://github.com/praveldev/pravel", version = "=0.2.0" }
```

Linux needs the system packages of Tauri. Installers need `cargo install tauri-cli --version "^2" --locked`.

| Feature | Default | Effect |
|---|---|---|
| `desktop` | yes | Tauri, `DesktopApp`, `#[pravel_app::main]` |

## Minimal example

```rust
use pravel::prelude::*;
use pravel_app::{WindowEmitter, WindowModule, commands};

/// Called by the page. Listed in `controllers`.
#[commands("cats")]
impl CatsCommands {
    fn constructor(window: WindowEmitter);

    /// Answers `invoke("cats.create", { name })` and tells every window.
    #[command("create")]
    pub async fn create(name: String) -> Result<String> {
        self.window.emit("cats:created", &name)?;
        Ok(name)
    }
}

/// The root module.
#[module(imports = [WindowModule], controllers = [CatsCommands])]
pub struct AppModule;
```

`src/main.rs` (needs `tauri.conf.json`, `build.rs`, a capability):

```rust,ignore
#[pravel_app::main(module = AppModule, title = "Cats", desktop(width = 1024, height = 768))]
fn main() {
    tracing_subscriber::fmt().init();
}
```

Page: `await window.__TAURI__.core.invoke("cats.create", { name: "Tom" })`, `await window.__TAURI__.event.listen("cats:created", e => e.payload)`.

## Common tasks

| Task | Code |
|---|---|
| Field, whole payload, other name | `id: u64`, `#[payload] dto: Dto`, `#[payload("ownerId", ParseIntPipe)] owner: i64` |
| Bytes from a `Uint8Array` | `#[custom(command_bytes())] data: Vec<u8>` |
| Calling window | `window: CallerWindow`, `window.label()` |
| Error | `Err(NotFoundException::new("..").into())`; the page gets `{ statusCode, message, error }` |
| Guard | `#[use_guards(G)]`; `ctx.switch_to_custom::<CommandArgs>()?`, `ctx.get_type() == pravel_app::APP` |
| Events | import `WindowModule`, inject `WindowEmitter`, `emit` / `emit_to(label, ..)` |
| HTTP and commands in one class | `#[controller]` with `#[route(command("cats.find"))]` |
| Macro-free | `command("cats.find").params((command_field("id").to::<u64>(),)).handler(Self::find)` |
| Global pipes, plugins | `configure = |app| ..`, `tauri = |builder| ..` |
| Serve HTTP too | `listen = "127.0.0.1:3000"` |
| No dialog when the start fails (kiosk, service) | `error_dialog = false` |
| Run, installers | `pravel start`, `pravel build desktop` |

## Rules that are easy to get wrong

- Names: commands are parts joined by `.`; event names must not contain `.`, use `:`.
- A parameter without an attribute is the payload field of the **same name as written** (`owner_id`, not `ownerId`).
- No headers or cookies: `switch_to_http()` in a command is an error (500). Keep the signed-in user in a provider.
- HTTP routes are not served without `listen`; with it every program on the computer can call them.
- Do not add a `permissions/` file casually: once one exists, **every** page needs a permission for each command, your own too.
- Keep the CSP and the script in a file.
- `app_handle()` and `webview()` exist only with `desktop`: gate the code, or tests without it do not compile.
- Put `println!("cargo:rerun-if-changed=ui");` before `tauri_build::build()` in `build.rs`.

## Testing

Without a window and without system libraries: `cargo test --no-default-features`.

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

    /// Tells every window.
    #[command("create")]
    pub async fn create(name: String) -> Result<String> {
        self.window.emit("cats:created", &name)?;
        Ok(name)
    }
}

/// The application under test.
#[module(imports = [WindowModule], controllers = [CatsCommands])]
pub struct AppModule;

/// Calls a command and reads the event.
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

## Do not

| Habit | Write instead |
|---|---|
| `#[tauri::command]`, `generate_handler!` | `#[commands]`: an `invoke_handler` of yours is replaced |
| `ipcMain.handle`, preload script | `#[command]`; `invoke` in the page |
| `throw new NotFoundException` | `Err(NotFoundException::new(..).into())` |
| Commands class in `providers` only | List it in `controllers` |
| `#[tokio::main]` around the window | `run` uses the runtime of Tauri |

Not supported: mobile, answers as bytes, channels, streams, TypeScript types.
