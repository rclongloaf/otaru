use crate::{
    operation::FragmentSyntax,
    parser::ParseArena,
};
use std::collections::HashSet;
use syn::ext::IdentExt;

pub fn binding_name(ident: &Ident) -> String {
    ident.unraw().to_string()
}

pub fn is_let_chain(expr: &syn::ExprBinary) -> bool {
    matches!(expr.op, syn::BinOp::And(_))
}
use syn::visit::{
    self,
    Visit,
};
use syn::{
    Block,
    Expr,
    Ident,
    Pat,
};

/// Lexical declarations shared by lowering and analyses.
#[derive(Default)]
pub struct LexicalBindings {
    frames: Vec<Vec<(String, Vec<syn::Meta>)>>,
}

pub enum Shadowing {
    None,
    Always,
    Conditional(Vec<Vec<syn::Meta>>),
}

impl LexicalBindings {
    pub fn enter(&mut self, names: &[Ident]) {
        self.frames.push(Vec::new());
        self.bind(names, Vec::new());
    }

    pub fn leave(&mut self) {
        self.frames.pop().expect("a lexical frame has been opened");
    }

    pub fn bind(&mut self, names: &[Ident], configuration: Vec<syn::Meta>) {
        self.frames
            .last_mut()
            .expect("a lexical frame has been opened")
            .extend(
                names
                    .iter()
                    .map(|name| (binding_name(name), configuration.clone())),
            );
    }

    pub fn shadowing(&self, name: &Ident, skip: usize) -> Shadowing {
        let name = binding_name(name);
        let mut conditional = Vec::new();
        for (binding, cfg) in self.frames.iter().skip(skip).flatten() {
            if binding != &name {
                continue;
            }
            if cfg.is_empty() {
                return Shadowing::Always;
            }
            conditional.push(cfg.clone());
        }
        if conditional.is_empty() {
            Shadowing::None
        } else {
            Shadowing::Conditional(conditional)
        }
    }

    pub(crate) fn visible(&self) -> HashSet<String> {
        self.frames
            .iter()
            .flatten()
            .map(|(name, _)| name.clone())
            .collect()
    }
}

pub fn pattern_names(pattern: &Pat, names: &mut Vec<Ident>) {
    struct Names<'a>(&'a mut Vec<Ident>);

    impl<'ast> Visit<'ast> for Names<'_> {
        fn visit_pat_guard(&mut self, pattern: &'ast syn::PatGuard) {
            self.visit_pat(&pattern.pat);
        }

        fn visit_pat_ident(&mut self, pattern: &'ast syn::PatIdent) {
            self.0.push(pattern.ident.clone());

            if let Some((_, subpattern)) = &pattern.subpat {
                self.visit_pat(subpattern);
            }
        }
    }

    Names(names).visit_pat(pattern);
}

pub fn condition_names(expression: &Expr, names: &mut Vec<Ident>) {
    match expression {
        Expr::Let(value) => pattern_names(&value.pat, names),
        Expr::Binary(value) if is_let_chain(value) => {
            condition_names(&value.left, names);
            condition_names(&value.right, names);
        }
        _ => {}
    }
}

