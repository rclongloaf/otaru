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
    Meta,
    Path,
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
            "#[context] requires a Rust free function",
        ));
    }
    let cfg = configuration_attributes(&function);
    let terms = terms.iter();
    Ok(quote! {
        #(#cfg)*
        #support::__otaru_resolve_schemas! {
            pending [[#([#terms])*]] resolved []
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
            let companion = companion(&function, &keys);
            let mut bindings = Vec::new();
            let mut locals = Vec::new();
            for (index, key) in keys.iter().enumerate() {
                let local = format_ident!("__otaru_context_{index}", span = Span::mixed_site());
                let id = &key.id;
                let marker = key.marker(&support);
                let value = match key.layout.to_string().as_str() {
                    "shared" => quote!(&#support::ContextTarget<#marker>),
                    "mutable" => quote!(&mut #support::ContextTarget<#marker>),
                    _ => quote!(#support::ContextValue<'_, #marker>),
                };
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

fn companion(function: &Function, keys: &[Key]) -> TokenStream {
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
    quote! {
        #(#cfg)*
        #[doc(hidden)]
        #export
        macro_rules! #helper {
            (@context_schema v1 then [$($resume:tt)+] state $state:tt) => {
                $($resume)+! {
                    state $state answer { required [#(#ids)*] arguments all_ordinary }
                }
            };
            (@context_invoke arguments $args:tt then [$($resume:tt)+] state $state:tt) => {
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
