//! Collecting errors, and the spans of generated code.

use proc_macro2::{Span, TokenStream};
use quote::{ToTokens, quote};

/// The errors of one macro call, reported together.
#[derive(Default)]
pub struct Errors(pub Vec<syn::Error>);

impl Errors {
    /// Records an error that points at `tokens`.
    pub fn push(&mut self, tokens: impl ToTokens, message: impl std::fmt::Display) {
        self.0.push(syn::Error::new_spanned(tokens, message));
    }

    /// Returns one `compile_error!` for each error, or nothing.
    pub fn to_compile_errors(&self) -> TokenStream {
        let errors = self.0.iter().map(syn::Error::to_compile_error);
        quote!(#(#errors)*)
    }
}

/// Returns the span for generated tokens that stand for the user's tokens at `span`: errors are shown there, but the
/// names stay the macro's.
pub fn at(span: Span) -> Span {
    Span::mixed_site().located_at(span)
}
