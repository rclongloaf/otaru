use std::collections::{
    BTreeMap,
    HashSet,
};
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
use syn::parse::{
    Parse,
    ParseStream,
};
use syn::punctuated::Punctuated;
use syn::{
    Attribute,
    Error,
    Expr,
    FnArg,
    Ident,
    NamedArg,
    Pat,
    Path,
    PathArguments,
    Result,
    Signature,
    Token,
    Type,
    TypeParamBound,
    Visibility,
    braced,
    bracketed,
    parenthesized,
    parse_quote,
};

use otaru_engine::{
    CompileContext,
    Engine,
    generated,
    pattern_names,
};

use crate::compiler::{
    Callback,
    Callbacks,
    ContextKey,
    registry,
};

struct Function {
    attributes: Vec<Attribute>,
    visibility: Visibility,
    signature: Signature,
    body: TokenStream,
}

impl Parse for Function {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let attributes = input.call(Attribute::parse_outer)?;
        let visibility = input.parse()?;
        let signature = input.parse()?;
        let body;
        braced!(body in input);

        Ok(Self {
            attributes,
            visibility,
            signature,
            body: body.parse()?,
        })
    }
}

struct Options {
    schema: Ident,
}

impl Parse for Options {
    fn parse(input: ParseStream) -> Result<Self> {
        if input.is_empty() {
            return Ok(Self {
                schema: Ident::new("Default", Span::call_site()),
            });
        }
        let key: Ident = input.parse()?;
        if key != "context" {
            return Err(Error::new(key.span(), "expected context(Schema)"));
        }
        let schema;
        parenthesized!(schema in input);
        Ok(Self {
            schema: schema.parse()?,
        })
    }
}

