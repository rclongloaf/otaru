use proc_macro2::TokenStream;
use quote::{
    format_ident,
    quote,
};
use syn::{
    Error,
    Generics,
    Ident,
    PathArguments,
    Result,
    Token,
    Type,
    TypeParamBound,
    Visibility,
    braced,
    bracketed,
    parse::{
        Parse,
        ParseStream,
        Parser,
    },
    parse_quote,
    punctuated::Punctuated,
};

use crate::{
    lifetimes::{
        Assignments,
        SignatureLifetimes,
    },
    schema::{
        self,
        bracket,
        word,
    },
};

pub(crate) fn expand_args(input: TokenStream) -> Result<TokenStream> {
    schema::parse_input(input, |input, support| {
        Assignments::resolve_schema(input, support, "__otaru_resume_ctx_args", |input| {
            input.parse::<Type>()
        })
    })
}

fn append_bounds(
    bounds: &mut Punctuated<TypeParamBound, Token![+]>,
    extra: &[Type],
    lifetimes: &SignatureLifetimes,
) -> Result<bool> {
    for bound in bounds {
        let TypeParamBound::Trait(bound) = bound else {
            continue;
        };
        let Some(segment) = bound.path.segments.last_mut() else {
            continue;
        };
        if matches!(
            segment.ident.to_string().as_str(),
            "Fn" | "FnMut" | "FnOnce" | "AsyncFn" | "AsyncFnMut" | "AsyncFnOnce"
        ) && let PathArguments::Parenthesized(args) = &mut segment.arguments
        {
            for ty in extra {
                args.inputs.push(parse_quote!(#ty));
            }
            lifetimes.introduce_bound(&mut bound.lifetimes)?;
            return Ok(true);
        }
    }
    Ok(false)
}

fn append_type(ty: &mut Type, extra: &[Type], lifetimes: &SignatureLifetimes) -> Result<bool> {
    match ty {
        Type::FnPtr(ty) if ty.variadic.is_none() => {
            for extra in extra {
                ty.inputs.push(parse_quote!(#extra));
            }
            lifetimes.introduce_bound(&mut ty.lifetimes)?;
            Ok(true)
        }
        Type::ImplTrait(ty) => append_bounds(&mut ty.bounds, extra, lifetimes),
        Type::TraitObject(ty) => append_bounds(&mut ty.bounds, extra, lifetimes),
        Type::Paren(ty) => append_type(&mut ty.elem, extra, lifetimes),
        Type::Group(ty) => append_type(&mut ty.elem, extra, lifetimes),
        Type::Reference(ty) => append_type(&mut ty.elem, extra, lifetimes),
        _ => Ok(false),
    }
}

fn resume(
    input: TokenStream,
    lower: impl FnOnce(ParseStream<'_>, Vec<Type>, SignatureLifetimes) -> Result<TokenStream>,
) -> Result<TokenStream> {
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
            let lifetimes = SignatureLifetimes::read(&state, &schemas, &keys)?;
            let extra = keys
                .iter()
                .enumerate()
                .map(|(index, key)| lifetimes.value_type(index, key, &support))
                .collect();
            lower(&state, extra, lifetimes)
        },
        input,
    )
}

pub(crate) fn resume_args(input: TokenStream) -> Result<TokenStream> {
    resume(input, |input, extra, lifetimes| {
        let mut ty: Type = input.parse()?;
        if !append_type(&mut ty, &extra, &lifetimes)? {
            return Err(Error::new_spanned(
                ty,
                "expected a fn pointer or an Fn or AsyncFn family trait",
            ));
        }
        Ok(quote!(#ty))
    })
}

struct TraitHeader {
    visibility: Visibility,
    name: Ident,
    generics: Generics,
}

impl Parse for TraitHeader {
    fn parse(input: ParseStream<'_>) -> Result<Self> {
        let visibility = input.parse()?;
        input.parse::<Token![trait]>()?;
        Ok(Self {
            visibility,
            name: input.parse()?,
            generics: input.parse()?,
        })
    }
}

pub(crate) fn expand_trait(input: TokenStream) -> Result<TokenStream> {
    schema::parse_input(input, |body, support| {
        let TraitHeader {
            visibility,
            name,
            generics,
        } = body.parse()?;
        body.parse::<Token![=]>()?;
        Assignments::resolve_schema(body, support, "__otaru_resume_ctx_trait", |input| {
            let bounds = Punctuated::<TypeParamBound, Token![+]>::parse_separated_nonempty(input)?;
            Ok(quote!(#visibility trait #name #generics #bounds))
        })
    })
}

pub(crate) fn resume_trait(input: TokenStream) -> Result<TokenStream> {
    resume(input, |input, extra, lifetimes| {
        let TraitHeader {
            visibility,
            name,
            generics,
        } = input.parse()?;
        let mut bounds = Punctuated::<TypeParamBound, Token![+]>::parse_separated_nonempty(input)?;
        if !append_bounds(&mut bounds, &extra, &lifetimes)? {
            return Err(Error::new_spanned(
                bounds,
                "expected a bound from the Fn or AsyncFn family",
            ));
        }
        let callback = format_ident!("__OtaruCallback", span = proc_macro2::Span::mixed_site());
        let mut blanket = generics.clone();
        blanket.params.push(parse_quote!(#callback));
        let (impl_generics, _, _) = blanket.split_for_impl();
        let (_, ty_generics, _) = generics.split_for_impl();
        Ok(quote! {
            #visibility trait #name #generics: #bounds {}
            impl #impl_generics #name #ty_generics for #callback where #callback: #bounds {}
        })
    })
}
