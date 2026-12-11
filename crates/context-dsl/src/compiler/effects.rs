use super::syntax::wire_tokens;
use std::{
    borrow::Cow,
    collections::HashSet,
};

use otaru_context::WireId;
use proc_macro2::TokenStream;

use quote::quote;
use syn::{
    Arm,
    Attribute,
    Block,
    Expr,
    ExprCall,
    Ident,
    Item,
    Local,
    Macro,
    Meta,
    Path,
    Stmt,
    UseTree,
    parse_quote,
    punctuated::Punctuated,
    visit::{
        self,
        Visit,
    },
};

use super::{
    ContextCompile,
    ContextEffects,
    ContextKeyRef,
    ContextUse,
    Overlay,
    callback_for,
    callbacks::unshadowed,
};
use otaru_engine::{
    CompileContext,
    FragmentSyntax,
    LexicalBindings,
    OperationInfo,
    Predicate,
    binding_name,
    configuration_attributes,
    expression_attributes,
    pattern_names,
};

impl ContextCompile for CompileContext<'_> {
    /// Analyze uses of the currently visible binding. Companion macro queries
    /// stay deferred until the compiler resolves the invocation path.
    fn context_use(&self, expr: &Expr, key: &ContextKeyRef) -> Predicate {
        self.context_use_in(expr, key, &[], &[])
    }

    /// The caller can supply bindings and attributes from the enclosing AST node
    /// when querying a fragment such as a match arm or loop body.
    fn context_use_in(
        &self,
        expr: &Expr,
        key: &ContextKeyRef,
        bound: &[Ident],
        attributes: &[Attribute],
    ) -> Predicate {
        let id = key.id();
        let literal = wire_tokens(id);
        analyze(
            self,
            expr,
            Some(id),
            quote!(#literal),
            &[],
            bound,
            attributes,
        )
    }
}

