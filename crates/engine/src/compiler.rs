use std::collections::BTreeMap;
use std::{
    any::{
        Any,
        TypeId,
    },
    cell::Cell,
    rc::Rc,
};

use proc_macro2::{
    Span,
    TokenStream,
};
use quote::{
    format_ident,
    quote,
};
use syn::fold::{
    self,
    Fold,
};
use syn::parse::ParseStream;
use syn::{
    Block,
    Error,
    Expr,
    ExprMacro,
    Ident,
    Pat,
    Path,
    Result,
    Stmt,
    parse_quote,
    spanned::Spanned,
};

use crate::{
    Predicate,
    bindings::{
        self,
        Shadowing,
    },
    configuration_attributes,
    graph::Extension,
    operation::{
        Operation,
        OperationInfo,
    },
    parser::{
        ParseArena,
        ParseContext,
        ParsedBlock,
    },
};

use crate::engine::Engine;
use crate::template::{
    Emissions,
    Plan,
};

/// A prefix syntax extension with a typed parse result.
pub trait Plugin {
    type Parsed: Clone + 'static;
    fn keyword(&self) -> &'static str;
    fn block_form(&self) -> bool {
        false
    }
    fn parse(
        &self,
        input: ParseStream<'_>,
        cx: &ParseContext<'_>,
    ) -> Result<Option<Operation<Self::Parsed>>>;
    fn lower(&self, operation: Self::Parsed, cx: &mut CompileContext<'_>) -> Result<Expr>;
}

/// An argument suffix attached to a Rust or contextual call.
/// The resulting expression is appended in source order.
pub trait ArgumentSuffix {
    fn keyword(&self) -> &'static str;
    fn parse(&self, input: ParseStream<'_>, cx: &ParseContext<'_>) -> Result<Option<Expr>>;
}

/// A transform over Rust expressions. Matching transforms run in graph order.
pub trait ExprTransform {
    fn name(&self) -> &'static str;
    fn accepts(&self, expr: &Expr, cx: &CompileContext<'_>) -> bool;
    fn transform(&self, expr: &mut Expr, cx: &mut TransformContext<'_, '_>) -> Result<()>;
}

type Rewrite = Box<dyn FnOnce(Expr, &mut CompileContext<'_>) -> Result<Expr>>;
type InstallDecoration =
    Box<dyn FnOnce(Expr, &mut CompileContext<'_>) -> Result<(Expr, Option<Rewrite>)>>;

pub struct TransformContext<'a, 'engine> {
    compiler: &'a CompileContext<'engine>,
    rewrites: Vec<InstallDecoration>,
    local_bindings: Vec<(TypeId, Option<Rc<dyn Any>>)>,
}

impl TransformContext<'_, '_> {
    pub fn analysis(&self) -> &CompileContext<'_> {
        self.compiler
    }

    /// Expose a plugin-owned binding while lowering this node's children.
    pub fn bind_local<T: 'static>(&mut self, value: T) {
        self.local_bindings
            .push((TypeId::of::<T>(), Some(Rc::new(value))));
    }

    /// Mask a binding inherited from an enclosing node.
    pub fn hide_local<T: 'static>(&mut self) {
        self.local_bindings.push((TypeId::of::<T>(), None));
    }

