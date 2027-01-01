//! `#[commands]`: rewrites the attributes of an `impl` block for `#[controller]`.

use proc_macro2::{Span, TokenStream};
use quote::{ToTokens, quote, quote_spanned};
use syn::{
    Attribute, FnArg, ImplItem, ImplItemFn, Item, ItemImpl, LitStr, Meta, parse_quote_spanned,
    spanned::Spanned,
};

use crate::{
    attributes::{
        Kind, explain_foreign, read_attribute, read_conditional, read_name, read_parameter,
    },
    errors::{Errors, at},
    name::{self, join},
    parameters::{self, shown},
};

/// The lifecycle hooks, which pravel calls itself. `#[controller]` reads them.
const LIFECYCLE: [&str; 5] = [
    "on_module_init",
    "on_application_bootstrap",
    "on_module_destroy",
    "before_application_shutdown",
    "on_application_shutdown",
];

/// Largest number of parameters, the size of the tuples `pravel-core` supports.
const MAX_PARAMS: usize = 8;

/// A command of the block that was read already.
struct Known {
    /// The name with the prefix.
    name: String,
    /// The method, `CatsCommands::find`.
    method: String,
}

/// The commands of one block.
struct Block {
    /// The type of the block, as it is written.
    class: String,
    prefix: Option<LitStr>,
    known: Vec<Known>,
}

