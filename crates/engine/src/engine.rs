//! Registration and compilation of Rust DSL extensions.

use std::{
    any::{
        Any,
        TypeId,
    },
    collections::HashMap,
    collections::HashSet,
    rc::Rc,
};

use proc_macro2::{
    Span,
    TokenStream,
};
use syn::{
    Error,
    Ident,
    Path,
};

pub use crate::compiler::{
    CompileContext,
    ExprTransformPlugin,
    PrefixPlugin,
    SuffixPlugin,
};
use crate::graph::{
    Extension,
    PluginGraph,
    PluginId,
};

/// A compile-time configuration. Each exported proc macro can construct its
/// own engine, register plugins and expose the resulting dialect.
pub struct Engine {
    protocol: Path,
    pub(crate) reserved: HashSet<String>,
    pub(crate) profile_hook: Option<Path>,
    settings: HashMap<TypeId, Box<dyn Any>>,
    pub(crate) graph: PluginGraph,
}

/// Where a registered keyword can be offered in a source document.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KeywordPosition {
    Prefix { block_form: bool },
    Suffix,
}

/// A syntax contribution shared by the compiler and editor tooling.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct KeywordMetadata {
    pub keyword: &'static str,
    pub position: KeywordPosition,
}

impl Engine {
    /// Start with an empty dialect and the shared expansion protocol path.
    pub fn new(protocol: Path) -> Self {
        Self {
            protocol,
            reserved: HashSet::new(),
            profile_hook: None,
            settings: HashMap::new(),
            graph: PluginGraph::default(),
        }
    }

    /// Dialect-wide configuration owned by an extension.
    pub fn config<T: 'static>(&self) -> Option<&T> {
        self.settings.get(&TypeId::of::<T>())?.downcast_ref()
    }

    pub fn config_mut<T: Default + 'static>(&mut self) -> &mut T {
        self.settings
            .entry(TypeId::of::<T>())
            .or_insert_with(|| Box::new(T::default()))
            .downcast_mut()
            .expect("settings are indexed by their concrete type")
    }

    pub fn protocol(&self) -> &Path {
        &self.protocol
    }

    pub fn reserve(&mut self, words: &[&str]) {
        self.reserved
            .extend(words.iter().map(|word| (*word).to_owned()));
    }

    /// Set a hook that takes a name and returns a guard to hold for the
    /// duration of a compiled function or an instrumented plugin block.
    pub fn set_profile_hook(&mut self, hook: Path) {
        self.profile_hook = Some(hook);
    }

    /// Register an identifier or the `#` prefix. Rust attributes keep their syntax.
    pub fn register_prefix(
        &mut self,
        plugin: impl PrefixPlugin + 'static,
    ) -> syn::Result<PluginId> {
        let keyword = plugin.keyword();
        validate_keyword(keyword, true)?;
        Ok(self.graph.add(Extension::prefix(keyword, plugin)))
    }

    /// Replace a prefix registration by its handle, keeping its graph position.
    pub fn replace_prefix(
        &mut self,
        id: PluginId,
        plugin: impl PrefixPlugin + 'static,
    ) -> syn::Result<()> {
        let keyword = plugin.keyword();
        validate_keyword(keyword, true)?;
        self.graph.replace_prefix(id, keyword, plugin)
    }

    pub fn remove(&mut self, id: PluginId) -> bool {
        self.graph.remove(id)
    }

    /// Register an identifier that attaches to the preceding Rust expression.
    pub fn register_suffix(
        &mut self,
        suffix: impl SuffixPlugin + 'static,
    ) -> syn::Result<PluginId> {
        let keyword = suffix.keyword();
        validate_keyword(keyword, false)?;
        Ok(self.graph.add(Extension::Suffix {
            keyword,
            plugin: Box::new(suffix),
        }))
    }

    pub fn register_transform(
        &mut self,
        transform: impl ExprTransformPlugin + 'static,
    ) -> PluginId {
        self.graph.add(Extension::Transform(Box::new(transform)))
    }

    /// Require `first` to run before `second` when they share an extension point.
    pub fn before(&mut self, first: PluginId, second: PluginId) -> syn::Result<()> {
        self.graph.before(first, second)
    }

    /// List the active syntax contributions in plugin order.
    pub fn keyword_metadata(&self) -> impl Iterator<Item = KeywordMetadata> {
        self.graph
            .in_order()
            .filter_map(|(_, extension)| match extension {
                Extension::Prefix {
                    keyword, plugin, ..
                } => Some(KeywordMetadata {
                    keyword,
                    position: KeywordPosition::Prefix {
                        block_form: plugin.block_form(),
                    },
                }),
                Extension::Suffix { keyword, .. } => Some(KeywordMetadata {
                    keyword,
                    position: KeywordPosition::Suffix,
                }),
                Extension::Transform(_) => None,
            })
    }

    /// Parse a DSL block for a frontend that supplies its own input syntax.
    pub fn parse_block(&self, tokens: TokenStream) -> syn::Result<crate::ParsedBlock> {
        let arena = Rc::new(crate::parser::ParseArena::default());
        let block = crate::ParseContext::new(self, &arena).block_tokens(tokens)?;
        Ok(crate::ParsedBlock { block, arena })
    }

    pub fn render(&self, plan: &crate::Plan) -> TokenStream {
        let protocol = self.protocol();
        quote::quote!(#protocol::render! { plan #plan })
    }

    /// Compile a parsed block to the shared protocol's token plan.
    /// DSL operations must have been parsed by this engine and still have
    /// their original prefix registrations.
    pub fn plan_block(
        &self,
        block: crate::ParsedBlock,
        visible: Vec<Ident>,
    ) -> syn::Result<crate::Plan> {
        CompileContext::new(self, visible).plan(block)
    }
}

fn validate_keyword(keyword: &str, prefix: bool) -> syn::Result<()> {
    let identifier = syn::parse_str::<Ident>(keyword).is_ok_and(|ident| ident == keyword)
        && !keyword.starts_with("r#")
        && !matches!(keyword, "gen" | "macro_rules" | "raw" | "safe" | "union");
    if identifier || (prefix && keyword == "#") {
        return Ok(());
    }

    let allowed = if prefix {
        "an identifier or `#`"
    } else {
        "an identifier"
    };
    Err(Error::new(
        Span::call_site(),
        format!(
            "invalid DSL keyword `{keyword}`; expected {allowed} outside Rust's reserved syntax"
        ),
    ))
}
