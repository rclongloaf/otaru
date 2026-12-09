//! Typed context overrides and the macros that declare, read, and pass context keys.
#![forbid(unsafe_code)]

mod binding;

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
}

/// The value that a context key supplies for a borrow.
pub type ContextValue<'ctx, K> = <<K as ContextKey>::Binding as ContextBinding>::Value<'ctx>;

#[doc(hidden)]
pub type ContextTarget<K> = <<K as ContextKey>::Binding as ContextReference>::Target;

#[doc(hidden)]
pub trait ContextSchemaKey<const ID: u64> {
    type Key: ContextKey;
}

impl<K: ContextKey, const ID: u64> ContextSchemaKey<ID> for K {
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
pub use otaru_context_macros::context as context_attr;
#[cfg(feature = "support")]
#[doc(hidden)]
pub use otaru_context_macros::{
    __otaru_capture_records,
    __otaru_contains_key,
    __otaru_context_for_facade,
    __otaru_define_context_set,
    __otaru_expand_context_scope,
    __otaru_install_context,
    __otaru_merge_records,
    __otaru_read_by_id,
    __otaru_resume_context,
};

#[cfg(feature = "key-macros")]
mod identity;
#[cfg(feature = "key-macros")]
#[doc(hidden)]
pub use identity::WireId;
#[cfg(feature = "key-macros")]
mod typed_keys;
#[cfg(feature = "key-macros")]
#[doc(hidden)]
pub use typed_keys::expand_context_key;

/// Export schema companion macros for Rust marker types.

#[cfg(feature = "key-macros")]
#[macro_export]
macro_rules! declare_key_macros {
    ($($name:ident = $key:ty),+ $(,)?) => {
        $(
            #[allow(non_snake_case)]
            #[proc_macro]
            pub fn $name(input: ::proc_macro::TokenStream) -> ::proc_macro::TokenStream {
                $crate::expand_context_key::<$key>(input.into())
                    .unwrap_or_else(|error| error.into_compile_error())
                    .into()
            }
        )+
    };
}
