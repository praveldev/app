# Changelog

`pravel-app` follows [Semantic Versioning](https://semver.org). Before 1.0, a new minor version may break code, and its entry says what to write instead.

## 0.3.0

For [pravel](https://github.com/praveldev/pravel) 0.3.0.

- Lifecycle hooks can be methods of the `#[commands]` block, such as `async fn on_module_init() -> Result<()>`. **A method with one of the five names of a hook now runs by itself.** A command with such a name is an error: rename it.
- The arguments and answers of a command can be declared with `#[interface]`, and `json!` is in the prelude of pravel.

## 0.2.0

The first version, for [pravel](https://github.com/praveldev/pravel) 0.2.0. It has been used on Linux; on macOS only its tests have run, and Windows has never been tried.

- Commands: `#[commands]` and `#[command]`, or `command(..)`. A page calls them with `invoke`, and guards, interceptors, pipes and filters run as for a route. The promise rejects with the body pravel would send over HTTP.
- Arguments: fields of the payload, `#[payload]`, bytes with `command_bytes`, the calling `CallerWindow`, and `CommandArgs` for guards, interceptors and filters.
- Events to the page: `WindowModule` and `WindowEmitter`, with a recording emitter for tests.
- A window on Tauri 2: `#[pravel_app::main]` and `DesktopApp`, with `configure`, the `tauri` escape hatch and `listen` for the HTTP routes.
- A dialog when an application that was not started from a terminal cannot start; `error_dialog = false` turns it off.
- Tests without a window: `RunningApp` and `CommandClient`, without the feature `desktop`.
- `pravel add app` and `pravel build desktop`, in `pravel-cli` 0.2.0.
