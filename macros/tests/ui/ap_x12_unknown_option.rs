//! AP-X12: options that do not exist or are given twice.

use pravel::prelude::*;

/// The root module.
#[module()]
struct AppModule;

/// Has a misspelled option, one twice, and one that no window has.
#[pravel_app_macros::main(
    module = AppModule,
    titel = "Cats",
    title = "Cats",
    title = "Dogs",
    desktop(width = 1024, depth = 3),
)]
fn main() {}
