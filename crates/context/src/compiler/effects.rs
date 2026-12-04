use std::collections::HashSet;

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
    ContextKey,
    ContextUse,
    Overlay,
    callback_for,
    callbacks::unshadowed,
    operation_use,
};
use otaru_engine::{
    CompileContext,
    FragmentSyntax,
    LexicalBindings,
    Predicate,
    binding_name,
    configuration_attributes,
    expression_attributes,
    pattern_names,
};

impl ContextCompile for CompileContext<'_> {
    /// Analyze uses of the currently visible binding. Companion macro queries
    /// stay deferred until the compiler resolves the invocation path.
    fn context_use(&self, expr: &Expr, key: &ContextKey) -> Predicate {
        self.context_use_in(expr, key, &[], &[])
    }

    /// The caller can supply bindings and attributes from the enclosing AST node
    /// when querying a fragment such as a match arm or loop body.
    fn context_use_in(
        &self,
        expr: &Expr,
        key: &ContextKey,
        bound: &[Ident],
        attributes: &[Attribute],
    ) -> Predicate {
        analyze(self, expr, key, bound, attributes)
    }

    fn context_key(&self, name: &Ident) -> syn::Result<ContextKey> {
        super::registry(self.engine())?.key(name)
    }

    fn context_captures(&self, block: &Block) -> syn::Result<Vec<(ContextKey, Predicate)>> {
        let block = Expr::Block(syn::ExprBlock {
            attrs: Vec::new(),
            label: None,
            block: block.clone(),
        });
        Ok(super::registry(self.engine())?
            .keys()
            .filter_map(|key| {
                let predicate = analyze(self, &block, key, &[], &[]);
                (predicate.known_value() != Some(false)).then(|| (key.clone(), predicate))
            })
            .collect())
    }
}

fn analyze(
    compiler: &CompileContext<'_>,
    expr: &Expr,
    key: &ContextKey,
    bound: &[Ident],
    attributes: &[Attribute],
) -> Predicate {
    let mut visitor = Uses {
        compiler,
        key,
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
    key: &'a ContextKey,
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
        let lookup = &self.key.lookup;
        let no_closure_effects = closures
            .iter()
            .all(|effect| effect.known_value() == Some(false));
        let closures = if no_closure_effects {
            Vec::new()
        } else {
            closures
                .iter()
                .map(|effect| effect.prepare(self.compiler))
                .collect()
        };
        let make_probe = |target: &Path| {
            let payload = quote!(target [#target] lookup [#lookup] closures [#(#closures)*]);
            if no_closure_effects {
                let identity = quote!(#probe #target #lookup).to_string();
                Predicate::test_once(probe.clone(), payload, identity)
            } else {
                Predicate::test(probe.clone(), payload)
            }
        };
        let resolved = self.resolve_target(&target, &mut HashSet::new(), &make_probe);
        self.uses.or(resolved);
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
            && callback
                .schema
                .iter()
                .any(|key| key.id.value() == self.key.id.value())
        {
            self.uses
                .or(unshadowed(enabled, self.names.shadowing(name, 0)));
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
        if let Some(argument) = self.compiler.appended_argument(mac) {
            self.visit_expr(&argument);
            return;
        }
        let Some(operation) = self.compiler.parsed_operation(mac) else {
            return;
        };
        match operation_use(&operation) {
            ContextUse::Read(name) if *name == self.key.name => self.uses = Predicate::known(true),
            ContextUse::Uses(ids) if ids.iter().any(|id| *id == self.key.id.value()) => {
                self.uses = Predicate::known(true)
            }
            ContextUse::Call => {
                if let Some(call) = operation.data::<ExprCall>() {
                    match super::support_path(self.compiler.engine()) {
                        Ok(support) => {
                            self.record_call(call, parse_quote!(#support::__otaru_context_probe))
                        }
                        Err(error) => self.uses.or(Predicate::error(error.into_compile_error())),
                    }
                }
            }
            ContextUse::Overlay => {
                let overlay = operation.data::<Overlay>().expect("typed overlay metadata");
                for (_, value) in &overlay.bindings {
                    self.visit_expr(value);
                }
                if !overlay
                    .bindings
                    .iter()
                    .any(|(name, _)| *name == self.key.name)
                {
                    self.visit_block(&overlay.body);
                }
            }
            ContextUse::Rebind(id) if id.value() == self.key.id.value() => {
                for fragment in operation.fragments() {
                    if let FragmentSyntax::Expression(expr) = &fragment.syntax {
                        self.visit_expr(expr);
                    }
                }
            }
            _ => {
                for fragment in operation.fragments() {
                    let mut names = Vec::new();
                    for pattern in &fragment.bindings {
                        pattern_names(pattern, &mut names);
                    }
                    self.with_names(names, |this| match &fragment.syntax {
                        FragmentSyntax::Expression(expr) => this.visit_expr(expr),
                        FragmentSyntax::Block(block) => this.visit_block(block),
                    });
                }
            }
        }
    }
}
