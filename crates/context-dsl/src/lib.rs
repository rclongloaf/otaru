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
    __otaru_add_visible_locals,
    __otaru_bind_paths,
    __otaru_capture_records,
    __otaru_contains_key,
    __otaru_define_locals_base,
    __otaru_expand_key,
    __otaru_read_current,
    __otaru_require_no_context,
    __otaru_select_visible_locals,
    __otaru_with_added_locals,
    __otaru_with_visible_locals,
    ContextKey,
    ContextValue,
    call,
    capture_locals,
    ctx,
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
///
/// Emitters can resolve captures against the Rust locals published by
/// `#[context]` or an explicit `locals [...], { ... }` header.
#[macro_export]
macro_rules! declare_context_block_macro {
    ($factory:path, $block:ident $(,)?) => {
        #[proc_macro]
        pub fn $block(input: ::proc_macro::TokenStream) -> ::proc_macro::TokenStream {
            $crate::__compiler::finish(
                ($factory)()
                    .and_then(|engine| $crate::frontend::expand_block(&engine, input.into())),
            )
            .into()
        }
    };
}
