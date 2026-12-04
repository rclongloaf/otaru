//! Maps registered syntax to expression nodes in a compilation-owned arena.

use std::{
    cell::RefCell,
    rc::Rc,
    sync::atomic::{
        AtomicUsize,
        Ordering,
    },
};

use proc_macro2::{
    Delimiter,
    Group,
    TokenStream,
    TokenTree,
};
use quote::{
    ToTokens,
    quote,
    quote_spanned,
};
use syn::ext::IdentExt;
use syn::parse::{
    ParseStream,
    Parser,
    discouraged::Speculative,
};
use syn::punctuated::Punctuated;
use syn::{
    Attribute,
    Block,
    Error,
    Expr,
    ExprClosure,
    ExprMacro,
    Ident,
    Pat,
    Result,
    Token,
    braced,
    parenthesized,
};

use crate::{
    Engine,
    graph::Extension,
    marker::Marker,
    operation::RegisteredOperation,
};

#[derive(Clone)]
pub struct ParsedBlock {
    pub(crate) block: Block,
    pub(crate) arena: Rc<ParseArena>,
}

impl ParsedBlock {
    pub fn captures(&self, visible: std::collections::HashSet<String>) -> crate::CaptureAnalysis {
        crate::bindings::captures_in(&self.block, visible, &self.arena)
    }
}

pub(crate) struct ParseArena {
    owner: usize,
    operations: RefCell<Vec<RegisteredOperation>>,
    arguments: RefCell<Vec<Expr>>,
}

impl Default for ParseArena {
    fn default() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        Self {
            owner: NEXT.fetch_add(1, Ordering::Relaxed),
            operations: RefCell::default(),
            arguments: RefCell::default(),
        }
    }
}

impl ParseArena {
    fn insert(&self, operation: RegisteredOperation) -> Group {
        let mut operations = self.operations.borrow_mut();
        let marker = Marker {
            owner: self.owner,
            index: operations.len(),
        };
        operations.push(operation);
        marker.tokens()
    }

    fn append_argument(&self, expr: Expr) -> Expr {
        let mut arguments = self.arguments.borrow_mut();
        let marker = Marker {
            owner: self.owner,
            index: arguments.len(),
        }
        .tokens();
        arguments.push(expr);
        syn::parse_quote!(__dsl_argument!(#marker))
    }

    pub fn argument(&self, mac: &syn::Macro) -> Option<Expr> {
        if !mac.path.is_ident("__dsl_argument") {
            return None;
        }
        let (marker, rest) = Marker::split(mac.tokens.clone())?;
        if marker.owner != self.owner || !rest.is_empty() {
            return None;
        }
        self.arguments.borrow().get(marker.index).cloned()
    }

    fn marker(mac: &syn::Macro) -> Option<Marker> {
        if !mac.path.is_ident("__dsl_operation") {
            return None;
        }
        let (marker, rest) = Marker::split(mac.tokens.clone())?;
        rest.is_empty().then_some(marker)
    }

    pub fn is_marker(mac: &syn::Macro) -> bool {
        Self::marker(mac).is_some()
    }

    pub fn operation(&self, mac: &syn::Macro) -> Option<RegisteredOperation> {
        let marker = Self::marker(mac)?;
        if marker.owner != self.owner {
            return None;
        }
        self.operations
            .borrow()
            .get(marker.index)
            .map(|op| RegisteredOperation {
                registration: op.registration,
                owner: op.owner,
                info: Rc::clone(&op.info),
            })
    }
}

/// Parsing access offered to a plugin after its trigger has been consumed.
/// Groups start as raw tokens. A plugin selects the regions that contain DSL.
pub struct ParseContext<'a> {
    engine: &'a Engine,
    arena: &'a ParseArena,
}

impl<'a> ParseContext<'a> {
    pub(crate) fn new(engine: &'a Engine, arena: &'a ParseArena) -> Self {
        Self { engine, arena }
    }

    pub fn block(&self, input: ParseStream<'_>) -> Result<Block> {
        let content;
        let brace_token = braced!(content in input);
        let mut block = self.block_tokens(content.parse()?)?;
        block.brace_token = brace_token;
        Ok(block)
    }

