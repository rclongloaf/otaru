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
    LitInt,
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
    SchemaKey,
    prepare_bindings,
    syntax::syntax,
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
    terms: Punctuated<Path, Token![+]>,
}

impl Parse for Options {
    fn parse(input: ParseStream) -> Result<Self> {
        let key: Ident = input.parse()?;
        if key != "context" {
            return Err(Error::new(key.span(), "expected context(Key + Set)"));
        }
        let terms;
        parenthesized!(terms in input);
        Ok(Self {
            terms: Punctuated::parse_terminated(&terms)?,
        })
    }
}

fn callback_options(attribute: &Attribute) -> Result<TokenStream> {
    match &attribute.meta {
        syn::Meta::Path(_) => Ok(TokenStream::new()),
        syn::Meta::List(list) => Ok(list.tokens.clone()),
        syn::Meta::NameValue(_) => {
            Err(Error::new_spanned(attribute, "expected context(Key + Set)"))
        }
    }
}

fn word(input: ParseStream, expected: &str) -> Result<()> {
    let actual: Ident = input.parse()?;
    if actual == expected {
        Ok(())
    } else {
        Err(Error::new(actual.span(), format!("expected {expected}")))
    }
}

#[doc(hidden)]
pub fn schema_resolver_path(macro_crate: &str, resolver: &str) -> Result<Path> {
    let mut path: Path = syn::parse_str(macro_crate)?;
    path.segments
        .push(Ident::new(resolver, Span::call_site()).into());
    Ok(path)
}

