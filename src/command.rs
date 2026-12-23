//! Declaring commands: the handlers that a page calls by name.

use pravel::{ContextType, RouteBuilder, TransportTrigger};

/// The context type of a command: `ContextType::Custom("app")`.
///
/// NestJS has no counterpart; it is what `getType()` would answer for a call of a window.
pub const APP: ContextType = ContextType::Custom("app");

/// What a handler listens to. Found again with `HandlerRegistry::compile::<CommandBinding>`.
pub(crate) struct CommandBinding(pub(crate) &'static str);

/// Starts a handler that the page calls by `name`. Add arguments with `params` and finish with `handler`, as for a
/// route. The name is checked when the application starts.
///
/// The counterpart of `ipcMain.handle(name, ..)` of Electron, inside the pipeline of NestJS: guards,
/// interceptors, pipes and filters run as for a route.
pub fn command(name: &'static str) -> RouteBuilder<(), TransportTrigger> {
    RouteBuilder::for_transport(APP, CommandBinding(name))
}

/// Says whether `name` consists of parts joined by `.`, each of ASCII letters, digits, `_` and `-`.
pub(crate) fn is_valid_name(name: &str) -> bool {
    name.split('.').all(|part| {
        !part.is_empty()
            && part
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// AP-R3: parts of letters, digits, `_` and `-`, joined by `.`.
    #[test]
    fn names_are_parts_joined_by_dots() {
        for name in ["find", "cats.find", "a_b-c.D9.e"] {
            assert!(is_valid_name(name), "{name}");
        }
        for name in ["", ".", "a.", ".a", "a..b", "a b", "plugin:x|y", "a/b", "é"] {
            assert!(!is_valid_name(name), "{name}");
        }
    }
}
