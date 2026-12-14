use std::{
    collections::HashMap,
    sync::atomic::{
        AtomicUsize,
        Ordering,
    },
};

use proc_macro2::TokenStream;
use quote::{
    format_ident,
    quote,
};
use syn::{
    Error,
    Ident,
    Lifetime,
    Path,
    Result,
    Token,
    Visibility,
    bracketed,
    ext::IdentExt,
    parenthesized,
    parse::{
        ParseStream,
        Parser,
    },
    punctuated::Punctuated,
};

use crate::{
    key::{
        KeyId,
        verdict,
    },
    scoped,
};

pub(crate) struct Key {
    pub(crate) path: Path,
    pub(crate) id: KeyId,
    aliases: Vec<Path>,
    pub(crate) layout: Ident,
}

impl Key {
    pub(crate) fn marker(&self, support: &TokenStream) -> TokenStream {
        let Self { path, id, .. } = self;
        let fingerprint = &id.fingerprint;
        quote!(<#path as #support::ContextSchemaKey<#fingerprint>>::Key)
    }

    pub(crate) fn alias_checks(&self, support: &TokenStream) -> TokenStream {
        let marker = self.marker(support);
        let id = &self.id.fingerprint;
        let aliases = &self.aliases;
        quote! {
            #(
                let _: ::core::marker::PhantomData<fn() -> #marker> =
                    ::core::marker::PhantomData::<fn() -> <#aliases as #support::ContextSchemaKey<#id>>::Key>;
            )*
        }
    }

    pub(crate) fn value_type(&self, support: &TokenStream) -> syn::Type {
        let marker = self.marker(support);
        if self.layout == "shared" || self.layout == "mutable" {
            self.reference_type(support, &marker, None)
        } else {
            syn::parse_quote!(#support::ContextValue<'_, #marker>)
        }
    }

    pub(crate) fn reference_type(
        &self,
        support: &TokenStream,
        marker: &impl quote::ToTokens,
        lifetime: Option<&Lifetime>,
    ) -> syn::Type {
        let mutable = (self.layout == "mutable").then(|| quote!(mut));
        syn::parse_quote!(&#lifetime #mutable #support::ContextTarget<#marker>)
    }
}

pub(crate) fn keys(input: ParseStream<'_>) -> Result<Vec<Key>> {
    let list;
    bracketed!(list in input);
    let mut keys: Vec<Key> = Vec::new();
    let mut seen: HashMap<u128, usize> = HashMap::new();
    while !list.is_empty() {
        let key;
        parenthesized!(key in list);
        let path = bracket(&key)?;
        let id: KeyId = key.parse()?;
        let layout = key.parse()?;
        let number = id.number()?;
        if let Some(&index) = seen.get(&number) {
            let first = &mut keys[index];
            first
                .id
                .clone()
                .with_path(&first.path)
                .matches(&id.with_path(&path))?;
            first.aliases.push(path);
        } else {
            seen.insert(number, keys.len());
            keys.push(Key {
                path,
                id,
                layout,
                aliases: Vec::new(),
            });
        }
    }
    Ok(keys)
}

pub(crate) fn define_set(input: TokenStream) -> Result<TokenStream> {
    Parser::parse2(
        |input: ParseStream<'_>| {
            word(input, "support")?;
            let support: TokenStream = bracket(input)?;
            word(input, "keys")?;
            let keys = keys(input)?;
            word(input, "visibility")?;
            let visibility: Visibility = bracket(input)?;
            word(input, "name")?;
            let name: Ident = input.parse()?;
            let module = format_ident!("__otaru_context_set_{}", name.unraw());
            let companion = set_companion(&name, &visibility, &keys);
            let members = keys.iter().map(|key| {
                let id = &key.id.fingerprint;
                let marker = key.marker(&support);
                quote! {
                    impl #support::ContextSchemaKey<#id> for #name {
                        type Key = #marker;
                    }
                }
            });
            let checks = keys.iter().map(|key| key.alias_checks(&support));
            Ok(quote! {
                const _: () = { #(#checks)* };
                #[doc(hidden)]
                #[allow(non_snake_case)]
                mod #module {
                    pub enum Set {}
                }
                #[doc(hidden)]
                #[allow(non_camel_case_types)]
                #visibility type #name = #module::Set;
                #(#members)*
                #companion
            })
        },
        input,
    )
}

