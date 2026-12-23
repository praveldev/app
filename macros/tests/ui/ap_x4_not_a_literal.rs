//! AP-X4: a name and a prefix that are not string literals.

#![allow(unused_variables)]

use pravel::prelude::*;
use pravel_app::commands;

/// Commands with a mistake.
#[injectable]
struct CatsCommands;

/// A name that the macro cannot read.
const FIND: &str = "find";

#[commands("cats")]
impl CatsCommands {
    /// Has a constant.
    #[command(FIND)]
    async fn find() {}

    /// Has no quotes.
    #[command(search)]
    async fn search() {}
}

/// Commands with a mistake in the prefix.
#[injectable]
struct DogsCommands;

#[commands(concat!("do", "gs"))]
impl DogsCommands {
    /// Is right.
    #[command("find")]
    async fn find() {}
}

/// Never runs.
fn main() {}
