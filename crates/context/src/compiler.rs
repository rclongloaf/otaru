use otaru_engine::{
    CompileContext,
    Engine,
    Fragment,
    Operation,
    OperationInfo,
    ParseContext,
    Plugin,
    Predicate,
    generated,
    pattern_names,
};
use proc_macro2::TokenStream;
use quote::quote;
use std::collections::HashSet;
use syn::ext::IdentExt;
use syn::{
    Attribute,
    Block,
    Error,
    Expr,
    ExprClosure,
    Ident,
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
mod registry;

use callbacks::callback_for;
pub(crate) use callbacks::{
    Callback,
    Callbacks,
};
pub(crate) use registry::registry;
pub use registry::{
    ContextKey,
    ContextRegistry,
    contexts,
};

/// Context queries used by compiler plugins that opt into the extension.
pub trait ContextCompile {
    fn context_key(&self, name: &Ident) -> Result<ContextKey>;
    fn context_captures(&self, block: &Block) -> Result<Vec<(ContextKey, Predicate)>>;
    fn context_use(&self, expr: &Expr, key: &ContextKey) -> Predicate;
    fn context_use_in(
        &self,
        expr: &Expr,
        key: &ContextKey,
        bound: &[Ident],
        attrs: &[Attribute],
    ) -> Predicate;
}

pub(super) enum ContextUse {
    None,
    Read(Ident),
    Uses(&'static [&'static str]),
    Call,
    Overlay,
    Rebind(syn::LitStr),
}

fn operation_use(operation: &OperationInfo) -> &ContextUse {
    operation.annotation().unwrap_or(&ContextUse::None)
}

/// Declare which current context bindings an operation needs.
pub fn uses_keys<T: 'static>(
    operation: Operation<T>,
    ids: &'static [&'static str],
) -> Operation<T> {
    operation.annotate(ContextUse::Uses(ids))
}

/// Expose a new lexical binding for this context key inside an operation.
pub fn rebinds_key<T: 'static>(operation: Operation<T>, id: syn::LitStr) -> Operation<T> {
    operation.annotate(ContextUse::Rebind(id))
}

#[derive(Clone)]
struct Overlay {
    bindings: Vec<(Ident, Expr)>,
    body: Block,
}

/// Prepare snapshot requests for the contexts a block reads, excluding the
/// bindings supplied by the operation itself.
pub fn capture_plan(
    cx: &CompileContext<'_>,
    block: &Block,
    excluded: &[&str],
) -> Result<TokenStream> {
    let reads = cx.context_captures(block)?;
    let captures = reads
        .iter()
        .filter(|(key, _)| !excluded.contains(&key.id.value().as_str()))
        .map(|(key, predicate)| {
            let lookup = &key.lookup;
            let predicate = predicate.prepare(cx);
            quote!(([#lookup] #predicate))
        });
    Ok(quote!([#(#captures)*]))
}

/// Return the support path registered for the context and call syntax.
pub fn support_path(engine: &Engine) -> Result<&syn::Path> {
    registry(engine)?.support.as_ref().ok_or_else(|| {
        Error::new(
            proc_macro2::Span::call_site(),
            "context support is not installed",
        )
    })
}

/// Install the context and composable call syntax.
pub fn install(engine: &mut Engine, support: syn::Path) -> Result<()> {
    let registry = contexts(engine);
    registry.support = Some(support);
    if registry.schema(&parse_quote!(Default)).is_err() {
        registry.register_schema("Default", &[])?;
    }
    engine.register_transform(callbacks::LocalCallbacks);
    engine.register_prefix(WithContext)?;
    engine.register_prefix(ContextRead)?;
    engine.register_prefix(ContextCall)?;
    Ok(())
}

struct ContextRead;

impl Plugin for ContextRead {
    type Parsed = Ident;
    fn keyword(&self) -> &'static str {
        "#"
    }

    fn parse(
        &self,
        input: ParseStream,
        _: &ParseContext<'_>,
    ) -> Result<Option<Operation<Self::Parsed>>> {
        if !input.peek(Ident) {
            return Ok(None);
        }
        let name: Ident = input.parse()?;
        Ok(Some(
            Operation::new(name.clone()).annotate(ContextUse::Read(name)),
        ))
    }

    fn lower(&self, name: Ident, cx: &mut CompileContext) -> Result<Expr> {
        let key = cx.context_key(&name)?;
        let lookup = key.lookup;
        let facade = support_path(cx.engine())?;
        cx.emit(
            &parse_quote!(#facade::__otaru_read),
            quote!(lookup [#lookup]),
        )
    }
}

struct ContextCall;

impl Plugin for ContextCall {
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
        cx.emit(&parse_quote!(#facade::__otaru_invoke), quote!(
            target [#target] function [#path] render [#protocol::render] facade [#facade] args [#(#args)*]
        ))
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
impl Plugin for WithContext {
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
                let key = values.parse::<Ident>()?;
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
        let mut bind = Vec::new();
        let mut replace = Vec::new();
        let mut seen = HashSet::new();
        for (name, expr) in operation.bindings {
            if !seen.insert(name.to_string()) {
                return Err(Error::new(name.span(), "duplicate context override"));
            }
            let key = cx.context_key(&name)?;
            let value = cx.expression_plan(expr)?;
            let local = generated(&format!("override_{name}"));
            let ty = &key.ty;
            let entry = key.binding(&local);
            let lookup = &key.lookup;
            bind.push(quote!((#local [#ty] #value)));
            replace.push(quote!(([#lookup] #entry)));
        }
        let body = cx.block_plan(operation.body)?;
        let facade = support_path(cx.engine())?;
        cx.emit(
            &parse_quote!(#facade::__otaru_overlay),
            quote!(
                bind [#(#bind)*] replace [#(#replace)*] body #body
            ),
        )
    }
}
