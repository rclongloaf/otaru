use std::collections::BTreeMap;
use std::sync::atomic::{
    AtomicUsize,
    Ordering,
};

use proc_macro2::{
    Span,
    TokenStream,
};
use quote::{
    format_ident,
    quote,
};
use syn::{
    Attribute,
    Error,
    Expr,
    ExprCall,
    ExprPath,
    FnArg,
    Meta,
    Pat,
    Path,
    PathArguments,
    Result,
    Signature,
    Token,
    Visibility,
    braced,
    bracketed,
    ext::IdentExt,
    parse::{
        Parse,
        ParseStream,
        Parser,
    },
    parse_quote,
    punctuated::Punctuated,
};

use crate::callback::{
    Callback,
    callback_bounds,
    host,
};
use crate::schema::{
    self,
    Key,
    bracket,
    word,
};

struct Function {
    attrs: Vec<Attribute>,
    vis: Visibility,
    sig: Signature,
    inner_attrs: Vec<Attribute>,
    body: TokenStream,
}

impl Parse for Function {
    fn parse(input: ParseStream<'_>) -> Result<Self> {
        let attrs = input.call(Attribute::parse_outer)?;
        let vis = input.parse()?;
        let sig = input.parse()?;
        let body;
        braced!(body in input);
        Ok(Self {
            attrs,
            vis,
            sig,
            inner_attrs: body.call(Attribute::parse_inner)?,
            body: body.parse()?,
        })
    }
}

fn callback_attribute(arg: &syn::PatType) -> Option<usize> {
    arg.attrs.iter().position(|attr| {
        attr.path()
            .segments
            .last()
            .is_some_and(|segment| segment.ident == "context_attr")
    })
}

