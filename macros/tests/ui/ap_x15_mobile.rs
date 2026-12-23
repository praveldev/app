//! AP-X15: the target that does not exist yet.

use pravel::prelude::*;

/// The root module.
#[module()]
struct AppModule;

/// Asks for a phone.
#[pravel_app_macros::main(module = AppModule, mobile(orientation = "portrait"))]
fn main() {}