fn set_companion(name: &Ident, visibility: &Visibility, keys: &[Key]) -> TokenStream {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let export = matches!(visibility, Visibility::Public(_));
    let helper = if export {
        let index = NEXT.fetch_add(1, Ordering::Relaxed);
        format_ident!("__otaru_context_set_macro_{}_{index}", name.unraw())
    } else {
        name.clone()
    };
    let export_attr = export.then(|| quote!(#[doc(hidden)] #[macro_export]));
    let reexport = export.then(|| quote!(#visibility use #helper as #name;));
    let ids = keys.iter().map(|key| {
        let Key { id, layout, .. } = key;
        quote!((#id #layout))
    });
    quote! {
        #export_attr
        macro_rules! #helper {
            (@context_keys v2 then [$($next:tt)+] state $state:tt) => {
                $($next)+! { state $state answer [#(#ids)*] }
            };
            (expand $expand:tt $($input:tt)*) => {
                ::core::compile_error!("expected a context key, found a context set")
            };
        }
        #reexport
    }
}

pub(crate) fn read_argument(input: TokenStream) -> Result<TokenStream> {
    Parser::parse2(
        |input: ParseStream<'_>| {
            word(input, "context")?;
            let context = scoped::records(input)?;
            word(input, "key")?;
            let id: KeyId = input.parse()?;
            word(input, "name")?;
            let name: Path = bracket(input)?;
            let id = id.with_path(&name);
            let site: TokenStream = if input.is_empty() {
                quote!(#name)
            } else {
                word(input, "at")?;
                bracket(input)?
            };
            for record in context {
                if id.matches(&record.id)? {
                    return Ok(record.local.stream());
                }
            }
            Err(Error::new_spanned(
                site,
                format!("missing context key {}", label(&name)),
            ))
        },
        input,
    )
}

pub(crate) fn contains_key(input: TokenStream) -> Result<TokenStream> {
    Parser::parse2(
        |input: ParseStream<'_>| {
            word(input, "key")?;
            let id: KeyId = input.parse()?;
            word(input, "keys")?;
            let keys;
            bracketed!(keys in input);
            let mut found = false;
            while !keys.is_empty() {
                found |= id.matches(&keys.parse()?)?;
            }
            word(input, "then")?;
            let next: TokenStream = bracket(input)?;
            word(input, "state")?;
            let state: proc_macro2::TokenTree = input.parse()?;
            let result = verdict(found);
            Ok(quote!(#next! { result #result state #state }))
        },
        input,
    )
}

fn label(path: &Path) -> String {
    quote!(#path).to_string().replace(' ', "")
}

pub(crate) fn resolve_input<T: quote::ToTokens>(
    input: TokenStream,
    next: &str,
    parse: impl FnOnce(ParseStream<'_>) -> Result<T>,
) -> Result<TokenStream> {
    parse_input(input, |body, support| {
        resolve_schema(body, support, next, parse)
    })
}

pub(crate) fn parse_input(
    input: TokenStream,
    parse: impl FnOnce(ParseStream<'_>, &TokenStream) -> Result<TokenStream>,
) -> Result<TokenStream> {
    Parser::parse2(
        |input: ParseStream<'_>| {
            word(input, "support")?;
            let support: TokenStream = bracket(input)?;
            let body;
            bracketed!(body in input);
            parse(&body, &support)
        },
        input,
    )
}

fn resolve_schema<T: quote::ToTokens>(
    input: ParseStream<'_>,
    support: &TokenStream,
    next: &str,
    parse: impl FnOnce(ParseStream<'_>) -> Result<T>,
) -> Result<TokenStream> {
    let terms = Punctuated::<Path, Token![+]>::parse_separated_nonempty(input)?;
    input.parse::<Token![,]>()?;
    let payload = parse(input)?;
    finish_input(input)?;
    Ok(resolve(support, next, &terms, &[], quote!(#payload)))
}

pub(crate) fn finish_input(input: ParseStream<'_>) -> Result<()> {
    if input.peek(Token![,]) {
        input.parse::<Token![,]>()?;
    }
    if !input.is_empty() {
        return Err(input.error("unexpected tokens after context operation"));
    }
    Ok(())
}

pub(crate) fn resolve(
    support: &TokenStream,
    next: &str,
    terms: &Punctuated<Path, Token![+]>,
    additional_keys: &[&Path],
    state: TokenStream,
) -> TokenStream {
    let next = format_ident!("{next}");
    let terms = terms.iter();
    quote! {
        #support::__otaru_resolve_schemas! {
            pending [[#([#terms])*] #([[#additional_keys]])*] resolved []
            then [#support::#next]
            state { support [#support] #state }
        }
    }
}

pub(crate) fn bracket<T: syn::parse::Parse>(input: ParseStream<'_>) -> Result<T> {
    let group;
    bracketed!(group in input);
    group.parse()
}

pub(crate) fn word(input: ParseStream<'_>, expected: &str) -> Result<()> {
    let actual: Ident = input.parse()?;
    if actual == expected {
        Ok(())
    } else {
        Err(Error::new(actual.span(), format!("expected {expected}")))
    }
}
