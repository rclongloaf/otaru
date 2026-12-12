use std::{
    any::Any,
    cell::OnceCell,
    collections::{
        BTreeSet,
        HashSet,
    },
    rc::Rc,
    sync::atomic::{
        AtomicUsize,
        Ordering,
    },
};

use crate::{
    CompileContext,
    OperationInfo,
    ParseContext,
};
use proc_macro2::Span;
use syn::{
    Error,
    Result,
};
use syn::{
    Expr,
    parse::ParseStream,
};

use crate::{
    ExprTransformPlugin,
    PrefixPlugin,
    SuffixPlugin,
};

/// Registration handle for defining precedence when assembling a dialect.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct PluginId {
    graph: usize,
    index: usize,
}

pub(crate) trait RegisteredPrefix {
    fn block_form(&self) -> bool;
    fn parse(&self, input: ParseStream<'_>, cx: &ParseContext<'_>)
    -> Result<Option<OperationInfo>>;
    fn lower(&self, operation: &OperationInfo, cx: &mut CompileContext<'_>) -> Result<Expr>;
}

impl<P: PrefixPlugin> RegisteredPrefix for P {
    fn block_form(&self) -> bool {
        PrefixPlugin::block_form(self)
    }

    fn parse(
        &self,
        input: ParseStream<'_>,
        cx: &ParseContext<'_>,
    ) -> Result<Option<OperationInfo>> {
        Ok(PrefixPlugin::parse(self, input, cx)?.map(crate::Operation::erase))
    }

    fn lower(&self, operation: &OperationInfo, cx: &mut CompileContext<'_>) -> Result<Expr> {
        let data = operation
            .data::<P::Parsed>()
            .expect("a registration owns its parsed data");
        PrefixPlugin::lower(self, data.clone(), cx)
    }
}

pub(crate) trait RegisteredSuffix {
    fn parse(&self, input: ParseStream<'_>, cx: &ParseContext<'_>) -> Result<Option<Rc<dyn Any>>>;
    fn lower(&self, left: Expr, right: &dyn Any, cx: &ParseContext<'_>) -> Result<Expr>;
}

impl<P: SuffixPlugin> RegisteredSuffix for P {
    fn parse(&self, input: ParseStream<'_>, cx: &ParseContext<'_>) -> Result<Option<Rc<dyn Any>>> {
        Ok(SuffixPlugin::parse(self, input, cx)?.map(|value| Rc::new(value) as Rc<dyn Any>))
    }

    fn lower(&self, left: Expr, right: &dyn Any, cx: &ParseContext<'_>) -> Result<Expr> {
        let right = right
            .downcast_ref::<P::Parsed>()
            .expect("a registration owns its parsed data");
        SuffixPlugin::lower(self, left, right.clone(), cx)
    }
}

pub(crate) enum Extension {
    Prefix {
        owner: usize,
        keyword: &'static str,
        plugin: Box<dyn RegisteredPrefix>,
    },
    Suffix {
        keyword: &'static str,
        plugin: Box<dyn RegisteredSuffix>,
    },
    Transform(Box<dyn ExprTransformPlugin>),
}

impl Extension {
    pub fn prefix(keyword: &'static str, plugin: impl PrefixPlugin + 'static) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        Self::Prefix {
            owner: NEXT.fetch_add(1, Ordering::Relaxed),
            keyword,
            plugin: Box::new(plugin),
        }
    }

    fn name(&self) -> &str {
        match self {
            Self::Prefix { keyword, .. } | Self::Suffix { keyword, .. } => keyword,
            Self::Transform(plugin) => plugin.name(),
        }
    }
}

pub(crate) struct PluginGraph {
    id: usize,
    entries: Vec<Option<Extension>>,
    edges: BTreeSet<(PluginId, PluginId)>,
    order: OnceCell<Vec<PluginId>>,
    keywords: OnceCell<HashSet<&'static str>>,
}

impl Default for PluginGraph {
    fn default() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        Self {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            entries: Vec::new(),
            edges: BTreeSet::new(),
            order: OnceCell::new(),
            keywords: OnceCell::new(),
        }
    }
}

impl PluginGraph {
    pub fn add(&mut self, plugin: Extension) -> PluginId {
        let id = self.handle(self.entries.len());
        self.entries.push(Some(plugin));
        self.order.take();
        self.keywords.take();
        id
    }

