//! AP-X10: `#[command]` under `#[controller]`, and on a function.

use pravel::prelude::*;
use pravel_app::command;

/// Controller with a command.
#[injectable]
struct Cats;

#[controller("cats")]
impl Cats {
    /// Belongs in a block of commands.
    #[command("find")]
    async fn find(&self) {}
}

/// Belongs to no class.
#[command("search")]
async fn search() {}

/// Never runs.
fn main() {}
