//! Trailing arguments for Rust calls in an Otaru dialect.
#![forbid(unsafe_code)]

use otaru_engine::{
    Engine,
    ParseContext,
    SuffixPlugin,
};
use syn::{
    Expr,
    Result,
    parse::ParseStream,
};

/// Allow successive `with` clauses to append arguments to a call.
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
        cx.suffix_argument(input).map(Some)
    }

    fn lower(&self, left: Expr, right: Expr, cx: &ParseContext<'_>) -> Result<Expr> {
        let argument = match right {
            Expr::Paren(group) if group.attrs.is_empty() => *group.expr,
            argument => argument,
        };
        cx.append_call_argument(left, argument)
    }
}
