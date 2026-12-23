//! Reading the names of commands, and joining them to the prefix.

use proc_macro2::TokenStream;
use syn::{Expr, ExprLit, Lit, LitStr, Token, parse::Parser, punctuated::Punctuated};

use crate::errors::Errors;

/// Reads the only argument of `#[commands]` or `#[command]`, a valid name. Returns `None` when there is none, and fails
/// after reporting another one.
pub fn read_name(arguments: TokenStream, errors: &mut Errors) -> Result<Option<LitStr>, ()> {
    let list = Punctuated::<Expr, Token![,]>::parse_terminated.parse2(arguments);
    let list = list.map_err(|error| errors.0.push(error))?;
    let mut list = list.into_iter();
    let Some(first) = list.next() else {
        return Ok(None);
    };
    if let Some(second) = list.next() {
        errors.push(second, "only the name goes here. Remove this argument");
        return Err(());
    }
    let Some(name) = literal(&first) else {
        errors.push(
            first,
            "the name must be a string literal, because it is joined to the prefix at compile time",
        );
        return Err(());
    };
    if !is_valid(&name.value()) {
        let message = format!(
            "the command name `{}` is not valid: use ASCII letters, digits, `_` and `-`, in parts joined by `.`",
            name.value()
        );
        errors.push(name, message);
        return Err(());
    }
    Ok(Some(name))
}

/// Returns the string literal that an expression is, also one that another macro passed on.
pub fn literal(value: &Expr) -> Option<LitStr> {
    match value {
        Expr::Group(group) => literal(&group.expr),
        Expr::Lit(ExprLit {
            lit: Lit::Str(text),
            ..
        }) => Some(text.clone()),
        _ => None,
    }
}

/// Returns `prefix.name`, or `name` without a prefix, at the place of `name`.
pub fn join(prefix: Option<&LitStr>, name: &LitStr) -> LitStr {
    match prefix {
        Some(prefix) => {
            let full = format!("{}.{}", prefix.value(), name.value());
            LitStr::new(&full, name.span())
        }
        None => name.clone(),
    }
}

/// Says whether `name` consists of parts joined by `.`, each of ASCII letters, digits, `_` and `-`. The library checks
/// names written by hand in the same way when the application starts.
fn is_valid(name: &str) -> bool {
    let is_allowed = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-';
    name.split('.')
        .all(|part| !part.is_empty() && part.bytes().all(is_allowed))
}
