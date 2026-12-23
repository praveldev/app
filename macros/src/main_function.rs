//! `#[pravel_app::main]`: writes the builder calls of a desktop application.

use std::net::SocketAddr;

use proc_macro2::{Ident, Literal, Span, TokenStream};
use quote::{ToTokens, quote, quote_spanned};
use syn::{
    Expr, ExprLit, ItemFn, Lit, ReturnType, Token, Type,
    ext::IdentExt,
    parenthesized,
    parse::{Parse, ParseStream},
    parse_quote,
    punctuated::Punctuated,
    spanned::Spanned,
};

use crate::{
    errors::{Errors, at},
    name::literal,
};

/// What stands after the name of an option.
enum Value {
    /// Nothing.
    None,
    /// `= Type`, for `module`.
    Type(Box<Type>),
    /// `= expression`.
    Expr(Box<Expr>),
    /// `(..)`, the options of one target.
    Group(TokenStream),
}

/// An option as it is written.
struct Argument {
    name: Ident,
    value: Value,
}

impl Parse for Argument {
    /// Reads a name and its value. Fails when the value is not Rust.
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let name = input.call(Ident::parse_any)?;
        let value = if input.parse::<Option<Token![=]>>()?.is_some() {
            if name == "module" {
                Value::Type(input.parse()?)
            } else {
                Value::Expr(input.parse()?)
            }
        } else if input.peek(syn::token::Paren) {
            let content;
            parenthesized!(content in input);
            Value::Group(content.parse()?)
        } else {
            Value::None
        };
        Ok(Self { name, value })
    }
}

/// The options of an application, each as the argument of its builder call.
#[derive(Default)]
struct Options {
    module: Option<Box<Type>>,
    /// Name and argument of the calls, in the order of the options.
    calls: Vec<(Ident, TokenStream)>,
}

