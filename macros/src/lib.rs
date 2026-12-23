//! `#[commands]`, `#[command]` and `#[pravel_app::main]`: a syntax shell over the builders of `pravel-app`.
//!
//! Use it through `pravel-app`, which re-exports it. The generated code refers to `::pravel_app`, `::pravel` and, for
//! `main`, `::tauri`, so an application depends on them.

mod attributes;
mod commands;
mod errors;
mod main_function;
mod name;
mod parameters;
#[cfg(test)]
mod tests;

use proc_macro::TokenStream;

/// Turns an `impl` block into a class whose methods the page calls, which is listed in `controllers` of its module.
///
/// NestJS has no counterpart; it is what `@Controller()` is for HTTP.
///
/// ```
/// # use pravel::prelude::*;
/// # use pravel_app::{CallerWindow, WindowEmitter, command_bytes};
/// # use pravel_app_macros::commands;
/// # #[derive(serde::Deserialize)]
/// # struct CreateCatDto { name: String }
/// #[commands("cats")]
/// impl CatsCommands {
///     fn constructor(window: WindowEmitter);
///
///     /// Answers `invoke("cats.find", { id: 1 })`.
///     #[command("find")]
///     pub async fn find(id: u64) -> Result<String> {
///         Ok(format!("cat {id}"))
///     }
///
///     /// Answers `invoke("cats.create", { name: "Tom" })`.
///     #[command("create")]
///     pub async fn create(#[payload] dto: CreateCatDto, caller: CallerWindow) -> Result<()> {
///         self.window.emit_to(caller.label(), "cats:created", dto.name)?;
///         Ok(())
///     }
///
///     /// Answers `invoke("cats.photo", new Uint8Array(..))`.
///     #[command("photo")]
///     pub async fn photo(#[custom(command_bytes())] data: Vec<u8>) -> usize {
///         data.len()
///     }
/// }
/// ```
///
/// The name of a command is the prefix and the name of `#[command]`, joined by `.`; `#[commands]` without a prefix
/// leaves only the latter. Both are string literals of ASCII letters, digits, `_`, `-` and `.`.
///
/// The block becomes a `#[controller]`, after these attributes are replaced:
///
/// | Written | Becomes |
/// |---|---|
/// | `#[command("find")]` | `#[route(command("cats.find"))]` |
/// | `id: u64` | `#[custom(command_field("id").to::<u64>())] id: u64` |
/// | `#[payload("ownerId")] owner_id: u64` | `#[custom(command_field("ownerId").to::<u64>())] owner_id: u64` |
/// | `#[payload("id", ParseIntPipe)] id: i64` | `#[custom(command_field("id").pipe(ParseIntPipe))] id: i64` |
/// | `#[payload] dto: Dto` | `#[custom(command_payload().to::<Dto>())] dto: Dto` |
/// | `window: CallerWindow` | `#[custom(caller_window())] window: CallerWindow` |
///
/// A value whose type implements `Validate` is validated too. A pipe of one argument is an expression, so one with
/// dependencies belongs into `#[use_pipes]` on the method. The macro sees names, not types: a `CallerWindow` behind a
/// type alias needs `#[custom(caller_window())]`.
///
/// `fn constructor(..);`, `#[use_guards]`, `#[set_metadata]`, `#[apply]`, `#[context]`, `#[custom]`,
/// `#[request_scoped]` and the like work as in a controller.
#[proc_macro_attribute]
pub fn commands(arguments: TokenStream, item: TokenStream) -> TokenStream {
    commands::expand(arguments.into(), item.into()).into()
}

/// Names a method that the page calls, in an `impl` block with [`macro@commands`] (`ipcMain.handle` of Electron).
///
/// `#[commands]` reads and removes it. Anywhere else it only reports that it is misplaced.
#[proc_macro_attribute]
pub fn command(_arguments: TokenStream, item: TokenStream) -> TokenStream {
    commands::misplaced(item.into()).into()
}

/// Runs an application in a window (`bootstrap()` of `main.ts`, with a `BrowserWindow` of Electron).
///
/// ```ignore
/// #[pravel_app::main(module = AppModule, title = "Cats", desktop(width = 1024, height = 768))]
/// fn main() {
///     tracing_subscriber::fmt().init();
/// }
/// ```
///
/// The body runs first, before anything of the framework. Then follows what could be written by hand:
///
/// ```ignore
/// DesktopApp::<AppModule>::new(tauri::generate_context!())
///     .title("Cats")
///     .width(1024.0)
///     .height(768.0)
///     .run()
/// ```
///
/// | Option | Value |
/// |---|---|
/// | `module` | The root module; required |
/// | `title` | A string literal, the text of the title bar |
/// | `desktop(width, height, resizable)` | Positive numbers and a `bool`; each is optional |
/// | `configure` | A function or closure that changes the `App`, for example with `use_global_pipes` |
/// | `tauri` | A function or closure that changes the builder of Tauri: plugins, menus, `setup` |
/// | `listen` | An address with a port, such as `"127.0.0.1:3000"`, to serve the HTTP routes too |
/// | `error_dialog` | A `bool`: whether a dialog tells the user that the application could not start |
///
/// The package has `tauri` as a dependency of its own, `tauri-build` in its `build.rs`, and a `tauri.conf.json`.
#[proc_macro_attribute]
pub fn main(arguments: TokenStream, item: TokenStream) -> TokenStream {
    main_function::expand(arguments.into(), item.into()).into()
}
