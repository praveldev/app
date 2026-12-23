//! AP-X11: no root module.

use pravel::prelude::*;

/// The root module.
#[module()]
struct AppModule;

/// Has a title only.
#[pravel_app_macros::main(title = "Cats")]
fn main() {}