/// Resolve an attribute's schema terms through their Rust companions.
pub fn expand_function(
    engine: &Engine,
    attribute_name: &str,
    resume: &Path,
    attrs: TokenStream,
    item: TokenStream,
    default: Option<&[Path]>,
    resolve_term: impl Fn(Path) -> Vec<Path>,
) -> Result<TokenStream> {
    let function: Function = syn::parse2(item.clone())?;
    let facade = crate::compiler::support_path(engine)?;
    let cfg = otaru_engine::configuration_attributes(&function.attributes);
    let resolve = |attrs: TokenStream| -> Result<Vec<Path>> {
        let options: Options = syn::parse2(attrs)?;
        Ok(options.terms.into_iter().flat_map(&resolve_term).collect())
    };
    let explicit_schema =
        || Error::new(Span::call_site(), "specify context(Key + Set) or context()");
    let schema = if attrs.is_empty() {
        default.ok_or_else(explicit_schema)?.to_vec()
    } else {
        resolve(attrs)?
    };
    let mut schemas = vec![schema.clone()];
    for arg in &function.signature.inputs {
        if let FnArg::Typed(arg) = arg
            && let Some(attr) = arg
                .attrs
                .iter()
                .find(|attr| attr.path().is_ident(attribute_name))
        {
            let attrs = callback_options(attr)?;
            schemas.push(if attrs.is_empty() {
                default.ok_or_else(explicit_schema)?;
                schema.clone()
            } else {
                resolve(attrs)?
            });
        }
    }
    let schemas = schemas.into_iter().map(|terms| quote!([#([#terms])*]));
    Ok(quote! {
        #(#[#cfg])*
        #facade::__otaru_resolve_schemas! {
            pending [#(#schemas)*] resolved []
            then [#resume] state { #item }
        }
    })
}

pub fn expand_typed_function(
    engine: &Engine,
    attribute_name: &str,
    resume: &Path,
    attrs: TokenStream,
    item: TokenStream,
) -> Result<TokenStream> {
    expand_function(engine, attribute_name, resume, attrs, item, None, |path| {
        vec![path]
    })
}

/// Complete a contextual function after its key and set companions have resolved.
pub fn resume_typed_function(
    engine: &Engine,
    attribute_name: &str,
    block_name: &str,
    input: TokenStream,
) -> Result<TokenStream> {
    struct Resolved {
        schemas: Vec<Vec<(Path, LitInt, Ident)>>,
        function: Function,
    }

    impl Parse for Resolved {
        fn parse(input: ParseStream) -> Result<Self> {
            word(input, "schemas")?;
            let list;
            bracketed!(list in input);
            let mut schemas = Vec::new();
            while !list.is_empty() {
                let schema;
                bracketed!(schema in list);
                let mut keys = Vec::new();
                while !schema.is_empty() {
                    let key;
                    parenthesized!(key in schema);
                    let path;
                    bracketed!(path in key);
                    keys.push((path.parse()?, key.parse()?, key.parse()?));
                }
                schemas.push(keys);
            }
            word(input, "state")?;
            let item;
            braced!(item in input);
            Ok(Self {
                schemas,
                function: item.parse()?,
            })
        }
    }

    let Resolved { schemas, function } = syn::parse2(input)?;
    let facade = crate::compiler::support_path(engine)?;
    let mut schemas = schemas.into_iter().map(|schema| {
        let mut keys = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        for (term, id, layout) in schema {
            if seen.insert(id.base10_parse::<u64>()?) {
                let marker = quote!(<#term as #facade::ContextSchemaKey<#id>>::Key);
                let ty = match layout.to_string().as_str() {
                    "shared" => parse_quote!(&#facade::ContextTarget<#marker>),
                    "mutable" => parse_quote!(&mut #facade::ContextTarget<#marker>),
                    _ => parse_quote!(#facade::ContextValue<'_, #marker>),
                };
                keys.push(SchemaKey { term, id, ty });
            }
        }
        Ok(keys)
    });
    let missing_schema = || Error::new(Span::call_site(), "missing resolved context schema");
    let schema = schemas.next().ok_or_else(missing_schema)??;
    expand_function_with_schema(
        engine,
        attribute_name,
        block_name,
        function,
        schema,
        |_, _| schemas.next().ok_or_else(missing_schema)?,
    )
}

fn callback_bounds(
    ty: &mut Type,
    generics: &mut syn::Generics,
    extra: &[SchemaKey],
) -> Result<usize> {
    fn extend(
        bounds: &mut Punctuated<TypeParamBound, Token![+]>,
        extra: &[SchemaKey],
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
    schema: &[SchemaKey],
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
    let lowered = args
        .iter()
        .enumerate()
        .map(|(position, name)| {
            if let Some(callback) = callbacks.get(&position) {
                let bindings = callback.schema.iter().enumerate().map(|(index, key)| {
                    let name = generated(&format!("callback_context_{index}"));
                    let id = &key.id;
                    let marker = key.marker(quote!($($facade)+), export_path(facade, &key.term));
                    quote!((#id [#name] [#marker]))
                });
                quote!($($facade)+::__otaru_callback_argument! {
                    render $render schema [#(#bindings)*] arg $#name
                })
            } else {
                quote!($($facade)+::__otaru_value_argument! { render $render arg $#name })
            }
        })
        .collect::<Vec<_>>();
    let required = schema.iter().map(|key| &key.id);
    let arguments = (0..arity).map(|position| {
        if let Some(callback) = callbacks.get(&position) {
            let keys = callback.schema.iter().map(|key| &key.id);
            quote!((callback [#(#keys)*]))
        } else {
            quote!((ordinary))
        }
    });
    let reads = schema.iter().map(|key| {
        let id = &key.id;
        let name = &key
            .term
            .segments
            .last()
            .expect("a path has a segment")
            .ident;
        quote!($($facade)+::__otaru_read_context_argument! { key #id name [#name] })
    });
    quote! {
        #(#[#cfg])*
        #[doc(hidden)]
        #export
        macro_rules! #helper {
            (@context_schema v1 then [$($resume:tt)+] state $state:tt) => {
                $($resume)+! {
                    state $state
                    answer { required [#(#required)*] arguments [#(#arguments)*] }
                }
            };
            (@context_invoke arguments $args:tt then [$($resume:tt)+] state $state:tt) => {
                $($resume)+! { state $state dialect }
            };
            (@otaru_call function [$($target:tt)+] render $render:tt
             facade [$($facade:tt)+] args [#($#args:tt)*]) => {
                $($target)+(#(#lowered,)* #(#reads,)*)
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
    let aliases = &syntax(cx.engine())?.block_macro_facades;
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

fn expand_function_with_schema(
    engine: &Engine,
    attribute_name: &str,
    block_name: &str,
    mut function: Function,
    schema: Vec<SchemaKey>,
    mut callback_schema: impl FnMut(&Attribute, &[SchemaKey]) -> Result<Vec<SchemaKey>>,
) -> Result<TokenStream> {
    let facade = crate::compiler::support_path(engine)?.clone();
    let protocol = engine.protocol();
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
            let extra = callback_schema(&attr, &schema)?;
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
        let id = &key.id;
        let term = &key.term;
        let marker = key.marker(quote!(#facade), quote!(#term));
        entries.push(quote!((#id [#name] [#marker])));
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
            #facade::with_context! {
                @bindings new [#(#entries)*] body { #protocol::render! { plan #plan } }
            }
        }
        #helper
    })
}

struct Standalone {
    values: Vec<(Path, Expr)>,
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
            let name = bindings.call(Path::parse_mod_style)?;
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

#[doc(hidden)]
pub fn expand_typed_block(
    engine: &Engine,
    block_name: &str,
    input: TokenStream,
) -> Result<TokenStream> {
    let mut tokens = input.clone().into_iter();
    if matches!(tokens.next(), Some(proc_macro2::TokenTree::Ident(name)) if name == "context")
        && matches!(tokens.next(), Some(proc_macro2::TokenTree::Group(group)) if group.delimiter() == proc_macro2::Delimiter::Brace)
        && matches!(tokens.next(), Some(proc_macro2::TokenTree::Punct(token)) if token.as_char() == ',')
    {
        return expand_block(engine, block_name, input);
    }

    let protocol = engine.protocol();
    let block = engine.parse_block(input)?;
    let mut cx = CompileContext::new(engine, Vec::new());
    inline_block(&mut cx, block_name)?;
    let plan = cx.plan(block)?;
    Ok(quote!(#protocol::render! { plan #plan }))
}

pub fn expand_block(engine: &Engine, block_name: &str, input: TokenStream) -> Result<TokenStream> {
    let protocol = engine.protocol();
    let facade = crate::compiler::support_path(engine)?;
    let Standalone {
        values,
        visible,
        body,
    } = syn::parse2(input)?;
    let initializers = values
        .into_iter()
        .enumerate()
        .map(|(index, (path, value))| {
            let local = generated(&format!("context_{index}"));
            (path, local, quote!({#value}))
        });
    let bindings = prepare_bindings(initializers);
    let body = engine.parse_block(body)?;
    let mut cx = CompileContext::new(engine, visible);
    inline_block(&mut cx, block_name)?;
    let plan = cx.plan(body)?;
    Ok(quote!(#facade::__otaru_start_block! {
        bindings #bindings render [#protocol::render] body #plan
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn callback_types_keep_their_arity_and_append_context() {
        let context = [SchemaKey {
            term: parse_quote!(Locale),
            id: parse_quote!(0),
            ty: parse_quote!(&'static str),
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
