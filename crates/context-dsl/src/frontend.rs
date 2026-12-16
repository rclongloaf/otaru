use otaru_engine::{
    CompileContext,
    Engine,
    generated,
};
use proc_macro2::{
    Delimiter,
    TokenStream,
    TokenTree,
};
use quote::quote;
use syn::ext::IdentExt;
use syn::parse::{
    Parse,
    ParseStream,
    Parser,
};
use syn::{
    Error,
    Expr,
    Ident,
    Path,
    Result,
    Token,
    braced,
    bracketed,
    punctuated::Punctuated,
};

use crate::compiler::prepare_bindings;

struct Standalone {
    header: Ident,
    values: Vec<(Path, Expr)>,
    visible: Vec<Ident>,
    body: TokenStream,
}

fn parse_local_list(input: ParseStream<'_>) -> Result<Vec<Ident>> {
    let visible;
    bracketed!(visible in input);
    let names = Punctuated::<Ident, Token![,]>::parse_terminated_with(&visible, Ident::parse_any)?;
    Ok(names.into_iter().collect())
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
            let names = parse_local_list(input)?;
            input.parse::<Token![,]>()?;
            names
        } else {
            Vec::new()
        };
        let body;
        braced!(body in input);
        Ok(Self {
            header,
            values,
            visible,
            body: body.parse()?,
        })
    }
}

fn has_header(input: &TokenStream, keyword: &str, delimiter: Delimiter) -> bool {
    let mut tokens = input.clone().into_iter();
    matches!(tokens.next(), Some(TokenTree::Ident(name)) if name == keyword)
        && matches!(tokens.next(), Some(TokenTree::Group(group)) if group.delimiter() == delimiter)
        && matches!(tokens.next(), Some(TokenTree::Punct(token)) if token.as_char() == ',')
}

/// Compile a DSL block whose emitters can resolve lexical local captures.
///
/// Headerless calls inherit the names published by `#[context]`.
/// Use `locals [name, ...], { ... }` to publish a list in an active context,
/// or `context { ... }, [name, ...], { ... }` to open a new context as well.
pub fn expand_block(engine: &Engine, input: TokenStream) -> Result<TokenStream> {
    if has_header(&input, "context", Delimiter::Brace) {
        return expand_standalone(engine, input);
    }
    let (visible, body) = if has_header(&input, "locals", Delimiter::Bracket) {
        let (names, body) = Parser::parse2(
            |input: ParseStream<'_>| {
                input.parse::<Ident>()?;
                let names = parse_local_list(input)?;
                input.parse::<Token![,]>()?;
                let body;
                braced!(body in input);
                Ok((names, body.parse()?))
            },
            input,
        )?;
        (Some(names), body)
    } else {
        (None, input)
    };
    let support = crate::compiler::support_path(engine)?;
    let protocol = engine.protocol();
    let mut cx = CompileContext::new(engine, visible.clone().unwrap_or_default());
    cx.publish_lexical_locals(support.clone());
    let plan = cx.plan(engine.parse_block(body)?)?;
    let render = quote!(#protocol::render! { plan #plan });
    Ok(match visible {
        Some(names) => quote!(#support::__otaru_with_visible_locals! {
            [$] locals [#(#names)*] body { #render }
        }),
        None => quote!(__otaru_visible_locals! { @body { #render } }),
    })
}

fn expand_standalone(engine: &Engine, input: TokenStream) -> Result<TokenStream> {
    let protocol = engine.protocol();
    let support = crate::compiler::support_path(engine)?;
    let Standalone {
        header,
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
    let mut cx = CompileContext::new(engine, visible.clone());
    cx.publish_lexical_locals(support.clone());
    let plan = cx.plan(body)?;
    let current = Ident::new("__otaru_current_context", header.span());
    Ok(quote!(#support::__otaru_start_block! {
        current #current bindings #bindings render [#protocol::render] body #plan locals [#(#visible)*]
    }))
}
