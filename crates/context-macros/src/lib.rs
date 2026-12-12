//! A function-level context schema shared by Otaru block macros.
#![forbid(unsafe_code)]

mod callback;
mod closure;
mod fields;
mod function;
mod key;
mod schema;
mod scoped;

use proc_macro::TokenStream;

/// Append the context keys in `#[context(Key + Set)]` as Rust parameters.
///
/// A parameter annotated with `#[context(Key + Set)]` receives its own
/// context arguments when invoked through `call!`. Use `#[context_args]` if
/// only the callback parameters need context.
///
/// The function body can use any block macro that requests its bindings
/// through `otaru_context::with_current_context!`.
/// Use `#[context(support = path::to::context, Key + Set)]` to specify the
/// support path when the default dependency name is unavailable.
/// Use `facade = path` after the support option if the dialect's host macro
/// belongs to a separate facade.
#[proc_macro_attribute]
pub fn context(args: TokenStream, item: TokenStream) -> TokenStream {
    finish(function::start(
        args.into(),
        item.into(),
        syn::parse_quote!(::otaru_context),
    ))
}

/// Declare context schemas for callback parameters without opening a context.
///
/// Open a scope with `with_context! { new … }` around the callback invocation.
/// Use `#[context()]` to open an empty context for the entire function.
#[proc_macro_attribute]
pub fn context_args(args: TokenStream, item: TokenStream) -> TokenStream {
    finish(function::start_args(
        args.into(),
        item.into(),
        syn::parse_quote!(::otaru_context),
    ))
}

/// Declare context schemas for callback fields annotated with `#[context(...)]`.
/// Invoke a field with `call!((job.body)(3))`.
#[proc_macro_attribute]
pub fn context_fields(args: TokenStream, item: TokenStream) -> TokenStream {
    finish(fields::start(args.into(), item.into()))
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
#[proc_macro_attribute]
pub fn __otaru_context_args_for_facade(args: TokenStream, item: TokenStream) -> TokenStream {
    finish(function::start_args(
        args.into(),
        item.into(),
        syn::parse_quote!(::otaru::__context_support),
    ))
}

#[doc(hidden)]
#[proc_macro_attribute]
pub fn __otaru_context_fields_for_facade(args: TokenStream, item: TokenStream) -> TokenStream {
    finish(fields::start_with_support(
        args.into(),
        item.into(),
        syn::parse_quote!(::otaru::__context_support),
    ))
}

#[doc(hidden)]
#[proc_macro]
pub fn __otaru_resume_fields(input: TokenStream) -> TokenStream {
    finish(fields::resume(input.into()))
}

#[doc(hidden)]
#[proc_macro]
pub fn __otaru_project_field_context(input: TokenStream) -> TokenStream {
    finish(fields::project_context(input.into()))
}

#[doc(hidden)]
#[proc_macro]
pub fn __otaru_resume_context(input: TokenStream) -> TokenStream {
    finish(function::resume(input.into()))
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
    finish(function::expand_call(input.into()))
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
