//! AP-X9: the context without its attribute.

#![allow(unused_variables)]

use pravel::prelude::*;
use pravel_app::commands;

/// Commands with a mistake.
#[injectable]
struct CatsCommands;

#[commands("cats")]
impl CatsCommands {
    /// Asks for the context.
    #[command("find")]
    async fn find(id: u64, ctx: ExecutionContext) {}
}

/// Never runs.
fn main() {}
