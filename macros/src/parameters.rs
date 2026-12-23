//! Finds out where the parameters of a command come from, and writes their sources.

use proc_macro2::Span;
use quote::{ToTokens, quote_spanned};
use syn::{
    Attribute, Expr, LitStr, Meta, Pat, PatType, Token, Type, ext::IdentExt, parse::Parser,
    parse_quote_spanned, punctuated::Punctuated, spanned::Spanned,
};

use crate::{
    attributes::{Kind, explain_foreign, read_attribute, read_parameter},
    errors::{Errors, at},
    name::literal,
};

/// Replaces the source of a parameter of a command with `#[custom(..)]`, or adds the one it needs.
pub fn rewrite(parameter: &mut PatType, errors: &mut Errors) {
    let before = errors.0.len();
    let mut has_source = false;
    for attribute in &mut parameter.attrs {
        // The first one also reports what is inside `#[cfg_attr]`.
        let known = read_attribute(attribute, errors);
        let Some((kind, name)) = known.or_else(|| read_parameter(attribute.path())) else {
            continue;
        };
        if kind.is_source() {
            if has_source {
                let message =
                    "a parameter has one source. Remove this attribute, or add another parameter";
                errors.push(&*attribute, message);
                continue;
            }
            has_source = true;
        }
        match kind {
            Kind::Source => {}
            Kind::Payload => rewrite_payload(attribute, &parameter.ty, errors),
            Kind::ForeignSource | Kind::ForeignHandler | Kind::ForeignDecoration => {
                errors.push(&*attribute, explain_foreign(&name));
            }
            Kind::Command | Kind::Built | Kind::Decoration => {
                let hint = if name == "use_pipes" {
                    ". For a pipe on one parameter, write `#[payload(\"id\", ParseIntPipe)]`"
                } else {
                    ""
                };
                let message = format!("`#[{name}]` belongs on the method{hint}");
                errors.push(&*attribute, message);
            }
        }
    }
    // What was reported may have been meant as the source.
    if !has_source && errors.0.len() == before {
        add_source(parameter, errors);
    }
}

/// Adds the source of a parameter that has none: the calling window, or the field of the same name. Reports a
/// parameter that is neither.
fn add_source(parameter: &mut PatType, errors: &mut Errors) {
    let span = at(parameter.pat.span());
    let source = match type_name(&parameter.ty).as_deref() {
        Some("CallerWindow") => {
            parse_quote_spanned!(span=> #[custom(::pravel_app::caller_window())])
        }
        Some("ExecutionContext") => {
            errors.push(&*parameter, "write `#[context]` before this parameter");
            return;
        }
        Some("Arc") => {
            let message = "a dependency belongs to `fn constructor(..);`, not to a command";
            errors.push(&*parameter, message);
            return;
        }
        _ => {
            let Pat::Ident(name) = &*parameter.pat else {
                let message = "this parameter has no name, so it is not a field of the payload. Give it one, or add \
                               `#[payload]` or `#[payload(\"field\")]`";
                errors.push(&parameter.pat, message);
                return;
            };
            let field = LitStr::new(&name.ident.unraw().to_string(), span);
            read_value(Some(&field), &[], &parameter.ty, span)
        }
    };
    parameter.attrs.push(source);
}

/// Replaces `#[payload]`, `#[payload("field")]` and `#[payload("field", Pipe)]` on a parameter of type `ty`.
fn rewrite_payload(attribute: &mut Attribute, ty: &Type, errors: &mut Errors) {
    let arguments = match &attribute.meta {
        Meta::Path(_) => Vec::new(),
        Meta::List(list) => {
            let parser = Punctuated::<Expr, Token![,]>::parse_terminated;
            match parser.parse2(list.tokens.clone()) {
                Ok(arguments) => arguments.into_iter().collect(),
                Err(error) => {
                    errors.0.push(error);
                    return;
                }
            }
        }
        Meta::NameValue(_) => {
            let message = "write the name of the field in parentheses: `#[payload(\"id\")]`";
            errors.push(attribute, message);
            return;
        }
    };
    let field = arguments.first().and_then(literal);
    let pipes = arguments.get(usize::from(field.is_some())..);
    let pipes = pipes.unwrap_or_default();
    if let (None, Some(word)) = (&field, pipes.first().and_then(bare_word)) {
        let message = format!("the name goes in quotes: `#[payload(\"{word}\")]`");
        errors.push(word, message);
        return;
    }
    *attribute = read_value(field.as_ref(), pipes, ty, at(attribute.span()));
}

/// Returns a lowercase name, which is a field without its quotes rather than a pipe.
fn bare_word(pipe: &Expr) -> Option<&syn::Ident> {
    let Expr::Path(path) = pipe else {
        return None;
    };
    let word = path.path.get_ident()?;
    let is_lowercase = word.to_string().starts_with(char::is_lowercase);
    is_lowercase.then_some(word)
}

/// Writes the source that reads a field, or the whole payload without one. Without pipes it decodes the value into `ty`
/// and validates a type that is `Validate`, as `#[body]` does in a controller.
fn read_value(field: Option<&LitStr>, pipes: &[Expr], ty: &Type, span: Span) -> Attribute {
    let source = match field {
        Some(field) => quote_spanned!(span=> ::pravel_app::command_field(#field)),
        None => quote_spanned!(span=> ::pravel_app::command_payload()),
    };
    if !pipes.is_empty() {
        return parse_quote_spanned!(span=> #[custom(#source #(.pipe(#pipes))*)]);
    }
    // A type that cannot be decoded is an error at the type.
    let decoded = quote_spanned! {at(ty.span())=> {
        let __pravel_source = #source.to::<#ty>();
        (&::pravel::__private::ValidateProbe::of(&__pravel_source)).__pravel_validated(__pravel_source)
    }};
    parse_quote_spanned!(span=> #[custom(#decoded)])
}

/// Writes the name or the pattern of a parameter for a message.
pub fn shown(parameter: &PatType) -> String {
    parameter.pat.to_token_stream().to_string()
}

/// Returns the last name in the path of a type, `Arc` for `std::sync::Arc<T>`. A reference counts as what it borrows:
/// `#[controller]` then explains that parameters are owned.
fn type_name(ty: &Type) -> Option<String> {
    match ty {
        Type::Group(group) => type_name(&group.elem),
        Type::Reference(reference) => type_name(&reference.elem),
        Type::Path(path) => path.path.segments.last().map(|last| last.ident.to_string()),
        _ => None,
    }
}
