//! Maps registered syntax to expression nodes in a compilation-owned arena.

use std::{
    any::Any,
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
    Span,
    TokenStream,
    TokenTree,
};
use quote::{
    ToTokens,
    quote,
    quote_spanned,
};
use syn::ext::IdentExt;
use syn::fold::{
    self,
    Fold,
};
use syn::parse::{
    ParseStream,
    Parser,
    discouraged::Speculative,
};
use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::{
    Attribute,
    Block,
    Error,
    Expr,
    ExprClosure,
    ExprMacro,
    ExprMethodCall,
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

fn path_or_macro_tokens(input: ParseStream<'_>) -> Result<TokenStream> {
    let mut tokens = input.parse::<syn::ExprPath>()?.into_token_stream();
    if input.peek(Token![!]) && !input.peek(Token![!=]) {
        input.parse::<Token![!]>()?.to_tokens(&mut tokens);
        input.parse::<Group>()?.to_tokens(&mut tokens);
    }
    Ok(tokens)
}

fn postfix_tokens(input: ParseStream<'_>) -> Result<Option<TokenStream>> {
    let tokens = if input.peek(syn::token::Paren) || input.peek(syn::token::Bracket) {
        input.parse::<TokenTree>()?.into_token_stream()
    } else if input.peek(Token![.]) && !input.peek(Token![..]) {
        let mut tokens = input.parse::<Token![.]>()?.into_token_stream();
        if input.peek(syn::LitInt) || input.peek(syn::LitFloat) {
            input.parse::<TokenTree>()?.to_tokens(&mut tokens);
        } else {
            input.call(Ident::parse_any)?.to_tokens(&mut tokens);
        }
        if input.peek(Token![::]) && input.peek3(Token![<]) {
            input
                .parse::<syn::AngleBracketedGenericArguments>()?
                .to_tokens(&mut tokens);
        }
        tokens
    } else if input.peek(Token![?]) {
        input.parse::<Token![?]>()?.into_token_stream()
    } else {
        return Ok(None);
    };
    Ok(Some(tokens))
}

#[derive(Clone)]
pub struct ParsedBlock {
    pub(crate) block: Block,
    pub(crate) arena: Rc<ParseArena>,
}

impl ParsedBlock {
    pub fn captures(&self, visible: std::collections::HashSet<String>) -> crate::CaptureAnalysis {
        crate::bindings::captures_in(&self.block, Some(visible), &self.arena)
    }
}

pub(crate) struct ParseArena {
    owner: usize,
    operations: RefCell<Vec<RegisteredOperation>>,
    suffixes: RefCell<Vec<ParsedSuffix>>,
}

impl Default for ParseArena {
    fn default() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        Self {
            owner: NEXT.fetch_add(1, Ordering::Relaxed),
            operations: RefCell::default(),
            suffixes: RefCell::default(),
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

    fn insert_suffix(&self, suffix: ParsedSuffix) -> Group {
        let mut suffixes = self.suffixes.borrow_mut();
        let marker = Marker {
            owner: self.owner,
            index: suffixes.len(),
        };
        suffixes.push(suffix);
        marker.tokens()
    }

    fn suffix(&self, call: &ExprMethodCall) -> Option<ParsedSuffix> {
        if call.method != "__dsl_suffix" || call.args.len() != 1 || call.turbofish.is_some() {
            return None;
        }
        let Expr::Macro(value) = call.args.first()? else {
            return None;
        };
        if !value.mac.path.is_ident("__dsl_suffix") {
            return None;
        }
        let (marker, rest) = Marker::split(value.mac.tokens.clone())?;
        if marker.owner != self.owner || !rest.is_empty() {
            return None;
        }
        self.suffixes.borrow().get(marker.index).cloned()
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

#[derive(Clone)]
struct ParsedSuffix {
    registration: usize,
    right: Rc<dyn Any>,
}

struct RewriteSuffixes<'a, 'parse> {
    parse: &'a ParseContext<'parse>,
    error: Option<Error>,
}

impl Fold for RewriteSuffixes<'_, '_> {
    fn fold_expr(&mut self, expr: Expr) -> Expr {
        let Expr::MethodCall(call) = expr else {
            return fold::fold_expr(self, expr);
        };
        let Some(suffix) = self.parse.arena.suffix(&call) else {
            return Expr::MethodCall(fold::fold_expr_method_call(self, call));
        };
        let left = self.fold_expr(*call.receiver);
        if self.error.is_some() {
            return left;
        }
        let plugin = self
            .parse
            .engine
            .graph
            .suffix(suffix.registration)
            .expect("the parser owns the suffix registration");
        match plugin.lower(left, suffix.right.as_ref(), self.parse) {
            Ok(expr) if call.attrs.is_empty() => expr,
            Ok(expr) => {
                let attributes = call.attrs;
                syn::parse_quote!(#(#attributes)* (#expr))
            }
            Err(error) => {
                self.error = Some(error);
                syn::parse_quote!(())
            }
        }
    }
}

/// Parsing access offered to a plugin after its trigger has been consumed.
/// Groups start as raw tokens. A plugin selects the regions that contain DSL.
pub struct ParseContext<'a> {
    engine: &'a Engine,
    arena: &'a ParseArena,
    prefix_span: Option<Span>,
}

impl<'a> ParseContext<'a> {
    pub(crate) fn new(engine: &'a Engine, arena: &'a ParseArena) -> Self {
        Self {
            engine,
            arena,
            prefix_span: None,
        }
    }

    /// Source span of the trigger when parsing a prefix.
    pub fn prefix_span(&self) -> Option<Span> {
        self.prefix_span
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
        let block = syn::parse2(quote!({ #body }))?;
        self.rewrite_suffixes(block, |rewrite, block| rewrite.fold_block(block))
    }

    pub fn expression(&self, tokens: TokenStream) -> Result<Expr> {
        let expression = syn::parse2(self.normalize(tokens)?)?;
        self.rewrite_expression(expression)
    }

    /// Resolve suffixes in an expression parsed from normalized tokens.
    pub fn rewrite_expression(&self, expression: Expr) -> Result<Expr> {
        self.rewrite_suffixes(expression, |rewrite, expr| rewrite.fold_expr(expr))
    }

    fn rewrite_suffixes<T>(
        &self,
        value: T,
        rewrite: impl FnOnce(&mut RewriteSuffixes<'_, '_>, T) -> T,
    ) -> Result<T> {
        if self.arena.suffixes.borrow().is_empty() {
            return Ok(value);
        }
        let mut resolver = RewriteSuffixes {
            parse: self,
            error: None,
        };
        let result = rewrite(&mut resolver, value);
        resolver.error.map_or(Ok(result), Err)
    }

    /// Append an argument to a Rust call or an operation declared with
    /// `Operation::call`, without lowering either operand.
    pub fn append_call_argument(&self, mut left: Expr, argument: Expr) -> Result<Expr> {
        let span = left.span();
        let missing_call = || Error::new(span, "an argument suffix must follow a Rust call");
        match &mut left {
            Expr::Call(call) => call.args.push(argument),
            Expr::MethodCall(call) => call.args.push(argument),
            Expr::Macro(value) => {
                let operation = self
                    .arena
                    .operation(&value.mac)
                    .and_then(|mut op| {
                        op.info = Rc::new(op.info.append_call_argument(argument)?);
                        Some(op)
                    })
                    .ok_or_else(missing_call)?;
                value.mac.tokens = self.arena.insert(operation).into_token_stream();
            }
            _ => return Err(missing_call()),
        }
        Ok(left)
    }

    /// Normalize DSL inside a braced group with custom syntax. After parsing
    /// the result, resolve each Rust expression with `rewrite_expression`.
    pub fn normalize_braced(&self, input: ParseStream<'_>) -> Result<TokenStream> {
        let content;
        braced!(content in input);
        self.normalize(content.parse()?)
    }

    /// Normalize DSL inside a parenthesized group with custom syntax. After
    /// parsing the result, resolve each Rust expression with `rewrite_expression`.
    pub fn normalize_parenthesized(&self, input: ParseStream<'_>) -> Result<TokenStream> {
        let content;
        parenthesized!(content in input);
        self.normalize(content.parse()?)
    }

    pub fn call_arguments(&self, input: ParseStream<'_>) -> Result<Punctuated<Expr, Token![,]>> {
        let content;
        parenthesized!(content in input);
        let tokens = self.normalize(content.parse()?)?;
        let args = Punctuated::<Expr, Token![,]>::parse_terminated.parse2(tokens)?;
        let mut resolved = Punctuated::new();
        for pair in args.into_pairs() {
            let (expression, comma) = pair.into_tuple();
            resolved.push_value(self.rewrite_expression(expression)?);
            if let Some(comma) = comma {
                resolved.push_punct(comma);
            }
        }
        Ok(resolved)
    }

    /// Read a Rust postfix expression through its last call. Trailing accesses,
    /// `.await`, `?`, and DSL suffixes stay in the enclosing expression.
    pub fn call_chain(&self, input: ParseStream<'_>) -> Result<Option<TokenStream>> {
        let fork = input.fork();
        let mut tokens = if fork.peek(syn::token::Paren) || fork.peek(syn::token::Bracket) {
            fork.parse::<Group>()?.into_token_stream()
        } else if let Ok(tokens) = path_or_macro_tokens(&fork) {
            tokens
        } else {
            return Ok(None);
        };

        let mut postfixes = Vec::new();
        let mut last_call = None;
        loop {
            let is_call = fork.peek(syn::token::Paren);
            let Some(postfix) = postfix_tokens(&fork)? else {
                break;
            };
            postfixes.push(postfix);
            if is_call {
                last_call = Some((fork.fork(), postfixes.len()));
            }
        }
        let Some((end, len)) = last_call else {
            return Ok(None);
        };
        input.advance_to(&end);
        tokens.extend(postfixes.into_iter().take(len).flatten());
        Ok(Some(tokens))
    }

    /// Parse the operand of an argument suffix. Binary expressions can be
    /// grouped explicitly to keep the operator inside the argument.
    pub fn suffix_argument(&self, input: ParseStream<'_>) -> Result<Expr> {
        if input.peek(Token![|])
            || input.peek(Token![move])
            || (input.peek(Token![async])
                && (input.peek2(Token![|]) || input.peek2(Token![move]) && input.peek3(Token![|])))
        {
            return self.closure(input).map(Expr::Closure);
        }
        if input.peek(Token![&])
            || input.peek(Token![-])
            || input.peek(Token![!])
            || input.peek(Token![*])
        {
            let operator: TokenTree = input.parse()?;
            let mutable = if input.peek(Token![mut]) {
                Some(input.parse::<Token![mut]>()?)
            } else {
                None
            };
            let operand = self.suffix_argument(input)?;
            return syn::parse2(quote!(#operator #mutable #operand));
        }
        let mut tokens = if let Some(prefix) = self.prefix(input)? {
            prefix
        } else if input.peek(syn::token::Brace)
            || input.peek(syn::token::Paren)
            || input.peek(syn::token::Bracket)
            || input.peek(syn::Lit)
        {
            input.parse::<TokenTree>()?.into_token_stream()
        } else {
            path_or_macro_tokens(input)?
        };
        while let Some(postfix) = postfix_tokens(input)? {
            tokens.extend(postfix);
        }
        self.expression(tokens)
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
                return self.rewrite_suffixes(closure, |rewrite, closure| {
                    rewrite.fold_expr_closure(closure)
                });
            }
            head.extend([fork.parse::<TokenTree>()?]);
        }
        Err(input.error("expected a braced closure body immediately after the closure header"))
    }

    pub fn operation(&self, input: ParseStream<'_>) -> Result<Option<Expr>> {
        let Some(mut tokens) = self.prefix(input)? else {
            return Ok(None);
        };
        while let Some(suffix) = self.suffix(input)? {
            tokens.extend(suffix);
        }
        self.rewrite_expression(syn::parse2(tokens)?).map(Some)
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
            let context = Self { engine: self.engine, arena: self.arena, prefix_span: Some(span) };
            if let Some(info) = plugin.parse(&candidate, &context)? {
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

    fn suffix(&self, input: ParseStream<'_>) -> Result<Option<TokenStream>> {
        let fork = input.fork();
        if !fork.peek(Ident) {
            return Ok(None);
        }
        let keyword: Ident = fork.parse()?;
        let word = keyword.to_string();
        for (registration, extension) in self.engine.graph.ordered(
            |extension| matches!(extension, Extension::Suffix { keyword, .. } if *keyword == word),
        )? {
            let Extension::Suffix { plugin, .. } = extension else {
                unreachable!()
            };
            let candidate = fork.fork();
            if let Some(right) = plugin.parse(&candidate, self)? {
                input.advance_to(&candidate);
                let marker = self.arena.insert_suffix(ParsedSuffix {
                    registration,
                    right,
                });
                // A method call places the marker at Rust's postfix precedence.
                return Ok(Some(
                    quote_spanned!(keyword.span()=> .__dsl_suffix(__dsl_suffix!(#marker))),
                ));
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
            let mut operand = false;
            let mut at_arm = false;
            let mut dot = false;
            while !input.is_empty() {
                if input.peek(Token![=>]) {
                    out.extend(input.parse::<Token![=>]>()?.to_token_stream());
                    at_arm = true;
                    qualified = false;
                    path_end = false;
                    operand = false;
                    continue;
                }
                if let Some(attribute) = rust_attribute(input)? {
                    out.extend(attribute);
                    operand = false;
                    continue;
                }
                if operand
                    && !qualified
                    && let Some(tokens) = self.suffix(input)?
                {
                    out.extend(tokens);
                    path_end = false;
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
                    operand = true;
                    continue;
                }
                if input.peek(Token![::]) {
                    out.extend(input.parse::<Token![::]>()?.to_token_stream());
                    qualified = true;
                    path_end = false;
                    operand = false;
                    continue;
                }
                if path_end && input.peek(Token![!]) && !input.peek(Token![!=]) {
                    let fork = input.fork();
                    let bang: Token![!] = fork.parse()?;
                    if fork.peek(syn::token::Paren)
                        || fork.peek(syn::token::Bracket)
                        || fork.peek(syn::token::Brace)
                    {
                        let group: Group = fork.parse()?;
                        operand = group.delimiter() != Delimiter::Brace;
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
                    operand = false;
                    continue;
                }

                let token: TokenTree = input.parse()?;
                let next_dot = matches!(&token, TokenTree::Punct(p) if p.as_char() == '.');
                // The right endpoint of a range starts an operand.
                qualified = next_dot && !dot;
                dot = next_dot;
                path_end = matches!(&token, TokenTree::Ident(id)
                    if syn::parse2::<Ident>(id.to_token_stream()).is_ok());
                operand = path_end
                    || match &token {
                        TokenTree::Ident(name) => matches!(
                            name.to_string().as_str(),
                            "self" | "true" | "false" | "await"
                        ),
                        TokenTree::Punct(punct) => operand && punct.as_char() == '?',
                        TokenTree::Literal(_) => true,
                        // A braced expression can end a statement without `;`.
                        // Parentheses make a following suffix unambiguous.
                        TokenTree::Group(group) => group.delimiter() != Delimiter::Brace,
                    };
                if let TokenTree::Group(group) = token {
                    let children = self.normalize(group.stream())?;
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
        if !(input.peek(Token![if]) || input.peek(Token![while]) || input.peek(Token![match])) {
            return Ok(());
        }
        let keywords = self.engine.graph.keywords();
        if keywords.is_empty() {
            return Ok(());
        }
        let fork = input.fork();
        let _: TokenTree = fork.parse()?;
        if let Ok(expr) = fork.call(Expr::parse_without_eager_brace)
            && fork.peek(syn::token::Brace)
            && let Some(word) = ending_name(&expr)
            && keywords.contains(word.to_string().as_str())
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
