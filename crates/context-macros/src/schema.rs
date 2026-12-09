use std::{
    collections::HashSet,
    sync::atomic::{
        AtomicUsize,
        Ordering,
    },
};

use proc_macro2::{
    Group,
    TokenStream,
};
use quote::{
    format_ident,
    quote,
};
use syn::{
    Error,
    Ident,
    LitInt,
    Path,
    Result,
    Visibility,
    bracketed,
    ext::IdentExt,
    parenthesized,
    parse::{
        ParseStream,
        Parser,
    },
};

pub(crate) struct Key {
    pub(crate) path: Path,
    pub(crate) id: LitInt,
    pub(crate) layout: Ident,
}

impl Key {
    pub(crate) fn marker(&self, support: &TokenStream) -> TokenStream {
        let Self { path, id, .. } = self;
        quote!(<#path as #support::ContextSchemaKey<#id>>::Key)
    }
}

pub(crate) fn keys(input: ParseStream<'_>) -> Result<Vec<Key>> {
    let list;
    bracketed!(list in input);
    let mut keys = Vec::new();
    let mut seen = HashSet::new();
    while !list.is_empty() {
        let key;
        parenthesized!(key in list);
        let path = bracket(&key)?;
        let id: LitInt = key.parse()?;
        let layout = key.parse()?;
        if seen.insert(id.base10_parse::<u64>()?) {
            keys.push(Key { path, id, layout });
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
                let id = &key.id;
                let marker = key.marker(&support);
                quote! {
                    impl #support::ContextSchemaKey<#id> for #name {
                        type Key = #marker;
                    }
                }
            });
            Ok(quote! {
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
            (@bind_key $($input:tt)*) => {
                ::core::compile_error!("expected a context key, found a context set")
            };
            (@matches_key $($input:tt)*) => {
                ::core::compile_error!("expected a context key, found a context set")
            };
            (@read_current $($input:tt)*) => {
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
            let context;
            bracketed!(context in input);
            word(input, "key")?;
            let id: LitInt = input.parse()?;
            let id = id.base10_parse::<u64>()?;
            word(input, "name")?;
            let name: Path = bracket(input)?;

            while !context.is_empty() {
                let binding: Group = context.parse()?;
                let argument = Parser::parse2(
                    |binding: ParseStream<'_>| {
                        let matches = is_key(binding.parse()?, id)?;
                        let local: TokenStream = bracket(binding)?;
                        binding.parse::<TokenStream>()?;
                        Ok(matches.then(|| quote!(#local)))
                    },
                    binding.stream(),
                )?;
                if let Some(argument) = argument {
                    context.parse::<TokenStream>()?;
                    return Ok(argument);
                }
            }
            Err(Error::new_spanned(
                &name,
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
            let id: LitInt = input.parse()?;
            let id = id.base10_parse::<u64>()?;
            word(input, "keys")?;
            let keys;
            bracketed!(keys in input);
            let mut found = false;
            while !keys.is_empty() {
                found |= is_key(keys.parse()?, id)?;
            }
            word(input, "then")?;
            let next: TokenStream = bracket(input)?;
            word(input, "state")?;
            let state: proc_macro2::TokenTree = input.parse()?;
            let result = if found { quote!(yes) } else { quote!(no) };
            Ok(quote!(#next! { result #result state #state }))
        },
        input,
    )
}

fn label(path: &Path) -> String {
    quote!(#path).to_string().replace(' ', "")
}

fn is_key(literal: LitInt, id: u64) -> Result<bool> {
    Ok(literal.base10_parse::<u64>()? == id)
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
