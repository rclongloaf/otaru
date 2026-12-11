use std::collections::{
    BTreeMap,
    HashMap,
};

use otaru_engine::{
    CompileContext,
    Engine,
    ExprTransformPlugin,
    Plan,
    Predicate,
    Shadowing,
    TransformContext,
    binding_name,
    pattern_names,
};
use proc_macro2::{
    Delimiter,
    Group,
    TokenStream,
    TokenTree,
};
use quote::quote;
use syn::{
    Expr,
    FnArg,
    Ident,
    Path,
    Signature,
};

use crate::schema::Key;

use syn::{
    Error,
    NamedArg,
    PathArguments,
    Result,
    Token,
    Type,
    TypeParamBound,
    parse_quote,
    punctuated::Punctuated,
};

pub(super) fn callback_bounds(
    ty: &mut Type,
    generics: &mut syn::Generics,
    extra: &[Type],
) -> Result<usize> {
    fn extend(bounds: &mut Punctuated<TypeParamBound, Token![+]>, extra: &[Type]) -> Option<usize> {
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
                    ty: context.clone(),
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
            for ty in extra {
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

pub(super) struct Callback {
    pub name: Ident,
    pub arity: usize,
    pub keys: Vec<Key>,
}

impl Callback {
    fn specification(&self) -> TokenStream {
        let arity = self.arity;
        let keys = self.keys.iter().map(|key| {
            let id = &key.id;
            let name = &key
                .path
                .segments
                .last()
                .expect("context key has a name")
                .ident;
            quote!((#id [#name]))
        });
        quote!(arity #arity keys [#(#keys)*])
    }
}

pub(super) fn host(
    body: TokenStream,
    signature: &Signature,
    support: &TokenStream,
    callbacks: &BTreeMap<usize, Callback>,
) -> TokenStream {
    let mut visible = Vec::new();
    for input in &signature.inputs {
        if let FnArg::Typed(arg) = input {
            pattern_names(&arg.pat, &mut visible);
        }
    }
    let name = &signature.ident;
    let callbacks = callbacks.values().map(|callback| {
        let name = &callback.name;
        let specification = callback.specification();
        quote!([#specification call [#name()]])
    });
    quote! {
        #support::__otaru_context_host! {
            support [#support] name [#name] visible [#(#visible)*] callbacks [#(#callbacks)*] body { #body }
        }
    }
}

pub(crate) fn expand_host(input: TokenStream) -> Result<TokenStream> {
    use crate::schema::{
        bracket,
        word,
    };
    use syn::parse::Parser;

    Parser::parse2(
        |input: syn::parse::ParseStream<'_>| {
            word(input, "support")?;
            let support: Path = bracket(input)?;
            word(input, "name")?;
            let _: Ident = bracket(input)?;
            word(input, "visible")?;
            let visible;
            syn::bracketed!(visible in input);
            let mut names = Vec::new();
            while !visible.is_empty() {
                names.push(visible.parse()?);
            }
            word(input, "callbacks")?;
            let records;
            syn::bracketed!(records in input);
            let mut callbacks = HashMap::new();
            while !records.is_empty() {
                let record;
                syn::bracketed!(record in records);
                word(&record, "arity")?;
                let arity = record.parse::<syn::LitInt>()?;
                word(&record, "keys")?;
                let keys: TokenStream = bracket(&record)?;
                word(&record, "call")?;
                let call: syn::ExprCall = bracket(&record)?;
                let Expr::Path(path) = *call.func else {
                    return Err(Error::new_spanned(call, "expected a callback name"));
                };
                let name = path.path.require_ident()?.clone();
                callbacks.insert(binding_name(&name), quote!(arity #arity keys [#keys]));
            }
            word(input, "body")?;
            let body;
            syn::braced!(body in input);

            let mut engine = Engine::new(parse_quote!(#support::__protocol));
            engine.register_transform(CallbackCalls {
                support: support.clone(),
                callbacks,
            });
            let block = engine.parse_block(body.parse()?)?;
            let mut compiler = CompileContext::new(&engine, names);
            compiler.transform_macro_statements();
            let plan = compiler.plan_host_block(block)?;
            let body = engine.render(&plan);
            Ok(quote!({
                #[allow(unused_imports)]
                use #support::__otaru_callback_call;
                #body
            }))
        },
        input,
    )
}

struct CallbackCalls {
    support: Path,
    callbacks: HashMap<String, TokenStream>,
}

impl CallbackCalls {
    fn lookup(&self, name: &Ident, cx: &CompileContext<'_>) -> Option<(&TokenStream, Predicate)> {
        let callback = self.callbacks.get(&binding_name(name))?;
        let enabled = match cx.input_shadowing(name) {
            Shadowing::None => Predicate::known(true),
            Shadowing::Always => return None,
            Shadowing::Conditional(alternatives) => Predicate::configured(
                alternatives
                    .into_iter()
                    .map(|attrs| (quote!(#( #[#attrs] )*), Predicate::known(false)))
                    .collect(),
                Predicate::known(true),
            ),
        };
        Some((callback, enabled))
    }

    fn mark_macro_tokens(&self, stream: TokenStream, cx: &CompileContext<'_>) -> TokenStream {
        let mut output = TokenStream::new();
        let mut tokens = stream.into_iter().peekable();
        let mut qualified = false;
        while let Some(token) = tokens.next() {
            if let TokenTree::Ident(name) = &token
                && matches!(
                    name.to_string().as_str(),
                    "stringify" | "quote" | "quote_spanned" | "macro_rules"
                )
                && matches!(tokens.peek(), Some(TokenTree::Punct(bang)) if bang.as_char() == '!')
            {
                let definition = name == "macro_rules";
                output.extend([token]);
                output.extend(tokens.next());
                if definition {
                    output.extend(tokens.next());
                }
                output.extend(tokens.next());
                qualified = false;
                continue;
            }
            if !qualified
                && let TokenTree::Ident(name) = &token
                && let Some(TokenTree::Group(group)) = tokens.peek()
                && group.delimiter() == Delimiter::Parenthesis
                && let Some((specification, enabled)) = self.lookup(name, cx)
                && enabled.known_value() == Some(true)
            {
                let args = self.mark_macro_tokens(group.stream(), cx);
                output.extend(quote!(
                    __otaru_callback_call! { #specification call [#name(#args)] }
                ));
                tokens.next();
            } else if let TokenTree::Group(group) = token {
                let mut marked = Group::new(
                    group.delimiter(),
                    self.mark_macro_tokens(group.stream(), cx),
                );
                marked.set_span(group.span());
                output.extend([TokenTree::Group(marked)]);
            } else {
                qualified = match &token {
                    TokenTree::Punct(value) => matches!(value.as_char(), '.' | ':'),
                    TokenTree::Ident(value) => matches!(value.to_string().as_str(), "fn" | "call"),
                    _ => false,
                };
                output.extend([token]);
                continue;
            }
            qualified = false;
        }
        output
    }
}

struct RustContextScope {
    mode: Ident,
    bindings: Group,
    body: syn::Block,
}

impl RustContextScope {
    fn parse_macro(mac: &syn::Macro) -> Option<Self> {
        use syn::parse::Parser;

        if mac.path.segments.last()?.ident != "with_context" {
            return None;
        }
        Parser::parse2(
            |input: syn::parse::ParseStream<'_>| {
                let mode = input.parse::<Ident>()?;
                if mode != "new" && mode != "merge" {
                    return Err(Error::new(mode.span(), "expected new or merge"));
                }
                let bindings = input.parse::<Group>()?;
                if bindings.delimiter() != Delimiter::Brace {
                    return Err(Error::new(bindings.span(), "expected context bindings"));
                }
                Ok(Self {
                    mode,
                    bindings,
                    body: input.parse()?,
                })
            },
            mac.tokens.clone(),
        )
        .ok()
    }
}

impl ExprTransformPlugin for CallbackCalls {
    fn name(&self) -> &'static str {
        "context callback calls in Rust"
    }

    fn accepts(&self, expr: &Expr, cx: &CompileContext<'_>) -> bool {
        match expr {
            Expr::Call(call) => matches!(call.func.as_ref(), Expr::Path(path)
                if path.path.get_ident().is_some_and(|name| self.lookup(name, cx).is_some())),
            Expr::Macro(mac) => !matches!(
                mac.mac
                    .path
                    .segments
                    .last()
                    .unwrap()
                    .ident
                    .to_string()
                    .as_str(),
                "stringify" | "quote" | "quote_spanned" | "macro_rules"
            ),
            _ => false,
        }
    }

    fn transform(&self, expr: &mut Expr, transform: &mut TransformContext<'_, '_>) -> Result<()> {
        if let Expr::Macro(mac) = expr {
            if let Some(RustContextScope {
                mode,
                bindings,
                body,
            }) = RustContextScope::parse_macro(&mac.mac)
            {
                let bindings =
                    self.mark_macro_tokens(TokenTree::Group(bindings).into(), transform.analysis());
                let support = self.support.clone();
                transform.after_children(move |expr, cx| {
                    let Expr::Macro(mut mac) = expr else {
                        unreachable!()
                    };
                    let plan = cx.block_plan(body)?;
                    mac.mac.tokens =
                        quote!(#mode #bindings { #support::__protocol::render! { plan #plan } });
                    Ok(Expr::Macro(mac))
                });
            } else {
                mac.mac.tokens =
                    self.mark_macro_tokens(mac.mac.tokens.clone(), transform.analysis());
            }
            return Ok(());
        }
        let Expr::Call(call) = expr else {
            return Ok(());
        };
        let Expr::Path(path) = call.func.as_ref() else {
            return Ok(());
        };
        let Some(name) = path.path.get_ident() else {
            return Ok(());
        };
        let Some((specification, enabled)) = self.lookup(name, transform.analysis()) else {
            return Ok(());
        };
        let specification = specification.clone();
        let name = name.clone();
        let support = self.support.clone();
        transform.after_children(move |expr, cx| {
            let Expr::Call(mut call) = expr else { unreachable!() };
            let attrs = std::mem::take(&mut call.attrs);
            let plain = cx.lowered_expression(&Expr::Call(call.clone()));
            let arguments = call.args.iter().map(|arg| cx.lowered_expression(arg));
            let contextual = Plan::emit(parse_quote!(#support::__otaru_callback_call),
                quote!(#specification target [#name] arguments [#(#arguments)*] render [#support::__protocol::render]));
            let plan = cx.choice_plan(enabled, contextual, plain);
            let expression = cx.embed(plan)?;
            if attrs.is_empty() {
                Ok(expression)
            } else {
                Ok(parse_quote!(#(#attrs)* { #expression }))
            }
        });
        Ok(())
    }
}
