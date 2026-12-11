//! Trailing closure arguments for Rust calls in an Otaru dialect.
#![forbid(unsafe_code)]

use otaru_engine::{
    Engine,
    ParseContext,
    SuffixPlugin,
};
use syn::{
    Expr,
    Result,
    Token,
    parse::ParseStream,
    parse_quote,
};

/// Allow successive `with` clauses to append closure arguments to a call.
pub fn install(engine: &mut Engine) -> Result<()> {
    engine.register_suffix(With)?;
    Ok(())
}

struct With;

impl SuffixPlugin for With {
    type Parsed = Expr;

    fn keyword(&self) -> &'static str {
        "with"
    }

    fn parse(&self, input: ParseStream, cx: &ParseContext<'_>) -> Result<Option<Expr>> {
        if input.peek(syn::token::Brace) {
            let block = cx.block(input)?;
            return Ok(Some(parse_quote!(|| #block)));
        }
        if input.peek(Token![|]) || input.peek(Token![move]) {
            return cx.closure(input).map(Expr::Closure).map(Some);
        }
        Ok(None)
    }

    fn lower(&self, left: Expr, right: Expr, cx: &ParseContext<'_>) -> Result<Expr> {
        cx.append_call_argument(left, right)
    }
}
