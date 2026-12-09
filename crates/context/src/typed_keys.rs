use proc_macro2::{
    Span,
    TokenStream,
};
use quote::quote;
use syn::{
    Error,
    Ident,
    LitInt,
    LitStr,
    Path,
    Result,
    Token,
    braced,
    bracketed,
    parse::{
        ParseStream,
        Parser,
    },
};

use crate::{
    BindingLayout,
    ContextBinding,
    ContextKey,
    WireId,
};

/// Expand a schema query or lexical lookup for a Rust marker.
pub fn expand_context_key<K: ContextKey>(input: TokenStream) -> Result<TokenStream> {
    let layout = K::Binding::LAYOUT;
    let wire = WireId::of::<K>();
    Parser::parse2(
        |input: ParseStream<'_>| {
            input.parse::<Token![@]>()?;
            let command: Ident = input.parse()?;
            if command == "context_keys" {
                word(input, "v2")?;
                let next = next_path(input)?;
                word(input, "state")?;
                let state: proc_macro2::TokenTree = input.parse()?;
                let id = wire.literal(Span::call_site());
                let layout = match layout {
                    BindingLayout::Value => "value",
                    BindingLayout::Shared => "shared",
                    BindingLayout::Mutable => "mutable",
                };
                let layout = Ident::new(layout, Span::call_site());
                return Ok(quote!(#next! { state #state answer [(#id #layout)] }));
            }
            if command == "bind_key" {
                return bind_key(input, wire);
            }
            if command == "matches_key" {
                let expected: LitInt = input.parse()?;
                let result = if expected.base10_parse::<u64>()? == wire.0 {
                    quote!(yes)
                } else {
                    quote!(no)
                };
                let next = next_path(input)?;
                word(input, "state")?;
                let state: proc_macro2::TokenTree = input.parse()?;
                return Ok(quote!(#next! { result #result state #state }));
            }

            let marker = token_group(input)?;
            let name = syn::parse2::<Path>(marker.clone())?
                .segments
                .into_iter()
                .last()
                .expect("a parsed path has at least one segment")
                .ident;
            let env;
            bracketed!(env in input);
            let mut kept = TokenStream::new();
            let mut selected = None;
            while !env.is_empty() {
                let group: proc_macro2::Group = env.parse()?;
                if selected.is_none() && binding_matches(&group, wire) {
                    selected = Some(group);
                } else {
                    kept.extend([proc_macro2::TokenTree::Group(group)]);
                }
            }

            match command.to_string().as_str() {
                "read_current" => {
                    let binding = selected.ok_or_else(|| {
                        Error::new(name.span(), format!("missing context key {name}"))
                    })?;
                    let (local, witness) = Parser::parse2(
                        |tokens: ParseStream<'_>| {
                            tokens.parse::<LitInt>()?;
                            let local = token_group(tokens)?;
                            let witness;
                            braced!(witness in tokens);
                            Ok((local, witness.parse::<Ident>()?))
                        },
                        binding.stream(),
                    )?;
                    let value = if layout == BindingLayout::Mutable {
                        quote!(&mut *#local)
                    } else {
                        quote!(#local)
                    };
                    Ok(quote! {{
                        let _: ::core::marker::PhantomData<fn() -> #marker> = #witness;
                        #value
                    }})
                }
                "remove" => {
                    word(input, "kept")?;
                    let preceding = token_group(input)?;
                    let next = next_path(input)?;
                    word(input, "args")?;
                    let args: proc_macro2::TokenTree = input.parse()?;
                    Ok(quote!(#next! { context [#preceding #kept] payload #args }))
                }
                "record" => {
                    let next = next_path(input)?;
                    word(input, "state")?;
                    let state: proc_macro2::TokenTree = input.parse()?;
                    Ok(quote!(#next! { @selected #state [#selected] }))
                }
                _ => Err(Error::new(command.span(), "unknown typed context request")),
            }
        },
        input,
    )
}

fn bind_key(input: ParseStream<'_>, wire: WireId) -> Result<TokenStream> {
    let path = token_group(input)?;
    let support = token_group(input)?;
    let seen;
    bracketed!(seen in input);
    let duplicate = has_wire(&seen, wire)?;
    let duplicate_message: LitStr = input.parse()?;
    let next = next_path(input)?;
    word(input, "state")?;
    let state: proc_macro2::TokenTree = input.parse()?;
    if duplicate {
        return Err(Error::new_spanned(path, duplicate_message.value()));
    }
    let id = wire.literal(Span::call_site());
    Ok(quote! {
        #next! { key (#id [#support::ContextValue<'_, #path>] [#path]) state #state }
    })
}

fn binding_matches(binding: &proc_macro2::Group, wire: WireId) -> bool {
    binding
        .stream()
        .into_iter()
        .next()
        .and_then(|token| syn::parse2::<LitInt>(token.into()).ok())
        .is_some_and(|id| id.base10_parse::<u64>().is_ok_and(|id| id == wire.0))
}

fn has_wire(input: ParseStream<'_>, wire: WireId) -> Result<bool> {
    let mut found = false;
    while !input.is_empty() {
        found |= input.parse::<LitInt>()?.base10_parse::<u64>()? == wire.0;
    }
    Ok(found)
}

fn token_group(input: ParseStream<'_>) -> Result<TokenStream> {
    let group;
    bracketed!(group in input);
    group.parse()
}

fn next_path(input: ParseStream<'_>) -> Result<TokenStream> {
    word(input, "then")?;
    token_group(input)
}

fn word(input: ParseStream<'_>, expected: &str) -> Result<()> {
    let actual: Ident = input.parse()?;
    if actual == expected {
        Ok(())
    } else {
        Err(Error::new(actual.span(), format!("expected {expected}")))
    }
}