pub(crate) fn expand_call(input: TokenStream) -> Result<TokenStream> {
    Parser::parse2(
        |input: ParseStream<'_>| {
            word(input, "support")?;
            let support: TokenStream = bracket(input)?;
            word(input, "call")?;
            let ExprCall { func, args, .. } = bracket(input)?;
            let Expr::Path(function @ ExprPath { qself: None, .. }) = *func else {
                return Err(Error::new_spanned(
                    func,
                    "expected a contextual function path",
                ));
            };
            let mut target = function.path.clone();
            for segment in &mut target.segments {
                segment.arguments = PathArguments::None;
            }
            Ok(quote! {
                #target! {
                    @context_invoke then [#support::__otaru_invoke_with_context]
                    state { function [#function] args [#args] at [#target] }
                }
            })
        },
        input,
    )
}

pub(crate) fn start(
    args: TokenStream,
    item: TokenStream,
    default_support: Path,
) -> Result<TokenStream> {
    let (support, terms) = Parser::parse2(
        |input: ParseStream<'_>| {
            let support = if input.peek(syn::Ident) && input.peek2(Token![=]) {
                word(input, "support")?;
                input.parse::<Token![=]>()?;
                let path = input.call(Path::parse_mod_style)?;
                if !input.is_empty() {
                    input.parse::<Token![,]>()?;
                }
                path
            } else {
                default_support
            };
            let terms = Punctuated::<Path, Token![+]>::parse_terminated(input)?;
            Ok((support, terms))
        },
        args,
    )?;
    let function: Function = syn::parse2(item.clone())?;
    if function.sig.receiver().is_some()
        || function.sig.variadic.is_some()
        || function.sig.abi.is_some()
    {
        return Err(Error::new_spanned(
            function.sig,
            "#[context_attr] requires a Rust free function",
        ));
    }
    let cfg = configuration_attributes(&function);
    let mut schemas = vec![terms.into_iter().collect::<Vec<_>>()];
    for input in &function.sig.inputs {
        let FnArg::Typed(arg) = input else { continue };
        if let Some(position) = callback_attribute(arg) {
            let terms = match &arg.attrs[position].meta {
                Meta::Path(_) => Vec::new(),
                Meta::List(list) => list
                    .parse_args_with(Punctuated::<Path, Token![+]>::parse_terminated)?
                    .into_iter()
                    .collect(),
                meta => {
                    return Err(Error::new_spanned(
                        meta,
                        "expected #[context_attr(Key + Set)]",
                    ));
                }
            };
            schemas.push(terms);
        }
    }
    let schemas = schemas.iter().map(|terms| quote!([#([#terms])*]));
    Ok(quote! {
        #(#cfg)*
        #support::__otaru_resolve_schemas! {
            pending [#(#schemas)*] resolved []
            then [#support::__otaru_resume_context] state { support [#support] #item }
        }
    })
}

pub(crate) fn resume(input: TokenStream) -> Result<TokenStream> {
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
            let mut function: Function = state.parse()?;
            let mut callbacks = BTreeMap::new();
            let mut alias_checks = keys
                .iter()
                .map(|key| key.alias_checks(&support))
                .collect::<TokenStream>();
            for (position, input) in function.sig.inputs.iter_mut().enumerate() {
                let FnArg::Typed(arg) = input else { continue };
                if let Some(attribute) = callback_attribute(arg) {
                    arg.attrs.remove(attribute);
                    if callback_attribute(arg).is_some() {
                        return Err(Error::new_spanned(
                            arg,
                            "only one context schema is allowed per callback",
                        ));
                    }
                    let Pat::Ident(name) = arg.pat.as_ref() else {
                        return Err(Error::new_spanned(
                            &arg.pat,
                            "a callback with context needs a parameter name",
                        ));
                    };
                    let keys = schema::keys(&schemas)?;
                    alias_checks.extend(keys.iter().map(|key| key.alias_checks(&support)));
                    let types: Vec<_> = keys.iter().map(|key| key.value_type(&support)).collect();
                    let arity = callback_bounds(&mut arg.ty, &mut function.sig.generics, &types)?;
                    callbacks.insert(
                        position,
                        Callback {
                            name: name.ident.clone(),
                            arity,
                            keys,
                        },
                    );
                }
            }
            let companion = companion(&function, &support, &keys, &callbacks);
            let body = host(function.body, &function.sig, &support, &callbacks);
            function.body = body;
            let mut bindings = Vec::new();
            let mut locals = Vec::new();
            for (index, key) in keys.iter().enumerate() {
                let local = format_ident!("__otaru_context_{index}", span = Span::mixed_site());
                let id = key.id.clone().with_path(&key.path);
                let marker = key.marker(&support);
                let value = key.value_type(&support);
                function.sig.inputs.push(parse_quote!(#local: #value));
                bindings.push(quote!((#id [#local] [#marker])));
                locals.push(local);
            }
            let Function {
                attrs,
                vis,
                sig,
                inner_attrs,
                body,
            } = function;
            Ok(quote! {
                #(#attrs)* #vis #sig {
                    #(#inner_attrs)*
                    #alias_checks
                    #(let _ = &#locals;)*
                    #support::with_context! {
                        @bindings new [#(#bindings)*] body { #body }
                    }
                }
                #companion
            })
        },
        input,
    )
}

fn companion(
    function: &Function,
    support: &TokenStream,
    keys: &[Key],
    callbacks: &BTreeMap<usize, Callback>,
) -> TokenStream {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let index = NEXT.fetch_add(1, Ordering::Relaxed);
    let name = &function.sig.ident;
    let helper = format_ident!(
        "__otaru_context_call_{}_{index}",
        name.unraw(),
        span = Span::mixed_site()
    );
    let vis = &function.vis;
    let export = matches!(vis, Visibility::Public(_)).then(|| quote!(#[macro_export]));
    let cfg = configuration_attributes(function);
    let ids = keys.iter().map(|key| &key.id);
    let required = keys
        .iter()
        .map(|Key { path, id, .. }| quote!((#id [#path])));
    let (arguments, invocation) = if callbacks.is_empty() {
        (quote!(all_ordinary), TokenStream::new())
    } else {
        let args: Vec<_> = (0..function.sig.inputs.len())
            .map(|position| format_ident!("arg{position}"))
            .collect();
        let arguments = args.iter().enumerate().map(|(position, _)| {
            callbacks.get(&position).map_or_else(
                || quote!((ordinary)),
                |callback| {
                    let keys = callback.keys.iter().map(|key| &key.id);
                    quote!((callback [#(#keys)*]))
                },
            )
        });
        let lowered = args.iter().enumerate().map(|(position, name)| {
            if let Some(callback) = callbacks.get(&position) {
                let bindings = callback.keys.iter().enumerate().map(|(index, key)| {
                    let local = format_ident!(
                        "__otaru_callback_context_{index}",
                        span = Span::mixed_site()
                    );
                    let id = &key.id;
                    let fingerprint = &id.fingerprint;
                    let path = exported_path(&key.path, support);
                    let marker =
                        quote!(<#path as $($facade)+::ContextSchemaKey<#fingerprint>>::Key);
                    quote!((#id [#local] [#marker]))
                });
                quote!($($facade)+::__otaru_callback_argument! {
                    render $render schema [#(#bindings)*] arg $#name
                })
            } else {
                quote!($($facade)+::__otaru_value_argument! { render $render arg $#name })
            }
        });
        let reads = keys.iter().map(|key| {
            let id = &key.id;
            let name = &key
                .path
                .segments
                .last()
                .expect("context key has a name")
                .ident;
            quote!($($facade)+::__otaru_read_context_argument! { key #id name [#name] })
        });
        (
            quote!([#(#arguments)*]),
            quote! {
                (@otaru_call function [$($target:tt)+] render $render:tt
                 facade [$($facade:tt)+] args [#($#args:tt)*]) => {
                    $($target)+(#(#lowered,)* #(#reads,)*)
                };
                (@otaru_call $($input:tt)*) => {
                    ::core::compile_error!(::core::concat!("incorrect argument count for call ", ::core::stringify!(#name)))
                };
            },
        )
    };
    quote! {
        #(#cfg)*
        #[doc(hidden)]
        #export
        macro_rules! #helper {
            (@context_schema v1 then [$($resume:tt)+] state $state:tt) => {
                $($resume)+! {
                    state $state answer { required [#(#ids)*] arguments #arguments }
                }
            };
            (@context_invoke then [$($resume:tt)+] state $state:tt) => {
                $($resume)+! { state $state required [#(#required)*] arguments #arguments }
            };
            #invocation
        }
        #(#cfg)*
        #[doc(hidden)]
        #[allow(unused_imports)]
        #vis use #helper as #name;
    }
}

fn exported_path(path: &Path, support: &TokenStream) -> TokenStream {
    let mut segments = path.segments.iter();
    if path.leading_colon.is_none()
        && segments
            .next()
            .is_some_and(|segment| segment.ident == "crate")
    {
        return quote!($crate #( :: #segments )*);
    }
    if let Ok(support) = syn::parse2::<Path>(support.clone())
        && path.leading_colon.is_some() == support.leading_colon.is_some()
        && path.segments.len() > support.segments.len()
        && path
            .segments
            .iter()
            .zip(&support.segments)
            .all(|(a, b)| a.ident == b.ident)
    {
        let suffix = path.segments.iter().skip(support.segments.len());
        return quote!($($facade)+ #( :: #suffix )*);
    }
    quote!(#path)
}

fn configuration_attributes(function: &Function) -> Vec<TokenStream> {
    fn configuration(meta: &Meta) -> Option<Meta> {
        if meta.path().is_ident("cfg") {
            return Some(meta.clone());
        }
        let Meta::List(list) = meta else { return None };
        if !list.path.is_ident("cfg_attr") {
            return None;
        }
        let args = list
            .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
            .ok()?;
        let mut args = args.iter();
        let condition = args.next()?;
        let attrs = args.filter_map(configuration).collect::<Vec<_>>();
        (!attrs.is_empty()).then(|| parse_quote!(cfg_attr(#condition, #(#attrs),*)))
    }

    function
        .attrs
        .iter()
        .chain(&function.inner_attrs)
        .filter_map(|attr| configuration(&attr.meta))
        .map(|meta| quote!(#[#meta]))
        .collect()
}