fn callback_bounds(
    ty: &mut Type,
    generics: &mut syn::Generics,
    extra: &[ContextKey],
) -> Result<usize> {
    fn extend(
        bounds: &mut Punctuated<TypeParamBound, Token![+]>,
        extra: &[ContextKey],
    ) -> Option<usize> {
        for bound in bounds {
            let TypeParamBound::Trait(bound) = bound else {
                continue;
            };
            let Some(segment) = bound.path.segments.last_mut() else {
                continue;
            };
            if !matches!(
                segment.ident.to_string().as_str(),
                "Fn" | "FnMut" | "FnOnce"
            ) {
                continue;
            }
            let PathArguments::Parenthesized(args) = &mut segment.arguments else {
                continue;
            };
            let arity = args.inputs.len();
            for context in extra {
                args.inputs.push(NamedArg {
                    attrs: Vec::new(),
                    name: None,
                    ty: context.ty.clone(),
                });
            }
            return Some(arity);
        }
        None
    }

    match ty {
        Type::ImplTrait(value) => {
            if let Some(arity) = extend(&mut value.bounds, extra) {
                return Ok(arity);
            }
        }
        Type::FnPtr(value) => {
            let arity = value.inputs.len();
            for key in extra {
                let ty = &key.ty;
                value.inputs.push(parse_quote!(#ty));
            }
            return Ok(arity);
        }
        Type::Path(path) if let Some(name) = path.path.get_ident() => {
            if let Some(parameter) = generics
                .type_params_mut()
                .find(|param| &param.ident == name)
                && let Some(arity) = extend(&mut parameter.bounds, extra)
            {
                return Ok(arity);
            }
            if let Some(clause) = &mut generics.where_clause {
                for predicate in &mut clause.predicates {
                    if let syn::WherePredicate::Type(predicate) = predicate
                        && matches!(&predicate.bounded_ty, Type::Path(ty) if ty.path.is_ident(name))
                        && let Some(arity) = extend(&mut predicate.bounds, extra)
                    {
                        return Ok(arity);
                    }
                }
            }
        }
        _ => {}
    }
    Err(Error::new_spanned(
        ty,
        "a callback with context needs a visible Fn, FnMut, FnOnce or fn signature",
    ))
}

fn export_path(facade: &Path, path: &Path) -> TokenStream {
    if path.leading_colon == facade.leading_colon
        && path.segments.len() > facade.segments.len()
        && path
            .segments
            .iter()
            .zip(&facade.segments)
            .all(|(a, b)| a == b)
    {
        let suffix = path.segments.iter().skip(facade.segments.len());
        quote!($($facade)+ #( :: #suffix )*)
    } else if path.leading_colon.is_none()
        && path
            .segments
            .first()
            .is_some_and(|segment| segment.ident == "crate")
    {
        let suffix = path.segments.iter().skip(1);
        quote!($crate #( :: #suffix )*)
    } else {
        quote!(#path)
    }
}

fn companion(
    function: &Function,
    facade: &Path,
    schema: &[ContextKey],
    callbacks: &BTreeMap<usize, Callback>,
    arity: usize,
) -> TokenStream {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let function_name = &function.signature.ident;
    let helper = format_ident!(
        "__otaru_call_{function_name}_{id}",
        span = Span::mixed_site()
    );
    let vis = &function.visibility;
    let export = matches!(vis, syn::Visibility::Public(_)).then(|| quote!(#[macro_export]));
    let cfg = otaru_engine::configuration_attributes(&function.attributes);
    let args = (0..arity)
        .map(|position| format_ident!("arg{position}"))
        .collect::<Vec<_>>();
    let lowered = args.iter().enumerate().map(|(position, name)| {
        if let Some(callback) = callbacks.get(&position) {
            let bindings = callback.schema.iter().enumerate().map(|(index, key)| {
                let name = generated(&format!("callback_context_{index}"));
                key.binding_with(&name, |path| export_path(facade, path))
            });
            quote!($($facade)+::__otaru_callback_argument! {
                context $env render $render schema [#(#bindings)*] arg $#name
            })
        } else {
            quote!($($facade)+::__otaru_value_argument! { context $env render $render arg $#name })
        }
    }).collect::<Vec<_>>();
    let required = schema.iter().map(|key| &key.id);
    let arguments = (0..arity).map(|position| {
        if let Some(callback) = callbacks.get(&position) {
            let keys = callback.schema.iter().map(|key| &key.id);
            quote!((callback [#(#keys)*]))
        } else {
            quote!((ordinary))
        }
    });
    let lookups = schema.iter().map(|key| export_path(facade, &key.lookup));
    quote! {
        #(#[#cfg])*
        #[doc(hidden)]
        #export
        macro_rules! #helper {
            (@dsl_metadata v1 context_schema then [$($resume:tt)+] state $state:tt) => {
                $($resume)+! {
                    state $state
                    answer { required [#(#required)*] arguments [#(#arguments)*] }
                }
            };
            (@otaru_call context $env:tt function [$($target:tt)+] render $render:tt
             facade [$($facade:tt)+] args [#($#args:tt)*]) => {
                $($target)+(#(#lowered,)* #($($facade)+::__otaru_read! { context $env payload { lookup [#lookups] } },)*)
            };
            (@otaru_call $($input:tt)*) => {
                ::core::compile_error!(::core::concat!("incorrect argument count for call ", ::core::stringify!(#function_name)))
            };
        }
        #(#[#cfg])*
        #[doc(hidden)]
        #[allow(unused_imports)]
        #vis use #helper as #function_name;
    }
}

fn inline_block(cx: &mut CompileContext<'_>, name: &str) -> Result<()> {
    let name = Ident::new(name, Span::call_site());
    let support = crate::compiler::support_path(cx.engine())?;
    let aliases = &registry(cx.engine())?.block_macro_facades;
    let qualified = std::iter::once(support)
        .chain(aliases)
        .filter(|path| path.leading_colon.is_some())
        .map(|path| {
            let mut path = path.clone();
            path.segments.push(name.clone().into());
            path
        })
        .collect::<Vec<_>>();
    cx.inline_block(parse_quote!(#name));
    for path in qualified {
        cx.inline_block(path);
    }
    Ok(())
}

pub fn expand_function(
    engine: &Engine,
    attribute_name: &str,
    block_name: &str,
    attrs: TokenStream,
    item: TokenStream,
) -> Result<TokenStream> {
    let options: Options = syn::parse2(attrs)?;
    let mut function: Function = syn::parse2(item)?;
    let facade = crate::compiler::support_path(engine)?.clone();
    let protocol = engine.protocol();
    let schema = registry(engine)?.schema(&options.schema)?;
    let arity = function.signature.inputs.len();

    let sig = &function.signature;
    if sig.asyncness.is_some()
        || sig.constness.is_some()
        || sig.variadic.is_some()
        || sig.abi.is_some()
        || sig.receiver().is_some()
    {
        return Err(Error::new_spanned(
            sig,
            format!("#[{attribute_name}] requires a synchronous free function"),
        ));
    }

    let mut visible = Vec::new();
    let mut callbacks = BTreeMap::new();
    let mut by_position = BTreeMap::new();
    for (position, arg) in function.signature.inputs.iter_mut().enumerate() {
        let FnArg::Typed(arg) = arg else {
            unreachable!()
        };
        pattern_names(&arg.pat, &mut visible);
        if let Some(index) = arg
            .attrs
            .iter()
            .position(|attribute| attribute.path().is_ident(attribute_name))
        {
            let attr = arg.attrs.remove(index);
            let extra = match &attr.meta {
                syn::Meta::Path(_) => schema.clone(),
                syn::Meta::List(list) if list.tokens.is_empty() => schema.clone(),
                syn::Meta::List(list) => {
                    let options: Options = syn::parse2(list.tokens.clone())?;
                    registry(engine)?.schema(&options.schema)?
                }
                syn::Meta::NameValue(_) => {
                    return Err(Error::new_spanned(
                        attr,
                        format!(
                            "expected #[{attribute_name}] or #[{attribute_name}(context(Schema))]"
                        ),
                    ));
                }
            };
            let Pat::Ident(name) = arg.pat.as_ref() else {
                return Err(Error::new_spanned(
                    &arg.pat,
                    "a callback with context needs a parameter name",
                ));
            };
            let callback = Callback {
                arity: callback_bounds(&mut arg.ty, &mut function.signature.generics, &extra)?,
                schema: extra,
            };
            callbacks.insert(otaru_engine::binding_name(&name.ident), callback.clone());
            by_position.insert(position, callback);
        }
    }
    let mut entries = Vec::new();
    let mut context_names = Vec::new();
    for (index, key) in schema.iter().enumerate() {
        let name = generated(&format!("context_{index}"));
        let ty = &key.ty;
        function.signature.inputs.push(parse_quote!(#name: #ty));
        entries.push(key.binding(&name));
        context_names.push(name);
    }
    let block = engine.parse_block(function.body.clone())?;
    let mut cx = CompileContext::new(engine, visible);
    inline_block(&mut cx, block_name)?;
    cx.set_state(Callbacks(callbacks));
    let plan = cx.plan_host_block(block)?;
    let helper = companion(&function, &facade, &schema, &by_position, arity);
    let attrs = &function.attributes;
    let vis = &function.visibility;
    let sig = &function.signature;
    let name = &sig.ident;
    let profile = cx.profile_entry(quote!(concat!(module_path!(), "::", stringify!(#name))));
    Ok(quote! {
        #(#attrs)* #vis #sig {
            #profile
            #(let _ = &#context_names;)*
            #protocol::render! { context [#(#entries)*] plan #plan }
        }
        #helper
    })
}

struct Standalone {
    values: Vec<(Ident, Expr)>,
    visible: Vec<Ident>,
    body: TokenStream,
}

impl Parse for Standalone {
    fn parse(input: ParseStream) -> Result<Self> {
        let header: Ident = input.parse()?;
        if header != "context" {
            return Err(Error::new(header.span(), "expected context { Key: value }"));
        }
        let bindings;
        braced!(bindings in input);
        let mut values = Vec::new();
        while !bindings.is_empty() {
            let name = bindings.parse()?;
            bindings.parse::<Token![:]>()?;
            values.push((name, bindings.parse()?));
            if !bindings.is_empty() {
                bindings.parse::<Token![,]>()?;
            }
        }
        input.parse::<Token![,]>()?;
        let visible = if input.peek(syn::token::Bracket) {
            let visible;
            bracketed!(visible in input);
            let names = Punctuated::<Ident, Token![,]>::parse_terminated(&visible)?;
            input.parse::<Token![,]>()?;
            names.into_iter().collect()
        } else {
            Vec::new()
        };
        let body;
        braced!(body in input);
        Ok(Self {
            values,
            visible,
            body: body.parse()?,
        })
    }
}

pub fn expand_block(engine: &Engine, block_name: &str, input: TokenStream) -> Result<TokenStream> {
    let protocol = engine.protocol();
    let Standalone {
        values,
        visible,
        body,
    } = syn::parse2(input)?;
    let mut entries = Vec::new();
    let mut statements = Vec::new();
    let mut seen = HashSet::new();
    for (index, (name, value)) in values.into_iter().enumerate() {
        if !seen.insert(name.to_string()) {
            return Err(Error::new(name.span(), "duplicate context binding"));
        }
        let key = registry(engine)?.key(&name)?;
        let local = generated(&format!("context_{index}"));
        let ty = &key.ty;
        statements.push(quote!(let #local: #ty = #value;));
        entries.push(key.binding(&local));
    }
    let body = engine.parse_block(body)?;
    let mut cx = CompileContext::new(engine, visible);
    inline_block(&mut cx, block_name)?;
    let plan = cx.plan(body)?;
    Ok(quote!({
        #(#statements)*
        #protocol::render! { context [#(#entries)*] plan #plan }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn callback_types_keep_their_arity_and_append_context() {
        let context = [ContextKey {
            name: parse_quote!(Locale),
            id: parse_quote!("test::Locale"),
            ty: parse_quote!(&'static str),
            lookup: parse_quote!(crate::lookup_locale),
            pass: parse_quote!(crate::copy_locale),
            save: parse_quote!(crate::copy_locale),
            restore: parse_quote!(crate::copy_locale),
        }];
        let cases: [(Type, Type); 2] = [
            (
                parse_quote!(impl FnOnce(u32) -> bool),
                parse_quote!(impl FnOnce(u32, &'static str) -> bool),
            ),
            (
                parse_quote!(fn(u32) -> bool),
                parse_quote!(fn(u32, &'static str) -> bool),
            ),
        ];
        for (mut callback, expected) in cases {
            let arity = callback_bounds(&mut callback, &mut syn::Generics::default(), &context);
            assert_eq!(arity.unwrap(), 1);
            assert_eq!(callback, expected);
        }
    }
}
