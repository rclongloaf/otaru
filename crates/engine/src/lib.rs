//! Compile-time parsing, binding analysis and lowering for Rust DSLs.
#![forbid(unsafe_code)]

mod bindings;
mod compiler;
mod engine;
mod graph;
mod marker;
mod operation;
mod parser;
mod predicate;
mod syntax;
mod template;
mod visible_locals;

pub use bindings::{
    CaptureAnalysis,
    CaptureWrite,
    LexicalBindings,
    Shadowing,
    binding_name,
    captures,
    check_boundary,
    condition_names,
    is_let_chain,
    pattern_names,
};
pub use compiler::TransformContext;
pub use compiler::generated;
pub use engine::{
    CompileContext,
    Engine,
    ExprTransformPlugin,
    KeywordMetadata,
    KeywordPosition,
    PrefixPlugin,
    SuffixPlugin,
};
pub use graph::PluginId;
pub use operation::{
    CallOperation,
    Fragment,
    FragmentSyntax,
    Operation,
    OperationInfo,
};
pub use parser::{
    ParseContext,
    ParsedBlock,
};
pub use predicate::Predicate;
pub use syntax::{
    configuration_attributes,
    expression_attributes,
    take_word,
};
pub use template::Plan;
#[doc(hidden)]
pub use visible_locals::{
    parameter_names,
    publish_function_locals,
};

use proc_macro2::TokenStream;

pub fn finish(result: syn::Result<TokenStream>) -> TokenStream {
    result.unwrap_or_else(|error| error.into_compile_error())
}

#[cfg(test)]
mod tests;
