//! AP-X2: one name for two commands of a class.

#![allow(unused_variables)]

use pravel::prelude::*;
use pravel_app::commands;

/// Commands with a mistake.
#[injectable]
struct CatsCommands;

#[commands("cats")]
impl CatsCommands {
    /// Has the name first.
    #[command("find")]
    async fn find() {}

    /// Has it again.
    #[command("find")]
    async fn search() {}
}

/// Never runs.
fn main() {}
