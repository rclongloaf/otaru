use otaru::prelude::{
    CompileContext,
    ExprTransformPlugin,
    Fragment,
    Operation,
    ParseContext,
    PrefixPlugin,
    SuffixPlugin,
    TransformContext,
};
use syn::{
    Block,
    Expr,
    LitInt,
    Result,
    Stmt,
    Token,
    parse::ParseStream,
    parse_quote,
    punctuated::Punctuated,
};

pub(crate) struct Seconds;
struct DurationLiteral;

impl PrefixPlugin for Seconds {
    type Parsed = LitInt;

    fn keyword(&self) -> &'static str {
        "seconds"
    }

    fn parse(
        &self,
        input: ParseStream<'_>,
        _: &ParseContext<'_>,
    ) -> Result<Option<Operation<LitInt>>> {
        let literal = input.parse::<LitInt>()?;
        Ok(Some(Operation::new(literal).annotate(DurationLiteral)))
    }

    fn lower(&self, literal: LitInt, _: &mut CompileContext<'_>) -> Result<Expr> {
        let seconds = literal.base10_parse::<u64>()?;
        Ok(parse_quote!(::core::time::Duration::from_secs(#seconds)))
    }
}

#[derive(Default)]
pub(crate) struct Settings {
    pub(crate) report_captures: bool,
}

struct BlocksSeen(usize);

pub(crate) struct Twice;

impl PrefixPlugin for Twice {
    type Parsed = Block;

    fn keyword(&self) -> &'static str {
        "twice"
    }

    fn block_form(&self) -> bool {
        true
    }

    fn parse(
        &self,
        input: ParseStream<'_>,
        cx: &ParseContext<'_>,
    ) -> Result<Option<Operation<Block>>> {
        if !input.peek(syn::token::Brace) {
            return Ok(None);
        }
        let body = cx.block(input)?;
        let fragment = Fragment::block(&body);
        Ok(Some(Operation::new(body).with_fragments([fragment])))
    }

    fn lower(&self, body: Block, cx: &mut CompileContext<'_>) -> Result<Expr> {
        if cx
            .engine()
            .config::<Settings>()
            .is_some_and(|settings| settings.report_captures)
        {
            report_captures(&body, cx)?;
        }

        let result = cx.fresh_ident("twice_value");
        let plan = cx.block_plan(body)?;
        let value = cx.embed(plan)?;
        Ok(parse_quote!({
            let #result = { #value };
            #result + #result
        }))
    }
}

fn report_captures(body: &Block, cx: &mut CompileContext<'_>) -> Result<()> {
    let captures = cx.captures(body).require_complete()?;
    let names: Vec<_> = captures.bindings.iter().map(ToString::to_string).collect();

    let count = cx.state::<BlocksSeen>().map_or(1, |state| state.0 + 1);
    cx.set_state(BlocksSeen(count));
    eprintln!("twice #{count} captures {names:?}");

    if let Some(Stmt::Expr(Expr::Macro(expr), None)) = body.stmts.last()
        && cx
            .parsed_operation(&expr.mac)
            .is_some_and(|operation| operation.annotation::<DurationLiteral>().is_some())
    {
        eprintln!("twice #{count} ends in a seconds literal");
    }
    Ok(())
}

pub(crate) struct Clamp;

impl SuffixPlugin for Clamp {
    type Parsed = Punctuated<Expr, Token![,]>;

    fn keyword(&self) -> &'static str {
        "clamp"
    }

    fn parse(&self, input: ParseStream<'_>, cx: &ParseContext<'_>) -> Result<Option<Self::Parsed>> {
        let bounds = cx.call_arguments(input)?;
        if bounds.len() != 2 {
            return Err(input.error("clamp expects two bounds"));
        }
        Ok(Some(bounds))
    }

    fn lower(&self, left: Expr, bounds: Self::Parsed, _: &ParseContext<'_>) -> Result<Expr> {
        Ok(parse_quote!((#left).clamp(#bounds)))
    }
}

pub(crate) struct By;

impl SuffixPlugin for By {
    type Parsed = LitInt;

    fn keyword(&self) -> &'static str {
        "by"
    }

    fn parse(&self, input: ParseStream<'_>, _: &ParseContext<'_>) -> Result<Option<LitInt>> {
        input.parse().map(Some)
    }

    fn lower(&self, left: Expr, factor: LitInt, cx: &ParseContext<'_>) -> Result<Expr> {
        cx.append_call_argument(left, parse_quote!(#factor))
    }
}

pub(crate) struct TraceIf(pub(crate) &'static str);

impl ExprTransformPlugin for TraceIf {
    fn name(&self) -> &'static str {
        self.0
    }

    fn accepts(&self, expr: &Expr, _: &CompileContext<'_>) -> bool {
        matches!(expr, Expr::If(_))
    }

    fn transform(&self, _: &mut Expr, cx: &mut TransformContext<'_, '_>) -> Result<()> {
        let label = self.0;
        cx.after_children(move |expr, _| {
            Ok(parse_quote!({
                ::std::eprintln!("{}", #label);
                #expr
            }))
        });
        Ok(())
    }
}
