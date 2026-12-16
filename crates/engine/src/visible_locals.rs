use std::collections::HashSet;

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
    Block,
    Expr,
    FnArg,
    Ident,
    Meta,
    Pat,
    Signature,
    Stmt,
    fold::{
        self,
        Fold,
    },
    parse_quote,
    visit::Visit,
};

use crate::{
    binding_name,
    configuration_attributes,
    is_let_chain,
    pattern_names,
};

struct Binding {
    name: Ident,
    select: Option<Ident>,
}

pub fn parameter_names(sig: &Signature) -> Vec<(Vec<Ident>, Vec<Meta>)> {
    sig.inputs
        .iter()
        .map(|arg| {
            let mut names = Vec::new();
            let attrs = match arg {
                FnArg::Typed(arg) => {
                    pattern_names(&arg.pat, &mut names);
                    &arg.attrs
                }
                FnArg::Receiver(arg) => {
                    names.push(Ident::new("self", arg.self_token.span));
                    &arg.attrs
                }
            };
            (names, configuration_attributes(attrs))
        })
        .collect()
}

pub fn publish_function_locals(
    block: Block,
    parameters: Vec<(Vec<Ident>, Vec<Meta>)>,
    support: &TokenStream,
) -> Block {
    Publisher {
        support,
        bindings: Vec::new(),
        next_selector: 0,
        unpublished: false,
        base: None,
        published: false,
    }
    .entry(block, parameters)
}

pub(crate) fn extend_locals(block: &Block, support: &TokenStream, base: &Ident) -> Option<Block> {
    // Blocks without macro calls have no consumer for a lexical publication.
    let mut calls = MacroCalls(false);
    calls.visit_block(block);
    if !calls.0 {
        return None;
    }

    let mut publisher = Publisher {
        support,
        bindings: Vec::new(),
        next_selector: 0,
        unpublished: false,
        base: Some(base),
        published: false,
    };
    let mut block = publisher.fold_block(block.clone());
    if publisher.published {
        block.stmts.insert(
            0,
            parse_quote!(#support::__otaru_define_locals_base! { [$] base [#base] }),
        );
        Some(block)
    } else {
        None
    }
}

struct MacroCalls(bool);

impl Visit<'_> for MacroCalls {
    fn visit_macro(&mut self, _: &syn::Macro) {
        self.0 = true;
    }
}

struct Publisher<'a> {
    support: &'a TokenStream,
    bindings: Vec<Binding>,
    next_selector: usize,
    unpublished: bool,
    base: Option<&'a Ident>,
    published: bool,
}

