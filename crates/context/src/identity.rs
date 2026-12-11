use std::{
    any::TypeId,
    hash::{
        DefaultHasher,
        Hash,
        Hasher,
    },
};

/// Key identity used during macro expansion.
#[derive(Clone, Copy)]
pub struct WireId {
    type_id: TypeId,
    pub fingerprint: u128,
    pub description: &'static str,
}

impl PartialEq for WireId {
    fn eq(&self, other: &Self) -> bool {
        self.type_id == other.type_id
    }
}

impl Eq for WireId {}

impl WireId {
    pub fn of<K: crate::ContextKey>() -> Self {
        let type_id = TypeId::of::<K>();
        let mut hash = DefaultHasher::new();
        type_id.hash(&mut hash);
        Self {
            type_id,
            fingerprint: u128::from(hash.finish()),
            description: K::__OTARU_KEY_DESCRIPTION,
        }
    }

    /// The compiler's textual identity travels alongside the hash to detect
    /// collisions within the current compiler build.
    pub fn declaration(self) -> String {
        format!("{:?}", self.type_id)
    }
}
