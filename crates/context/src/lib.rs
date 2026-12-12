//! Typed context overrides and the macros that declare, read, and pass context keys.
#![forbid(unsafe_code)]

#[doc(hidden)]
#[path = "field.rs"]
pub mod __field;
mod binding;
mod identity;
#[cfg(feature = "key-macros")]
mod typed_keys;

#[cfg(feature = "key-macros")]
#[doc(hidden)]
pub use typed_keys::{
    __otaru_check_key_name,
    __otaru_expand_declared_key,
};

#[doc(hidden)]
pub use identity::WireId;

#[doc(hidden)]
pub use binding::{
    BindingLayout,
    ContextReference,
};
pub use binding::{
    ContextBinding,
    Mutable,
    Owned,
    Shared,
};

/// A nominal context key and the binding that supplies its value.
pub trait ContextKey: 'static {
    type Binding: ContextBinding;

    #[doc(hidden)]
    const __OTARU_KEY_NAME: &'static str;
    #[doc(hidden)]
    const __OTARU_KEY_DESCRIPTION: &'static str;
}

/// The value that a context key supplies for a borrow.
pub type ContextValue<'ctx, K> = <<K as ContextKey>::Binding as ContextBinding>::Value<'ctx>;

#[doc(hidden)]
pub type ContextTarget<K> = <<K as ContextKey>::Binding as ContextReference>::Target;

#[doc(hidden)]
pub trait ContextSchemaKey<const ID: u128> {
    type Key: ContextKey;
}

impl<K: ContextKey, const ID: u128> ContextSchemaKey<ID> for K {
    type Key = K;
}

/// A key that can be retained by a plugin and restored in a later execution.
pub trait ContextSnapshot: ContextKey {
    type Saved: 'static;

    fn save(value: &ContextValue<'_, Self>) -> Self::Saved;
    fn restore(saved: &Self::Saved) -> ContextValue<'_, Self>;
}

#[doc(hidden)]
pub fn __otaru_save<K: ContextSnapshot>(
    _: ::core::marker::PhantomData<fn() -> K>,
    value: &ContextValue<'_, K>,
) -> K::Saved {
    K::save(value)
}

#[doc(hidden)]
pub fn __otaru_restore<K: ContextSnapshot>(
    _: ::core::marker::PhantomData<fn() -> K>,
    saved: &K::Saved,
) -> ContextValue<'_, K> {
    K::restore(saved)
}

#[cfg(feature = "support")]
mod support;
#[cfg(feature = "support")]
#[doc(hidden)]
pub use otaru_context_macros::{
    __otaru_capture_records,
    __otaru_contains_key,
    __otaru_context_args_for_facade,
    __otaru_context_fields_for_facade,
    __otaru_context_for_facade,
    __otaru_context_key_for_facade,
    __otaru_define_context_set,
    __otaru_expand_call,
    __otaru_expand_context_scope,
    __otaru_expand_ctx,
    __otaru_expand_key,
    __otaru_install_context,
    __otaru_merge_records,
    __otaru_project_field_context,
    __otaru_read_by_id,
    __otaru_resume_context,
    __otaru_resume_ctx,
    __otaru_resume_fields,
};
#[cfg(feature = "support")]
pub use otaru_context_macros::{
    context,
    context_args,
    context_fields,
    context_key,
};

#[cfg(feature = "support")]
#[doc(hidden)]
pub use otaru_protocol as __protocol;
