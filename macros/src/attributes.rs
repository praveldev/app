//! Recognising the attributes in a block of commands, and the errors for those of other classes.

use syn::{Attribute, Meta, Path, Token, punctuated::Punctuated};

use crate::errors::Errors;

/// What an attribute in a block of commands is for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `#[command]`.
    Command,
    /// `#[route]`, a handler that an expression starts.
    Built,
    /// `#[payload]`.
    Payload,
    /// `#[context]`, `#[custom]` and `#[request_scoped]`, which `#[controller]` reads.
    Source,
    /// `#[use_guards]` and the like, which `#[controller]` reads.
    Decoration,
    /// `#[get]`, `#[message_pattern]` and the other handlers that are not commands.
    ForeignHandler,
    /// `#[http_code]` and `#[version]`, which only HTTP routes have.
    ForeignDecoration,
    /// `#[body]` and the other sources that a command does not have.
    ForeignSource,
}

impl Kind {
    /// Tells whether the attribute says where a parameter comes from.
    pub fn is_source(self) -> bool {
        matches!(self, Self::Payload | Self::Source | Self::ForeignSource)
    }
}

/// Returns the kind and the name of an attribute, written with or without its crate in front, or `None` for one that
/// is not of pravel.
pub fn read_name(path: &Path) -> Option<(Kind, String)> {
    let name = path.segments.last()?.ident.to_string();
    let first = &path.segments.first()?.ident;
    let is_ours = match path.segments.len() {
        1 => true,
        2 => ["pravel", "pravel_app", "pravel_websockets"]
            .iter()
            .any(|name| first == name),
        _ => false,
    };
    let kind = match name.as_str() {
        "command" => Kind::Command,
        "route" => Kind::Built,
        "payload" => Kind::Payload,
        "context" | "custom" | "request_scoped" => Kind::Source,
        "use_guards" | "use_interceptors" | "use_pipes" | "use_filters" | "set_metadata"
        | "apply" => Kind::Decoration,
        "get" | "post" | "put" | "patch" | "delete" | "all" | "options" | "head" | "sse"
        | "message_pattern" | "event_pattern" | "subscribe_message" | "handle_connection"
        | "handle_disconnect" => Kind::ForeignHandler,
        "http_code" | "version" => Kind::ForeignDecoration,
        "param" | "query" | "body" | "header" | "ctx" | "message_body" | "connected_socket" => {
            Kind::ForeignSource
        }
        _ => return None,
    };
    is_ours.then_some((kind, name))
}

/// Returns the kind and the name of an attribute of a parameter. One that is neither of pravel nor of Rust is a source of
/// the user, such as `#[current_user]`, which `#[controller]` reads.
pub fn read_parameter(path: &Path) -> Option<(Kind, String)> {
    const RUST: [&str; 8] = [
        "allow", "cfg", "cfg_attr", "deny", "doc", "expect", "forbid", "warn",
    ];
    const TOOLS: [&str; 5] = ["clippy", "diagnostic", "miri", "rust_analyzer", "rustfmt"];
    let known = if path.segments.len() == 1 {
        &RUST[..]
    } else {
        &TOOLS[..]
    };
    let first = path.segments.first()?.ident.to_string();
    read_name(path).or_else(|| (!known.contains(&first.as_str())).then_some((Kind::Source, first)))
}

/// Returns the kind and the name of an attribute of pravel. One inside `#[cfg_attr]` is reported, because whether it
/// applies is decided after the macro ran.
pub fn read_attribute(attribute: &Attribute, errors: &mut Errors) -> Option<(Kind, String)> {
    if let Some(name) = read_conditional(&attribute.meta) {
        let message = format!(
            "`#[{name}]` is not supported inside `#[cfg_attr]`. Write the method or the `impl` block twice, each \
             under its own `#[cfg]`"
        );
        errors.push(attribute, message);
    }
    read_name(attribute.path())
}

/// Returns the name of the first attribute of pravel inside a `#[cfg_attr]`, also a nested one.
pub fn read_conditional(meta: &Meta) -> Option<String> {
    if !meta.path().is_ident("cfg_attr") {
        return None;
    }
    let parser = Punctuated::<Meta, Token![,]>::parse_terminated;
    let metas = meta.require_list().ok()?.parse_args_with(parser).ok()?;
    // The first one is the condition.
    metas.iter().skip(1).find_map(|meta| {
        let name = read_name(meta.path()).map(|(_, name)| name);
        name.or_else(|| read_conditional(meta))
    })
}

/// Explains where the attribute `name` belongs, or what to write in its place.
pub fn explain_foreign(name: &str) -> String {
    let (declares, class) = match name {
        "param" | "query" | "body" | "header" | "ctx" | "message_body" | "connected_socket" => {
            return format!(
                "a command has no `#[{name}]`: use `#[payload]` for the whole payload, or a parameter with the name \
                 of the field"
            );
        }
        "http_code" | "version" => {
            return format!("a command has no `#[{name}]`, which is for HTTP routes. Remove it");
        }
        "message_pattern" => ("a message handler", "controller"),
        "event_pattern" => ("an event handler", "controller"),
        "subscribe_message" => ("a WebSocket message", "gateway"),
        "handle_connection" | "handle_disconnect" => ("a WebSocket hook", "gateway"),
        _ => ("an HTTP route", "controller"),
    };
    format!(
        "`#[{name}]` declares {declares}, and `#[commands]` has only commands: put it into a `#[{class}]`"
    )
}
