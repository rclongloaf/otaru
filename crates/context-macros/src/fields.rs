use proc_macro2::{
    Span,
    TokenStream,
};
use quote::{
    format_ident,
    quote,
};
use syn::{
    Error,
    Fields,
    Ident,
    ItemStruct,
    Path,
    Result,
    braced,
    bracketed,
    ext::IdentExt,
    parse::Parser,
    parse_quote,
};

use crate::{
    callback::callback_bounds,
    function::{
        attribute_args,
        callback_attribute,
        callback_terms,
    },
    schema::{
        bracket,
        keys,
        word,
    },
    scoped::records,
};

pub(super) fn method_name(field: &Ident) -> Ident {
    format_ident!("__otaru_call_{}", field.unraw(), span = field.span())
}

pub(crate) fn start(args: TokenStream, item: TokenStream) -> Result<TokenStream> {
    start_with_support(args, item, parse_quote!(::otaru_context))
}

pub(crate) fn start_with_support(
    args: TokenStream,
    item: TokenStream,
    default_support: Path,
) -> Result<TokenStream> {
    let (support, facade, terms) = attribute_args(args, default_support)?;
    if let Some(facade) = facade {
        return Err(Error::new_spanned(
            facade,
            "#[context_fields] accepts only a support path",
        ));
    }
    if let Some(term) = terms.first() {
        return Err(Error::new_spanned(
            term,
            "declare context on each field with #[context(...)]",
        ));
    }
    let structure: ItemStruct = syn::parse2(item.clone())?;
    let Fields::Named(fields) = structure.fields else {
        return Err(Error::new_spanned(
            structure,
            "#[context_fields] requires a struct with named fields",
        ));
    };
    let schemas = fields
        .named
        .iter()
        .filter_map(|field| {
            callback_attribute(&field.attrs).map(|index| callback_terms(&field.attrs[index]))
        })
        .collect::<Result<Vec<_>>>()?;
    let schemas = schemas.iter().map(|terms| quote!([#([#terms])*]));
    let cfg = otaru_engine::configuration_attributes(&structure.attrs);
    Ok(quote! {
        #(#[#cfg])*
        #support::__otaru_resolve_schemas! {
            pending [#(#schemas)*] resolved [] then [#support::__otaru_resume_fields]
            state { support [#support] #item }
        }
    })
}

pub(crate) fn resume(input: TokenStream) -> Result<TokenStream> {
    Parser::parse2(
        |input: syn::parse::ParseStream<'_>| {
            word(input, "schemas")?;
            let schemas;
            bracketed!(schemas in input);
            word(input, "state")?;
            let state;
            braced!(state in input);
            word(&state, "support")?;
            let support: TokenStream = bracket(&state)?;
            let mut structure: ItemStruct = state.parse()?;
            let Fields::Named(fields) = &mut structure.fields else {
                unreachable!()
            };
            let mut methods = Vec::new();
            for field in &mut fields.named {
                let Some(index) = callback_attribute(&field.attrs) else {
                    continue;
                };
                field.attrs.remove(index);
                if callback_attribute(&field.attrs).is_some() {
                    return Err(Error::new_spanned(
                        field,
                        "only one context schema is allowed per field",
                    ));
                }
                let keys = keys(&schemas)?;
                let types: Vec<_> = keys.iter().map(|key| key.value_type(&support)).collect();
                let signature = callback_bounds(&mut field.ty, &mut structure.generics, &types)?;
                let receiver = signature.receiver;
                let arguments = signature.inputs;
                let output = signature.output;
                let argument_names: Vec<_> = (0..arguments.len())
                    .map(|index| format_ident!("__otaru_arg_{index}", span = Span::mixed_site()))
                    .collect();
                let values: Vec<_> = (0..keys.len())
                    .map(|index| format_ident!("__otaru_key_{index}", span = Span::mixed_site()))
                    .collect();
                let schema = nested(keys.iter().map(|key| key.marker(&support)));
                let value_types = nested(keys.iter().map(|key| {
                    let marker = key.marker(&support);
                    quote!(#support::ContextValue<'__otaru_ctx, #marker>)
                }));
                let destructure = nested(values.iter().map(|value| quote!(#value)));
                let aliases = keys.iter().map(|key| key.alias_checks(&support));
                let field_name = field.ident.as_ref().expect("named field");
                let method = method_name(field_name);
                let vis = &field.vis;
                let cfg = otaru_engine::configuration_attributes(&field.attrs);
                methods.push(quote! {
                #(#[#cfg])*
                #[doc(hidden)]
                #[inline]
                #vis fn #method<'__otaru_ctx, __OtaruContext, __OtaruIndices>(
                    #receiver, #(#argument_names: #arguments,)* __otaru_context: __OtaruContext
                ) #output
                where __OtaruContext: #support::__field::Select<#schema, __OtaruIndices, Values = #value_types> {
                    #(#aliases)*
                    let #destructure = #support::__field::Select::select(__otaru_context);
                    (self.#field_name)(#(#argument_names,)* #(#values),*)
                }
            });
            }
            let cfg = otaru_engine::configuration_attributes(&structure.attrs);
            let name = &structure.ident;
            let (impl_generics, ty_generics, where_clause) = structure.generics.split_for_impl();
            Ok(quote! {
                #structure
                #(#[#cfg])*
                impl #impl_generics #name #ty_generics #where_clause {
                    #(#methods)*
                }
            })
        },
        input,
    )
}

fn nested(parts: impl DoubleEndedIterator<Item = TokenStream>) -> TokenStream {
    parts
        .rev()
        .fold(quote!(()), |tail, item| quote!((#item, #tail)))
}

pub(crate) fn project_context(input: TokenStream) -> Result<TokenStream> {
    Parser::parse2(
        |input: syn::parse::ParseStream<'_>| {
            word(input, "context")?;
            let records = records(input)?;
            word(input, "support")?;
            let support: TokenStream = bracket(input)?;
            Ok(records.iter().rev().fold(quote!(()), |tail, record| {
                let witness = record.witness();
                let local = record.local.stream();
                quote!(#support::__field::entry(#witness, &mut #local, #tail))
            }))
        },
        input,
    )
}