/// Facts available from syntax about free variables in a block.
pub struct CaptureAnalysis {
    pub bindings: Vec<Ident>,
    pub writes: Vec<(Ident, CaptureWrite)>,
    pub opaque: Vec<syn::Error>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CaptureWrite {
    Assignment,
    CompoundAssignment,
    MutableBorrow,
}

impl CaptureAnalysis {
    /// Require a complete result for clients that generate automatic inputs.
    pub fn require_complete(self) -> syn::Result<Self> {
        let Some(error) = self.opaque.first() else {
            return Ok(self);
        };
        Err(error.clone())
    }
}

/// Lexical free-variable analysis over the declarations visible to this macro.
/// Binding stacks distinguish same-spelled shadowed declarations during
/// expansion. Rust infers types and implicit borrows after expansion.
pub fn captures(body: &Block, visible: HashSet<String>) -> CaptureAnalysis {
    captures_in(body, visible, &ParseArena::default())
}

pub(crate) fn captures_in(
    body: &Block,
    visible: HashSet<String>,
    arena: &ParseArena,
) -> CaptureAnalysis {
    let mut visitor = Captures {
        arena,
        visible: visible
            .into_iter()
            .map(|name| name.strip_prefix("r#").unwrap_or(&name).to_owned())
            .collect(),
        locals: LexicalBindings::default(),
        seen: HashSet::new(),
        result: CaptureAnalysis {
            bindings: Vec::new(),
            writes: Vec::new(),
            opaque: Vec::new(),
        },
    };

    visitor.visit_block(body);
    visitor.result
}

struct Captures<'a> {
    arena: &'a ParseArena,
    visible: HashSet<String>,
    locals: LexicalBindings,
    seen: HashSet<String>,
    result: CaptureAnalysis,
}

impl Captures<'_> {
    fn bind(&mut self, pattern: &Pat) {
        let mut names = Vec::new();
        pattern_names(pattern, &mut names);
        self.locals.bind(&names, Vec::new());
    }

    fn external(&self, name: &Ident) -> bool {
        self.visible.contains(&binding_name(name))
            && !matches!(self.locals.shadowing(name, 0), Shadowing::Always)
    }

    fn condition(&mut self, expression: &Expr) {
        match expression {
            Expr::Let(value) => {
                self.visit_expr(&value.expr);
                self.bind(&value.pat);
            }
            Expr::Binary(value) if is_let_chain(value) => {
                self.condition(&value.left);
                self.condition(&value.right);
            }
            _ => self.visit_expr(expression),
        }
    }

    fn fail(&mut self, error: syn::Error) {
        self.result.opaque.push(error);
    }

    fn assign(&mut self, expr: &Expr) {
        match expr {
            Expr::Paren(expr) => self.assign(&expr.expr),
            Expr::Tuple(expr) => expr.elems.iter().for_each(|expr| self.assign(expr)),
            Expr::Array(expr) => expr.elems.iter().for_each(|expr| self.assign(expr)),
            Expr::Struct(expr) => expr
                .fields
                .iter()
                .for_each(|field| self.assign(&field.expr)),
            Expr::Call(expr) => expr.args.iter().for_each(|expr| self.assign(expr)),
            _ => {
                if let Some(name) = root_name(expr)
                    && self.external(name)
                {
                    self.result
                        .writes
                        .push((name.clone(), CaptureWrite::Assignment));
                }
            }
        }
    }

    fn macro_body(&mut self, mac: &syn::Macro) -> syn::Result<()> {
        if let Some(argument) = self.arena.argument(mac) {
            self.visit_expr(&argument);
            return Ok(());
        }
        if let Some(operation) = self.arena.operation(mac) {
            for fragment in operation.info.fragments() {
                self.locals.enter(&[]);
                for pattern in &fragment.bindings {
                    self.bind(pattern);
                }
                match &fragment.syntax {
                    FragmentSyntax::Expression(expr) => self.visit_expr(expr),
                    FragmentSyntax::Block(block) => self.visit_block(block),
                }
                self.locals.leave();
            }
            Ok(())
        } else {
            Err(syn::Error::new_spanned(
                mac,
                "automatic captures cannot inspect this macro; supply explicit inputs",
            ))
        }
    }
}

