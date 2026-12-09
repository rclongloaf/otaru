use std::any::TypeId;

use otaru_context::WireId;
use otaru_engine::{
    Engine,
    KeywordMetadata,
};
use proc_macro2::{
    Span,
    TokenStream,
};
use quote::quote;
use syn::{
    Ident,
    Path,
    Result,
};

/// A key referenced by a compiler plugin. The path names its companion in
/// generated Rust, and the marker supplies its compile-time identity.
#[derive(Clone)]
pub struct ContextKeyRef {
    path: Path,
    id: TypeId,
}

impl ContextKeyRef {
    pub fn of<K: otaru_context::ContextKey>(path: Path) -> Self {
        Self {
            path,
            id: TypeId::of::<K>(),
        }
    }

    pub fn type_id(&self) -> TypeId {
        self.id
    }

    pub fn lookup(&self) -> TokenStream {
        let path = &self.path;
        quote!(#path)
    }

    pub fn binding(&self, name: &Ident) -> TokenStream {
        let id = WireId::from_type_id(self.id).literal(name.span());
        let marker = &self.path;
        quote!((#id [#name] [#marker]))
    }
}

#[derive(Default)]
pub(crate) struct ContextSyntax {
    pub(super) support: Option<Path>,
    pub(crate) block_macro_facades: Vec<Path>,
}

pub fn add_block_macro_facade(engine: &mut Engine, facade: Path) {
    engine
        .config_mut::<ContextSyntax>()
        .block_macro_facades
        .push(facade);
}

/// Source-level keyword metadata for a configured dialect.
pub struct DialectMetadata {
    pub version: u32,
    pub keywords: Vec<KeywordMetadata>,
}

pub fn dialect_metadata(engine: &Engine) -> Result<DialectMetadata> {
    super::support_path(engine)?;
    Ok(DialectMetadata {
        version: 1,
        keywords: engine.keyword_metadata().collect(),
    })
}

pub(crate) fn syntax(engine: &Engine) -> Result<&ContextSyntax> {
    engine
        .config()
        .ok_or_else(|| syn::Error::new(Span::call_site(), "context extension is not configured"))
}
