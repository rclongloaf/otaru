use proc_macro2::TokenStream;
use quote::quote;
use syn::{
    Ident,
    Result,
    Token,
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

/// Export a companion proc macro with the same name as a context key.
///
/// Use this at the root of a proc-macro crate. Pass the original key name or
/// its full Rust path, for example `declare_context_key!(keys::Scale)`.
#[macro_export]
macro_rules! declare_context_key {
    (:: $($key:ident)::+ $(,)?) => {
        $crate::declare_context_key!(@path [::] $($key)::+);
    };
    ($($key:ident)::+ $(,)?) => {
        $crate::declare_context_key!(@path [] $($key)::+);
    };
    (@path [$($prefix:tt)*] $module:ident :: $($rest:ident)::+) => {
        $crate::declare_context_key!(@path [$($prefix)* $module::] $($rest)::+);
    };
    (@path [$($prefix:tt)*] $key:ident) => {
        const _: () = $crate::__otaru_check_key_name::<$($prefix)* $key>(stringify!($key));

        #[allow(non_snake_case)]
        #[proc_macro]
        pub fn $key(input: ::proc_macro::TokenStream) -> ::proc_macro::TokenStream {
            $crate::__otaru_expand_declared_key::<$($prefix)* $key>(input.into()).into()
        }
    };
}

pub const fn __otaru_check_key_name<K: ContextKey>(companion: &str) {
    let name = K::__OTARU_KEY_NAME.as_bytes();
    let companion = companion.as_bytes();
    assert!(
        name.len() == companion.len(),
        "a context key companion must use the key's declared name"
    );
    let mut index = 0;
    while index < name.len() {
        assert!(
            name[index] == companion[index],
            "a context key companion must use the key's declared name"
        );
        index += 1;
    }
}

pub fn __otaru_expand_declared_key<K: ContextKey>(input: TokenStream) -> TokenStream {
    let id = WireId::of::<K>();
    let fingerprint = id.fingerprint;
    let declaration = id.declaration();
    let description = id.description;
    let id = quote!((#fingerprint #declaration #description));
    let layout = match K::Binding::LAYOUT {
        BindingLayout::Value => quote!(value),
        BindingLayout::Shared => quote!(shared),
        BindingLayout::Mutable => quote!(mutable),
    };
    Parser::parse2(
        |input: ParseStream<'_>| -> Result<TokenStream> {
            if input.peek(Token![@]) {
                input.parse::<Token![@]>()?;
                keyword(input, "context_keys")?;
                keyword(input, "v2")?;
                keyword(input, "then")?;
                let next;
                bracketed!(next in input);
                let next: TokenStream = next.parse()?;
                keyword(input, "state")?;
                let state: proc_macro2::TokenTree = input.parse()?;
                Ok(quote!(#next! { state #state answer [(#id #layout)] }))
            } else {
                keyword(input, "expand")?;
                let next;
                bracketed!(next in input);
                let next: TokenStream = next.parse()?;
                let request: TokenStream = input.parse()?;
                Ok(quote!(#next! { key #id layout #layout #request }))
            }
        },
        input,
    )
    .unwrap_or_else(|error| error.into_compile_error())
}

fn keyword(input: ParseStream<'_>, expected: &str) -> Result<()> {
    let word: Ident = input.parse()?;
    if word != expected {
        return Err(syn::Error::new(word.span(), format!("expected {expected}")));
    }
    Ok(())
}
