use std::collections::HashSet;

use otaru_engine::binding_name;
use proc_macro2::TokenStream;
use quote::{
    format_ident,
    quote,
};
use syn::{
    Ident,
    Result,
    Token,
    braced,
    bracketed,
    ext::IdentExt,
    parenthesized,
    parse::{
        ParseStream,
        Parser,
    },
};

use crate::schema::{
    bracket,
    word,
};

pub(crate) fn finish(input: TokenStream) -> Result<TokenStream> {
    Parser::parse2(
        |input: ParseStream<'_>| {
            word(input, "then")?;
            let next: TokenStream = bracket(input)?;
            word(input, "tail")?;
            let tail;
            braced!(tail in input);
            let tail: TokenStream = tail.parse()?;
            word(input, "locals")?;
            let mut seen = HashSet::new();
            let mut names = names(input)?
                .into_iter()
                .rev()
                .filter(|name| seen.insert(binding_name(name)))
                .collect::<Vec<_>>();
            names.reverse();
            Ok(quote!(#next! { @otaru_visible_locals v1 locals [#(#names)*] input { #tail } }))
        },
        input,
    )
}

pub(crate) fn resolve_captures(input: TokenStream) -> Result<TokenStream> {
    Parser::parse2(
        |input: ParseStream<'_>| {
            input.parse::<Token![@]>()?;
            word(input, "otaru_visible_locals")?;
            word(input, "v1")?;
            word(input, "locals")?;
            let visible = names(input)?;
            let visible = visible.iter().map(binding_name).collect::<HashSet<_>>();
            word(input, "input")?;
            let request;
            braced!(request in input);
            word(&request, "candidates")?;
            let candidates = names(&request)?;
            word(&request, "writes")?;
            let writes;
            bracketed!(writes in request);
            let mut write_error = None;
            while !writes.is_empty() {
                let write;
                parenthesized!(write in writes);
                let name = write.call(Ident::parse_any)?;
                let msg: syn::LitStr = write.parse()?;
                if write_error.is_none() && visible.contains(&binding_name(&name)) {
                    write_error = Some(syn::Error::new(name.span(), msg.value()));
                }
            }
            word(&request, "selector")?;
            let selector: Ident = request.parse()?;
            if let Some(error) = write_error {
                let error = error.into_compile_error();
                return Ok(quote! {
                    macro_rules! #selector {
                        (candidates $_names:tt then $_next:tt state $_state:tt) => { #error };
                    }
                });
            }
            let parameters = (0..candidates.len())
                .map(|index| format_ident!("candidate_{index}"))
                .collect::<Vec<_>>();
            let selected = candidates
                .iter()
                .zip(&parameters)
                .filter_map(|(name, parameter)| {
                    visible.contains(&binding_name(name)).then_some(parameter)
                });
            // Return the caller's tokens through metavariables so the
            // deferred selection preserves their Rust hygiene.
            Ok(quote! {
                macro_rules! #selector {
                    (candidates [#($#parameters:ident)*] then [$($next:tt)+] state $state:tt) => {
                        $($next)+! { @local_captures [#($#selected)*] state $state }
                    };
                }
            })
        },
        input,
    )
}

fn names(input: ParseStream<'_>) -> Result<Vec<Ident>> {
    let list;
    bracketed!(list in input);
    let mut names = Vec::new();
    while !list.is_empty() {
        names.push(list.call(Ident::parse_any)?);
    }
    Ok(names)
}
