//! AP-X7: parts of an HTTP request in a command.

#![allow(unused_variables)]

use pravel::prelude::*;
use pravel_app::commands;

/// Commands with a mistake.
#[injectable]
struct CatsCommands;

#[commands("cats")]
impl CatsCommands {
    /// Reads what a command does not have.
    #[command("find")]
    async fn find(
        #[param("id")] id: u64,
        #[query] page: u64,
        #[body] dto: String,
        #[header("x-role")] role: String,
    ) {
    }
}

/// Never runs.
fn main() {}
