//! A function-level context schema shared by Otaru block macros.
#![forbid(unsafe_code)]

mod call;
mod callback;
mod closure;
mod function;
mod key;
mod lifetimes;
mod schema;
mod scoped;
mod visible_locals;

use proc_macro::TokenStream;

/// Append the context keys in `#[context(Key + Set)]` as Rust parameters.
///
/// Apply this to a function, method, or trait method declaration. The body
/// can use any block macro that requests its bindings
/// through `otaru_context::with_current_context!`.
/// In `#[context(Set, lifetimes(Key))]`, the `Key` reference receives a named
/// lifetime derived from its path. Use `lifetimes(Key = 'a)` for an existing lifetime.
/// Use `#[context(support = path::to::context, Key + Set)]` to specify the
/// support path when the default dependency name is unavailable.
/// A DSL can also request visible Rust bindings through
/// `otaru_context::with_visible_locals!`.
/// Use `profile = path` to hold a profiling guard for the function body.
#[proc_macro_attribute]
pub fn context(args: TokenStream, item: TokenStream) -> TokenStream {
    finish(function::start(
        args.into(),
        item.into(),
        syn::parse_quote!(::otaru_context),
    ))
}

/// Implement the context key trait for a marker type.
///
/// Use `#[context_key(Owned<T>)]`, `#[context_key(Shared<T>)]` or
/// `#[context_key(Mutable<T>)]` on a struct or enum. Use `support = path` when the
/// `otaru-context` dependency is available through a different path.
#[proc_macro_attribute]
pub fn context_key(args: TokenStream, item: TokenStream) -> TokenStream {
    finish(key::declare(
        args.into(),
        item.into(),
        syn::parse_quote!(::otaru_context),
    ))
}

#[doc(hidden)]
#[proc_macro_attribute]
pub fn __otaru_context_key_for_facade(args: TokenStream, item: TokenStream) -> TokenStream {
    finish(key::declare(
        args.into(),
        item.into(),
        syn::parse_quote!(::otaru::__context_support),
    ))
}

#[doc(hidden)]
#[proc_macro]
pub fn __otaru_expand_key(input: TokenStream) -> TokenStream {
    finish(key::expand(input.into()))
}

#[doc(hidden)]
#[proc_macro_attribute]
pub fn __otaru_context_for_facade(args: TokenStream, item: TokenStream) -> TokenStream {
    finish(function::start(
        args.into(),
        item.into(),
        syn::parse_quote!(::otaru::__context_support),
    ))
}

#[doc(hidden)]
#[proc_macro]
pub fn __otaru_resume_context(input: TokenStream) -> TokenStream {
    finish(function::resume(input.into()))
}

#[doc(hidden)]
#[proc_macro]
pub fn __otaru_finish_visible_locals(input: TokenStream) -> TokenStream {
    finish(visible_locals::finish(input.into()))
}

#[doc(hidden)]
#[proc_macro]
pub fn __otaru_resolve_local_captures(input: TokenStream) -> TokenStream {
    finish(visible_locals::resolve_captures(input.into()))
}

#[doc(hidden)]
#[proc_macro]
pub fn __otaru_expand_ctx(input: TokenStream) -> TokenStream {
    finish(closure::expand(input.into()))
}

#[doc(hidden)]
#[proc_macro]
pub fn __otaru_resume_ctx(input: TokenStream) -> TokenStream {
    finish(closure::resume(input.into()))
}

#[doc(hidden)]
#[proc_macro]
pub fn __otaru_expand_call(input: TokenStream) -> TokenStream {
    finish(call::expand(input.into()))
}

#[doc(hidden)]
#[proc_macro]
pub fn __otaru_resume_call(input: TokenStream) -> TokenStream {
    finish(call::resume(input.into()))
}

#[doc(hidden)]
#[proc_macro]
pub fn __otaru_expand_ctx_args(input: TokenStream) -> TokenStream {
    finish(callback::expand_args(input.into()))
}

#[doc(hidden)]
#[proc_macro]
pub fn __otaru_resume_ctx_args(input: TokenStream) -> TokenStream {
    finish(callback::resume_args(input.into()))
}

#[doc(hidden)]
#[proc_macro]
pub fn __otaru_expand_ctx_trait(input: TokenStream) -> TokenStream {
    finish(callback::expand_trait(input.into()))
}

#[doc(hidden)]
#[proc_macro]
pub fn __otaru_resume_ctx_trait(input: TokenStream) -> TokenStream {
    finish(callback::resume_trait(input.into()))
}

#[doc(hidden)]
#[proc_macro]
pub fn __otaru_define_context_set(input: TokenStream) -> TokenStream {
    finish(schema::define_set(input.into()))
}

#[doc(hidden)]
#[proc_macro]
pub fn __otaru_read_by_id(input: TokenStream) -> TokenStream {
    finish(schema::read_argument(input.into()))
}

#[doc(hidden)]
#[proc_macro]
pub fn __otaru_contains_key(input: TokenStream) -> TokenStream {
    finish(schema::contains_key(input.into()))
}

#[doc(hidden)]
#[proc_macro]
pub fn __otaru_expand_context_scope(input: TokenStream) -> TokenStream {
    finish(scoped::expand(input.into()))
}

#[doc(hidden)]
#[proc_macro]
pub fn __otaru_install_context(input: TokenStream) -> TokenStream {
    finish(scoped::install(input.into()))
}

#[doc(hidden)]
#[proc_macro]
pub fn __otaru_merge_records(input: TokenStream) -> TokenStream {
    finish(scoped::merge(input.into()))
}

#[doc(hidden)]
#[proc_macro]
pub fn __otaru_capture_records(input: TokenStream) -> TokenStream {
    finish(scoped::capture(input.into()))
}

fn finish(result: syn::Result<proc_macro2::TokenStream>) -> TokenStream {
    result
        .unwrap_or_else(|error| error.into_compile_error())
        .into()
}
