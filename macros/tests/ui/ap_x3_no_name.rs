//! AP-X3: a command without a name.

#![allow(unused_variables)]

use pravel::prelude::*;
use pravel_app::commands;

/// Commands with a mistake.
#[injectable]
struct CatsCommands;

#[commands("cats")]
impl CatsCommands {
    /// Has no arguments.
    #[command]
    async fn find() {}

    /// Has empty arguments.
    #[command()]
    async fn search() {}
}

/// Never runs.
fn main() {}