impl<'ast> Visit<'ast> for Captures<'_> {
    fn visit_attribute(&mut self, attribute: &'ast syn::Attribute) {
        if attribute.path().is_ident("cfg") || attribute.path().is_ident("cfg_attr") {
            self.fail(syn::Error::new_spanned(
                attribute,
                "conditional declarations in automatic captures require explicit inputs",
            ));
        }
    }

    fn visit_block(&mut self, block: &'ast Block) {
        self.locals.enter(&[]);
        for statement in &block.stmts {
            match statement {
                syn::Stmt::Local(local) => {
                    for attribute in &local.attrs {
                        self.visit_attribute(attribute);
                    }
                    if let Some(init) = &local.init {
                        self.visit_expr(&init.expr);
                        if let Some((_, diverge)) = &init.diverge {
                            self.visit_expr(diverge);
                        }
                    }
                    self.bind(&local.pat);
                }
                syn::Stmt::Item(item) => self.fail(syn::Error::new_spanned(
                    item,
                    "local items in automatic captures require explicit inputs",
                )),
                _ => self.visit_stmt(statement),
            }
        }
        self.locals.leave();
    }

    fn visit_expr_path(&mut self, value: &'ast syn::ExprPath) {
        if value.qself.is_none() && value.path.segments.len() == 1 {
            let name = &value.path.segments[0].ident;
            if self.external(name) && self.seen.insert(binding_name(name)) {
                self.result.bindings.push(name.clone());
            }
        }
        visit::visit_expr_path(self, value);
    }

    fn visit_expr_closure(&mut self, value: &'ast syn::ExprClosure) {
        self.locals.enter(&[]);
        for pattern in &value.inputs {
            self.bind(pattern);
        }
        self.visit_expr(&value.body);
        self.locals.leave();
    }

    fn visit_expr_for_loop(&mut self, value: &'ast syn::ExprForLoop) {
        self.visit_expr(&value.expr);
        self.locals.enter(&[]);
        self.bind(&value.pat);
        self.visit_block(&value.body);
        self.locals.leave();
    }

    fn visit_expr_match(&mut self, value: &'ast syn::ExprMatch) {
        self.visit_expr(&value.expr);
        for arm in &value.arms {
            self.locals.enter(&[]);
            self.bind(&arm.pat);
            if let Pat::Guard(pattern) = &arm.pat {
                self.visit_expr(&pattern.guard);
            }
            self.visit_expr(&arm.body);
            self.locals.leave();
        }
    }

    fn visit_expr_if(&mut self, value: &'ast syn::ExprIf) {
        self.locals.enter(&[]);
        self.condition(&value.cond);
        self.visit_block(&value.then_branch);
        self.locals.leave();
        if let Some((_, other)) = &value.else_branch {
            self.visit_expr(other);
        }
    }

    fn visit_expr_while(&mut self, value: &'ast syn::ExprWhile) {
        self.locals.enter(&[]);
        self.condition(&value.cond);
        self.visit_block(&value.body);
        self.locals.leave();
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        if let Err(error) = self.macro_body(mac) {
            self.fail(error);
        }
    }

    fn visit_expr_assign(&mut self, value: &'ast syn::ExprAssign) {
        self.assign(&value.left);
        visit::visit_expr_assign(self, value);
    }

    fn visit_expr_binary(&mut self, value: &'ast syn::ExprBinary) {
        if matches!(
            value.op,
            syn::BinOp::AddAssign(_)
                | syn::BinOp::SubAssign(_)
                | syn::BinOp::MulAssign(_)
                | syn::BinOp::DivAssign(_)
                | syn::BinOp::RemAssign(_)
                | syn::BinOp::BitXorAssign(_)
                | syn::BinOp::BitAndAssign(_)
                | syn::BinOp::BitOrAssign(_)
                | syn::BinOp::ShlAssign(_)
                | syn::BinOp::ShrAssign(_)
        ) && let Some(name) = root_name(&value.left)
            && self.external(name)
        {
            self.result
                .writes
                .push((name.clone(), CaptureWrite::CompoundAssignment));
        }
        visit::visit_expr_binary(self, value);
    }

    fn visit_expr_reference(&mut self, value: &'ast syn::ExprReference) {
        if value.mutability.is_some()
            && let Some(name) = root_name(&value.expr)
            && self.external(name)
        {
            self.result
                .writes
                .push((name.clone(), CaptureWrite::MutableBorrow));
        }
        visit::visit_expr_reference(self, value);
    }
}

