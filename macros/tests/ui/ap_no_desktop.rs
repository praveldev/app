//! `#[pravel_app::main]` without the feature `desktop`: rustc names the feature.

use pravel::prelude::*;

/// The root module.
#[module()]
struct AppModule;

/// Needs the window.
#[pravel_app::main(module = AppModule)]
fn main() {}
