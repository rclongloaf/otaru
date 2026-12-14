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
    FnArg,
    Path,
    Result,
    Signature,
    Token,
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

struct Function {
    attrs: Vec<Attribute>,
    vis: Visibility,
    sig: Signature,
    body: Option<(Vec<Attribute>, TokenStream)>,
}

impl Parse for Function {
    fn parse(input: ParseStream<'_>) -> Result<Self> {
        let attrs = input.call(Attribute::parse_outer)?;
        let vis = input.parse()?;
        let sig = input.parse()?;
        let body = if input.peek(Token![;]) {
            input.parse::<Token![;]>()?;
            None
        } else {
            let body;
            braced!(body in input);
            Some((body.call(Attribute::parse_inner)?, body.parse()?))
        };
        Ok(Self {
            attrs,
            vis,
            sig,
            body,
        })
    }
}

pub(crate) fn start(
    args: TokenStream,
    item: TokenStream,
    default_support: Path,
) -> Result<TokenStream> {
    let (support, facade, terms, lifetimes) = Parser::parse2(
        |input: ParseStream<'_>| {
            fn option(input: ParseStream<'_>, name: &str) -> Result<Option<Path>> {
                let fork = input.fork();
                if !fork.peek(syn::Ident)
                    || !fork.peek2(Token![=])
                    || fork.parse::<syn::Ident>()? != name
                {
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
            let support = option(input, "support")?.unwrap_or(default_support);
            let facade = option(input, "facade")?.unwrap_or_else(|| support.clone());
            let terms = if input.is_empty() {
                Punctuated::new()
            } else {
                Punctuated::<Path, Token![+]>::parse_separated_nonempty(input)?
            };
            let lifetimes = if input.peek(Token![,]) {
                input.parse::<Token![,]>()?;
                Assignments::parse_option(input)?.unwrap_or_default()
            } else {
                Assignments::default()
            };
            schema::finish_input(input)?;
            Ok((support, facade, terms, lifetimes))
        },
        args,
    )?;
    let function: Function = syn::parse2(item.clone())?;
    if function.sig.variadic.is_some() || function.sig.abi.is_some() {
        return Err(Error::new_spanned(
            function.sig,
            "#[context] requires a Rust function or method",
        ));
    }
    for input in &function.sig.inputs {
        if let FnArg::Typed(arg) = input
            && let Some(attr) = arg.attrs.iter().find(|attr| {
                attr.path()
                    .segments
                    .last()
                    .is_some_and(|segment| segment.ident == "context")
            })
        {
            return Err(Error::new_spanned(
                attr,
                "use ctx_args!(Set, impl FnOnce(...)) in the parameter type",
            ));
        }
    }
    let mut cfg = otaru_engine::configuration_attributes(&function.attrs);
    if let Some((attrs, _)) = &function.body {
        cfg.extend(otaru_engine::configuration_attributes(attrs));
    }
    let expanded = lifetimes.resolve(
        &quote!(#support),
        "__otaru_resume_context",
        &terms,
        quote!(facade [#facade] #item),
    );
    Ok(quote! {
        #(#[#cfg])*
        #expanded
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
            let lifetimes = SignatureLifetimes::read(&state, &schemas, &keys)?;
            word(&state, "facade")?;
            let facade: TokenStream = bracket(&state)?;
            let Function {
                attrs,
                vis,
                mut sig,
                body,
            } = state.parse()?;
            lifetimes.introduce(&mut sig.generics.params)?;

            let mut visible = Vec::new();
            for input in &sig.inputs {
                match input {
                    FnArg::Typed(arg) => otaru_engine::pattern_names(&arg.pat, &mut visible),
                    FnArg::Receiver(receiver) => {
                        visible.push(syn::Ident::new("self", receiver.self_token.span))
                    }
                }
            }
            let mut bindings = Vec::new();
            let mut locals = Vec::new();
            for (index, key) in keys.iter().enumerate() {
                let local = format_ident!("__otaru_context_{index}", span = Span::mixed_site());
                let id = key.id.clone().with_path(&key.path);
                let marker = key.marker(&support);
                let value = lifetimes.value_type(index, key, &support);
                let mutable = body.is_some().then(|| quote!(#[allow(unused_mut)] mut));
                sig.inputs.push(parse_quote!(#mutable #local: #value));
                bindings.push(quote!((#id [#local] [#marker])));
                locals.push(local);
            }
            let Some((inner_attrs, body)) = body else {
                return Ok(quote!(#(#attrs)* #vis #sig;));
            };
            let name = &sig.ident;
            let alias_checks = keys.iter().map(|key| key.alias_checks(&support));
            Ok(quote! {
                #(#attrs)* #vis #sig {
                    #(#inner_attrs)*
                    #(#alias_checks)*
                    #(let _ = &#locals;)*
                    #support::with_context! { @bindings new [#(#bindings)*] body {
                        #facade::__otaru_context_host! {
                            support [#support] name [#name] visible [#(#visible)*] body { #body }
                        }
                    } }
                }
            })
        },
        input,
    )
}
