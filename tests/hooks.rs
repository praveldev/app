//! HK7: a lifecycle hook in a `#[commands]` block runs, with the dependencies of the class.

use std::cell::RefCell;

use pravel::prelude::*;
use pravel_app::{RunningApp, WindowEmitter, WindowModule, commands};
use serde_json::json;

thread_local! {
    /// What ran, in order.
    static JOURNAL: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
}

/// Records what ran.
fn note(text: &'static str) {
    JOURNAL.with_borrow_mut(|journal| journal.push(text));
}

/// Commands with two hooks.
#[commands("cats")]
impl Cats {
    fn constructor(window: WindowEmitter);

    /// Runs before the first command.
    async fn on_module_init() -> Result<()> {
        let _ = &self.window;
        note("init");
        Ok(())
    }

    /// Runs after the last one.
    async fn on_module_destroy() -> Result<()> {
        note("destroy");
        Ok(())
    }

    /// Returns a name.
    #[command("find")]
    async fn find() -> &'static str {
        note("command");
        "Tom"
    }
}

/// Root module.
#[module(imports = [WindowModule], controllers = [Cats])]
struct AppModule;

/// The hooks run around the commands, once each.
#[tokio::test]
async fn hooks_of_commands() {
    let app = Factory::create::<AppModule>().await.unwrap();
    let app = RunningApp::start(app).await.unwrap();
    let answer = app.client().invoke("cats.find", json!({})).await;
    assert_eq!(answer, Ok(json!("Tom")));
    app.stop().await.unwrap();
    assert_eq!(JOURNAL.take(), ["init", "command", "destroy"]);
}