    /// Compose an emission around this expression once its children have been lowered.
    pub fn after_children(
        &mut self,
        rewrite: impl FnOnce(Expr, &mut CompileContext<'_>) -> Result<Expr> + 'static,
    ) {
        self.rewrites
            .push(Box::new(move |expr, cx| Ok((rewrite(expr, cx)?, None))));
    }

    /// Edit the lowered AST, then wrap its final form after all such edits.
    pub fn decorate<W>(
        &mut self,
        install: impl FnOnce(Expr, &mut CompileContext<'_>) -> Result<(Expr, W)> + 'static,
    ) where
        W: FnOnce(Expr, &mut CompileContext<'_>) -> Result<Expr> + 'static,
    {
        self.rewrites.push(Box::new(move |expr, cx| {
            let (expr, wrap) = install(expr, cx)?;
            Ok((expr, Some(Box::new(wrap))))
        }));
    }
}

/// Shared lexical analysis and code generation for plugins. Emission produces
/// plans usable even when another crate supplies the environment later.
pub struct CompileContext<'a> {
    engine: &'a Engine,
    names: bindings::LexicalBindings,
    local_bindings: BTreeMap<TypeId, Rc<dyn Any>>,
    state: std::collections::HashMap<std::any::TypeId, Box<dyn std::any::Any>>,
    inline_blocks: Vec<Path>,
    in_dsl_block: bool,
    macro_shadows: bindings::LexicalBindings,
    inline_selectors: Vec<Stmt>,
    diagnostics: Vec<Option<Error>>,
    parsed: Rc<ParseArena>,
    emissions: Emissions,
    next_binding: Cell<usize>,
}

impl<'a> CompileContext<'a> {
    pub fn new(engine: &'a Engine, visible: Vec<Ident>) -> Self {
        let mut names = bindings::LexicalBindings::default();
        names.enter(&visible);
        Self {
            engine,
            names,
            local_bindings: BTreeMap::new(),
            state: std::collections::HashMap::new(),
            inline_blocks: Vec::new(),
            in_dsl_block: false,
            macro_shadows: bindings::LexicalBindings::default(),
            inline_selectors: Vec::new(),
            diagnostics: Vec::new(),
            parsed: Rc::new(ParseArena::default()),
            emissions: Emissions::default(),
            next_binding: Cell::new(0),
        }
    }

    pub fn engine(&self) -> &Engine {
        self.engine
    }

    /// Set expansion-local state for a plugin.
    pub fn set_state<T: 'static>(&mut self, value: T) {
        self.state
            .insert(std::any::TypeId::of::<T>(), Box::new(value));
    }

    pub fn state<T: 'static>(&self) -> Option<&T> {
        self.state.get(&std::any::TypeId::of::<T>())?.downcast_ref()
    }

    /// Recognize this macro path as a DSL entry point in a host block.
    pub fn inline_block(&mut self, path: Path) {
        self.inline_blocks.push(path);
    }

    pub fn input_shadowing(&self, name: &Ident) -> bindings::Shadowing {
        self.names.shadowing(name, 1)
    }

    pub fn fresh_ident(&self, stem: &str) -> Ident {
        let index = self.next_binding.get();
        self.next_binding.set(index + 1);
        generated(&format!("{stem}_{index}"))
    }

    /// Emit a statement holding the profiling guard for the enclosing block.
    pub fn profile_entry(&self, name: TokenStream) -> TokenStream {
        self.engine
            .profile_hook
            .as_ref()
            .map(|hook| {
                let guard = generated("profile");
                quote!(let #guard = #hook(#name);)
            })
            .unwrap_or_default()
    }

    fn inline_shadowing(&self, path: &Path) -> Option<Shadowing> {
        let is_inline = self.inline_blocks.iter().any(|candidate| {
            path.leading_colon.is_some() == candidate.leading_colon.is_some()
                && path.segments.len() == candidate.segments.len()
                && path
                    .segments
                    .iter()
                    .zip(&candidate.segments)
                    .all(|(actual, expected)| {
                        bindings::binding_name(&actual.ident)
                            == bindings::binding_name(&expected.ident)
                            && actual.arguments.is_none()
                            && expected.arguments.is_none()
                    })
        });
        is_inline.then(|| {
            path.get_ident().map_or(Shadowing::None, |name| {
                self.macro_shadows.shadowing(name, 0)
            })
        })
    }

    fn inline_block_plan(&mut self, mac: &syn::Macro) -> Result<Plan> {
        if self.in_dsl_block {
            let name = &mac.path.segments.last().expect("a macro has a name").ident;
            let error = Error::new(
                name.span(),
                format!(
                    "nested `{name}!` is not allowed; use a Rust block inside the existing DSL block"
                ),
            );
            // Let Rust discard this diagnostic when the invocation is disabled.
            return Ok(Plan::raw(error.into_compile_error()));
        }
        let block =
            ParseContext::new(self.engine, &self.parsed).block_tokens(mac.tokens.clone())?;
        self.with_dsl_block(|cx| cx.block_plan(block))
    }

    fn with_dsl_block(&mut self, compile: impl FnOnce(&mut Self) -> Result<Plan>) -> Result<Plan> {
        let previous = std::mem::replace(&mut self.in_dsl_block, true);
        let result = compile(self);
        self.in_dsl_block = previous;
        result
    }

    fn inline_selector(&mut self, configurations: Vec<Vec<syn::Meta>>) -> Ident {
        // Let Rust apply the same cfg attributes and splice the selected tokens
        // at the invocation, preserving the scope of any emitted statements.
        let selector = self.fresh_ident("inline_selector");
        self.inline_selectors.push(parse_quote! {
            #[allow(unused_macros)]
            macro_rules! #selector {
                ({$($original:tt)*} {$($inline:tt)*}) => { $($inline)* };
            }
        });
        for attrs in configurations {
            self.inline_selectors.push(parse_quote! {
                #(#[#attrs])*
                #[allow(unused_macros)]
                macro_rules! #selector {
                    ({$($original:tt)*} {$($inline:tt)*}) => { $($original)* };
                }
            });
        }
        selector
    }

