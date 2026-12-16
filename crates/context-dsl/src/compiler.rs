use otaru_context::WireId;
use otaru_engine::{
    CallOperation,
    CompileContext,
    Engine,
    Fragment,
    Operation,
    ParseContext,
    Predicate,
    PrefixPlugin,
    generated,
    pattern_names,
};
use proc_macro2::TokenStream;
use quote::ToTokens;
use quote::quote;
use std::sync::atomic::{
    AtomicUsize,
    Ordering,
};

use syn::{
    Attribute,
    Block,
    Error,
    Expr,
    ExprClosure,
    Ident,
    Path,
    Result,
    Token,
    parenthesized,
    parse::{
        ParseStream,
        Parser,
        discouraged::Speculative,
    },
    parse_quote,
    punctuated::Punctuated,
};

mod effects;
pub(crate) mod syntax;

pub use syntax::{
    ContextKeyRef,
    DialectMetadata,
    dialect_metadata,
};

/// Context queries used by compiler plugins that opt into the extension.
pub trait ContextCompile {
    fn context_use(&self, expr: &Expr, key: &ContextKeyRef) -> Predicate;
    fn context_use_in(&self, expr: &Expr, key: &ContextKeyRef, attrs: &[Attribute]) -> Predicate;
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

/// Rust-local captures and the names already known while lowering the block.
/// Pass the plan to `capture_locals!` in the emitter to obtain the final names.
pub struct LocalCapturePlan {
    known: Vec<Ident>,
    tokens: TokenStream,
}

impl LocalCapturePlan {
    /// Names available during lowering for scope and shadowing analysis.
    pub fn known(&self) -> &[Ident] {
        &self.known
    }
}

impl ToTokens for LocalCapturePlan {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        tokens.extend(self.tokens.clone());
    }
}

/// Analyze a body for implicit Rust-local captures.
/// The emitter resolves the plan in a scope with published lexical names.
/// Write errors are reported only for bindings present in the enclosing scope.
pub fn local_capture_plan(
    cx: &CompileContext<'_>,
    body: &Block,
    write_error: &str,
) -> Result<LocalCapturePlan> {
    static NEXT_CAPTURE: AtomicUsize = AtomicUsize::new(0);
    let selector = generated(&format!(
        "capture_selection_{}",
        NEXT_CAPTURE.fetch_add(1, Ordering::Relaxed)
    ));
    let analysis = cx.capture_candidates(body).require_complete()?;
    let known = cx.known_capture_names(&analysis.bindings);
    let candidates = analysis.bindings;
    let writes = analysis
        .writes
        .iter()
        .map(|(name, _)| quote!((#name #write_error)));
    Ok(LocalCapturePlan {
        known,
        tokens: quote!([[#selector] [#(#candidates)*] [#(#writes)*]]),
    })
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

/// Return the facade used by plugins to address dialect keys and runtime exports.
pub fn facade_path(engine: &Engine) -> Result<&syn::Path> {
    let syntax = syntax::syntax(engine)?;
    match &syntax.facade {
        Some(facade) => Ok(facade),
        None => support_path(engine),
    }
}

/// Set the plugin facade when the context support module is nested.
pub fn set_facade_path(engine: &mut Engine, facade: syn::Path) {
    engine.config_mut::<syntax::ContextSyntax>().facade = Some(facade);
}

/// Install the context syntax using the given runtime path.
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

#[derive(Clone)]
struct ContextInvocation {
    schema: Vec<Path>,
    call: Expr,
}

impl ContextInvocation {
    fn fragments(&self) -> impl Iterator<Item = Fragment> {
        let (target, args) = match &self.call {
            Expr::Call(call) => (call.func.as_ref(), &call.args),
            Expr::MethodCall(call) => (call.receiver.as_ref(), &call.args),
            _ => unreachable!("call form was validated during parsing"),
        };
        std::iter::once(target)
            .chain(args)
            .map(Fragment::expression)
    }
}

impl CallOperation for ContextInvocation {
    fn append_argument(&mut self, argument: Expr) {
        match &mut self.call {
            Expr::Call(call) => call.args.push(argument),
            Expr::MethodCall(call) => call.args.push(argument),
            _ => unreachable!("call form was validated during parsing"),
        }
    }
}

struct ContextCall;

impl PrefixPlugin for ContextCall {
    type Parsed = ContextInvocation;

    fn keyword(&self) -> &'static str {
        "call"
    }

    fn parse(
        &self,
        input: ParseStream<'_>,
        cx: &ParseContext<'_>,
    ) -> Result<Option<Operation<Self::Parsed>>> {
        if !input.peek(syn::token::Paren) {
            if input.peek(Ident) || input.peek(Token![as]) {
                return Err(input.error("write call(Key + Set) function(...)"));
            }
            return Ok(None);
        }
        let fork = input.fork();
        let terms: proc_macro2::Group = fork.parse()?;
        let may_be_rust_postfix = fork.peek(syn::token::Paren) || fork.peek(syn::token::Bracket);
        let Some(target) = cx.call_chain(&fork)? else {
            return Ok(None);
        };
        let schema =
            match Punctuated::<Path, Token![+]>::parse_separated_nonempty.parse2(terms.stream()) {
                Ok(schema) => schema,
                Err(_) if may_be_rust_postfix => return Ok(None),
                Err(error) => return Err(error),
            };
        input.advance_to(&fork);
        let call = cx.expression(target)?;
        if !matches!(call, Expr::Call(_) | Expr::MethodCall(_)) {
            return Err(Error::new_spanned(
                call,
                "expected a function, closure or method call",
            ));
        }
        let invocation = ContextInvocation {
            schema: schema.into_iter().collect(),
            call,
        };
        let fragments = invocation.fragments().collect::<Vec<_>>();
        Ok(Some(
            Operation::new(invocation)
                .with_fragments(fragments)
                .with_call_arguments()
                .annotate(ContextUse::Call),
        ))
    }

    fn lower(&self, invocation: ContextInvocation, cx: &mut CompileContext) -> Result<Expr> {
        let ContextInvocation { schema, call } = invocation;
        let call = cx.lower_expression(call)?;
        let runtime = support_path(cx.engine())?;
        Ok(parse_quote!(#runtime::call!(#(#schema)+*, #call)))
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
        if !fork.peek(Token![|]) && !fork.peek(Token![move]) && !fork.peek(Token![async]) {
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
        let runtime = support_path(cx.engine())?;
        closure.body = if cx.publishes_lexical_locals() && !names.is_empty() {
            Box::new(parse_quote!({
                #runtime::__otaru_with_added_locals! { locals [#(#names)*] body { #body } }
            }))
        } else {
            Box::new(parse_quote!({ #body }))
        };
        Ok(parse_quote!(#runtime::ctx!(#schema, #closure)))
    }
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
