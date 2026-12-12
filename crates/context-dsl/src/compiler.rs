use otaru_context::WireId;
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
use syn::ext::IdentExt;
use syn::{
    Attribute,
    Block,
    Error,
    Expr,
    ExprCall,
    ExprClosure,
    Ident,
    Path,
    PathArguments,
    Result,
    Token,
    parenthesized,
    parse::{
        ParseStream,
        Parser,
    },
    parse_quote,
    punctuated::Punctuated,
};

mod effects;
pub(crate) mod syntax;

pub use syntax::{
    ContextKeyRef,
    DialectMetadata,
    add_block_macro_facade,
    dialect_metadata,
};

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
    Lambda,
    Overlay,
}

/// Context dependencies of a plugin operation. Attach one instance with
/// [`Operation::annotate`] when returning the parsed operation.
#[derive(Default)]
pub struct ContextEffects {
    reads: Vec<WireId>,
}

impl ContextEffects {
    pub fn new() -> Self {
        Self::default()
    }

    /// The operation itself reads the enclosing binding of `K`.
    pub fn reads<K: otaru_context::ContextKey>(mut self) -> Self {
        self.reads.push(WireId::of::<K>());
        self
    }
}

#[derive(Clone, Default)]
struct ContextRebindings(Vec<WireId>);

/// Describe the bindings a plugin replaces around an individual Rust fragment.
pub trait ContextFragmentExt {
    /// Reads of `K` inside this fragment use the replacement binding.
    fn rebinds<K: otaru_context::ContextKey>(self) -> Self;

    /// Declare a replacement for a key chosen when the plugin is installed.
    fn rebinds_key(self, key: &ContextKeyRef) -> Self;
}

impl ContextFragmentExt for Fragment {
    fn rebinds<K: otaru_context::ContextKey>(self) -> Self {
        annotate_rebinding(self, WireId::of::<K>())
    }

    fn rebinds_key(self, key: &ContextKeyRef) -> Self {
        annotate_rebinding(self, key.id())
    }
}

fn annotate_rebinding(fragment: Fragment, key: WireId) -> Fragment {
    let mut keys = fragment
        .annotation::<ContextRebindings>()
        .cloned()
        .unwrap_or_default();
    keys.0.push(key);
    fragment.annotate(keys)
}

#[derive(Clone)]
struct Overlay {
    current: Ident,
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
pub fn capture_plan(cx: &CompileContext<'_>, block: &Block, excluded: &[WireId]) -> TokenStream {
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

/// Return the facade for dialect keys and block macros.
pub fn facade_path(engine: &Engine) -> Result<&syn::Path> {
    let syntax = syntax::syntax(engine)?;
    match &syntax.facade {
        Some(facade) => Ok(facade),
        None => support_path(engine),
    }
}

/// Set the facade for dialect keys and block macros when runtime support is nested.
pub fn set_facade_path(engine: &mut Engine, facade: syn::Path) {
    engine.config_mut::<syntax::ContextSyntax>().facade = Some(facade);
}

/// Install the context and composable call syntax using the given runtime path.
pub fn install(engine: &mut Engine, support: syn::Path) -> Result<()> {
    engine.config_mut::<syntax::ContextSyntax>().support = Some(support);
    engine.register_prefix(WithContext)?;
    engine.register_prefix(ContextRead)?;
    engine.register_prefix(ContextCall)?;
    engine.register_prefix(ContextClosure)?;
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
        let call = parse_quote!(#path(#args));
        Ok(Some(Operation::call(call).annotate(ContextUse::Call)))
    }

    fn lower(&self, call: ExprCall, cx: &mut CompileContext) -> Result<Expr> {
        let Expr::Path(path) = *call.func else {
            unreachable!()
        };
        let target = companion_path(&path.path);
        let args = call
            .args
            .into_iter()
            .map(|arg| cx.expression_plan(arg))
            .collect::<Result<Vec<_>>>()?;
        let runtime = support_path(cx.engine())?;
        let protocol = cx.engine().protocol();
        cx.emit(
            &parse_quote!(#runtime::__otaru_invoke),
            quote!(
                target [#target] function [#path] render [#protocol::render] args [#(#args)*]
            ),
        )
    }
}

struct ContextClosure;

impl PrefixPlugin for ContextClosure {
    type Parsed = (Punctuated<Path, Token![+]>, ExprClosure);

    fn keyword(&self) -> &'static str {
        "ctx"
    }

    fn parse(
        &self,
        input: ParseStream,
        cx: &ParseContext<'_>,
    ) -> Result<Option<Operation<Self::Parsed>>> {
        if !input.peek(syn::token::Paren) {
            return Ok(None);
        }
        let fork = input.fork();
        let schema;
        parenthesized!(schema in fork);
        if !fork.peek(Token![|]) && !fork.peek(Token![move]) {
            return Ok(None);
        }

        let terms;
        parenthesized!(terms in input);
        let schema = Punctuated::<Path, Token![+]>::parse_separated_nonempty(&terms)?;
        if !terms.is_empty() {
            return Err(terms.error("expected a context schema with keys and sets joined by `+`"));
        }
        let closure = cx.closure(input)?;
        let fragment = Fragment::expression(&Expr::Closure(closure.clone()));
        Ok(Some(
            Operation::new((schema, closure))
                .with_fragments([fragment])
                .annotate(ContextUse::Lambda),
        ))
    }

    fn lower(
        &self,
        (schema, mut closure): Self::Parsed,
        cx: &mut CompileContext<'_>,
    ) -> Result<Expr> {
        let mut names = Vec::new();
        for pattern in &closure.inputs {
            pattern_names(pattern, &mut names);
        }
        let body = cx.with_bound_names(&names, |cx| {
            cx.without_local_bindings(|cx| match *closure.body {
                Expr::Block(body) if body.label.is_none() && body.attrs.is_empty() => {
                    cx.block_plan(body.block)
                }
                body => cx.expression_plan(body),
            })
        })?;
        let body = cx.embed(body)?;
        closure.body = Box::new(parse_quote!({ #body }));
        let runtime = support_path(cx.engine())?;
        Ok(parse_quote!(#runtime::ctx!(#schema, #closure)))
    }
}

fn companion_path(path: &Path) -> Path {
    let mut target = path.clone();
    for segment in &mut target.segments {
        segment.arguments = PathArguments::None;
    }
    target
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
        let span = cx.prefix_span().unwrap_or_else(|| input.span());
        let current = Ident::new("__otaru_current_context", span);
        let values = cx.normalize_braced(input)?;
        let bindings = (|values: ParseStream| {
            let mut bindings = Vec::new();
            while !values.is_empty() {
                let key = values.call(Path::parse_mod_style)?;
                values.parse::<Token![:]>()?;
                bindings.push((key, cx.rewrite_expression(values.parse()?)?));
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
            Operation::new(Overlay {
                current,
                bindings,
                body,
            })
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
        let current = operation.current;
        cx.emit(
            &parse_quote!(#facade::__otaru_overlay_paths),
            quote!(current #current bindings #bindings body #body),
        )
    }
}