    pub fn appended_argument(&self, mac: &syn::Macro) -> Option<Expr> {
        self.parsed.argument(mac)
    }

    pub fn parsed_operation(&self, mac: &syn::Macro) -> Option<Rc<OperationInfo>> {
        Some(self.parsed.operation(mac)?.info)
    }

    pub fn captures(&self, block: &Block) -> crate::CaptureAnalysis {
        bindings::captures_in(block, self.names.visible(), &self.parsed)
    }

    pub fn check_boundary(&self, block: &Block) -> Result<()> {
        bindings::check_boundary_in(block, &self.parsed)
    }

    /// Compile the body of a standalone DSL invocation.
    pub fn plan(&mut self, block: ParsedBlock) -> Result<Plan> {
        self.with_dsl_block(|cx| cx.plan_host_block(block))
    }

    /// Compile a surrounding Rust block where registered DSL entry macros may be invoked.
    pub fn plan_host_block(&mut self, block: ParsedBlock) -> Result<Plan> {
        let previous = std::mem::replace(&mut self.parsed, block.arena);
        let result = self.block_plan(block.block);
        self.parsed = previous;
        result
    }

    fn lower_fragment<T>(&mut self, lower: impl FnOnce(&mut Self) -> T) -> Result<T> {
        self.diagnostics.push(None);
        let fragment = lower(self);
        match self.diagnostics.pop().unwrap() {
            Some(error) => Err(error),
            None => Ok(fragment),
        }
    }

    pub fn block_plan(&mut self, block: Block) -> Result<Plan> {
        let block = self.lower_fragment(|cx| cx.lower_block(block))?;
        Ok(self.lowered_block(&block))
    }

    pub fn expression_plan(&mut self, expr: Expr) -> Result<Plan> {
        let expr = self.lower_fragment(|cx| cx.fold_expr(expr))?;
        Ok(self.lowered_expression(&expr))
    }