pub(super) fn capture_plan(
    cx: &CompileContext<'_>,
    block: &Block,
    excluded: &[WireId],
) -> TokenStream {
    let expr = Expr::Block(syn::ExprBlock {
        attrs: Vec::new(),
        label: None,
        block: block.clone(),
    });
    let test = analyze(
        cx,
        &expr,
        None,
        quote!([@ context_wire]),
        excluded,
        &[],
        &[],
    );
    if test.known_value() == Some(false) {
        return quote!([]);
    }
    let test = test.prepare_with(cx, &mark_predicate);
    let excluded = excluded.iter().copied().map(wire_tokens);
    quote!([#test [#(#excluded)*]])
}

fn mark_predicate(name: Ident) -> TokenStream {
    quote!([@ predicate #name])
}

fn analyze(
    compiler: &CompileContext<'_>,
    expr: &Expr,
    id: Option<WireId>,
    wire: TokenStream,
    excluded: &[WireId],
    bound: &[Ident],
    attributes: &[Attribute],
) -> Predicate {
    let mut visitor = Uses {
        compiler,
        id,
        wire,
        excluded,
        uses: Predicate::default(),
        names: {
            let mut scope = LexicalBindings::default();
            scope.enter(bound);
            scope
        },
        imports: Vec::new(),
    };
    visitor.visit_expr(expr);
    let uses = std::mem::take(&mut visitor.uses);
    visitor.with_configuration(uses, attributes)
}

struct Uses<'a, 'engine> {
    compiler: &'a CompileContext<'engine>,
    id: Option<WireId>,
    wire: TokenStream,
    excluded: &'a [WireId],
    uses: Predicate,
    names: LexicalBindings,
    imports: Vec<Imports>,
}

#[derive(Default)]
struct Imports {
    aliases: Vec<UseAlias>,
    glob: bool,
}

struct UseAlias {
    name: Ident,
    source: Path,
    attrs: Vec<Meta>,
}

impl Imports {
    fn record(&mut self, item: &syn::ItemUse) {
        let config = configuration_attributes(&item.attrs);
        let mut path = Path {
            leading_colon: item.leading_colon,
            segments: Punctuated::new(),
        };
        self.visit(&item.tree, &mut path, &config);
    }

    fn visit(&mut self, tree: &UseTree, prefix: &mut Path, attrs: &[Meta]) {
        match tree {
            UseTree::Path(path) => {
                let mut nested = prefix.clone();
                nested.segments.push(path.ident.clone().into());
                self.visit(&path.tree, &mut nested, attrs);
            }
            UseTree::Name(name) => self.alias(&name.ident, &name.ident, prefix, attrs),
            UseTree::Rename(rename) => self.alias(&rename.ident, &rename.rename, prefix, attrs),
            UseTree::Group(group) => {
                for tree in &group.items {
                    self.visit(tree, prefix, attrs);
                }
            }
            UseTree::Glob(_) => self.glob = true,
        }
    }

    fn alias(&mut self, source: &Ident, alias: &Ident, prefix: &Path, attrs: &[Meta]) {
        let mut path = prefix.clone();
        let name = if source == "self" && !prefix.segments.is_empty() {
            if alias == "self" {
                path.segments.last().unwrap().ident.clone()
            } else {
                alias.clone()
            }
        } else {
            path.segments.push(source.clone().into());
            alias.clone()
        };
        self.aliases.push(UseAlias {
            name,
            source: path,
            attrs: attrs.to_vec(),
        });
    }
}

impl Uses<'_, '_> {
    fn prepare(&self, predicate: &Predicate) -> TokenStream {
        if self.id.is_some() {
            predicate.prepare(self.compiler)
        } else {
            predicate.prepare_with(self.compiler, &mark_predicate)
        }
    }

    fn condition(&mut self, expression: &Expr) {
        match expression {
            Expr::Let(value) => {
                self.visit_expr(&value.expr);
                let mut names = Vec::new();
                pattern_names(&value.pat, &mut names);
                self.names.bind(&names, Vec::new());
            }
            Expr::Binary(value) if otaru_engine::is_let_chain(value) => {
                self.condition(&value.left);
                self.condition(&value.right);
            }
            _ => self.visit_expr(expression),
        }
    }

    fn subexpression(&mut self, visit: impl FnOnce(&mut Self)) -> Predicate {
        let enclosing = std::mem::take(&mut self.uses);
        visit(self);
        std::mem::replace(&mut self.uses, enclosing)
    }

    fn with_names(&mut self, names: Vec<Ident>, visit: impl FnOnce(&mut Self)) {
        self.names.enter(&names);
        visit(self);
        self.names.leave();
    }

    fn with_configuration(&self, uses: Predicate, attrs: &[Attribute]) -> Predicate {
        let attrs = configuration_attributes(attrs);
        if attrs.is_empty() || uses.known_value() == Some(false) {
            return uses;
        }
        Predicate::configured(
            vec![(quote!(#( #[#attrs] )*), uses)],
            Predicate::known(false),
        )
    }

    fn include_configured(&mut self, attrs: &[Attribute], visit: impl FnOnce(&mut Self)) {
        if attrs
            .iter()
            .any(|attr| attr.path().is_ident("cfg") || attr.path().is_ident("cfg_attr"))
        {
            let effect = self.subexpression(visit);
            self.uses.or(self.with_configuration(effect, attrs));
        } else {
            visit(self);
        }
    }

    fn record_call(&mut self, call: &ExprCall, probe: syn::Path) {
        let Expr::Path(path) = call.func.as_ref() else {
            return;
        };
        let mut target = path.path.clone();
        for segment in &mut target.segments {
            segment.arguments = syn::PathArguments::None;
        }
        let mut closures = Vec::new();
        for argument in &call.args {
            if let Expr::Closure(closure) = argument
                && closure.asyncness.is_none()
            {
                closures.push(self.subexpression(|this| this.visit_expr(argument)));
            } else {
                closures.push(Predicate::known(false));
                self.visit_expr(argument);
            }
        }
        let wire = &self.wire;
        let no_closure_effects = closures
            .iter()
            .all(|effect| effect.known_value() == Some(false));
        let closures = if no_closure_effects {
            Vec::new()
        } else {
            closures.iter().map(|effect| self.prepare(effect)).collect()
        };
        let make_probe = |target: &Path| {
            let payload = quote!(target [#target] wire #wire closures [#(#closures)*]);
            if no_closure_effects {
                let identity = quote!(#probe #target #wire).to_string();
                Predicate::test_once(probe.clone(), payload, identity)
            } else {
                Predicate::test(probe.clone(), payload)
            }
        };
        let resolved = self.resolve_target(&target, &mut HashSet::new(), &make_probe);
        self.uses.or(resolved);
    }

    fn key_matches_path(&self, path: &Path) -> Predicate {
        let engine = self.compiler.engine();
        let result = (|| {
            let support = super::support_path(engine)?;
            let wire = &self.wire;
            let probe: Path = parse_quote!(#support::__otaru_key_probe);
            Ok(self.resolve_target(path, &mut HashSet::new(), &|target| {
                let payload = quote!(target [#target] wire #wire);
                Predicate::test_once(
                    probe.clone(),
                    payload,
                    quote!(#probe #target #wire).to_string(),
                )
            }))
        })();
        result.unwrap_or_else(|error: syn::Error| Predicate::error(error.into_compile_error()))
    }

    fn matches_ids<'a>(
        &self,
        ids: impl IntoIterator<Item = (u128, Cow<'a, str>, &'a str)>,
    ) -> Predicate {
        if let Some(id) = self.id {
            let expected = id.declaration();
            let mut found = false;
            for (fingerprint, declaration, description) in ids {
                if fingerprint == id.fingerprint {
                    if declaration != expected {
                        let message = format!(
                            "context key identifier collision between {} and {description}",
                            id.description
                        );
                        return Predicate::error(quote!(::core::compile_error!(#message)));
                    }
                    found = true;
                }
            }
            return Predicate::known(found);
        }
        let mut allowed =
            ids.into_iter()
                .filter(|(fingerprint, declaration, _)| {
                    !self.excluded.iter().any(|id| {
                        id.fingerprint == *fingerprint && id.declaration() == *declaration
                    })
                })
                .map(|(fingerprint, declaration, description)| {
                    let declaration = declaration.as_ref();
                    quote!((#fingerprint #declaration #description))
                })
                .peekable();
        if allowed.peek().is_none() {
            return Predicate::known(false);
        }
        let support = match super::support_path(self.compiler.engine()) {
            Ok(support) => support,
            Err(error) => return Predicate::error(error.into_compile_error()),
        };
        let wire = &self.wire;
        Predicate::test(
            parse_quote!(#support::__otaru_wire_probe),
            quote!(key #wire keys [#(#allowed)*]),
        )
    }

    fn unless_shadowed(&mut self, shadows: Predicate, visit: impl FnOnce(&mut Self)) {
        match shadows.known_value() {
            Some(false) => visit(self),
            Some(true) => {}
            None => {
                let usage = self.subexpression(visit);
                if usage.known_value() == Some(false) {
                    return;
                }
                let support = match super::support_path(self.compiler.engine()) {
                    Ok(support) => support,
                    Err(error) => {
                        self.uses.or(Predicate::error(error.into_compile_error()));
                        return;
                    }
                };
                let shadows = self.prepare(&shadows);
                let usage = self.prepare(&usage);
                self.uses.or(Predicate::test(
                    parse_quote!(#support::__otaru_unshadowed_key_use),
                    quote!(shadows #shadows usage #usage),
                ));
            }
        }
    }

    fn record_overlay(&mut self, overlay: &Overlay) {
        let mut shadows = Predicate::known(false);
        for (path, value) in &overlay.bindings {
            self.visit_expr(value);
            shadows.or(self.key_matches_path(path));
        }
        self.unless_shadowed(shadows, |this| this.visit_block(&overlay.body));
    }

    fn resolve_target(
        &self,
        target: &Path,
        pending: &mut HashSet<String>,
        test: &impl Fn(&Path) -> Predicate,
    ) -> Predicate {
        let Some(first) = target.segments.first() else {
            return test(target);
        };
        let name = binding_name(&first.ident);
        if target.leading_colon.is_some()
            || matches!(name.as_str(), "self" | "super" | "crate")
            || !pending.insert(name.clone())
        {
            return test(target);
        }

        let mut alternatives = Vec::new();
        let mut fallback = None;
        for layer in self.imports.iter().rev() {
            for alias in layer
                .aliases
                .iter()
                .filter(|alias| binding_name(&alias.name) == name)
            {
                let mut path = alias.source.clone();
                path.segments
                    .extend(target.segments.iter().skip(1).cloned());
                let resolved = self.resolve_target(&path, pending, test);
                if alias.attrs.is_empty() {
                    fallback = Some(resolved);
                    break;
                }
                let attrs = &alias.attrs;
                alternatives.push((quote!(#( #[#attrs] )*), resolved));
            }
            if fallback.is_some() {
                break;
            }
            if layer.glob {
                let error = syn::Error::new_spanned(
                    target,
                    "qualify this DSL call or import it explicitly to resolve its metadata outside the block",
                ).into_compile_error();
                fallback = Some(Predicate::error(error));
                break;
            }
        }
        pending.remove(&name);
        let fallback = fallback.unwrap_or_else(|| test(target));
        if alternatives.is_empty() {
            return fallback;
        }
        alternatives.reverse();
        Predicate::configured(alternatives, fallback)
    }
}

impl<'ast> Visit<'ast> for Uses<'_, '_> {
    fn visit_expr(&mut self, expr: &'ast Expr) {
        if self.uses.known_value() == Some(true) {
            return;
        }
        self.include_configured(expression_attributes(expr), |this| {
            visit::visit_expr(this, expr)
        });
    }

    fn visit_block(&mut self, block: &'ast Block) {
        let mut imports = Imports::default();
        for stmt in &block.stmts {
            if let Stmt::Item(Item::Use(import)) = stmt {
                imports.record(import);
            }
        }
        let has_imports = imports.glob || !imports.aliases.is_empty();
        if has_imports {
            self.imports.push(imports);
        }
        self.with_names(Vec::new(), |this| {
            for stmt in &block.stmts {
                this.visit_stmt(stmt);
            }
        });
        if has_imports {
            self.imports.pop();
        }
    }

    fn visit_local(&mut self, local: &'ast Local) {
        self.include_configured(&local.attrs, |this| {
            if let Some(init) = &local.init {
                this.visit_expr(&init.expr);
                if let Some((_, diverge)) = &init.diverge {
                    this.visit_expr(diverge);
                }
            }
        });
        let mut names = Vec::new();
        pattern_names(&local.pat, &mut names);
        self.names
            .bind(&names, configuration_attributes(&local.attrs));
    }

    fn visit_stmt_macro(&mut self, value: &'ast syn::StmtMacro) {
        self.include_configured(&value.attrs, |this| this.visit_macro(&value.mac));
    }

    fn visit_item(&mut self, _: &'ast Item) {}

    fn visit_expr_call(&mut self, call: &'ast ExprCall) {
        if let Expr::Path(path) = call.func.as_ref()
            && let Some(name) = path.path.get_ident()
            && let Some((callback, enabled)) = callback_for(self.compiler, name)
        {
            let matches = self.matches_ids(callback.schema.iter().map(|key| {
                (
                    key.fingerprint,
                    Cow::Borrowed(key.declaration.as_str()),
                    key.description.as_str(),
                )
            }));
            let effect = if enabled.known_value() == Some(true) {
                matches
            } else if let Some(matches) = matches.known_value() {
                if matches {
                    enabled
                } else {
                    Predicate::known(false)
                }
            } else {
                // Both the callback binding and the marker must match.
                let Some(support) = super::support_path(self.compiler.engine()).ok() else {
                    return;
                };
                Predicate::test(parse_quote!(#support::__otaru_callback_key_use), {
                    let enabled = self.prepare(&enabled);
                    let matches = self.prepare(&matches);
                    quote!(enabled #enabled usage #matches)
                })
            };
            self.uses
                .or(unshadowed(effect, self.names.shadowing(name, 0)));
        }
        visit::visit_expr_call(self, call);
    }

    fn visit_expr_closure(&mut self, value: &'ast syn::ExprClosure) {
        let mut names = Vec::new();
        for pat in &value.inputs {
            pattern_names(pat, &mut names);
        }
        self.with_names(names, |this| this.visit_expr(&value.body));
    }

    fn visit_expr_if(&mut self, value: &'ast syn::ExprIf) {
        self.with_names(Vec::new(), |this| {
            this.condition(&value.cond);
            this.visit_block(&value.then_branch);
        });
        if let Some((_, other)) = &value.else_branch {
            self.visit_expr(other);
        }
    }

    fn visit_arm(&mut self, arm: &'ast Arm) {
        self.include_configured(&arm.attrs, |this| {
            let mut names = Vec::new();
            pattern_names(&arm.pat, &mut names);
            this.with_names(names, |this| visit::visit_arm(this, arm));
        });
    }

    fn visit_field_value(&mut self, field: &'ast syn::FieldValue) {
        self.include_configured(&field.attrs, |this| this.visit_expr(&field.expr));
    }

    fn visit_expr_for_loop(&mut self, value: &'ast syn::ExprForLoop) {
        self.visit_expr(&value.expr);
        let mut names = Vec::new();
        pattern_names(&value.pat, &mut names);
        self.with_names(names, |this| this.visit_block(&value.body));
    }

    fn visit_expr_while(&mut self, value: &'ast syn::ExprWhile) {
        self.with_names(Vec::new(), |this| {
            this.condition(&value.cond);
            this.visit_block(&value.body);
        });
    }

    fn visit_macro(&mut self, mac: &'ast Macro) {
        let Some(operation) = self.compiler.parsed_operation(mac) else {
            return;
        };
        match operation.annotation::<ContextUse>() {
            Some(ContextUse::Read(path)) => self.uses.or(self.key_matches_path(path)),
            Some(ContextUse::Call) => {
                if let Some(call) = operation.data::<ExprCall>() {
                    match super::support_path(self.compiler.engine()) {
                        Ok(support) => {
                            self.record_call(call, parse_quote!(#support::__otaru_context_probe))
                        }
                        Err(error) => self.uses.or(Predicate::error(error.into_compile_error())),
                    }
                }
            }
            Some(ContextUse::Overlay) => {
                let overlay = operation.data::<Overlay>().expect("typed overlay metadata");
                self.record_overlay(overlay);
            }
            None => self.visit_fragments(&operation),
        }
    }
}

impl Uses<'_, '_> {
    fn visit_fragments(&mut self, operation: &OperationInfo) {
        let effects = operation.annotation::<ContextEffects>();
        let reads = self.matches_ids(
            effects
                .into_iter()
                .flat_map(|effects| effects.reads.iter())
                .map(|key| {
                    (
                        key.fingerprint,
                        Cow::Owned(key.declaration()),
                        key.description,
                    )
                }),
        );
        if reads.known_value() == Some(true) {
            self.uses.or(reads);
            return;
        }
        for (index, fragment) in operation.fragments().iter().enumerate() {
            let shadows = self.matches_ids(
                effects
                    .into_iter()
                    .flat_map(|effects| &effects.rebindings)
                    .filter(|(fragment, _)| *fragment == index)
                    .map(|(_, key)| {
                        (
                            key.fingerprint,
                            Cow::Owned(key.declaration()),
                            key.description,
                        )
                    }),
            );
            let mut names = Vec::new();
            for pattern in &fragment.bindings {
                pattern_names(pattern, &mut names);
            }
            self.with_names(names, |this| {
                this.unless_shadowed(shadows, |this| match &fragment.syntax {
                    FragmentSyntax::Expression(expr) => this.visit_expr(expr),
                    FragmentSyntax::Block(block) => this.visit_block(block),
                });
            });
        }
        self.uses.or(reads);
    }
}
