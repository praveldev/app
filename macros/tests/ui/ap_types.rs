//! Types that do not fit: the errors are at the types.

#![allow(unused_variables)]

use pravel::prelude::*;
use pravel_app::commands;
use pravel_app::command_bytes;

/// Commands with a mistake.
#[injectable]
struct CatsCommands;

/// Data without a decoder.
struct Opaque;

#[commands("cats")]
impl CatsCommands {
    /// Reads a field that has no decoder.
    #[command("field")]
    async fn field(data: Opaque) {}

    /// Has another type than its pipe.
    #[command("pipe")]
    async fn pipe(#[payload("id", ParseIntPipe)] id: String) {}

    /// Reads bytes into text.
    #[command("bytes")]
    async fn bytes(#[custom(command_bytes())] data: String) {}

    /// Borrows its data.
    #[command("borrowed")]
    async fn borrowed(name: &str) {}
}

/// Never runs.
fn main() {}