impl Publisher<'_> {
    fn scope<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let depth = self.bindings.len();
        let result = f(self);
        self.bindings.truncate(depth);
        result
    }

    fn with_publication<R>(&mut self, unpublished: bool, fold: impl FnOnce(&mut Self) -> R) -> R {
        let previous = std::mem::replace(&mut self.unpublished, unpublished);
        let result = fold(self);
        self.unpublished = previous;
        result
    }

    fn bind(&mut self, names: Vec<Ident>, cfg: Vec<Meta>) -> Vec<Stmt> {
        if names.is_empty() {
            return Vec::new();
        }
        if cfg.is_empty() {
            self.bindings
                .extend(names.into_iter().map(|name| Binding { name, select: None }));
            return Vec::new();
        }

        let mut selectors = Vec::new();
        let support = &self.support;
        // Rust evaluates these attributes in the consuming crate, where this
        // declaration and the original Rust binding have the same configuration.
        for name in names {
            let select = format_ident!(
                "__otaru_local_cfg_{}",
                self.next_selector,
                span = Span::mixed_site()
            );
            self.next_selector += 1;
            selectors.push(parse_quote! {
                #[allow(unused_macros)]
                macro_rules! #select {
                    (then $next:tt tail $tail:tt kept $kept:tt rest $rest:tt) => {
                        #support::__otaru_select_visible_locals! {
                            then $next tail $tail kept $kept rest $rest
                        }
                    };
                }
            });
            selectors.push(parse_quote! {
                #(#[#cfg])*
                #[allow(unused_macros)]
                macro_rules! #select {
                    (then $next:tt tail $tail:tt kept [$($kept:ident)*] rest $rest:tt) => {
                        #support::__otaru_select_visible_locals! {
                            then $next tail $tail kept [$($kept)* #name] rest $rest
                        }
                    };
                }
            });
            self.bindings.push(Binding {
                name,
                select: Some(select),
            });
        }
        selectors
    }

    fn bind_pattern(&mut self, pattern: &Pat, attrs: &[Attribute]) -> Vec<Stmt> {
        let mut names = Vec::new();
        pattern_names(pattern, &mut names);
        self.bind(names, configuration_attributes(attrs))
    }

    fn provider(&mut self) -> Stmt {
        self.published = true;
        let mut shadowed = HashSet::new();
        let visible = self
            .bindings
            .iter()
            .rev()
            .filter(|binding| {
                let name = binding_name(&binding.name);
                if binding.select.is_some() {
                    !shadowed.contains(&name)
                } else {
                    shadowed.insert(name)
                }
            })
            .collect::<Vec<_>>();
        let visible = visible.into_iter().rev();
        let responder = if visible.clone().any(|binding| binding.select.is_some()) {
            let support = &self.support;
            let mut pending = Vec::new();
            let mut names = Vec::new();
            for binding in visible {
                if let Some(select) = &binding.select {
                    pending.push(quote!(names [#(#names)*] conditional #select));
                    names.clear();
                } else {
                    names.push(&binding.name);
                }
            }
            let (next, tail) = if let Some(base) = self.base {
                (
                    quote!([#support::__otaru_add_visible_locals]),
                    quote!({ base [#base] then [$($next)+] tail $tail }),
                )
            } else {
                (quote!([$($next)+]), quote!($tail))
            };
            quote! {
                #support::__otaru_select_visible_locals! {
                    then #next tail #tail kept [] rest [#(#pending)* names [#(#names)*]]
                }
            }
        } else {
            let names = visible.map(|binding| &binding.name);
            if let Some(base) = self.base {
                quote! { #base! { add [#(#names)*] then [$($next)+] tail $tail } }
            } else {
                quote! { $($next)+! { @otaru_visible_locals v1 locals [#(#names)*] input $tail } }
            }
        };
        parse_quote! {
            #[allow(unused_macros)]
            macro_rules! __otaru_visible_locals {
                (@body $body:tt) => { $body };
                (v1 then [$($next:tt)+] tail $tail:tt) => { #responder };
            }
        }
    }

    fn entry(&mut self, body: Block, parameters: Vec<(Vec<Ident>, Vec<Meta>)>) -> Block {
        let mut statements = Vec::new();
        for (names, cfg) in parameters {
            statements.extend(self.bind(names, cfg));
        }
        statements.push(self.provider());
        let mut body = self.with_publication(false, |this| this.fold_block(body));
        body.stmts.splice(0..0, statements);
        body
    }

    fn condition(&mut self, expr: Expr, publish: bool) -> Expr {
        match expr {
            Expr::Let(mut expr) => {
                expr.expr = Box::new(self.condition_operand(*expr.expr, publish));
                self.bind_pattern(&expr.pat, &[]);
                Expr::Let(expr)
            }
            Expr::Binary(mut expr) if is_let_chain(&expr) => {
                let depth = self.bindings.len();
                expr.left = Box::new(self.condition(*expr.left, publish));
                expr.right =
                    Box::new(self.condition(*expr.right, publish || depth != self.bindings.len()));
                Expr::Binary(expr)
            }
            expr => self.condition_operand(expr, publish),
        }
    }

    fn condition_operand(&mut self, expr: Expr, publish: bool) -> Expr {
        self.with_publication(self.unpublished || publish, |this| this.fold_expr(expr))
    }
}

impl Fold for Publisher<'_> {
    fn fold_block(&mut self, mut body: Block) -> Block {
        if self.unpublished {
            return self.entry(body, Vec::new());
        }
        body.stmts = self.scope(|this| {
            let mut statements = Vec::new();
            for stmt in body.stmts {
                if let Stmt::Local(mut local) = stmt {
                    // Neither the initializer nor its else sees the new names.
                    local.init = local.init.map(|init| fold::fold_local_init(this, init));
                    let old_len = this.bindings.len();
                    let selectors = this.bind_pattern(&local.pat, &local.attrs);
                    statements.push(Stmt::Local(local));
                    if this.bindings.len() != old_len {
                        statements.extend(selectors);
                        statements.push(this.provider());
                    }
                } else {
                    statements.push(this.fold_stmt(stmt));
                }
            }
            statements
        });
        body
    }

    fn fold_expr(&mut self, expr: Expr) -> Expr {
        if self.unpublished
            && let Expr::Macro(mut expr) = expr
        {
            // Conditions and unbraced branches have no statement scope.
            // Introduce one at the macro, keeping other subexpressions and
            // the enclosing scrutinee in their original temporary scopes.
            let provider = self.provider();
            let attrs = std::mem::take(&mut expr.attrs);
            return parse_quote!(#(#attrs)* { #provider #expr });
        }
        fold::fold_expr(self, expr)
    }

    fn fold_expr_closure(&mut self, mut expr: syn::ExprClosure) -> syn::ExprClosure {
        self.scope(|this| {
            let depth = this.bindings.len();
            for pattern in &expr.inputs {
                this.bind_pattern(pattern, &[]);
            }
            expr.body = Box::new(this.condition_operand(*expr.body, depth != this.bindings.len()));
            expr
        })
    }

    fn fold_expr_for_loop(&mut self, mut expr: syn::ExprForLoop) -> syn::ExprForLoop {
        expr.expr = Box::new(self.fold_expr(*expr.expr));
        expr.body = self.scope(|this| {
            this.bind_pattern(&expr.pat, &[]);
            this.entry(expr.body, Vec::new())
        });
        expr
    }

    fn fold_expr_if(&mut self, mut expr: syn::ExprIf) -> syn::ExprIf {
        (expr.cond, expr.then_branch) = self.scope(|this| {
            let depth = this.bindings.len();
            let cond = Box::new(this.condition(*expr.cond, false));
            let body = if this.bindings.len() == depth {
                this.fold_block(expr.then_branch)
            } else {
                this.entry(expr.then_branch, Vec::new())
            };
            (cond, body)
        });
        expr.else_branch = expr
            .else_branch
            .map(|(token, other)| (token, Box::new(self.fold_expr(*other))));
        expr
    }

    fn fold_expr_while(&mut self, mut expr: syn::ExprWhile) -> syn::ExprWhile {
        self.scope(|this| {
            let depth = this.bindings.len();
            expr.cond = Box::new(this.condition(*expr.cond, false));
            expr.body = if this.bindings.len() == depth {
                this.fold_block(expr.body)
            } else {
                this.entry(expr.body, Vec::new())
            };
            expr
        })
    }

    fn fold_arm(&mut self, mut arm: syn::Arm) -> syn::Arm {
        self.scope(|this| {
            let depth = this.bindings.len();
            this.bind_pattern(&arm.pat, &[]);
            if let Pat::Guard(mut guard) = arm.pat {
                guard.guard = Box::new(this.condition(*guard.guard, this.bindings.len() != depth));
                arm.pat = Pat::Guard(guard);
            }
            arm.body = Box::new(this.condition_operand(*arm.body, this.bindings.len() != depth));
            arm
        })
    }

    fn fold_item(&mut self, item: syn::Item) -> syn::Item {
        let enclosing = std::mem::take(&mut self.bindings);
        let base = self.base.take();
        let item = fold::fold_item(self, item);
        self.bindings = enclosing;
        self.base = base;
        item
    }

    fn fold_item_fn(&mut self, mut item: syn::ItemFn) -> syn::ItemFn {
        item.block = Box::new(self.entry(*item.block, parameter_names(&item.sig)));
        item
    }

    fn fold_impl_item_fn(&mut self, mut item: syn::ImplItemFn) -> syn::ImplItemFn {
        item.block = self.scope(|this| this.entry(item.block, parameter_names(&item.sig)));
        item
    }

    fn fold_trait_item_fn(&mut self, mut item: syn::TraitItemFn) -> syn::TraitItemFn {
        item.default = item
            .default
            .map(|body| self.scope(|this| this.entry(body, parameter_names(&item.sig))));
        item
    }

    fn fold_expr_const(&mut self, mut expr: syn::ExprConst) -> syn::ExprConst {
        let enclosing = std::mem::take(&mut self.bindings);
        let base = self.base.take();
        expr.block = self.entry(expr.block, Vec::new());
        self.bindings = enclosing;
        self.base = base;
        expr
    }
}
