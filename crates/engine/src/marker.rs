use proc_macro2::{
    Delimiter,
    Group,
    TokenStream,
    TokenTree,
};
use quote::quote;
use syn::LitInt;
use syn::parse::{
    ParseStream,
    Parser,
};

pub(crate) struct Marker {
    pub owner: usize,
    pub index: usize,
}

impl Marker {
    // A delimiter-less group distinguishes compiler markers from a Rust
    // macro with the same spelling and arguments in the source.
    pub fn tokens(&self) -> Group {
        let Self { owner, index } = self;
        Group::new(Delimiter::None, quote!(#owner #index))
    }

    pub fn split(tokens: TokenStream) -> Option<(Self, TokenStream)> {
        let mut tokens = tokens.into_iter();
        let TokenTree::Group(group) = tokens.next()? else {
            return None;
        };
        if group.delimiter() != Delimiter::None {
            return None;
        }
        let marker = (|input: ParseStream| {
            Ok(Self {
                owner: input.parse::<LitInt>()?.base10_parse()?,
                index: input.parse::<LitInt>()?.base10_parse()?,
            })
        })
        .parse2(group.stream())
        .ok()?;
        Some((marker, tokens.collect()))
    }
}
