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

pub(super) fn callback_attribute(attrs: &[Attribute]) -> Option<usize> {
    attrs.iter().position(|attr| {
        attr.path()
            .segments
            .last()
            .is_some_and(|segment| segment.ident == "context")
    })
}

pub(super) fn callback_terms(attribute: &Attribute) -> Result<Vec<Path>> {
    match &attribute.meta {
        Meta::Path(_) => Ok(Vec::new()),
        Meta::List(list) => Ok(list
            .parse_args_with(Punctuated::<Path, Token![+]>::parse_terminated)?
            .into_iter()
            .collect()),
        meta => Err(Error::new_spanned(meta, "expected #[context(Key + Set)]")),
    }
}

pub(crate) fn expand_call(input: TokenStream) -> Result<TokenStream> {
    Parser::parse2(
        |input: ParseStream<'_>| {
            word(input, "support")?;
            let support: TokenStream = bracket(input)?;
            word(input, "call")?;
            let ExprCall { func, args, .. } = bracket(input)?;
            let mut receiver = func.as_ref();
            while let Expr::Paren(expr) = receiver {
                receiver = &expr.expr;
            }
            if let Expr::Field(field) = receiver {
                let syn::Member::Named(name) = &field.member else {
                    return Err(Error::new_spanned(field, "expected a named context field"));
                };
                let receiver = &field.base;
                let method = crate::fields::method_name(name);
                let args = args.iter();
                return Ok(quote! {
                    (#receiver).#method(#(#args,)* #support::with_current_context! {
                        then [#support::__otaru_project_field_context] tail { support [#support] }
                    })
                });
            }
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

pub(super) fn attribute_args(
    args: TokenStream,
    default_support: Path,
) -> Result<(Path, Option<Path>, Vec<Path>)> {
    fn option(input: ParseStream<'_>, name: &str) -> Result<Option<Path>> {
        let fork = input.fork();
        if !fork.peek(syn::Ident) || !fork.peek2(Token![=]) || fork.parse::<syn::Ident>()? != name {
            return Ok(None);
        }
        word(input, name)?;
        input.parse::<Token![=]>()?;
        let path = input.call(Path::parse_mod_style)?;
        if !input.is_empty() {
            input.parse::<Token![,]>()?;
        }
        Ok(Some(path))
    }

    Parser::parse2(
        |input: ParseStream<'_>| {
            let support = option(input, "support")?.unwrap_or(default_support);
            let facade = option(input, "facade")?;
            let terms = Punctuated::<Path, Token![+]>::parse_terminated(input)?;
            Ok((support, facade, terms.into_iter().collect()))
        },
        args,
    )
}

pub(crate) fn start(
    args: TokenStream,
    item: TokenStream,
    default_support: Path,
) -> Result<TokenStream> {
    let (support, facade, terms) = attribute_args(args, default_support)?;
    start_function(item, support, facade, Some(terms))
}

pub(crate) fn start_args(
    args: TokenStream,
    item: TokenStream,
    default_support: Path,
) -> Result<TokenStream> {
    let (support, facade, terms) = attribute_args(args, default_support)?;
    if let Some(term) = terms.first() {
        return Err(Error::new_spanned(
            term,
            "use #[context(...)] for the function's own context",
        ));
    }
    start_function(item, support, facade, None)
}

fn start_function(
    item: TokenStream,
    support: Path,
    facade: Option<Path>,
    terms: Option<Vec<Path>>,
) -> Result<TokenStream> {
    let function: Function = syn::parse2(item.clone())?;
    if function.sig.receiver().is_some()
        || function.sig.variadic.is_some()
        || function.sig.abi.is_some()
    {
        return Err(Error::new_spanned(
            function.sig,
            "#[context] requires a Rust free function",
        ));
    }
    let cfg = configuration_attributes(&function);
    let opens_context = terms.is_some();
    let facade = facade.as_ref().unwrap_or(&support);
    let mut schemas: Vec<_> = terms.into_iter().collect();
    for input in &function.sig.inputs {
        let FnArg::Typed(arg) = input else { continue };
        if let Some(position) = callback_attribute(&arg.attrs) {
            schemas.push(callback_terms(&arg.attrs[position])?);
        }
    }
    let schemas = schemas.iter().map(|terms| quote!([#([#terms])*]));
    Ok(quote! {
        #(#cfg)*
        #support::__otaru_resolve_schemas! {
            pending [#(#schemas)*] resolved []
            then [#support::__otaru_resume_context]
            state { support [#support] facade [#facade] opens_context #opens_context #item }
        }
    })
}

pub(crate) fn resume(input: TokenStream) -> Result<TokenStream> {
    Parser::parse2(
        |input: ParseStream<'_>| {
            word(input, "schemas")?;
            let schemas;
            bracketed!(schemas in input);
            word(input, "state")?;
            let state;
            braced!(state in input);
            word(&state, "support")?;
            let support: TokenStream = bracket(&state)?;
            word(&state, "facade")?;
            let facade: TokenStream = bracket(&state)?;
            word(&state, "opens_context")?;
            let opens_context: syn::LitBool = state.parse()?;
            let opens_context = opens_context.value;
            let keys = if opens_context {
                schema::keys(&schemas)?
            } else {
                Vec::new()
            };
            let mut function: Function = state.parse()?;
            let mut callbacks = BTreeMap::new();
            let mut alias_checks = keys
                .iter()
                .map(|key| key.alias_checks(&support))
                .collect::<TokenStream>();
            for (position, input) in function.sig.inputs.iter_mut().enumerate() {
                let FnArg::Typed(arg) = input else { continue };
                if let Some(attribute) = callback_attribute(&arg.attrs) {
                    arg.attrs.remove(attribute);
                    if callback_attribute(&arg.attrs).is_some() {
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
                    callback_bounds(&mut arg.ty, &mut function.sig.generics, &types)?;
                    callbacks.insert(
                        position,
                        Callback {
                            name: name.ident.clone(),
                            keys,
                        },
                    );
                }
            }
            let companion = companion(&function, &keys, &callbacks);
            let mut bindings = Vec::new();
            let mut locals = Vec::new();
            for (index, key) in keys.iter().enumerate() {
                let local = format_ident!("__otaru_context_{index}", span = Span::mixed_site());
                let id = key.id.clone().with_path(&key.path);
                let marker = key.marker(&support);
                let value = key.value_type(&support);
                function
                    .sig
                    .inputs
                    .push(parse_quote!(#[allow(unused_mut)] mut #local: #value));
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
            let local_companions = callbacks.values().map(local_companion);
            let mut visible = Vec::new();
            for input in &sig.inputs {
                if let FnArg::Typed(arg) = input {
                    otaru_engine::pattern_names(&arg.pat, &mut visible);
                }
            }
            let name = &sig.ident;
            let body = quote! {
                #facade::__otaru_context_host! {
                    support [#support] name [#name] visible [#(#visible)*] body { #body }
                }
            };
            let body = if opens_context {
                quote! {
                    #support::with_context! { @bindings new [#(#bindings)*] body { #body } }
                }
            } else {
                body
            };
            Ok(quote! {
                #(#attrs)* #vis #sig {
                    #(#inner_attrs)*
                    #alias_checks
                    #(let _ = &#locals;)*
                    #(#local_companions)*
                    #body
                }
                #companion
            })
        },
        input,
    )
}

fn local_companion(callback: &Callback) -> TokenStream {
    let name = &callback.name;
    let ids = callback.keys.iter().map(|key| &key.id);
    let required = callback
        .keys
        .iter()
        .map(|Key { path, id, .. }| quote!((#id [#path])));
    quote! {
        #[allow(unused_macros)]
        macro_rules! #name {
            (@context_schema v1 then [$($resume:tt)+] state $state:tt) => {
                $($resume)+! { state $state answer { required [#(#ids)*] arguments all_ordinary } }
            };
            (@context_invoke then [$($resume:tt)+] state $state:tt) => {
                $($resume)+! { state $state required [#(#required)*] }
            };
        }
    }
}

fn companion(
    function: &Function,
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
    let arguments = if callbacks.is_empty() {
        quote!(all_ordinary)
    } else {
        let arguments = (0..function.sig.inputs.len()).map(|position| {
            callbacks.get(&position).map_or_else(
                || quote!((ordinary)),
                |callback| {
                    let keys = callback.keys.iter().map(|key| &key.id);
                    quote!((callback [#(#keys)*]))
                },
            )
        });
        quote!([#(#arguments)*])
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
                $($resume)+! { state $state required [#(#required)*] }
            };

        }
        #(#cfg)*
        #[doc(hidden)]
        #[allow(unused_imports)]
        #vis use #helper as #name;
    }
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
