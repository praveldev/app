//! AP-X14: sizes and an address that are not valid.

use pravel::prelude::*;

/// The root module.
#[module()]
struct AppModule;

/// Has a negative width, a height of zero and an address without a port.
#[pravel_app_macros::main(
    module = AppModule,
    desktop(width = -1024, height = 0),
    listen = "127.0.0.1",
)]
fn main() {}
