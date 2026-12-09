use otaru_engine::{
    CompileContext,
    Engine,
    Fragment,
    Operation,
    ParseContext,
    Predicate,
    PrefixPlugin,
    pattern_names,
};
use proc_macro2::TokenStream;
use quote::quote;
use std::any::TypeId;
use syn::ext::IdentExt;
use syn::{
    Attribute,
    Block,
    Error,
    Expr,
    ExprClosure,
    Ident,
    Path,
    PathArguments,
    Result,
    Token,
    parse::{
        ParseStream,
        Parser,
    },
    parse_quote,
};

mod callbacks;
mod effects;
pub(crate) mod syntax;

use callbacks::callback_for;
pub(crate) use callbacks::{
    Callback,
    Callbacks,
};
pub use syntax::{
    ContextKeyRef,
    DialectMetadata,
    add_block_macro_facade,
    dialect_metadata,
};

#[derive(Clone)]
pub(crate) struct SchemaKey {
    pub(crate) term: Path,
    pub(crate) id: syn::LitInt,
    pub(crate) ty: syn::Type,
}

impl SchemaKey {
    pub(crate) fn marker(&self, support: TokenStream, term: TokenStream) -> TokenStream {
        let id = &self.id;
        quote!(<#term as #support::ContextSchemaKey<#id>>::Key)
    }
}

/// Context queries used by compiler plugins that opt into the extension.
pub trait ContextCompile {
    fn context_use(&self, expr: &Expr, key: &ContextKeyRef) -> Predicate;
    fn context_use_in(
        &self,
        expr: &Expr,
        key: &ContextKeyRef,
        bound: &[Ident],
        attrs: &[Attribute],
    ) -> Predicate;
}

pub(super) enum ContextUse {
    Read(Path),
    Call,
    Overlay,
}

/// Context dependencies of a plugin operation. Attach one instance with
/// [`Operation::annotate`] when returning the parsed operation.
#[derive(Default)]
pub struct ContextEffects {
    reads: Vec<TypeId>,
    rebindings: Vec<(usize, TypeId)>,
}

impl ContextEffects {
    pub fn new() -> Self {
        Self::default()
    }

    /// The operation itself reads the enclosing binding of `K`.
    pub fn reads<K: otaru_context::ContextKey>(mut self) -> Self {
        self.reads.push(TypeId::of::<K>());
        self
    }

    /// The operation supplies a new binding of `K` for one fragment.
    ///
    /// The index is zero-based in the order passed to
    /// [`Operation::with_fragments`]. Sibling fragments use the enclosing binding.
    pub fn rebinds_in<K: otaru_context::ContextKey>(mut self, fragment: usize) -> Self {
        self.rebindings.push((fragment, TypeId::of::<K>()));
        self
    }

