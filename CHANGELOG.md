# Changelog

`pravel-app` follows [Semantic Versioning](https://semver.org). Before 1.0, a new minor version may break code, and its entry says what to write instead.

## 0.2.0

- For [pravel](https://github.com/praveldev/pravel) 0.2.0. Nothing else has changed for users.

## 0.1.0

The first version, for [pravel](https://github.com/praveldev/pravel) 0.1.0. It is not on crates.io. It has been tried on Linux only.

- Commands: `#[commands]` and `#[command]`, or `command(..)`. A page calls them with `invoke`, and guards, interceptors, pipes and filters run as for a route. The promise rejects with the body pravel would send over HTTP.
- Arguments: fields of the payload, `#[payload]`, bytes with `command_bytes`, the calling `CallerWindow`, and `CommandArgs` for guards, interceptors and filters.
- Events to the page: `WindowModule` and `WindowEmitter`, with a recording emitter for tests.
- A window on Tauri 2: `#[pravel_app::main]` and `DesktopApp`, with `configure`, the `tauri` escape hatch and `listen` for the HTTP routes.
- A dialog when an application that was not started from a terminal cannot start; `error_dialog = false` turns it off.
- Tests without a window: `RunningApp` and `CommandClient`, without the feature `desktop`.
- `pravel add app` and `pravel build desktop`, in a `pravel-cli` newer than 0.1.0.
