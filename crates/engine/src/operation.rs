use std::{
    any::{
        Any,
        TypeId,
    },
    collections::HashMap,
    rc::Rc,
};

use syn::{
    Block,
    Expr,
    Pat,
};

/// A Rust fragment of an operation and the bindings introduced for it.
pub struct Fragment {
    pub syntax: FragmentSyntax,
    pub bindings: Vec<Pat>,
    pub callback: bool,
}

pub enum FragmentSyntax {
    Expression(Expr),
    Block(Block),
}

impl Fragment {
    pub fn expression(expr: &Expr) -> Self {
        Self {
            syntax: FragmentSyntax::Expression(expr.clone()),
            bindings: Vec::new(),
            callback: false,
        }
    }

    pub fn block(block: &Block) -> Self {
        Self {
            syntax: FragmentSyntax::Block(block.clone()),
            bindings: Vec::new(),
            callback: false,
        }
    }

    pub fn with_bindings(mut self, bindings: impl IntoIterator<Item = Pat>) -> Self {
        self.bindings.extend(bindings);
        self
    }

    pub fn in_callback(mut self) -> Self {
        self.callback = true;
        self
    }
}

/// A plugin owns its parsed data. Other phases see the Rust fragments and
/// typed metadata the plugin has chosen to expose.
pub struct Operation<T> {
    data: T,
    fragments: Vec<Fragment>,
    metadata: HashMap<TypeId, Box<dyn Any>>,
}

impl<T: 'static> Operation<T> {
    pub fn new(data: T) -> Self {
        Self {
            data,
            fragments: Vec::new(),
            metadata: HashMap::new(),
        }
    }

    pub fn with_fragments(mut self, fragments: impl IntoIterator<Item = Fragment>) -> Self {
        self.fragments.extend(fragments);
        self
    }

    pub fn annotate<M: 'static>(mut self, metadata: M) -> Self {
        self.metadata.insert(TypeId::of::<M>(), Box::new(metadata));
        self
    }

    pub(crate) fn erase(self) -> OperationInfo {
        OperationInfo {
            data: Box::new(self.data),
            fragments: self.fragments,
            metadata: self.metadata,
        }
    }
}

pub struct OperationInfo {
    data: Box<dyn Any>,
    fragments: Vec<Fragment>,
    metadata: HashMap<TypeId, Box<dyn Any>>,
}

impl OperationInfo {
    pub fn data<T: 'static>(&self) -> Option<&T> {
        self.data.downcast_ref()
    }

    pub fn fragments(&self) -> &[Fragment] {
        &self.fragments
    }

    pub fn annotation<M: 'static>(&self) -> Option<&M> {
        self.metadata.get(&TypeId::of::<M>())?.downcast_ref()
    }
}

pub(crate) struct RegisteredOperation {
    pub registration: usize,
    pub owner: usize,
    pub info: Rc<OperationInfo>,
}
