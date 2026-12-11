use proc_macro2::{
    Span,
    TokenStream,
};
use quote::{
    ToTokens,
    quote,
};
use syn::{
    Error,
    Ident,
    Item,
    LitStr,
    Result,
    Token,
    braced,
    bracketed,
    parse::{
        Parse,
        ParseStream,
        Parser,
    },
    spanned::Spanned,
};

use crate::{
    schema::{
        bracket,
        word,
    },
    scoped,
};

#[derive(Clone)]
pub(crate) struct KeyId {
    pub(crate) fingerprint: syn::LitInt,
    declaration: LitStr,
    description: LitStr,
}

impl Parse for KeyId {
    fn parse(input: ParseStream<'_>) -> Result<Self> {
        let contents;
        syn::parenthesized!(contents in input);
        Ok(Self {
            fingerprint: contents.parse()?,
            declaration: contents.parse()?,
            description: contents.parse()?,
        })
    }
}

impl ToTokens for KeyId {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let Self {
            fingerprint,
            declaration,
            description,
        } = self;
        tokens.extend(quote!((#fingerprint #declaration #description)));
    }
}

impl KeyId {
    pub(crate) fn number(&self) -> Result<u128> {
        self.fingerprint.base10_parse()
    }

    pub(crate) fn with_path(mut self, path: &impl ToTokens) -> Self {
        let tokens = path.to_token_stream();
        let description = format!(
            "`{}` ({})",
            tokens.to_string().replace(' ', ""),
            self.description.value()
        );
        self.description = LitStr::new(&description, path.span());
        self
    }

    pub(crate) fn matches(&self, other: &Self) -> Result<bool> {
        if self.number()? != other.number()? {
            return Ok(false);
        }
        if self.declaration.value() != other.declaration.value() {
            return Err(Error::new(
                other.description.span(),
                format!(
                    "context key identifier collision between {} and {}",
                    self.description.value(),
                    other.description.value()
                ),
            ));
        }
        Ok(true)
    }
}

pub(crate) fn declare(
    args: TokenStream,
    item: TokenStream,
    default_support: syn::Path,
) -> Result<TokenStream> {
    let (binding, support) = Parser::parse2(
        |input: ParseStream<'_>| {
            let binding: syn::TypePath = input.parse()?;
            let support = if input.is_empty() {
                default_support
            } else {
                input.parse::<Token![,]>()?;
                if input.is_empty() {
                    default_support
                } else {
                    word(input, "support")?;
                    input.parse::<Token![=]>()?;
                    let support = input.parse::<syn::Path>()?;
                    if !input.is_empty() {
                        input.parse::<Token![,]>()?;
                    }
                    support
                }
            };
            Ok((binding, support))
        },
        args,
    )?;

    let item: Item = syn::parse2(item)?;
    let (name, generics, attrs) = match &item {
        Item::Struct(item) => (&item.ident, &item.generics, &item.attrs),
        Item::Enum(item) => (&item.ident, &item.generics, &item.attrs),
        _ => {
            return Err(Error::new_spanned(
                item,
                "context_key requires a struct or enum",
            ));
        }
    };
    if !generics.params.is_empty() {
        return Err(Error::new_spanned(
            generics,
            "a context key must name a single type",
        ));
    }
    let cfg = otaru_engine::configuration_attributes(attrs);

    Ok(quote! {
        #item

        #(#[#cfg])*
        impl #support::ContextKey for #name {
            type Binding = #binding;
            const __OTARU_KEY_NAME: &'static str = stringify!(#name);
            const __OTARU_KEY_DESCRIPTION: &'static str = concat!(
                "`", module_path!(), "::", stringify!(#name), "` declared in `",
                file!(), ":", line!(), ":", column!(), "`"
            );
        }
    })
}

pub(crate) fn expand(input: TokenStream) -> Result<TokenStream> {
    Parser::parse2(
        |input: ParseStream<'_>| {
            word(input, "key")?;
            let id: KeyId = input.parse()?;
            word(input, "layout")?;
            let layout: Ident = input.parse()?;
            input.parse::<Token![@]>()?;
            let request: Ident = input.parse()?;
            let command = request.to_string();
            match command.as_str() {
                "bind_key" => {
                    let path: TokenStream = bracket(input)?;
                    let id = id.with_path(&path);
                    let support: TokenStream = bracket(input)?;
                    let seen;
                    bracketed!(seen in input);
                    let message: LitStr = input.parse()?;
                    while !seen.is_empty() {
                        if id.matches(&seen.parse()?)? {
                            return Err(Error::new_spanned(path, message.value()));
                        }
                    }
                    let (next, state) = continuation(input)?;
                    Ok(quote! {
                        #next! { key (#id [#support::ContextValue<'_, #path>] [#path]) state #state }
                    })
                }
                "matches_key" => {
                    let expected: KeyId = input.parse()?;
                    let (next, state) = continuation(input)?;
                    let answer = verdict(id.matches(&expected)?);
                    Ok(quote!(#next! { result #answer state #state }))
                }
                "read_current" | "record" | "remove" => {
                    let marker: syn::Path = bracket(input)?;
                    let (selected, kept) = scoped::select_record(input, &id.with_path(&marker))?;
                    match command.as_str() {
                        "read_current" => {
                            let record = selected.ok_or_else(|| {
                                Error::new_spanned(
                                    &marker,
                                    format!(
                                        "missing context key {}",
                                        quote!(#marker).to_string().replace(' ', "")
                                    ),
                                )
                            })?;
                            let local = record.local.stream();
                            let witness = record.witness();
                            let value = if layout == "mutable" {
                                quote!(&mut *#local)
                            } else {
                                local
                            };
                            Ok(quote! {{
                                let _: ::core::marker::PhantomData<fn() -> #marker> = #witness;
                                #value
                            }})
                        }
                        "record" => {
                            let (next, state) = continuation(input)?;
                            let selected = selected.map(|record| record.tokens());
                            Ok(quote!(#next! { @selected #state [#selected] }))
                        }
                        _ => {
                            word(input, "kept")?;
                            let preceding: TokenStream = bracket(input)?;
                            word(input, "then")?;
                            let next: TokenStream = bracket(input)?;
                            word(input, "args")?;
                            let args;
                            braced!(args in input);
                            let args: TokenStream = args.parse()?;
                            let kept = kept.iter().map(|record| record.tokens());
                            let check = selected.map(|record| {
                                let witness = record.witness();
                                quote!(let _: ::core::marker::PhantomData<fn() -> #marker> = #witness;)
                            });
                            Ok(quote! {{
                                #check
                                #next! { context [#preceding #(#kept)*] payload {#args} }
                            }})
                        }
                    }
                }
                _ => Err(Error::new(request.span(), "unknown typed context request")),
            }
        },
        input,
    )
}

fn continuation(input: ParseStream<'_>) -> Result<(TokenStream, proc_macro2::TokenTree)> {
    word(input, "then")?;
    let next = bracket(input)?;
    word(input, "state")?;
    Ok((next, input.parse()?))
}

pub(crate) fn verdict(matches: bool) -> Ident {
    Ident::new(if matches { "yes" } else { "no" }, Span::call_site())
}
