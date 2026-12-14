use proc_macro2::{
    Span,
    TokenStream,
};
use quote::{
    format_ident,
    quote,
};
use syn::{
    Expr,
    ExprClosure,
    Result,
    braced,
    bracketed,
    parse::Parser,
};

use crate::schema::{
    bracket,
    keys,
    word,
};

pub(crate) fn expand(input: TokenStream) -> Result<TokenStream> {
    crate::schema::resolve_input(input, "__otaru_resume_ctx", |input| {
        input.parse::<ExprClosure>()
    })
}

pub(crate) fn resume(input: TokenStream) -> Result<TokenStream> {
    Parser::parse2(
        |input: syn::parse::ParseStream<'_>| {
            word(input, "schemas")?;
            let schemas;
            bracketed!(schemas in input);
            let keys = keys(&schemas)?;
            word(input, "state")?;
            let state;
            braced!(state in input);
            word(&state, "support")?;
            let support: TokenStream = bracket(&state)?;
            let ExprClosure {
                attrs,
                lifetimes,
                constness,
                asyncness,
                capture,
                inputs,
                output,
                body,
                ..
            } = state.parse()?;
            let body = match *body {
                Expr::Block(block) if block.label.is_none() && block.attrs.is_empty() => {
                    let statements = block.block.stmts;
                    quote!(#(#statements)*)
                }
                body => quote!(#body),
            };
            let comma = (!inputs.is_empty() && !inputs.trailing_punct()).then(|| quote!(,));
            let aliases = keys.iter().map(|key| key.alias_checks(&support));
            let mut parameters = Vec::new();
            let mut locals = Vec::new();
            let mut bindings = Vec::new();
            for (index, key) in keys.iter().enumerate() {
                let local = format_ident!("__otaru_ctx_{index}", span = Span::mixed_site());
                let id = key.id.clone().with_path(&key.path);
                let marker = key.marker(&support);
                let ty = key.value_type(&support);
                parameters.push(quote!(#local: #ty));
                bindings.push(quote!((#id [#local] [#marker])));
                locals.push(local);
            }
            Ok(quote! {
                #(#attrs)* #lifetimes #constness #asyncness #capture
                |#inputs #comma #(#parameters,)*| #output {
                    #(#aliases)*
                    #(#[allow(unused_mut)] let mut #locals = #locals;)*
                    #support::with_context! { @bindings new [#(#bindings)*] body { #body } }
                }
            })
        },
        input,
    )
}
