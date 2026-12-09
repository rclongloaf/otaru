use std::{
    any::TypeId,
    hash::{
        DefaultHasher,
        Hash,
        Hasher,
    },
};

/// Key identity carried through macro expansions in the current compiler build.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct WireId(pub u64);

impl WireId {
    pub fn of<K: 'static>() -> Self {
        Self::from_type_id(TypeId::of::<K>())
    }

    pub fn from_type_id(id: TypeId) -> Self {
        let mut hash = DefaultHasher::new();
        id.hash(&mut hash);
        Self(hash.finish())
    }

    pub fn literal(self, span: proc_macro2::Span) -> syn::LitInt {
        syn::LitInt::new(&self.0.to_string(), span)
    }
}