fn root_name(expression: &Expr) -> Option<&Ident> {
    match expression {
        Expr::Path(value) => value.path.get_ident(),
        Expr::Field(value) => root_name(&value.base),
        Expr::Index(value) => root_name(&value.expr),
        Expr::Paren(value) => root_name(&value.expr),
        _ => None,
    }
}

pub fn check_boundary(body: &Block) -> syn::Result<()> {
    check_boundary_in(body, &ParseArena::default())
}

pub(crate) fn check_boundary_in(body: &Block, arena: &ParseArena) -> syn::Result<()> {
    struct Check<'a> {
        arena: &'a ParseArena,
        error: Option<syn::Error>,
        loops: usize,
        labels: Vec<(Ident, bool)>,
    }

    impl Check<'_> {
        fn local_target(&self, label: Option<&syn::Lifetime>, is_continue: bool) -> bool {
            if let Some(label) = label {
                self.labels
                    .iter()
                    .rev()
                    .find(|(name, _)| name == &label.ident)
                    .is_some_and(|(_, is_loop)| !is_continue || *is_loop)
            } else {
                self.loops > 0
            }
        }

        fn with_target(
            &mut self,
            label: Option<&syn::Label>,
            is_loop: bool,
            visit: impl FnOnce(&mut Self),
        ) {
            if is_loop {
                self.loops += 1;
            }
            if let Some(label) = label {
                self.labels.push((label.name.ident.clone(), is_loop));
            }
            visit(self);
            if label.is_some() {
                self.labels.pop();
            }
            if is_loop {
                self.loops -= 1;
            }
        }
    }

    impl<'ast> Visit<'ast> for Check<'_> {
        fn visit_expr(&mut self, value: &'ast Expr) {
            let crosses = match value {
                Expr::Return(_) | Expr::Try(_) | Expr::Yield(_) => true,
                Expr::Break(value) => !self.local_target(value.label.as_ref(), false),
                Expr::Continue(value) => !self.local_target(value.label.as_ref(), true),
                Expr::Closure(_) | Expr::Async(_) => return,
                _ => false,
            };
            if crosses && self.error.is_none() {
                self.error = Some(syn::Error::new_spanned(
                    value,
                    "this control transfer crosses a generated callback boundary; return a tail expression instead",
                ));
            }
            visit::visit_expr(self, value);
        }

        fn visit_expr_for_loop(&mut self, value: &'ast syn::ExprForLoop) {
            self.visit_expr(&value.expr);
            self.with_target(value.label.as_ref(), true, |check| {
                check.visit_block(&value.body)
            });
        }

        fn visit_expr_while(&mut self, value: &'ast syn::ExprWhile) {
            self.with_target(value.label.as_ref(), true, |check| {
                check.visit_expr(&value.cond);
                check.visit_block(&value.body);
            });
        }

        fn visit_expr_loop(&mut self, value: &'ast syn::ExprLoop) {
            self.with_target(value.label.as_ref(), true, |check| {
                check.visit_block(&value.body)
            });
        }

        fn visit_expr_block(&mut self, value: &'ast syn::ExprBlock) {
            self.with_target(value.label.as_ref(), false, |check| {
                check.visit_block(&value.block)
            });
        }

        fn visit_item(&mut self, _: &'ast syn::Item) {}

        fn visit_macro(&mut self, mac: &'ast syn::Macro) {
            if let Some(argument) = self.arena.argument(mac) {
                self.visit_expr(&argument);
                return;
            }
            if let Some(operation) = self.arena.operation(mac) {
                for fragment in operation
                    .info
                    .fragments()
                    .iter()
                    .filter(|fragment| !fragment.callback)
                {
                    match &fragment.syntax {
                        FragmentSyntax::Expression(expr) => self.visit_expr(expr),
                        FragmentSyntax::Block(block) => self.visit_block(block),
                    }
                }
            }
        }
    }

    let mut check = Check {
        arena,
        error: None,
        loops: 0,
        labels: Vec::new(),
    };
    check.visit_block(body);
    check.error.map_or(Ok(()), Err)
}
