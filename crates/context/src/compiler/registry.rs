use std::collections::{
    BTreeMap,
    BTreeSet,
};

use otaru_engine::Engine;
use proc_macro2::{
    Span,
    TokenStream,
};
use quote::{
    format_ident,
    quote,
};
use syn::{
    Ident,
    Path,
    Result,
    Type,
};

/// Code generation for one context key.
///
/// The lookup macro can be declared by the context extension.
/// The pass, save and restore macros each accept a single binding identifier.
/// A retained boundary calls save on the current value and restore on the
/// owned input. Restore can borrow from that input for the current pass.
#[derive(Clone)]
pub struct ContextKey {
    pub name: Ident,
    pub id: syn::LitStr,
    pub ty: Type,
    pub lookup: Path,
    pub pass: Path,
    pub save: Path,
    pub restore: Path,
}

impl ContextKey {
    pub fn binding(&self, name: &Ident) -> TokenStream {
        self.binding_with(name, |path| quote!(#path))
    }

    pub fn binding_with(&self, name: &Ident, path: impl Fn(&Path) -> TokenStream) -> TokenStream {
        let key = &self.id;
        let pass = path(&self.pass);
        let save = path(&self.save);
        let restore = path(&self.restore);
        quote!((#key [#name] [#pass] [#save] [#restore]))
    }
}

/// The key descriptors and contextual call schemas for a dialect.
#[derive(Default)]
pub struct ContextRegistry {
    keys: BTreeMap<String, ContextKey>,
    schemas: BTreeMap<String, Vec<String>>,
    pub(super) support: Option<Path>,
    pub(crate) block_macro_facades: Vec<Path>,
}

impl ContextRegistry {
    /// Also recognize the block macro at this absolute facade path.
    pub fn add_block_macro_facade(&mut self, facade: Path) {
        self.block_macro_facades.push(facade);
    }

    pub fn set_default_schema(&mut self, name: &str) -> syn::Result<()> {
        let keys = self.schemas.get(name).cloned().ok_or_else(|| {
            syn::Error::new(Span::call_site(), format!("unknown context schema {name}"))
        })?;
        self.schemas.insert("Default".into(), keys);
        Ok(())
    }

    /// Change the representation associated with a context key. Plugins that
    /// consume the key must agree on the same Rust contract.
    pub fn replace_key(&mut self, key: ContextKey) -> syn::Result<()> {
        let name = key.name.to_string();
        let current = self.keys.get(&name).ok_or_else(|| {
            syn::Error::new(key.name.span(), format!("unknown context key {name}"))
        })?;
        if current.id.value() != key.id.value() {
            return Err(syn::Error::new(
                key.id.span(),
                "cannot replace a context key's identity",
            ));
        }
        self.keys.insert(name, key);
        Ok(())
    }

    pub fn register_key(&mut self, key: ContextKey) -> syn::Result<()> {
        let name = key.name.to_string();
        if self.keys.contains_key(&name) {
            return Err(syn::Error::new(
                key.name.span(),
                format!("duplicate context key {name}"),
            ));
        }
        if self
            .keys
            .values()
            .any(|other| other.id.value() == key.id.value())
        {
            return Err(syn::Error::new(
                key.id.span(),
                "duplicate context key identity",
            ));
        }
        self.keys.insert(name, key);
        Ok(())
    }

    pub fn register_schema(&mut self, name: &str, keys: &[&str]) -> syn::Result<()> {
        if self.schemas.contains_key(name) {
            return Err(syn::Error::new(
                Span::call_site(),
                format!("duplicate context schema {name}"),
            ));
        }
        let mut seen = BTreeSet::new();
        for &key in keys {
            if !self.keys.contains_key(key) {
                return Err(syn::Error::new(
                    Span::call_site(),
                    format!("unknown context key {key}"),
                ));
            }
            if !seen.insert(key) {
                return Err(syn::Error::new(
                    Span::call_site(),
                    format!("repeated context key {key}"),
                ));
            }
        }
        self.schemas
            .insert(name.into(), keys.iter().map(|key| (*key).into()).collect());
        Ok(())
    }

    pub fn key(&self, name: &Ident) -> syn::Result<ContextKey> {
        self.keys
            .get(&name.to_string())
            .cloned()
            .ok_or_else(|| syn::Error::new(name.span(), format!("unknown context key {name}")))
    }

    pub(super) fn keys(&self) -> impl Iterator<Item = &ContextKey> {
        self.keys.values()
    }

    pub fn schema(&self, name: &Ident) -> syn::Result<Vec<ContextKey>> {
        let keys = self.schemas.get(&name.to_string()).ok_or_else(|| {
            syn::Error::new(name.span(), format!("unknown context schema {name}"))
        })?;
        keys.iter()
            .map(|key| self.key(&format_ident!("{key}", span = name.span())))
            .collect()
    }
}

pub fn contexts(engine: &mut Engine) -> &mut ContextRegistry {
    engine.config_mut()
}

pub(crate) fn registry(engine: &Engine) -> Result<&ContextRegistry> {
    engine
        .config()
        .ok_or_else(|| syn::Error::new(Span::call_site(), "context extension is not configured"))
}
