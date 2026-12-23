//! AP-X1: names that are not parts of letters, digits, `_` and `-`.

#![allow(unused_variables)]

use pravel::prelude::*;
use pravel_app::commands;

/// Commands with a mistake.
#[injectable]
struct CatsCommands;

#[commands("cats")]
impl CatsCommands {
    /// Has a space.
    #[command("a b")]
    async fn space() {}

    /// Looks like a command of a plugin.
    #[command("event|listen")]
    async fn plugin() {}

    /// Ends with a dot.
    #[command("find.")]
    async fn dot() {}

    /// Has no letters.
    #[command("")]
    async fn empty() {}
}

/// Commands with a mistake in the prefix.
#[injectable]
struct DogsCommands;

#[commands("dogs:")]
impl DogsCommands {
    /// Is right.
    #[command("find")]
    async fn find() {}
}

/// Never runs.
fn main() {}
