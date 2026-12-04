//! Tools for defining and extending DSLs embedded in Rust.
#![forbid(unsafe_code)]

/// Engine, plugin, and protocol imports for dialect authors.
pub mod prelude {
    #[cfg(feature = "compiler")]
    pub use otaru_closure as closure;
    #[cfg(any(feature = "compiler", feature = "support"))]
    pub use otaru_context as context;
    #[cfg(feature = "compiler")]
    pub use otaru_engine::{
        ArgumentSuffix,
        CompileContext,
        Engine,
        ExprTransform,
        Fragment,
        FragmentSyntax,
        Operation,
        OperationInfo,
        ParseContext,
        ParsedBlock,
        Plan,
        Plugin,
        PluginId,
        Predicate,
        TransformContext,
        finish,
    };
    pub use otaru_protocol as protocol;
}