/// Expands `#[pravel_app::main]`: the body moves into a function of its own, which runs before the application.
pub fn expand(arguments: TokenStream, item: TokenStream) -> TokenStream {
    let mut errors = Errors::default();
    let options = read_options(arguments, &mut errors);
    let Ok(mut function) = syn::parse2::<ItemFn>(item.clone()) else {
        errors.push(&item, WRONG_FUNCTION);
        let errors = errors.to_compile_errors();
        return quote!(#item #errors);
    };
    if function.sig.ident != "main" {
        errors.push(&function.sig.ident, WRONG_FUNCTION);
        // Its callers still find it.
        let errors = errors.to_compile_errors();
        return quote!(#item #errors);
    }
    if let Some(place) = find_mistake(&function) {
        errors.push(place, WRONG_FUNCTION);
        // `main` is still there, and nothing else is reported for it.
        function.sig = parse_quote!(fn main());
        function.block = parse_quote!({});
    }
    let (true, Some(module)) = (errors.0.is_empty(), options.module) else {
        let errors = errors.to_compile_errors();
        return quote!(#function #errors);
    };
    let body = &function.block;
    let calls = options.calls.iter().map(|(name, value)| {
        let span = at(name.span());
        let name = Ident::new(&name.to_string(), span);
        quote_spanned!(span=> .#name(#value))
    });
    // A type that is not a module is an error at the type.
    let start = quote_spanned! {at(module.span())=>
        ::pravel_app::DesktopApp::<#module>::new
    };
    let run = quote_spanned! {at(Span::call_site())=> {
        /// Runs what stands in `main`, before anything of the framework.
        fn __pravel_main() #body
        __pravel_main();
        #start(::tauri::generate_context!()) #(#calls)* .run()
    }};
    function.block = parse_quote!(#run);
    function.sig.output = parse_quote!(-> ::std::process::ExitCode);
    function.to_token_stream()
}

/// The error for anything but `fn main()`.
const WRONG_FUNCTION: &str =
    "`#[pravel_app::main]` belongs on `fn main()` without parameters, `async` or a return type";

/// Returns the first part of the signature that `main` must not have.
fn find_mistake(function: &ItemFn) -> Option<TokenStream> {
    let signature = &function.sig;
    let generics = &signature.generics;
    if let Some(asyncness) = &signature.asyncness {
        return Some(asyncness.to_token_stream());
    }
    if !generics.params.is_empty() {
        return Some(generics.to_token_stream());
    }
    if !signature.inputs.is_empty() {
        return Some(signature.inputs.to_token_stream());
    }
    match &signature.output {
        ReturnType::Default => None,
        ReturnType::Type(..) => Some(signature.output.to_token_stream()),
    }
}

/// Reads the options at the top of the attribute, and reports each mistake.
fn read_options(arguments: TokenStream, errors: &mut Errors) -> Options {
    let mut options = Options::default();
    let mut has_module = false;
    let mut seen = Vec::new();
    for Argument { name, value } in read_list(arguments, errors) {
        if is_repeated(&name, &mut seen, errors) {
            continue;
        }
        match (name.to_string().as_str(), value) {
            ("module", value) => {
                has_module = true;
                match value {
                    Value::Type(module) => options.module = Some(module),
                    _ => errors.push(name, "write `module = AppModule`"),
                }
            }
            ("title", value) => match expression(&value).and_then(literal) {
                Some(title) => options.calls.push((name, title.to_token_stream())),
                None => {
                    let message = "the title must be a string literal: `title = \"Cats\"`";
                    errors.push(place(&name, &value), message);
                }
            },
            ("desktop", Value::Group(group)) => read_desktop(group, &mut options, errors),
            ("desktop", _) => {
                errors.push(name, "write `desktop(width = 1024, height = 768)`");
            }
            ("configure" | "tauri", Value::Expr(change)) => {
                options.calls.push((name, change.to_token_stream()));
            }
            ("configure" | "tauri", _) => {
                let message =
                    format!("`{name}` needs a function or a closure: `{name} = |it| ..`");
                errors.push(name, message);
            }
            ("listen", value) => match expression(&value).and_then(read_address) {
                Some(address) => options.calls.push((name, address)),
                None => errors.push(
                    place(&name, &value),
                    "expected an address with a port, for example \"127.0.0.1:3000\"",
                ),
            },
            ("error_dialog", value) => match expression(&value).and_then(read_bool) {
                Some(shown) => options.calls.push((name, shown)),
                None => errors.push(
                    place(&name, &value),
                    "`error_dialog` must be `true` or `false`",
                ),
            },
            ("mobile", _) => errors.push(
                name,
                "the target `mobile` is not available yet; this version of pravel-app builds `desktop` only",
            ),
            (option @ ("width" | "height" | "resizable"), value) => {
                let example = match (expression(&value), option) {
                    (Some(value), _) => value.to_token_stream().to_string(),
                    (None, "width") => "1024".to_owned(),
                    (None, "height") => "768".to_owned(),
                    (None, _) => "false".to_owned(),
                };
                let message = format!(
                    "write it in the group of its target: `desktop({option} = {example})`"
                );
                errors.push(name, message);
            }
            _ => {
                let message = format!(
                    "unknown option `{name}`: expected `module`, `title`, `desktop(..)`, `configure`, `tauri`, \
                     `listen` or `error_dialog`"
                );
                errors.push(name, message);
            }
        }
    }
    // After another mistake it may be there, behind what could not be read.
    if !has_module && errors.0.is_empty() {
        errors.0.push(syn::Error::new(
            Span::call_site(),
            "name the root module: `#[pravel_app::main(module = AppModule)]`",
        ));
    }
    options
}

/// Reads the options in `desktop(..)`, and reports each mistake.
fn read_desktop(group: TokenStream, options: &mut Options, errors: &mut Errors) {
    let mut seen = Vec::new();
    for Argument { name, value } in read_list(group, errors) {
        if is_repeated(&name, &mut seen, errors) {
            continue;
        }
        let argument = match name.to_string().as_str() {
            "width" | "height" => expression(&value)
                .and_then(read_size)
                .ok_or_else(|| format!("the {name} must be a positive number")),
            "resizable" => expression(&value)
                .and_then(read_bool)
                .ok_or_else(|| "`resizable` must be `true` or `false`".to_owned()),
            _ => {
                let message =
                    format!("unknown option `{name}`: expected `width`, `height` or `resizable`");
                errors.push(name, message);
                continue;
            }
        };
        match argument {
            Ok(argument) => options.calls.push((name, argument)),
            Err(message) => errors.push(place(&name, &value), message),
        }
    }
}

/// Reads a list of options. Reports one that is not Rust, and then returns none.
fn read_list(arguments: TokenStream, errors: &mut Errors) -> Vec<Argument> {
    let parser = Punctuated::<Argument, Token![,]>::parse_terminated;
    match syn::parse::Parser::parse2(parser, arguments) {
        Ok(list) => list.into_iter().collect(),
        Err(error) => {
            errors.0.push(error);
            Vec::new()
        }
    }
}

/// Notes the name of an option in `seen`. Reports one that was there before, and then returns `true`.
fn is_repeated(name: &Ident, seen: &mut Vec<Ident>, errors: &mut Errors) -> bool {
    if seen.contains(name) {
        errors.push(name, format!("the option `{name}` is given twice"));
        return true;
    }
    seen.push(name.clone());
    false
}

/// Returns the expression after `=`.
fn expression(value: &Value) -> Option<&Expr> {
    match value {
        Value::Expr(value) => Some(value),
        Value::None | Value::Type(_) | Value::Group(_) => None,
    }
}

/// Returns where a wrong value is reported: at the value, or at the name when there is none.
fn place(name: &Ident, value: &Value) -> TokenStream {
    let value = expression(value).map(ToTokens::to_token_stream);
    value.unwrap_or_else(|| name.to_token_stream())
}

/// Returns the literal that an expression is, also one that another macro passed on.
fn read_literal(value: &Expr) -> Option<&Lit> {
    match value {
        Expr::Group(group) => read_literal(&group.expr),
        Expr::Lit(ExprLit { lit, .. }) => Some(lit),
        _ => None,
    }
}

/// Writes a positive number as an `f64`.
fn read_size(value: &Expr) -> Option<TokenStream> {
    let lit = read_literal(value)?;
    let number: f64 = match lit {
        Lit::Int(number) => number.base10_parse().ok()?,
        Lit::Float(number) => number.base10_parse().ok()?,
        _ => return None,
    };
    if !number.is_finite() || number <= 0.0 {
        return None;
    }
    let mut number = Literal::f64_unsuffixed(number);
    number.set_span(lit.span());
    Some(number.to_token_stream())
}

/// Returns `true` or `false`.
fn read_bool(value: &Expr) -> Option<TokenStream> {
    match read_literal(value)? {
        Lit::Bool(value) => Some(value.to_token_stream()),
        _ => None,
    }
}

/// Writes an address with a port as a `SocketAddr`, which cannot fail when the program runs.
fn read_address(value: &Expr) -> Option<TokenStream> {
    let text = literal(value)?;
    let address = text.value().parse::<SocketAddr>().ok()?;
    let port = address.port();
    let span = at(text.span());
    Some(match address {
        SocketAddr::V4(address) => {
            let parts = address.ip().octets();
            quote_spanned!(span=> ::std::net::SocketAddr::from(([#(#parts),*], #port)))
        }
        SocketAddr::V6(address) => {
            let parts = address.ip().segments();
            let (flow, scope) = (address.flowinfo(), address.scope_id());
            quote_spanned! {span=>
                ::std::net::SocketAddr::V6(::std::net::SocketAddrV6::new(
                    ::std::net::Ipv6Addr::from([#(#parts),*]), #port, #flow, #scope
                ))
            }
        }
    })
}
