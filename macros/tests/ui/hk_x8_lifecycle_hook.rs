//! HK-X8: a lifecycle hook as a command, or with an attribute that needs a request.

use pravel::prelude::*;
use pravel_app::commands;

#[commands("cats")]
impl Cats {
    /// Cannot be a command.
    #[command("init")]
    async fn on_module_init() -> Result<()> {
        Ok(())
    }

    /// Runs without a call, so that nothing asks the guard.
    #[use_guards(Deny)]
    async fn on_application_shutdown() -> Result<()> {
        Ok(())
    }
}

/// A guard.
#[injectable]
pub struct Deny;

fn main() {}
