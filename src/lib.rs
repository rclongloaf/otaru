//! Tools for defining and extending DSLs embedded in Rust.
#![forbid(unsafe_code)]

#[cfg(feature = "support")]
#[doc(hidden)]
pub use otaru_context as __context_support;

/// Engine, plugin, and protocol imports for dialect authors.
pub mod prelude {
    #[cfg(feature = "compiler")]
    pub use otaru_closure as closure;
    #[cfg(feature = "support")]
    /// Typed Rust context bindings.
    pub mod context {
        pub use otaru_context::__otaru_context_args_for_facade as context_args;
        pub use otaru_context::__otaru_context_fields_for_facade as context_fields;
        /// Declare a function's context using keys and sets joined by `+`.
        ///
        /// Use `#[context(support = path::to::context, Key)]` to override
        /// the support path when the facade dependency is renamed.
        #[doc(inline)]
        pub use otaru_context::__otaru_context_for_facade as context;
        #[doc(inline)]
        pub use otaru_context::__otaru_context_key_for_facade as context_key;
        pub use otaru_context::*;
    }
    #[cfg(any(feature = "compiler", feature = "support"))]
    pub use otaru_context_dsl as context_dsl;
    #[cfg(feature = "compiler")]
    pub use otaru_engine::{
        CompileContext,
        Engine,
        ExprTransformPlugin,
        Fragment,
        FragmentSyntax,
        KeywordMetadata,
        KeywordPosition,
        Operation,
        OperationInfo,
        ParseContext,
        ParsedBlock,
        Plan,
        PluginId,
        Predicate,
        PrefixPlugin,
        SuffixPlugin,
        TransformContext,
        finish,
    };
    pub use otaru_protocol as protocol;
}
