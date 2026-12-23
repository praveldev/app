# Pravel App

[![CI](https://github.com/praveldev/app/actions/workflows/ci.yml/badge.svg)](https://github.com/praveldev/app/actions/workflows/ci.yml)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)
[![Rust 1.100+](https://img.shields.io/badge/rust-1.100%2B-orange.svg)](Cargo.toml)

> **Status: in development and not ready for production.** `pravel-app` is an extension of [Pravel](https://github.com/praveldev/pravel), a Rust framework with the structure of NestJS. Its API may change before 1.0.

`pravel-app` runs a pravel application in a desktop window, on [Tauri 2](https://v2.tauri.app). A call of the page is a handler like any other: guards, interceptors, pipes and filters run for it. NestJS has no counterpart; there you would put the application into Electron and write the bridge by hand.

**State:** tried on Linux only. Windows and macOS have never been tried, mobile is not available, and the crate is not on crates.io. [GUIDE.md](GUIDE.md) is the full documentation.

## Install

In a project made with `pravel new`, the command is:

```bash
pravel add app
```

It adds the dependencies and writes `build.rs`, `tauri.conf.json`, a capability, icons, a page in `ui/`, a first command and `src/main.rs`. It overwrites no file of yours.

**Today this needs two things**, because neither the crate nor a CLI that knows `app` is published:

- a `pravel` command built from a checkout of pravel that has it (`cargo install --locked --path <checkout>/crates/cli`); `pravel-cli` 0.1.0 from crates.io does not,
- a folder with this repository, given with `--path`: `pravel add app --path ../app`.

This crate takes pravel from Git, so the application must take `pravel` and `pravel-testing` from the same source. Before `add`, write them in `Cargo.toml` as:

```toml
[dependencies]
pravel = { git = "https://github.com/praveldev/pravel", version = "=0.1.0" }

[dev-dependencies]
pravel-testing = { git = "https://github.com/praveldev/pravel", version = "=0.1.0" }
```

You need Rust 1.100 or newer and, on Linux, the [system packages of Tauri](https://v2.tauri.app/start/prerequisites/). Then `pravel start` opens the window.

## A command

Electron, next to a NestJS application:

```ts
// main.ts
const app = await NestFactory.createApplicationContext(AppModule);
ipcMain.handle('cats.find', (_event, { id }) => app.get(CatsService).find(id));
await new BrowserWindow({ title: 'Cats' }).loadFile('ui/index.html');

// the page, through a preload script
await ipcRenderer.invoke('cats.find', { id: 1 });
```

pravel. A class with commands is a controller, and is listed in `controllers`:

```rust
use pravel::prelude::*;
use pravel_app::commands;

/// Called by the page.
#[commands("cats")]
impl CatsCommands {
    /// Answers `invoke("cats.find", { id })`.
    #[command("find")]
    pub async fn find(id: u64) -> Result<String> {
        if id != 1 {
            return Err(NotFoundException::new("no such cat").into());
        }
        Ok("Tom".into())
    }
}

/// The root module.
#[module(controllers = [CatsCommands])]
pub struct AppModule;
```

`src/main.rs` opens the window. This block needs the files of a Tauri application next to it, so it is not run as a test here:

```rust,ignore
#[pravel_app::main(module = AppModule, title = "Cats", desktop(width = 1024, height = 768))]
fn main() {
    tracing_subscriber::fmt().init();
}
```

The page, `ui/app.js`:

```javascript
const { invoke } = window.__TAURI__.core;
await invoke("cats.find", { id: 1 });                       // "Tom"
await invoke("cats.find", { id: 9 }).catch(e => e.message); // "no such cat"
```

The same command without `#[commands]`:

```rust
use pravel::prelude::*;
use pravel_app::{command, command_field};

/// Called by the page.
pub struct CatsCommands;

impl Injectable for CatsCommands {
    type Dependencies = ();

    /// Creates the class. Never fails.
    async fn inject((): ()) -> Result<Self> {
        Ok(Self)
    }
}

impl Controller for CatsCommands {
    type Injectables = ();

    /// Declares the command.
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
#[module(controllers = [CatsCommands], providers = [CatsCommands])]
pub struct AppModule;
```

In `main`, `#[pravel_app::main]` stands for `DesktopApp::<AppModule>::new(tauri::generate_context!())`, the options and `run()`.

## What it has

| NestJS with Electron | pravel |
|---|---|
| `ipcMain.handle('cats.find', ..)` | `#[commands("cats")]` and `#[command("find")]`, or `command("cats.find")` |
| The arguments of `invoke` | A parameter per field, `#[payload]` for the whole payload |
| A `Uint8Array` argument | `#[custom(command_bytes())] data: Vec<u8>` |
| Guards, pipes and interceptors, wired by hand | The pipeline of a route: `#[use_guards]`, pipes, interceptors, filters, `APP_*` |
| A rejected promise | The body pravel sends over HTTP: `{ statusCode, message, error? }` |
| `event.sender` | A parameter of type `CallerWindow` |
| `webContents.send(..)` | `WindowEmitter::emit` and `emit_to`, from `WindowModule` |
| `new BrowserWindow({ .. })` | `title`, `desktop(width, height, resizable)` |
| Plugins, menus, tray | `tauri = ..`, the builder of Tauri |
| `app.listen(..)` next to the window | `listen = "127.0.0.1:3000"` |
| Testing without Electron | `RunningApp` and `CommandClient`, without the feature `desktop` |
| Building installers | `pravel build desktop` |

## Security

The pages of the application may call every command. A page from another address may call none: Tauri refuses it. Payloads are never logged. A command has no headers or cookies. Read [Security](GUIDE.md#security) before you allow a remote page or give `listen` an address.

## Limits

- Tried on Linux only. Windows and macOS have never been tried.
- No mobile.
- Not on crates.io.
- A command answers with JSON: no channels, streams or answers as bytes, and the headers of `invoke` are not read.
- No TypeScript types are generated.
- When the application cannot start, a dialog says only that; the reason goes to stderr and to the log. From a terminal no dialog appears.

The full list is in [the guide](GUIDE.md#not-supported-yet).

## For AI assistants

[skills/pravel-app](skills/pravel-app/SKILL.md) is an agent skill: one file with what an assistant needs to use this crate. Copy the folder to `.claude/skills/` of your project, or to the place where your tool looks for skills. Its Rust blocks compile on their own. [AGENTS.md](AGENTS.md) is for assistants that work on this repository.

## Contributing

Issues and pull requests are welcome: see [CONTRIBUTING.md](CONTRIBUTING.md) and the [code of conduct](CODE_OF_CONDUCT.md). Report a vulnerability in private, as [SECURITY.md](SECURITY.md) describes. What changed is in the [changelog](CHANGELOG.md).

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in `pravel-app` by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
