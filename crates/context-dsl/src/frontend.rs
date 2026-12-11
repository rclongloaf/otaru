use otaru_engine::{
    CompileContext,
    Engine,
    binding_name,
    generated,
};
use proc_macro2::{
    Group,
    TokenStream,
    TokenTree,
};
use quote::quote;
use syn::parse::{
    Parse,
    ParseStream,
};
use syn::{
    Error,
    Expr,
    Ident,
    LitInt,
    Path,
    Result,
    Token,
    braced,
    bracketed,
    parenthesized,
    parse_quote,
    punctuated::Punctuated,
};

use crate::compiler::{
    Callback,
    CallbackKey,
    Callbacks,
    prepare_bindings,
    syntax::syntax,
};

fn inline_block(cx: &mut CompileContext<'_>, name: &str) -> Result<()> {
    let name = Ident::new(name, proc_macro2::Span::call_site());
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

// The function attribute leaves markers in macro input, where it cannot parse
// the dialect's syntax. Restore the calls before lexical analysis of the DSL.
fn recover_callbacks(input: TokenStream, callbacks: &mut Callbacks) -> Result<TokenStream> {
    let mut tokens = input.into_iter().peekable();
    let mut output = TokenStream::new();
    while let Some(token) = tokens.next() {
        match token {
            TokenTree::Ident(name)
                if name == "__otaru_callback_call"
                    && matches!(tokens.peek(), Some(TokenTree::Punct(bang)) if bang.as_char() == '!') =>
            {
                let Some(TokenTree::Punct(bang)) = tokens.next() else {
                    return Err(syn::Error::new(
                        name.span(),
                        "expected a callback call marker",
                    ));
                };
                let Some(TokenTree::Group(payload)) = tokens.next() else {
                    return Err(syn::Error::new(
                        bang.span(),
                        "expected callback call metadata",
                    ));
                };
                let marker: CallbackMarker = syn::parse2(payload.stream())?;
                callbacks
                    .0
                    .insert(binding_name(&marker.name), marker.callback);
                output.extend(recover_callbacks(marker.call, callbacks)?);
            }
            TokenTree::Ident(name) if matches!(tokens.peek(), Some(TokenTree::Punct(bang)) if bang.as_char() == '!') =>
            {
                let bang = tokens.next().expect("peeked macro bang");
                let Some(TokenTree::Group(group)) = tokens.peek() else {
                    let definition = name == "macro_rules";
                    output.extend([TokenTree::Ident(name), bang]);
                    if definition {
                        output.extend(tokens.next());
                        output.extend(tokens.next());
                    }
                    continue;
                };
                // Leave callback markers inside nested macros for their own
                // Rust expansion or DSL frontend.
                let group = group.clone();
                tokens.next();
                output.extend([TokenTree::Ident(name), bang, TokenTree::Group(group)]);
            }
            TokenTree::Group(group) => {
                let mut recovered = Group::new(
                    group.delimiter(),
                    recover_callbacks(group.stream(), callbacks)?,
                );
                recovered.set_span(group.span());
                output.extend([TokenTree::Group(recovered)]);
            }
            token => output.extend([token]),
        }
    }
    Ok(output)
}

mod keyword {
    syn::custom_keyword!(arity);
    syn::custom_keyword!(keys);
    syn::custom_keyword!(call);
}

struct CallbackMarker {
    name: Ident,
    call: TokenStream,
    callback: Callback,
}

impl Parse for CallbackMarker {
    fn parse(input: ParseStream<'_>) -> Result<Self> {
        input.parse::<keyword::arity>()?;
        let arity = input.parse::<LitInt>()?.base10_parse()?;
        input.parse::<keyword::keys>()?;
        let keys;
        bracketed!(keys in input);
        let mut schema = Vec::new();
        while !keys.is_empty() {
            let key;
            parenthesized!(key in keys);
            let id;
            parenthesized!(id in key);
            let fingerprint = id.parse::<LitInt>()?.base10_parse()?;
            let declaration = id.parse::<syn::LitStr>()?.value();
            let description = id.parse::<syn::LitStr>()?.value();
            let name;
            bracketed!(name in key);
            schema.push(CallbackKey {
                fingerprint,
                declaration,
                description,
                name: name.parse()?,
            });
        }
        input.parse::<keyword::call>()?;
        let call;
        bracketed!(call in input);
        let name = call.fork().parse()?;
        Ok(Self {
            name,
            call: call.parse()?,
            callback: Callback { arity, schema },
        })
    }
}

/// Compile Rust enclosing this dialect's blocks, retaining lexical bindings
/// for plugins that analyze captures across block boundaries.
#[doc(hidden)]
pub fn expand_host(engine: &Engine, block_name: &str, input: TokenStream) -> Result<TokenStream> {
    use syn::parse::Parser;
    mod field {
        syn::custom_keyword!(support);
        syn::custom_keyword!(name);
        syn::custom_keyword!(visible);
        syn::custom_keyword!(callbacks);
        syn::custom_keyword!(body);
    }

    Parser::parse2(
        |input: ParseStream<'_>| {
            input.parse::<field::support>()?;
            let support;
            bracketed!(support in input);
            support.parse::<Path>()?;
            input.parse::<field::name>()?;
            let name;
            bracketed!(name in input);
            let name = name.parse::<Ident>()?;
            input.parse::<field::visible>()?;
            let visible;
            bracketed!(visible in input);
            let mut names = Vec::new();
            while !visible.is_empty() {
                names.push(visible.parse()?);
            }
            input.parse::<field::callbacks>()?;
            let records;
            bracketed!(records in input);
            let mut callbacks = Callbacks::default();
            while !records.is_empty() {
                let record;
                bracketed!(record in records);
                let marker: CallbackMarker = record.parse()?;
                callbacks
                    .0
                    .insert(binding_name(&marker.name), marker.callback);
            }
            input.parse::<field::body>()?;
            let body;
            braced!(body in input);
            let block = engine.parse_block(body.parse()?)?;
            let mut compiler = CompileContext::new(engine, names);
            inline_block(&mut compiler, block_name)?;
            compiler.set_state(callbacks);
            let plan = compiler.plan_host_block(block)?;
            let profile =
                compiler.profile_entry(quote!(concat!(module_path!(), "::", stringify!(#name))));
            let body = engine.render(&plan);
            Ok(quote!({ #profile #body }))
        },
        input,
    )
}

struct Standalone {
    header: Ident,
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
            header,
            values,
            visible,
            body: body.parse()?,
        })
    }
}

/// Compile a DSL block with inherited context or a standalone `context` header.
pub fn expand_block(engine: &Engine, block_name: &str, input: TokenStream) -> Result<TokenStream> {
    let mut callbacks = Callbacks::default();
    let input = recover_callbacks(input, &mut callbacks)?;
    let mut tokens = input.clone().into_iter();
    if matches!(tokens.next(), Some(proc_macro2::TokenTree::Ident(name)) if name == "context")
        && matches!(tokens.next(), Some(proc_macro2::TokenTree::Group(group)) if group.delimiter() == proc_macro2::Delimiter::Brace)
        && matches!(tokens.next(), Some(proc_macro2::TokenTree::Punct(token)) if token.as_char() == ',')
    {
        return expand_standalone(engine, block_name, input, callbacks);
    }

    let protocol = engine.protocol();
    let block = engine.parse_block(input)?;
    let mut cx = CompileContext::new(engine, Vec::new());
    inline_block(&mut cx, block_name)?;
    cx.set_state(callbacks);
    let plan = cx.plan(block)?;
    Ok(quote!(#protocol::render! { plan #plan }))
}

fn expand_standalone(
    engine: &Engine,
    block_name: &str,
    input: TokenStream,
    callbacks: Callbacks,
) -> Result<TokenStream> {
    let protocol = engine.protocol();
    let facade = crate::compiler::support_path(engine)?;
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
    let mut cx = CompileContext::new(engine, visible);
    inline_block(&mut cx, block_name)?;
    cx.set_state(callbacks);
    let plan = cx.plan(body)?;
    let current = Ident::new("__otaru_current_context", header.span());
    Ok(quote!(#facade::__otaru_start_block! {
        current #current bindings #bindings render [#protocol::render] body #plan
    }))
}
