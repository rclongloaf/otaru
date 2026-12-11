//! Context syntax, calls and capture analysis for Otaru DSLs.
#![forbid(unsafe_code)]

#[cfg(feature = "compiler")]
pub mod compiler;
#[cfg(feature = "compiler")]
pub mod frontend;
#[cfg(feature = "support")]
mod support;
#[cfg(feature = "support")]
#[doc(hidden)]
pub use otaru_context::{
    __otaru_bind_paths,
    __otaru_capture_records,
    __otaru_contains_key,
    __otaru_expand_key,
    __otaru_invoke_with_context,
    __otaru_read_by_id,
    __otaru_read_context_argument,
    __otaru_read_current,
    __otaru_require_no_context,
    __otaru_resolve_schemas,
    ContextKey,
    ContextSchemaKey,
    ContextTarget,
    ContextValue,
    with_context,
    with_current_context,
};
#[cfg(feature = "compiler")]
#[doc(hidden)]
pub use otaru_engine as __compiler;
#[cfg(feature = "support")]
#[doc(hidden)]
pub use otaru_protocol as __protocol;

/// Export a context-aware DSL block macro from a factory returning a configured `Engine`.
#[macro_export]
macro_rules! declare_context_block_macro {
    ($factory:path, $block:ident $(,)?) => {
        #[proc_macro]
        pub fn $block(input: ::proc_macro::TokenStream) -> ::proc_macro::TokenStream {
            $crate::__compiler::finish(($factory)().and_then(|engine| {
                $crate::frontend::expand_block(&engine, ::core::stringify!($block), input.into())
            }))
            .into()
        }
    };
}