    /// Like [`Self::rebinds_in`], for a key chosen when the plugin is installed.
    pub fn rebinds_key_in(mut self, fragment: usize, key: &ContextKeyRef) -> Self {
        self.rebindings.push((fragment, key.type_id()));
        self
    }
}

#[derive(Clone)]
struct Overlay {
    bindings: Vec<(Path, Expr)>,
    body: Block,
}

pub(crate) fn prepare_bindings(
    bindings: impl IntoIterator<Item = (Path, Ident, TokenStream)>,
) -> TokenStream {
    let prepared = bindings
        .into_iter()
        .map(|(path, local, value)| quote!(([#path] [#local] #value)));
    quote!([#(#prepared)*])
}

/// Prepare a predicate to evaluate for each active context binding.
pub fn capture_plan(cx: &CompileContext<'_>, block: &Block, excluded: &[TypeId]) -> TokenStream {
    effects::capture_plan(cx, block, excluded)
}

/// Return the support path registered for the context and call syntax.
pub fn support_path(engine: &Engine) -> Result<&syn::Path> {
    syntax::syntax(engine)?.support.as_ref().ok_or_else(|| {
        Error::new(
            proc_macro2::Span::call_site(),
            "context support is not installed",
        )
    })
}

/// Install the context and composable call syntax.
pub fn install(engine: &mut Engine, support: syn::Path) -> Result<()> {
    engine.config_mut::<syntax::ContextSyntax>().support = Some(support);
    engine.register_transform(callbacks::LocalCallbacks);
    engine.register_prefix(WithContext)?;
    engine.register_prefix(ContextRead)?;
    engine.register_prefix(ContextCall)?;
    Ok(())
}

struct ContextRead;

impl PrefixPlugin for ContextRead {
    type Parsed = Path;
    fn keyword(&self) -> &'static str {
        "#"
    }

    fn parse(
        &self,
        input: ParseStream,
        _: &ParseContext<'_>,
    ) -> Result<Option<Operation<Self::Parsed>>> {
        if !(input.peek(Ident)
            || input.peek(Token![::])
            || input.peek(Token![crate])
            || input.peek(Token![self])
            || input.peek(Token![super]))
        {
            return Ok(None);
        }
        let path = input.call(Path::parse_mod_style)?;
        Ok(Some(
            Operation::new(path.clone()).annotate(ContextUse::Read(path)),
        ))
    }

    fn lower(&self, path: Path, cx: &mut CompileContext) -> Result<Expr> {
        let facade = support_path(cx.engine())?;
        let value = cx.emit(
            &parse_quote!(#facade::__otaru_read_path),
            quote!(path [#path]),
        )?;
        // A brace-delimited emitter at the start of an expression must stay
        // in expression position, for example in `#Scale + 1`.
        Ok(parse_quote!((#value)))
    }
}

struct ContextCall;

impl PrefixPlugin for ContextCall {
    type Parsed = syn::ExprCall;

    fn keyword(&self) -> &'static str {
        "call"
    }

    fn parse(
        &self,
        input: ParseStream,
        cx: &ParseContext<'_>,
    ) -> Result<Option<Operation<Self::Parsed>>> {
        if input.peek(syn::Token![as]) {
            return Err(input.error(
                "`call` is reserved here; rename the variable or write `call function(...)`",
            ));
        }
        if !input.peek(Ident::peek_any) {
            return Ok(None);
        }
        let path: syn::ExprPath = input.parse()?;
        if !input.peek(syn::token::Paren) {
            return Err(Error::new_spanned(
                path,
                "expected a function call after call",
            ));
        }
        let args = cx.call_arguments(input)?;
        let fragments = args.iter().map(Fragment::expression).collect::<Vec<_>>();
        let call = parse_quote!(#path(#args));
        Ok(Some(
            Operation::new(call)
                .with_fragments(fragments)
                .annotate(ContextUse::Call),
        ))
    }

    fn lower(&self, call: syn::ExprCall, cx: &mut CompileContext) -> Result<Expr> {
        let Expr::Path(path) = *call.func else {
            unreachable!()
        };
        let mut target = path.path.clone();
        for segment in &mut target.segments {
            segment.arguments = PathArguments::None;
        }
        let args = call
            .args
            .into_iter()
            .map(|arg| match arg {
                Expr::Closure(closure) if closure.asyncness.is_none() => closure_plan(cx, closure),
                expr => cx.expression_plan(expr).map(|plan| quote!([value #plan])),
            })
            .collect::<Result<Vec<_>>>()?;
        let facade = support_path(cx.engine())?;
        let protocol = cx.engine().protocol();
        cx.emit(
            &parse_quote!(#facade::__otaru_invoke),
            quote!(
                target [#target] function [#path] render [#protocol::render] facade [#facade]
                args [#(#args)*]
            ),
        )
    }
}

fn closure_plan(cx: &mut CompileContext<'_>, closure: ExprClosure) -> Result<TokenStream> {
    let mut names = Vec::new();
    for pattern in &closure.inputs {
        pattern_names(pattern, &mut names);
    }
    let body = cx.with_bound_names(&names, |cx| {
        cx.without_local_bindings(|cx| match *closure.body {
            Expr::Block(value) if value.label.is_none() => cx.block_plan(value.block),
            value => cx.expression_plan(value),
        })
    })?;
    let prefix = closure.capture;
    let params = closure.inputs;
    let output = closure.output;
    let comma = (!params.is_empty() && !params.trailing_punct()).then(|| quote!(,));
    Ok(quote!([closure [#prefix] [#params #comma] [#output] #body]))
}

struct WithContext;
impl PrefixPlugin for WithContext {
    type Parsed = Overlay;

    fn keyword(&self) -> &'static str {
        "with_context"
    }

    fn block_form(&self) -> bool {
        true
    }

    fn parse(
        &self,
        input: ParseStream,
        cx: &ParseContext<'_>,
    ) -> Result<Option<Operation<Self::Parsed>>> {
        if !input.peek(syn::token::Brace) {
            return Ok(None);
        }
        let values = cx.normalize_braced(input)?;
        let bindings = (|values: ParseStream| {
            let mut bindings = Vec::new();
            while !values.is_empty() {
                let key = values.call(Path::parse_mod_style)?;
                values.parse::<Token![:]>()?;
                bindings.push((key, values.parse::<Expr>()?));
                if !values.is_empty() {
                    values.parse::<Token![,]>()?;
                }
            }
            Ok(bindings)
        })
        .parse2(values)?;
        let body = cx.block(input)?;
        let fragments = bindings
            .iter()
            .map(|(_, expr)| Fragment::expression(expr))
            .chain(std::iter::once(Fragment::block(&body)))
            .collect::<Vec<_>>();
        Ok(Some(
            Operation::new(Overlay { bindings, body })
                .with_fragments(fragments)
                .annotate(ContextUse::Overlay),
        ))
    }

    fn lower(&self, operation: Overlay, cx: &mut CompileContext) -> Result<Expr> {
        let mut planned = Vec::new();
        let facade = support_path(cx.engine())?.clone();
        for (path, expr) in operation.bindings {
            let value = cx.expression_plan(expr)?;
            let local = cx.fresh_ident("context_override");
            planned.push((path, local, quote!(#value)));
        }
        let bindings = prepare_bindings(planned);
        let body = cx.block_plan(operation.body)?;
        cx.emit(
            &parse_quote!(#facade::__otaru_overlay_paths),
            quote!(
                bindings #bindings body #body
            ),
        )
    }
}
