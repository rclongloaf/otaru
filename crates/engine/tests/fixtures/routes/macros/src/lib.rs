use otaru::prelude::{
    CompileContext,
    Engine,
    ExprTransformPlugin,
    Operation,
    ParseContext,
    Plan,
    Predicate,
    PrefixPlugin,
    TransformContext,
    closure,
    finish,
};
use quote::quote;
use syn::{
    Expr,
    Result,
    Stmt,
    bracketed,
    parse::ParseStream,
    parse_quote,
};

struct GetRoute;

impl PrefixPlugin for GetRoute {
    type Parsed = syn::ExprPath;
    fn keyword(&self) -> &'static str {
        "get_route"
    }

    fn parse(
        &self,
        input: ParseStream,
        _: &ParseContext<'_>,
    ) -> Result<Option<Operation<Self::Parsed>>> {
        if !input.peek(syn::token::Bracket) {
            return Ok(None);
        }
        let target;
        bracketed!(target in input);
        Ok(Some(Operation::new(target.parse()?)))
    }

    fn lower(&self, target: Self::Parsed, cx: &mut CompileContext) -> Result<Expr> {
        let predicate = Predicate::test(parse_quote!(crate::is_get), quote!(target [#target]));
        cx.embed(cx.choice_plan(predicate, Plan::raw(quote!(true)), Plan::raw(quote!(false))))
    }
}

struct Literal;
impl PrefixPlugin for Literal {
    type Parsed = proc_macro2::TokenStream;

    fn keyword(&self) -> &'static str {
        "literal"
    }

    fn parse(
        &self,
        input: ParseStream,
        _: &ParseContext<'_>,
    ) -> Result<Option<Operation<Self::Parsed>>> {
        if !input.peek(syn::token::Brace) {
            return Ok(None);
        }
        let tokens;
        syn::braced!(tokens in input);
        Ok(Some(Operation::new(tokens.parse()?)))
    }

    fn lower(&self, tokens: Self::Parsed, _: &mut CompileContext<'_>) -> Result<Expr> {
        let literal = tokens.to_string();
        Ok(parse_quote!(#literal))
    }
}

struct PrependTrace(u8);

impl ExprTransformPlugin for PrependTrace {
    fn name(&self) -> &'static str {
        "prepend trace"
    }

    fn accepts(&self, expr: &Expr, _cx: &CompileContext<'_>) -> bool {
        matches!(expr, Expr::If(_))
    }

    fn transform(&self, expr: &mut Expr, _: &mut TransformContext<'_, '_>) -> Result<()> {
        if let Expr::If(value) = expr {
            let number = self.0;
            let trace: Stmt = parse_quote!(events.push(#number););
            value.then_branch.stmts.insert(0, trace.clone());
            if let Some((_, other)) = &mut value.else_branch
                && let Expr::Block(other) = other.as_mut()
            {
                other.block.stmts.insert(0, trace);
            }
        }
        Ok(())
    }
}

#[proc_macro]
pub fn routes(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    finish((|| {
        let mut engine = Engine::new(parse_quote!(::otaru_protocol));
        closure::install(&mut engine)?;
        engine.register_prefix(GetRoute)?;
        engine.register_prefix(Literal)?;
        let second = engine.register_transform(PrependTrace(2));
        let first = engine.register_transform(PrependTrace(1));
        engine.before(first, second)?;
        let block = engine.parse_block(input.into())?;
        let plan = engine.plan_block(block, Vec::new())?;
        Ok(engine.render(&plan))
    })())
    .into()
}
