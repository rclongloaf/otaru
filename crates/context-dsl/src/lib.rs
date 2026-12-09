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
    __otaru_read_by_id,
    __otaru_read_current,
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

/// Export the two macros for a dialect from a factory returning a configured
/// `Engine`.
///
/// Supply the attribute, block and schema resolver names and the macro crate
/// path. The dialect also recognizes the attribute on callback
/// parameters and `view! { ... }` as an inline block.
#[macro_export]
macro_rules! declare_macros {
    ($factory:path, attribute_name = $attribute:ident, block_name = $block:ident,
     schema_resolver = $resume:ident, macro_crate = $macro_crate:path $(,)?) => {
        #[proc_macro_attribute]
        pub fn $attribute(
            attributes: ::proc_macro::TokenStream,
            item: ::proc_macro::TokenStream,
        ) -> ::proc_macro::TokenStream {
            $crate::__compiler::finish(($factory)().and_then(|engine| {
                $crate::frontend::expand_typed_function(
                    &engine,
                    ::core::stringify!($attribute),
                    &$crate::frontend::schema_resolver_path(
                        ::core::stringify!($macro_crate),
                        ::core::stringify!($resume),
                    )?,
                    attributes.into(),
                    item.into(),
                )
            }))
            .into()
        }

        #[doc(hidden)]
        #[proc_macro]
        pub fn $resume(input: ::proc_macro::TokenStream) -> ::proc_macro::TokenStream {
            $crate::__compiler::finish(($factory)().and_then(|engine| {
                $crate::frontend::resume_typed_function(
                    &engine,
                    ::core::stringify!($attribute),
                    ::core::stringify!($block),
                    input.into(),
                )
            }))
            .into()
        }

        $crate::declare_macros!(@block $factory, $block, expand_typed_block);
    };

    (@block $factory:path, $block_name:ident, $expand:ident) => {
        #[proc_macro]
        pub fn $block_name(input: ::proc_macro::TokenStream) -> ::proc_macro::TokenStream {
            $crate::__compiler::finish(($factory)().and_then(|engine| {
                $crate::frontend::$expand(
                    &engine,
                    ::core::stringify!($block_name),
                    input.into(),
                )
            }))
            .into()
        }
    };
}
