//! AP-X5: HTTP routes in a block of commands.

#![allow(unused_variables)]

use pravel::prelude::*;
use pravel_app::commands;

/// Commands with a mistake.
#[injectable]
struct CatsCommands;

#[commands("cats")]
impl CatsCommands {
    /// Is a route; its parameter needs no error of its own.
    #[get(":id")]
    async fn find(#[param("id")] id: u64) {}

    /// Is a command and a route.
    #[command("create")]
    #[pravel::post]
    async fn create() {}
}

/// Never runs.
fn main() {}
