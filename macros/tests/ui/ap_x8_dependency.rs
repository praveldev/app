//! AP-X8: a dependency as a parameter.

#![allow(unused_variables)]

use pravel::prelude::*;
use pravel_app::commands;

/// Commands with a mistake.
#[injectable]
struct CatsCommands;

/// A provider.
#[injectable]
struct CatsService;

#[commands("cats")]
impl CatsCommands {
    /// Asks for the provider.
    #[command("find")]
    async fn find(id: u64, cats: Arc<CatsService>) {}
}

/// Never runs.
fn main() {}