    /// Build a plan from an expression whose descendants have been lowered.
    pub fn lowered_expression(&self, expr: &Expr) -> Plan {
        Plan::from_rust(quote!(#expr), &self.emissions)
    }

    /// Build a plan from a block whose descendants have been lowered.
    pub fn lowered_block(&self, block: &Block) -> Plan {
        let statements = &block.stmts;
        Plan::from_rust(quote!(#(#statements)*), &self.emissions)
    }

    pub fn choice_plan(&self, predicate: Predicate, yes: Plan, no: Plan) -> Plan {
        match predicate.known_value() {
            Some(true) => yes,
            Some(false) => no,
            None => Plan::decision(predicate.prepare(self), yes, no),
        }
    }

    pub fn embed(&mut self, plan: Plan) -> Result<Expr> {
        let protocol = self.engine.protocol();
        self.emit(&parse_quote!(#protocol::__dsl_embed), quote!(plan #plan))
    }

    /// The handler receives `context [..] payload {..}`. Its body may hand a
    /// child plan back to the shared renderer without naming any child plugin.
    pub fn emit(&mut self, handler: &Path, payload: TokenStream) -> Result<Expr> {
        let marker = self.emissions.push(handler.clone(), payload).tokens();
        Ok(parse_quote!(__dsl_emission! { #marker }))
    }

    pub fn with_limited_names<T>(
        &mut self,
        names: &[Ident],
        inherit_bindings: bool,
        body: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        let mut limited = bindings::LexicalBindings::default();
        limited.enter(names);
        limited.enter(&[]);
        for name in names {
            let shadowing = if inherit_bindings {
                self.input_shadowing(name)
            } else {
                bindings::Shadowing::Always
            };
            match shadowing {
                bindings::Shadowing::None => {}
                bindings::Shadowing::Always => limited.bind(std::slice::from_ref(name), Vec::new()),
                bindings::Shadowing::Conditional(conditions) => {
                    for condition in conditions {
                        limited.bind(std::slice::from_ref(name), condition);
                    }
                }
            }
        }
        let original = std::mem::replace(&mut self.names, limited);
        let result = self.without_local_bindings(body);
        self.names = original;
        result
    }

    /// Bind an emitter-owned local while compiling an inline block.
    pub fn with_local_binding<T: 'static, R>(
        &mut self,
        value: T,
        body: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let key = TypeId::of::<T>();
        let previous = self.local_bindings.insert(key, Rc::new(value));
        let result = body(self);
        if let Some(previous) = previous {
            self.local_bindings.insert(key, previous);
        } else {
            self.local_bindings.remove(&key);
        }
        result
    }

    pub fn local_binding<T: 'static>(&self) -> Option<&T> {
        self.local_bindings.get(&TypeId::of::<T>())?.downcast_ref()
    }

    /// Hide local plugin bindings when a nested block has a separate execution boundary.
    pub fn without_local_bindings<T>(&mut self, body: impl FnOnce(&mut Self) -> T) -> T {
        let bindings = std::mem::take(&mut self.local_bindings);
        let result = body(self);
        self.local_bindings = bindings;
        result
    }

    pub fn with_bound_names<T>(&mut self, names: &[Ident], body: impl FnOnce(&mut Self) -> T) -> T {
        self.names.enter(names);
        let result = body(self);
        self.names.leave();
        result
    }

    fn binding_names(&mut self, pat: &Pat) {
        let mut names = Vec::new();
        bindings::pattern_names(pat, &mut names);
        self.names.bind(&names, Vec::new());
    }

    fn operation(&mut self, value: ExprMacro) -> Result<Expr> {
        let span = value.mac.path.span();
        let operation = self
            .parsed
            .operation(&value.mac)
            .ok_or_else(|| Error::new(span, "foreign or invalid DSL operation"))?;
        let plugin = self
            .engine
            .graph
            .prefix(operation.registration, operation.owner)
            .ok_or_else(|| {
                Error::new(
                    span,
                    "this operation does not belong to an active DSL prefix in this engine",
                )
            })?;
        let lowered = plugin.lower(&operation.info, self)?;
        let attributes = value.attrs;
        if attributes.is_empty() {
            Ok(lowered)
        } else {
            Ok(parse_quote!(#(#attributes)* { #lowered }))
        }
    }
}

impl CompileContext<'_> {
    fn apply_transforms(&mut self, mut expr: Expr) -> Result<Expr> {
        let mut cx = TransformContext {
            compiler: self,
            rewrites: Vec::new(),
            local_bindings: Vec::new(),
        };
        let graph = &self.engine.graph;
        graph.ordered(|extension| {
            matches!(extension, Extension::Transform(transform) if transform.accepts(&expr, self))
        })?;
        let mut previous = None;
        for (id, extension) in graph.in_order() {
            if let Extension::Transform(transform) = extension
                && transform.accepts(&expr, self)
            {
                if let Some(previous) = previous {
                    graph.require_order(previous, id)?;
                }
                transform.transform(&mut expr, &mut cx)?;
                previous = Some(id);
            }
        }
        let rewrites = cx.rewrites;
        let bindings = cx.local_bindings;
        let mut previous = Vec::new();
        for (key, value) in bindings {
            let replaced = match value {
                Some(value) => self.local_bindings.insert(key, value),
                None => self.local_bindings.remove(&key),
            };
            previous.push((key, replaced));
        }
        let lowered = self.lower_expr(expr);
        for (key, value) in previous.into_iter().rev() {
            if let Some(value) = value {
                self.local_bindings.insert(key, value);
            } else {
                self.local_bindings.remove(&key);
            }
        }
        let mut expr = lowered?;
        let mut wrappers = Vec::new();
        for rewrite in rewrites {
            let (next, wrapper) = rewrite(expr, self)?;
            expr = next;
            wrappers.extend(wrapper);
        }
        for wrap in wrappers {
            expr = wrap(expr, self)?;
        }
        Ok(expr)
    }

    fn lower_block(&mut self, mut body: Block) -> Block {
        self.names.enter(&[]);
        self.macro_shadows.enter(&[]);
        for stmt in &body.stmts {
            if let Stmt::Item(syn::Item::Use(item)) = stmt {
                let mut names = Vec::new();
                collect_imported_names(&item.tree, &mut names);
                self.macro_shadows
                    .bind(&names, configuration_attributes(&item.attrs));
            }
        }
        let first_selector = self.inline_selectors.len();
        body.stmts = body
            .stmts
            .into_iter()
            .map(|statement| match statement {
                Stmt::Item(syn::Item::Macro(item)) if item.mac.path.is_ident("macro_rules") => {
                    if let Some(name) = &item.ident {
                        self.macro_shadows.bind(
                            std::slice::from_ref(name),
                            configuration_attributes(&item.attrs),
                        );
                    }
                    Stmt::Item(syn::Item::Macro(item))
                }
                Stmt::Local(mut local) => {
                    if let Some(init) = local.init.take() {
                        local.init = Some(fold::fold_local_init(self, init));
                    }
                    let mut names = Vec::new();
                    bindings::pattern_names(&local.pat, &mut names);
                    self.names
                        .bind(&names, crate::configuration_attributes(&local.attrs));
                    Stmt::Local(local)
                }
                Stmt::Macro(stmt)
                    if ParseArena::is_marker(&stmt.mac)
                        || matches!(
                            self.inline_shadowing(&stmt.mac.path),
                            Some(Shadowing::None | Shadowing::Conditional(_))
                        ) =>
                {
                    Stmt::Expr(
                        self.fold_expr(Expr::Macro(ExprMacro {
                            attrs: stmt.attrs,
                            mac: stmt.mac,
                        })),
                        stmt.semi_token,
                    )
                }
                stmt => fold::fold_stmt(self, stmt),
            })
            .collect();
        body.stmts
            .splice(0..0, self.inline_selectors.drain(first_selector..));
        self.names.leave();
        self.macro_shadows.leave();
        body
    }

    fn fold_condition(&mut self, expr: Expr) -> Expr {
        match expr {
            Expr::Let(mut value) => {
                value.expr = Box::new(self.fold_expr(*value.expr));
                self.binding_names(&value.pat);
                Expr::Let(value)
            }
            Expr::Binary(mut value) if bindings::is_let_chain(&value) => {
                value.left = Box::new(self.fold_condition(*value.left));
                value.right = Box::new(self.fold_condition(*value.right));
                Expr::Binary(value)
            }
            value => self.fold_expr(value),
        }
    }

    fn lower_expr(&mut self, expr: Expr) -> Result<Expr> {
        match expr {
            Expr::Macro(value) if ParseArena::is_marker(&value.mac) => self.operation(value),
            Expr::Macro(value) if self.parsed.argument(&value.mac).is_some() => Err(Error::new(
                value.mac.path.span(),
                "an argument suffix must follow a Rust call",
            )),
            Expr::Macro(value) => {
                let emitted = match self.inline_shadowing(&value.mac.path) {
                    None | Some(Shadowing::Always) => return Ok(Expr::Macro(value)),
                    Some(Shadowing::None) => {
                        let plan = self.inline_block_plan(&value.mac)?;
                        self.embed(plan)?
                    }
                    Some(Shadowing::Conditional(configurations)) => {
                        // Only the active alternative can report errors. Leave the
                        // original macro in statement or expression position.
                        let selector = self.inline_selector(configurations);
                        let path = &value.mac.path;
                        let tokens = &value.mac.tokens;
                        let plan = self
                            .inline_block_plan(&value.mac)
                            .unwrap_or_else(|error| Plan::raw(error.into_compile_error()));
                        let protocol = self.engine.protocol();
                        self.emit(
                            &parse_quote!(#protocol::__dsl_inline),
                            quote! {
                                selector [#selector] original { #path! { #tokens } } plan #plan
                            },
                        )?
                    }
                };
                let Expr::Macro(mut embedded) = emitted else {
                    unreachable!()
                };
                embedded.attrs = value.attrs;
                Ok(Expr::Macro(embedded))
            }
            Expr::Closure(closure) => {
                self.names.enter(&[]);
                for pat in &closure.inputs {
                    self.binding_names(pat);
                }
                let closure =
                    self.without_local_bindings(|cx| fold::fold_expr_closure(cx, closure));
                self.names.leave();
                Ok(Expr::Closure(closure))
            }
            expr @ (Expr::Async(_) | Expr::Const(_)) => {
                Ok(self.without_local_bindings(|cx| fold::fold_expr(cx, expr)))
            }
            expr => Ok(fold::fold_expr(self, expr)),
        }
    }
}

impl CompileContext<'_> {
    fn lower_arguments(&mut self, args: &mut syn::punctuated::Punctuated<Expr, syn::Token![,]>) {
        for arg in args.iter_mut() {
            if let Expr::Macro(value) = arg
                && let Some(suffix) = self.parsed.argument(&value.mac)
            {
                *arg = suffix;
            }
        }
    }
}

impl Fold for CompileContext<'_> {
    fn fold_expr_call(&mut self, mut call: syn::ExprCall) -> syn::ExprCall {
        self.lower_arguments(&mut call.args);
        fold::fold_expr_call(self, call)
    }

    fn fold_expr_method_call(&mut self, mut call: syn::ExprMethodCall) -> syn::ExprMethodCall {
        self.lower_arguments(&mut call.args);
        fold::fold_expr_method_call(self, call)
    }

    fn fold_block(&mut self, body: Block) -> Block {
        let mut body = self.lower_block(body);
        let plan = self.lowered_block(&body);
        if plan.has_emissions() {
            let expression = self
                .embed(plan)
                .expect("a compiled plan is a valid emission");
            body.stmts = vec![Stmt::Expr(expression, None)];
        }
        body
    }

    fn fold_item(&mut self, item: syn::Item) -> syn::Item {
        item
    }

    fn fold_arm(&mut self, arm: syn::Arm) -> syn::Arm {
        self.names.enter(&[]);
        self.binding_names(&arm.pat);
        let result = fold::fold_arm(self, arm);
        self.names.leave();
        result
    }

    fn fold_expr_if(&mut self, mut value: syn::ExprIf) -> syn::ExprIf {
        self.names.enter(&[]);
        value.cond = Box::new(self.fold_condition(*value.cond));
        value.then_branch = self.fold_block(value.then_branch);
        self.names.leave();
        value.else_branch = value
            .else_branch
            .map(|(token, branch)| (token, Box::new(self.fold_expr(*branch))));
        value
    }

    fn fold_expr_while(&mut self, mut value: syn::ExprWhile) -> syn::ExprWhile {
        self.names.enter(&[]);
        value.cond = Box::new(self.fold_condition(*value.cond));
        value.body = self.fold_block(value.body);
        self.names.leave();
        value
    }

    fn fold_expr_for_loop(&mut self, mut value: syn::ExprForLoop) -> syn::ExprForLoop {
        value.expr = Box::new(self.fold_expr(*value.expr));
        self.names.enter(&[]);
        self.binding_names(&value.pat);
        value.body = self.fold_block(value.body);
        self.names.leave();
        value
    }

    fn fold_expr(&mut self, expr: Expr) -> Expr {
        if self.diagnostics.last().is_some_and(Option::is_some) {
            return parse_quote!(());
        }
        self.apply_transforms(expr).unwrap_or_else(|error| {
            let frame = self
                .diagnostics
                .last_mut()
                .expect("lowering owns a diagnostic frame");
            if frame.is_none() {
                *frame = Some(error);
            }
            parse_quote!(())
        })
    }
}

fn collect_imported_names(tree: &syn::UseTree, names: &mut Vec<Ident>) {
    match tree {
        syn::UseTree::Path(path) => collect_imported_names(&path.tree, names),
        syn::UseTree::Name(name) => {
            names.push(name.ident.clone());
        }
        syn::UseTree::Rename(rename) => {
            names.push(rename.rename.clone());
        }
        syn::UseTree::Group(group) => {
            for item in &group.items {
                collect_imported_names(item, names);
            }
        }
        syn::UseTree::Glob(_) => {}
    }
}

/// Create a compiler-owned identifier for an emitted binding.
pub fn generated(name: &str) -> Ident {
    format_ident!("__dsl_{name}", span = Span::mixed_site())
}
