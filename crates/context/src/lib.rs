//! Typed context overrides and the macros that declare, read, and pass context keys.
#![forbid(unsafe_code)]

#[cfg(feature = "compiler")]
pub mod compiler;
#[cfg(feature = "support")]
mod support;
#[cfg(feature = "support")]
#[doc(hidden)]
pub use otaru_protocol as __protocol;

#[cfg(feature = "compiler")]
pub mod frontend;
#[cfg(feature = "compiler")]
#[doc(hidden)]
pub use otaru_engine as __compiler;

/// Export the two macros for a dialect from a factory returning a configured
/// `Engine`.
///
/// Use `declare_macros!(engine, attribute_name = widget, block_name = view)`
/// for custom names. The engine also recognizes `#[widget]` on callback
/// parameters and `view! { ... }` as an inline block.
#[macro_export]
macro_rules! declare_macros {
    ($factory:path, attribute_name = $attribute_name:ident, block_name = $block_name:ident $(,)?) => {
        #[proc_macro_attribute]
        pub fn $attribute_name(
            attributes: ::proc_macro::TokenStream,
            item: ::proc_macro::TokenStream,
        ) -> ::proc_macro::TokenStream {
            $crate::__compiler::finish(($factory)().and_then(|engine| {
                $crate::frontend::expand_function(
                    &engine,
                    ::core::stringify!($attribute_name),
                    ::core::stringify!($block_name),
                    attributes.into(),
                    item.into(),
                )
            }))
            .into()
        }

        #[proc_macro]
        pub fn $block_name(input: ::proc_macro::TokenStream) -> ::proc_macro::TokenStream {
            $crate::__compiler::finish(($factory)().and_then(|engine| {
                $crate::frontend::expand_block(
                    &engine,
                    ::core::stringify!($block_name),
                    input.into(),
                )
            }))
            .into()
        }
    };
}
