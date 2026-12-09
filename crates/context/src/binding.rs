use core::marker::PhantomData;

/// The value type and read behavior of a context binding.
pub trait ContextBinding: 'static {
    type Value<'ctx>;

    #[doc(hidden)]
    const LAYOUT: BindingLayout = BindingLayout::Value;
}

#[doc(hidden)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BindingLayout {
    Value,
    Shared,
    Mutable,
}

/// Supplies a value of type `T` directly.
pub struct Owned<T>(PhantomData<T>);

/// Supplies a shared borrow of `T`.
pub struct Shared<T: ?Sized>(PhantomData<T>);

/// Supplies an exclusive borrow of `T`. Each context read reborrows it.
pub struct Mutable<T: ?Sized>(PhantomData<T>);

impl<T: 'static> ContextBinding for Owned<T> {
    type Value<'ctx> = T;
}

impl<T: ?Sized + 'static> ContextBinding for Shared<T> {
    type Value<'ctx> = &'ctx T;
    const LAYOUT: BindingLayout = BindingLayout::Shared;
}

impl<T: ?Sized + 'static> ContextBinding for Mutable<T> {
    type Value<'ctx> = &'ctx mut T;
    const LAYOUT: BindingLayout = BindingLayout::Mutable;
}

// Emit explicit references in function signatures so Rust can apply its usual
// lifetime elision and late binding rules. Keep the target lifetime-free.
#[doc(hidden)]
pub trait ContextReference {
    type Target: ?Sized;
}

impl<T: ?Sized> ContextReference for Shared<T> {
    type Target = T;
}

impl<T: ?Sized> ContextReference for Mutable<T> {
    type Target = T;
}