    pub fn block_tokens(&self, tokens: TokenStream) -> Result<Block> {
        let body = self.normalize(tokens)?;
        syn::parse2(quote!({ #body }))
    }

    pub fn expression(&self, tokens: TokenStream) -> Result<Expr> {
        syn::parse2(self.normalize(tokens)?)
    }

    pub fn normalize_braced(&self, input: ParseStream<'_>) -> Result<TokenStream> {
        let content;
        braced!(content in input);
        self.normalize(content.parse()?)
    }

    pub fn normalize_parenthesized(&self, input: ParseStream<'_>) -> Result<TokenStream> {
        let content;
        parenthesized!(content in input);
        self.normalize(content.parse()?)
    }

    pub fn call_arguments(&self, input: ParseStream<'_>) -> Result<Punctuated<Expr, Token![,]>> {
        let content;
        parenthesized!(content in input);
        let tokens = self.normalize(content.parse()?)?;
        let mut args = Punctuated::<Expr, Token![,]>::parse_terminated.parse2(tokens)?;
        while let Some(expr) = self.suffix(input)? {
            args.push(expr);
        }
        Ok(args)
    }

    /// Parse a closure with a braced body, leaving any trailing suffixes untouched.
    pub fn closure(&self, input: ParseStream<'_>) -> Result<ExprClosure> {
        let fork = input.fork();
        let mut head = TokenStream::new();
        // Locate the braced body by parsing the closure header with an empty
        // body. This leaves its trailing tokens available to the enclosing call.
        while !fork.is_empty() && !fork.peek(Token![;]) {
            if fork.peek(syn::token::Brace)
                && let Ok(mut closure) = syn::parse2::<ExprClosure>(quote!(#head {}))
            {
                if !matches!(
                    closure.body.as_ref(),
                    Expr::Block(body) if body.attrs.is_empty() && body.label.is_none()
                ) {
                    break;
                }
                let body = self.block(&fork)?;
                closure.body = Box::new(syn::parse_quote!(#body));
                input.advance_to(&fork);
                return Ok(closure);
            }
            head.extend([fork.parse::<TokenTree>()?]);
        }
        Err(input.error("expected a braced closure body immediately after the closure header"))
    }

    pub fn operation(&self, input: ParseStream<'_>) -> Result<Option<Expr>> {
        self.prefix(input)?.map(syn::parse2).transpose()
    }

    fn prefix(&self, input: ParseStream<'_>) -> Result<Option<TokenStream>> {
        if input.is_empty() {
            return Ok(None);
        }
        let fork = input.fork();
        let (trigger, span) = match fork.parse::<TokenTree>()? {
            TokenTree::Ident(name) => (name.to_string(), name.span()),
            TokenTree::Punct(punct) => (punct.as_char().to_string(), punct.span()),
            _ => return Ok(None),
        };
        for (registration, extension) in self.engine.graph.ordered(|extension| {
            matches!(extension, Extension::Prefix { keyword, .. } if *keyword == trigger)
        })? {
            let Extension::Prefix { owner, plugin, .. } = extension else { unreachable!() };
            let candidate = fork.fork();
            if let Some(info) = plugin.parse(&candidate, self)? {
                input.advance_to(&candidate);
                let marker = self.arena.insert(RegisteredOperation {
                    registration,
                    owner: *owner,
                    info: Rc::new(info),
                });
                return Ok(Some(if plugin.block_form() {
                    quote_spanned!(span=> __dsl_operation! { #marker })
                } else {
                    quote_spanned!(span=> __dsl_operation!(#marker))
                }));
            }
        }
        Ok(None)
    }

    fn suffix(&self, input: ParseStream<'_>) -> Result<Option<Expr>> {
        let fork = input.fork();
        if !fork.peek(Ident::peek_any) {
            return Ok(None);
        }
        let word = fork.call(Ident::parse_any)?.to_string();
        for (_, extension) in self.engine.graph.ordered(
            |extension| matches!(extension, Extension::Suffix { keyword, .. } if *keyword == word),
        )? {
            let Extension::Suffix { plugin, .. } = extension else {
                unreachable!()
            };
            let candidate = fork.fork();
            if let Some(expr) = plugin.parse(&candidate, self)? {
                input.advance_to(&candidate);
                return Ok(Some(expr));
            }
        }
        Ok(None)
    }

    /// The scanner only owns registered forms and Rust token-tree delimiters.
    /// Rust parses the resulting expressions, statements and patterns.
    fn normalize(&self, tokens: TokenStream) -> Result<TokenStream> {
        let mut dsl_arm = false;
        let result = (|input: ParseStream| {
            let mut out = TokenStream::new();
            let mut qualified = false;
            let mut path_end = false;
            let mut at_arm = false;
            let mut dot = false;
            while !input.is_empty() {
                if input.peek(Token![=>]) {
                    out.extend(input.parse::<Token![=>]>()?.to_token_stream());
                    at_arm = true;
                    qualified = false;
                    path_end = false;
                    continue;
                }
                if let Some(attribute) = rust_attribute(input)? {
                    out.extend(attribute);
                    continue;
                }
                self.check_control_head(input)?;
                let starts_arm = std::mem::take(&mut at_arm);
                if !qualified && let Some(tokens) = self.prefix(input)? {
                    dsl_arm |= starts_arm;
                    if input.peek(Token![else]) {
                        out.extend(quote!((#tokens)));
                    } else {
                        out.extend(tokens);
                    }
                    path_end = false;
                    continue;
                }
                if input.peek(Token![::]) {
                    out.extend(input.parse::<Token![::]>()?.to_token_stream());
                    qualified = true;
                    path_end = false;
                    continue;
                }
                if path_end && input.peek(Token![!]) && !input.peek(Token![!=]) {
                    let fork = input.fork();
                    let bang: Token![!] = fork.parse()?;
                    if fork.peek(syn::token::Paren)
                        || fork.peek(syn::token::Bracket)
                        || fork.peek(syn::token::Brace)
                    {
                        let group: TokenTree = fork.parse()?;
                        out.extend(quote!(#bang #group));
                        input.advance_to(&fork);
                        path_end = false;
                        continue;
                    }
                }
                if input.peek(Ident::peek_any)
                    && input.peek2(Token![!])
                    && input
                        .fork()
                        .call(Ident::parse_any)
                        .is_ok_and(|word| word == "macro_rules")
                {
                    let fork = input.fork();
                    let name: TokenTree = fork.parse()?;
                    let bang: Token![!] = fork.parse()?;
                    let ident = fork.call(Ident::parse_any)?;
                    let body: TokenTree = fork.parse()?;
                    input.advance_to(&fork);
                    out.extend(quote!(#name #bang #ident #body));
                    path_end = false;
                    continue;
                }

                let token: TokenTree = input.parse()?;
                let next_dot = matches!(&token, TokenTree::Punct(p) if p.as_char() == '.');
                // The right endpoint of a range starts an operand.
                qualified = next_dot && !dot;
                dot = next_dot;
                path_end = matches!(&token, TokenTree::Ident(id)
                    if syn::parse2::<Ident>(id.to_token_stream()).is_ok());
                if let TokenTree::Group(group) = token {
                    let mut children = self.normalize(group.stream())?;
                    if group.delimiter() == Delimiter::Parenthesis
                        && let Some(first) = self.suffix(input)?
                    {
                        let mut args =
                            Punctuated::<Expr, Token![,]>::parse_terminated.parse2(children)?;
                        args.push(self.arena.append_argument(first));
                        while let Some(extra) = self.suffix(input)? {
                            args.push(self.arena.append_argument(extra));
                        }
                        children = args.to_token_stream();
                    }
                    let mut normalized = Group::new(group.delimiter(), children);
                    normalized.set_span(group.span());
                    out.extend([TokenTree::Group(normalized)]);
                } else {
                    out.extend([token]);
                }
            }
            Ok(out)
        })
        .parse2(tokens)?;
        if dsl_arm {
            complete_dsl_arms(result)
        } else {
            Ok(result)
        }
    }

    fn check_control_head(&self, input: ParseStream<'_>) -> Result<()> {
        if self.engine.reserved.is_empty()
            || !(input.peek(Token![if]) || input.peek(Token![while]) || input.peek(Token![match]))
        {
            return Ok(());
        }
        let fork = input.fork();
        let _: TokenTree = fork.parse()?;
        if let Ok(expr) = fork.call(Expr::parse_without_eager_brace)
            && fork.peek(syn::token::Brace)
            && let Some(word) = ending_name(&expr)
            && self.engine.reserved.contains(&word.to_string())
        {
            return Err(Error::new(
                word.span(),
                format!("the name `{word}` is reserved by this DSL here"),
            ));
        }
        Ok(())
    }
}

fn ending_name(expr: &Expr) -> Option<&Ident> {
    match expr {
        Expr::Path(path) => path.path.get_ident(),
        Expr::Binary(expr) => ending_name(&expr.right),
        Expr::Unary(expr) => ending_name(&expr.expr),
        Expr::Reference(expr) => ending_name(&expr.expr),
        Expr::Index(expr) => ending_name(&expr.expr),
        _ => None,
    }
}

fn rust_attribute(input: ParseStream<'_>) -> Result<Option<TokenStream>> {
    if !input.peek(Token![#]) {
        return Ok(None);
    }
    let fork = input.fork();
    let hash: Token![#] = fork.parse()?;
    let bang: Option<Token![!]> = fork.parse()?;
    if !fork.peek(syn::token::Bracket) {
        return Ok(None);
    }
    let group: TokenTree = fork.parse()?;
    input.advance_to(&fork);
    Ok(Some(quote!(#hash #bang #group)))
}

fn complete_dsl_arms(tokens: TokenStream) -> Result<TokenStream> {
    (|input: ParseStream| {
        let mut out = TokenStream::new();
        while !input.is_empty() {
            if !input.peek(Token![=>]) {
                out.extend([input.parse::<TokenTree>()?]);
                continue;
            }
            out.extend(input.parse::<Token![=>]>()?.to_token_stream());
            let fork = input.fork();
            let attrs = fork.call(Attribute::parse_outer)?;
            if let Ok(expr) = fork.parse::<ExprMacro>()
                && ParseArena::is_marker(&expr.mac)
            {
                input.advance_to(&fork);
                out.extend(quote!(#(#attrs)* (#expr)));
                if matches!(expr.mac.delimiter, syn::MacroDelimiter::Brace(_))
                    && arm_head(&fork.fork()).is_ok()
                {
                    out.extend(quote!(,));
                }
            }
        }
        Ok(out)
    })
    .parse2(tokens)
}

fn arm_head(input: ParseStream<'_>) -> Result<()> {
    input.call(Attribute::parse_outer)?;
    input.call(Pat::parse_multi_with_leading_vert)?;
    if input.peek(Token![if]) {
        input.parse::<Token![if]>()?;
        input.parse::<Expr>()?;
    }
    input.parse::<Token![=>]>()?;
    Ok(())
}
