use std::sync::atomic::{
    AtomicUsize,
    Ordering,
};

use proc_macro2::{
    Group,
    Span,
    TokenStream,
    TokenTree,
};
use quote::{
    format_ident,
    quote,
};
use syn::{
    Error,
    Expr,
    Ident,
    Path,
    Result,
    Token,
    Type,
    braced,
    bracketed,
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

pub(crate) fn expand(input: TokenStream) -> Result<TokenStream> {
    Parser::parse2(
        |input: ParseStream<'_>| {
            word(input, "mode")?;
            let mode: Ident = input.parse()?;
            if mode != "new" && mode != "merge" {
                return Err(Error::new(mode.span(), "expected new or merge"));
            }
            word(input, "support")?;
            let support: TokenStream = bracket(input)?;
            word(input, "bindings")?;
            let bindings;
            braced!(bindings in input);
            let mut entries = Vec::new();
            while !bindings.is_empty() {
                let path = bindings.call(Path::parse_mod_style)?;
                bindings.parse::<Token![:]>()?;
                let value: Expr = bindings.parse()?;
                let local = format_ident!(
                    "__otaru_binding_{}",
                    entries.len(),
                    span = Span::mixed_site()
                );
                entries.push(quote!(([#path] [#local] {#value})));
                if !bindings.is_empty() {
                    bindings.parse::<Token![,]>()?;
                }
            }
            word(input, "body")?;
            let content;
            braced!(content in input);
            let body: TokenStream = content.parse()?;
            Ok(quote! {
                #support::__otaru_bind_paths! {
                    bindings [#(#entries)*] support [#support]
                    duplicate "duplicate context binding"
                    then [#support::__otaru_rust_context_body] state { mode #mode body { #body } }
                }
            })
        },
        input,
    )
}

pub(crate) fn install(input: TokenStream) -> Result<TokenStream> {
    static NEXT_WITNESS: AtomicUsize = AtomicUsize::new(0);

    Parser::parse2(
        |input: ParseStream<'_>| {
            word(input, "bindings")?;
            let bindings;
            bracketed!(bindings in input);
            word(input, "then")?;
            let next: TokenStream = bracket(input)?;
            word(input, "body")?;
            let body: Group = input.parse()?;

            let mut records = Vec::new();
            let mut witnesses = Vec::new();
            while !bindings.is_empty() {
                let record;
                parenthesized!(record in bindings);
                let id: syn::LitInt = record.parse()?;
                let local: Group = record.parse()?;
                // New typed bindings carry a type in brackets. Inherited
                // bindings already carry the local witness in braces.
                let key = if record.peek(syn::token::Bracket) {
                    let marker: Type = bracket(&record)?;
                    let index = NEXT_WITNESS.fetch_add(1, Ordering::Relaxed);
                    let witness = format_ident!("__OTARU_KEY_{index}", span = Span::mixed_site());
                    witnesses.push(quote! {
                        const #witness: ::core::marker::PhantomData<fn() -> #marker> =
                            ::core::marker::PhantomData;
                    });
                    quote!({#witness})
                } else {
                    let witness;
                    braced!(witness in record);
                    let witness: Ident = witness.parse()?;
                    quote!({#witness})
                };
                records.push(quote!((#id #local #key)));
            }

            // Resolve marker types outside the user's block, where an import
            // could shadow the spelling from the binding.
            Ok(quote! {{
                #(#witnesses)*
                { #next! { [$] context [#(#records)*] body #body } }
            }})
        },
        input,
    )
}

fn records(input: ParseStream<'_>) -> Result<Vec<(u64, Group)>> {
    let list;
    bracketed!(list in input);
    let mut records = Vec::new();
    while !list.is_empty() {
        let group: Group = list.parse()?;
        let id = Parser::parse2(
            |tokens: ParseStream<'_>| {
                let id = tokens.parse::<syn::LitInt>()?.base10_parse::<u64>()?;
                tokens.parse::<TokenStream>()?;
                Ok(id)
            },
            group.stream(),
        )?;
        records.push((id, group));
    }
    Ok(records)
}

pub(crate) fn merge(input: TokenStream) -> Result<TokenStream> {
    Parser::parse2(
        |input: ParseStream<'_>| {
            word(input, "context")?;
            let ambient = records(input)?;
            word(input, "replace")?;
            let replacements = records(input)?;
            word(input, "then")?;
            let next: TokenStream = bracket(input)?;
            word(input, "args")?;
            let args;
            braced!(args in input);
            let args: TokenStream = args.parse()?;
            let ids: std::collections::BTreeSet<_> =
                replacements.iter().map(|(id, _)| *id).collect();
            let inherited = ambient.into_iter().filter(|(id, _)| !ids.contains(id));
            let bindings = replacements
                .into_iter()
                .chain(inherited)
                .map(|(_, record)| record);
            Ok(quote!(#next! { context [#(#bindings)*] #args }))
        },
        input,
    )
}

pub(crate) fn capture(input: TokenStream) -> Result<TokenStream> {
    static NEXT_CHOICE: AtomicUsize = AtomicUsize::new(0);

    fn instantiate(template: TokenStream, wire: u64, index: usize) -> TokenStream {
        template
            .into_iter()
            .map(|token| {
                let TokenTree::Group(group) = token else {
                    return token;
                };
                let stream = group.stream();
                if group.delimiter() == proc_macro2::Delimiter::Bracket {
                    let mut tokens = stream.clone().into_iter();
                    if let Some(TokenTree::Punct(at)) = tokens.next()
                        && at.as_char() == '@'
                        && let Some(TokenTree::Ident(kind)) = tokens.next()
                    {
                        if kind == "context_wire" && tokens.next().is_none() {
                            return TokenTree::Literal(proc_macro2::Literal::u64_unsuffixed(wire));
                        }
                        if kind == "predicate"
                            && let Some(TokenTree::Ident(name)) = tokens.next()
                            && tokens.next().is_none()
                        {
                            return TokenTree::Ident(format_ident!("{name}_{index}"));
                        }
                    }
                }
                let mut expanded = Group::new(group.delimiter(), instantiate(stream, wire, index));
                expanded.set_span(group.span());
                TokenTree::Group(expanded)
            })
            .collect()
    }

    Parser::parse2(
        |input: ParseStream<'_>| {
            word(input, "context")?;
            let ambient = records(input)?;
            word(input, "predicate")?;
            let plan: TokenStream = bracket(input)?;
            let plan = quote!([#plan]);
            word(input, "excluded")?;
            let ids;
            bracketed!(ids in input);
            let mut excluded = Vec::new();
            while !ids.is_empty() {
                excluded.push(ids.parse::<syn::LitInt>()?.base10_parse::<u64>()?);
            }
            word(input, "then")?;
            let next: TokenStream = bracket(input)?;
            word(input, "args")?;
            let args;
            braced!(args in input);
            let args: TokenStream = args.parse()?;
            let entries = ambient
                .into_iter()
                .filter(|(id, _)| !excluded.contains(id))
                .map(|(id, record)| {
                    let index = NEXT_CHOICE.fetch_add(1, Ordering::Relaxed);
                    let choice =
                        format_ident!("__otaru_capture_result_{index}", span = Span::mixed_site());
                    let test = instantiate(plan.clone(), id, index);
                    quote!((#choice #test #record))
                });
            Ok(quote!(#next! { entries [#(#entries)*] #args }))
        },
        input,
    )
}
