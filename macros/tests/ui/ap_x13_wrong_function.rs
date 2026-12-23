//! AP-X13: functions that are not `fn main()`.

use pravel::prelude::*;

/// The root module.
#[module()]
struct AppModule;

/// Is not where the program starts.
#[pravel_app_macros::main(module = AppModule)]
fn start() {}

/// A module for another `main`.
mod parameters {
    /// Takes a parameter.
    #[pravel_app_macros::main(module = super::AppModule)]
    pub fn main(count: u8) {}
}

/// A module for another `main`.
mod output {
    /// Returns something.
    #[pravel_app_macros::main(module = super::AppModule)]
    pub fn main() -> pravel::Result<()> {
        Ok(())
    }
}

/// Is async.
#[pravel_app_macros::main(module = AppModule)]
async fn main() {}
