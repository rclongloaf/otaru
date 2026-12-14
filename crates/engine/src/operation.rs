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
    ExprCall,
    Pat,
};

/// A Rust fragment of an operation and the bindings introduced for it.
#[derive(Clone)]
pub struct Fragment {
    pub syntax: FragmentSyntax,
    pub bindings: Vec<Pat>,
    pub callback: bool,
    metadata: HashMap<TypeId, Rc<dyn Any>>,
}

#[derive(Clone)]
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
            metadata: HashMap::new(),
        }
    }

    pub fn block(block: &Block) -> Self {
        Self {
            syntax: FragmentSyntax::Block(block.clone()),
            bindings: Vec::new(),
            callback: false,
            metadata: HashMap::new(),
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

    /// Attach metadata to this fragment for other compilation phases.
    pub fn annotate<M: 'static>(mut self, metadata: M) -> Self {
        self.metadata.insert(TypeId::of::<M>(), Rc::new(metadata));
        self
    }

    pub fn annotation<M: 'static>(&self) -> Option<&M> {
        self.metadata.get(&TypeId::of::<M>())?.downcast_ref()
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
            metadata: Rc::new(self.metadata),
        }
    }
}

type AppendArgument = fn(&dyn Any, Expr) -> Box<dyn Any>;
struct CallArguments(AppendArgument);

/// Parsed call data that accepts arguments appended by a suffix plugin.
pub trait CallOperation: Clone + 'static {
    fn append_argument(&mut self, argument: Expr);
}

impl<T: CallOperation> Operation<T> {
    /// Allow a suffix to append arguments while preserving the operation's data and metadata.
    pub fn with_call_arguments(self) -> Self {
        self.annotate(CallArguments(|data, argument| {
            let mut call = data
                .downcast_ref::<T>()
                .expect("call operation type")
                .clone();
            call.append_argument(argument);
            Box::new(call)
        }))
    }
}

impl CallOperation for ExprCall {
    fn append_argument(&mut self, argument: Expr) {
        self.args.push(argument);
    }
}

impl Operation<ExprCall> {
    /// Build an operation that accepts arguments appended by suffix plugins.
    pub fn call(call: ExprCall) -> Self {
        let fragments = std::iter::once(call.func.as_ref())
            .chain(call.args.iter())
            .map(Fragment::expression)
            .collect::<Vec<_>>();
        Self::new(call)
            .with_fragments(fragments)
            .with_call_arguments()
    }
}

pub struct OperationInfo {
    data: Box<dyn Any>,
    fragments: Vec<Fragment>,
    metadata: Rc<HashMap<TypeId, Box<dyn Any>>>,
}

impl OperationInfo {
    pub(crate) fn append_call_argument(&self, argument: Expr) -> Option<Self> {
        let append = self.annotation::<CallArguments>()?.0;
        let mut fragments = self.fragments.clone();
        fragments.push(Fragment::expression(&argument));
        Some(Self {
            data: append(self.data.as_ref(), argument),
            fragments,
            metadata: Rc::clone(&self.metadata),
        })
    }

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