/// Expands `#[commands]`.
pub fn expand(arguments: TokenStream, item: TokenStream) -> TokenStream {
    let mut errors = Errors::default();
    // After a mistake in the prefix, the commands are checked without one.
    let prefix = name::read_name(arguments, &mut errors).unwrap_or_default();
    let output = match syn::parse2::<Item>(item.clone()) {
        Ok(Item::Impl(mut block)) if block.trait_.is_none() => {
            rewrite_block(&mut block, prefix, &mut errors);
            quote!(#[::pravel::controller("")] #block)
        }
        Ok(other) => {
            let place = match &other {
                Item::Impl(block) => {
                    let path = block.trait_.as_ref().map(|(_, path, _)| path);
                    path.to_token_stream()
                }
                Item::Struct(class) => class.ident.to_token_stream(),
                other => other.to_token_stream(),
            };
            let message = "`#[commands]` goes on the `impl X` block that contains the commands";
            errors.push(place, message);
            item
        }
        Err(error) => {
            errors.0.push(error);
            item
        }
    };
    let errors = errors.to_compile_errors();
    quote!(#output #errors)
}

/// Returns the item unchanged, with the error for a `#[command]` that no `#[commands]` read.
pub fn misplaced(item: TokenStream) -> TokenStream {
    let message = "`#[command]` works only in an `impl` block with `#[commands]`";
    let error = syn::Error::new(Span::call_site(), message).to_compile_error();
    quote!(#item #error)
}

/// Rewrites the attributes of the methods, and checks those of the block, which `#[controller]` reads.
fn rewrite_block(block: &mut ItemImpl, prefix: Option<LitStr>, errors: &mut Errors) {
    block.attrs.retain(|attribute| {
        let path = attribute.path();
        let last = path.segments.last().map(|last| last.ident.to_string());
        let message = match (read_name(path), last.as_deref()) {
            (Some((Kind::Decoration, _)), _) => return true,
            (Some((Kind::ForeignHandler | Kind::ForeignDecoration, name)), _) => {
                explain_foreign(&name)
            }
            (Some((kind, name)), _) => {
                let place = if kind.is_source() {
                    "parameter"
                } else {
                    "method"
                };
                format!("`#[{name}]` belongs on a {place}, not on the block")
            }
            (None, Some("controller")) => {
                "`#[commands]` already makes the class a controller. Remove `#[controller]`"
                    .to_owned()
            }
            _ => return true,
        };
        errors.push(attribute, message);
        false
    });
    let class = block.self_ty.to_token_stream().to_string();
    let mut commands = Block {
        class: class.replace(' ', ""),
        prefix,
        known: Vec::new(),
    };
    for item in &mut block.items {
        if let ImplItem::Fn(method) = item {
            let mut own = Errors::default();
            rewrite_method(method, &mut commands, &mut own);
            if !own.0.is_empty() {
                // `#[controller]` must not report the rest of the same mistake.
                strip(method);
                errors.0.append(&mut own.0);
            }
        }
    }
}

/// Rewrites the attributes of a method and its parameters. A method without any is left alone.
fn rewrite_method(method: &mut ImplItemFn, commands: &mut Block, errors: &mut Errors) {
    let mut is_handler = false;
    let is_lifecycle = LIFECYCLE.iter().any(|name| method.sig.ident == name);
    // Attributes that need a command, reported when there is none.
    let mut waiting = Vec::new();
    let is_conditional = method.attrs.iter().any(|one| one.path().is_ident("cfg"));
    for attribute in &mut method.attrs {
        let Some((kind, name)) = read_attribute(attribute, errors) else {
            continue;
        };
        match kind {
            Kind::ForeignHandler => {
                errors.0.clear();
                errors.push(&*attribute, explain_foreign(&name));
                // The rest of the method belongs to that handler.
                return;
            }
            Kind::ForeignDecoration => errors.push(&*attribute, explain_foreign(&name)),
            Kind::Decoration => waiting.push(attribute.clone()),
            Kind::Payload | Kind::Source | Kind::ForeignSource => {
                let message = format!("`#[{name}]` belongs on a parameter of the method");
                errors.push(&*attribute, message);
            }
            Kind::Command | Kind::Built if method.sig.ident == "new" => {
                let message = format!(
                    "`new` is the constructor and cannot be a command. Remove `#[{name}]`, or rename the method"
                );
                errors.push(&*attribute, message);
            }
            Kind::Command | Kind::Built if is_lifecycle => {
                let hook = &method.sig.ident;
                let message = format!(
                    "`{hook}` is a lifecycle hook, which pravel calls itself. Remove `#[{name}]`, or rename the method"
                );
                errors.push(&*attribute, message);
            }
            Kind::Command | Kind::Built if is_handler => errors.push(
                &*attribute,
                "a method is one command. Remove this attribute, or add another method",
            ),
            Kind::Built => is_handler = true,
            Kind::Command => {
                is_handler = true;
                let method = format!("{}::{}", commands.class, method.sig.ident);
                rewrite_command(attribute, method, is_conditional, commands, errors);
            }
        }
    }
    let mut count = 0;
    for argument in &mut method.sig.inputs {
        match argument {
            FnArg::Receiver(receiver) => {
                for attribute in &receiver.attrs {
                    if let Some((_, name)) = read_attribute(attribute, errors) {
                        let message = format!(
                            "`#[{name}]` cannot be on `self`. Move it to another parameter"
                        );
                        errors.push(attribute, message);
                    }
                }
            }
            FnArg::Typed(parameter) if is_handler => {
                count += 1;
                if count == MAX_PARAMS + 1 {
                    let message = format!(
                        "a command takes at most {MAX_PARAMS} parameters. Group `{}` and others in one struct with \
                         `#[payload]`",
                        shown(parameter)
                    );
                    errors.push(&*parameter, message);
                }
                parameters::rewrite(parameter, errors);
            }
            FnArg::Typed(parameter) => waiting.extend(
                parameter
                    .attrs
                    .iter()
                    .filter(|attribute| read_attribute(attribute, errors).is_some())
                    .cloned(),
            ),
        }
    }
    // `#[controller]` reports what a lifecycle hook cannot have.
    if !is_handler && !is_lifecycle && errors.0.is_empty() {
        let name = &method.sig.ident;
        let message = format!("`{name}` is not a command. Add `#[command(\"{name}\")]`");
        for attribute in waiting {
            errors.push(attribute, &message);
        }
    }
}

/// Replaces `#[command("find")]` with `#[route(command("cats.find"))]`, and reports a name that the block has already.
///
/// `method` is the path of the method. When it has a `#[cfg]`, another method may have the same name: at most one of
/// them may exist, which only the start of the application can tell.
fn rewrite_command(
    attribute: &mut Attribute,
    method: String,
    is_conditional: bool,
    commands: &mut Block,
    errors: &mut Errors,
) {
    let arguments = match &attribute.meta {
        Meta::List(list) => list.tokens.clone(),
        Meta::Path(_) | Meta::NameValue(_) => TokenStream::new(),
    };
    let name = match name::read_name(arguments, errors) {
        Ok(Some(name)) => join(commands.prefix.as_ref(), &name),
        Ok(None) => {
            errors.push(attribute, "a command needs a name: `#[command(\"find\")]`");
            return;
        }
        Err(()) => return,
    };
    let full = name.value();
    if !is_conditional {
        if let Some(known) = commands.known.iter().find(|known| known.name == full) {
            let message = format!(
                "the command `{full}` exists already, in `{}`: give one of them another name",
                known.method
            );
            errors.push(&name, message);
            return;
        }
        commands.known.push(Known { name: full, method });
    }
    let span = at(attribute.span());
    let start = quote_spanned!(span=> ::pravel_app::command(#name));
    *attribute = parse_quote_spanned!(span=> #[route(#start)]);
}

/// Removes every attribute of pravel from a method and its parameters.
fn strip(method: &mut ImplItemFn) {
    let is_foreign = |attribute: &Attribute| {
        read_name(attribute.path()).is_none() && read_conditional(&attribute.meta).is_none()
    };
    method.attrs.retain(is_foreign);
    for argument in &mut method.sig.inputs {
        match argument {
            FnArg::Receiver(receiver) => receiver.attrs.retain(is_foreign),
            FnArg::Typed(parameter) => parameter.attrs.retain(|attribute| {
                is_foreign(attribute) && read_parameter(attribute.path()).is_none()
            }),
        }
    }
}
