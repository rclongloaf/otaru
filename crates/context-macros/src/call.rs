use proc_macro2::TokenStream;
use quote::quote;
use syn::{
    Error,
    Expr,
    Result,
    braced,
    bracketed,
    parse::{
        ParseStream,
        Parser,
    },
    parse_quote,
};

use crate::schema::{
    self,
    bracket,
    word,
};

pub(crate) fn expand(input: TokenStream) -> Result<TokenStream> {
    schema::resolve_input(input, "__otaru_resume_call", |input| {
        let call: Expr = input.parse()?;
        match call {
            Expr::Call(_) | Expr::MethodCall(_) => Ok(call),
            _ => Err(Error::new_spanned(
                call,
                "expected a function, closure or method call",
            )),
        }
    })
}

pub(crate) fn resume(input: TokenStream) -> Result<TokenStream> {
    Parser::parse2(
        |input: ParseStream<'_>| {
            word(input, "schemas")?;
            let schemas;
            bracketed!(schemas in input);
            let keys = schema::keys(&schemas)?;
            word(input, "state")?;
            let state;
            braced!(state in input);
            word(&state, "support")?;
            let support: TokenStream = bracket(&state)?;
            let mut call: Expr = state.parse()?;
            let args = match &mut call {
                Expr::Call(call) => &mut call.args,
                Expr::MethodCall(call) => &mut call.args,
                _ => unreachable!("call form was validated before resolving keys"),
            };
            for key in keys {
                let path = key.path;
                let id = key.id.with_path(&path);
                args.push(parse_quote!(#support::__otaru_read_context_argument! { key #id name [#path] at [#path] }));
            }
            Ok(quote!(#call))
        },
        input,
    )
}
