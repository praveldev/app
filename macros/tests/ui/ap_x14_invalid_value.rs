//! AP-X14: sizes, an address and a switch that are not valid.

use pravel::prelude::*;

/// The root module.
#[module()]
struct AppModule;

/// Has a negative width, a height of zero, an address without a port and text for a `bool`.
#[pravel_app_macros::main(
    module = AppModule,
    desktop(width = -1024, height = 0),
    listen = "127.0.0.1",
    error_dialog = "no",
)]
fn main() {}