    pub fn keywords(&self) -> &HashSet<&'static str> {
        self.keywords.get_or_init(|| {
            self.entries
                .iter()
                .flatten()
                .filter_map(|extension| match extension {
                    Extension::Prefix { keyword, .. } | Extension::Suffix { keyword, .. } => {
                        Some(*keyword)
                    }
                    Extension::Transform(_) => None,
                })
                .collect()
        })
    }

    pub fn before(&mut self, first: PluginId, second: PluginId) -> Result<()> {
        self.get(first)?;
        self.get(second)?;
        if first == second || self.reaches(second, first) {
            return Err(Error::new(
                Span::call_site(),
                "cycle in the DSL plugin graph",
            ));
        }
        self.edges.insert((first, second));
        self.order.take();
        Ok(())
    }

    fn get(&self, id: PluginId) -> Result<&Extension> {
        (self.id == id.graph)
            .then(|| self.entries.get(id.index).and_then(Option::as_ref))
            .flatten()
            .ok_or_else(|| Error::new(Span::call_site(), "unknown DSL plugin registration"))
    }

    fn reaches(&self, from: PluginId, to: PluginId) -> bool {
        let mut pending = vec![from];
        let mut seen = BTreeSet::new();
        while let Some(node) = pending.pop() {
            if node == to {
                return true;
            }
            if seen.insert(node) {
                pending.extend(
                    self.edges
                        .iter()
                        .filter_map(|&(source, target)| (node == source).then_some(target)),
                );
            }
        }
        false
    }

    pub fn require_order(&self, first: PluginId, second: PluginId) -> Result<()> {
        if self.reaches(first, second) {
            return Ok(());
        }
        Err(Error::new(
            Span::call_site(),
            format!(
                "set the order of DSL plugins `{}` and `{}` in the dialect",
                self.get(first)?.name(),
                self.get(second)?.name()
            ),
        ))
    }

    pub fn in_order(&self) -> impl Iterator<Item = (PluginId, &Extension)> {
        let order = self.order.get_or_init(|| {
            let mut degrees = vec![0; self.entries.len()];
            for &(_, target) in &self.edges {
                degrees[target.index] += 1;
            }
            let mut ready: BTreeSet<_> = degrees
                .iter()
                .enumerate()
                .filter_map(|(index, &degree)| {
                    (degree == 0 && self.entries[index].is_some()).then_some(self.handle(index))
                })
                .collect();
            let mut order = Vec::new();
            while let Some(node) = ready.pop_first() {
                order.push(node);
                for &(source, target) in &self.edges {
                    if node == source {
                        degrees[target.index] -= 1;
                        if degrees[target.index] == 0 {
                            ready.insert(target);
                        }
                    }
                }
            }
            order
        });
        order.iter().copied().filter_map(|id| {
            self.entries[id.index]
                .as_ref()
                .map(|extension| (id, extension))
        })
    }

    pub fn ordered(
        &self,
        matches: impl Fn(&Extension) -> bool,
    ) -> Result<Vec<(usize, &Extension)>> {
        let mut selected = Vec::new();
        let mut previous = None;
        for (id, extension) in self.in_order().filter(|(_, extension)| matches(extension)) {
            if let Some(previous_id) = previous {
                self.require_order(previous_id, id)?;
            }
            selected.push((id.index, extension));
            previous = Some(id);
        }
        Ok(selected)
    }

    fn handle(&self, index: usize) -> PluginId {
        PluginId {
            graph: self.id,
            index,
        }
    }

    pub fn prefix(&self, id: usize, owner: usize) -> Option<&dyn RegisteredPrefix> {
        match self.entries.get(id)?.as_ref()? {
            Extension::Prefix {
                owner: actual,
                plugin,
                ..
            } if *actual == owner => Some(plugin.as_ref()),
            _ => None,
        }
    }

    pub fn suffix(&self, id: usize) -> Option<&dyn RegisteredSuffix> {
        match self.entries.get(id)?.as_ref()? {
            Extension::Suffix { plugin, .. } => Some(plugin.as_ref()),
            _ => None,
        }
    }

    pub fn replace_prefix(
        &mut self,
        id: PluginId,
        keyword: &'static str,
        plugin: impl PrefixPlugin + 'static,
    ) -> Result<()> {
        if !matches!(self.get(id)?, Extension::Prefix { .. }) {
            return Err(Error::new(
                Span::call_site(),
                "this registration is not a prefix plugin",
            ));
        }
        self.entries[id.index] = Some(Extension::prefix(keyword, plugin));
        self.keywords.take();
        Ok(())
    }

    pub fn remove(&mut self, id: PluginId) -> bool {
        if self.id != id.graph
            || self
                .entries
                .get_mut(id.index)
                .and_then(Option::take)
                .is_none()
        {
            return false;
        }
        self.edges
            .retain(|&(first, second)| first != id && second != id);
        self.order.take();
        self.keywords.take();
        true
    }
}
