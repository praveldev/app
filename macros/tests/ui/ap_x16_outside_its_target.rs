//! AP-X16: options of the desktop at the top.

use pravel::prelude::*;

/// The root module.
#[module()]
struct AppModule;

/// Has the size outside the group.
#[pravel_app_macros::main(module = AppModule, width = 1024, height = 768, resizable = false)]
fn main() {}
