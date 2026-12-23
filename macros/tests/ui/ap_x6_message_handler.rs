//! AP-X6: handlers of a gateway and of a microservice in a block of commands.

#![allow(unused_variables)]

use pravel::prelude::*;
use pravel_app::commands;

/// Commands with a mistake.
#[injectable]
struct CatsCommands;

#[commands("cats")]
impl CatsCommands {
    /// Belongs to a gateway.
    #[subscribe_message("find")]
    async fn over_socket(#[message_body] id: u64) {}

    /// Answers a microservice.
    #[message_pattern("find")]
    async fn message(#[payload] id: u64) {}

    /// Handles an event.
    #[event_pattern("found")]
    async fn event(#[payload] id: u64) {}
}

/// Never runs.
fn main() {}
