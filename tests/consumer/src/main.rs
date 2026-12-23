//! An application in the syntax of the macros. `tests/main_macro.rs` runs it and reads what it prints.

use std::{thread, time::Duration};

use pravel::prelude::*;
use pravel_app::{CallerWindow, WindowEmitter, WindowModule, command_bytes, commands};

/// What the page does with cats.
#[commands("cats")]
impl CatsCommands {
    fn constructor(window: WindowEmitter);

    /// Finds the first cat only.
    #[command("find")]
    async fn find(id: u64) -> Result<String> {
        if id == 1 {
            Ok("Tom".into())
        } else {
            Err(NotFoundException::new("no such cat").into())
        }
    }

    /// Tells every window about the new cat.
    #[command("create")]
    async fn create(name: String) -> Result<()> {
        self.window.emit("cats:created", name)?;
        Ok(())
    }

    /// Counts the bytes.
    #[command("photo")]
    async fn photo(#[custom(command_bytes())] data: Vec<u8>) -> usize {
        data.len()
    }
}

/// What the page tells the test.
#[commands("page")]
impl PageCommands {
    fn constructor(window: WindowEmitter);

    /// Prints what the page saw.
    #[command("say")]
    async fn say(text: String) {
        println!("page: {text}");
    }

    /// Describes the window that called. Fails when it is gone.
    #[command("window")]
    async fn window(caller: CallerWindow) -> Result<String> {
        let webview = caller.webview();
        let webview = webview.ok_or_else(|| NotFoundException::new("no window"))?;
        let window = webview.window();
        let resizable = window.is_resizable()?;
        Ok(format!(
            "{} `{}` {resizable}",
            caller.label(),
            window.title()?
        ))
    }

    /// Closes the application. Fails when it has no window.
    #[command("close")]
    async fn close() -> Result<()> {
        let handle = self.window.app_handle();
        let handle = handle.ok_or_else(|| NotFoundException::new("no window"))?;
        handle.exit(0);
        Ok(())
    }
}

/// Prints that the application stopped.
#[injectable]
struct Farewell;

#[injectable]
impl OnApplicationShutdown for Farewell {
    /// Runs after the window closed. Never fails.
    async fn on_application_shutdown(&self, _signal: Option<ShutdownSignal>) -> Result<()> {
        println!("hook: shutdown");
        Ok(())
    }
}

/// The root module.
#[module(
    imports = [WindowModule],
    controllers = [CatsCommands, PageCommands],
    providers = [Farewell]
)]
struct AppModule;

/// Changes the builder of Tauri.
fn customize(builder: tauri::Builder<tauri::Wry>) -> tauri::Builder<tauri::Wry> {
    builder.setup(|_| {
        println!("tauri: ran");
        Ok(())
    })
}

/// Runs the application.
#[pravel_app::main(
    module = AppModule,
    title = "Pravel test",
    desktop(width = 360, height = 160.5, resizable = false),
    configure = |_| println!("configure: ran"),
    tauri = customize,
    listen = "127.0.0.1:0",
    // The test reads stderr, so a failing start would open a dialog that nobody closes.
    error_dialog = false,
)]
fn main() {
    println!("body: ran");
    // No window may outlive the test, whatever happens to it.
    thread::spawn(|| {
        thread::sleep(Duration::from_secs(30));
        std::process::exit(3);
    });
}
