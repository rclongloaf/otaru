use core::marker::PhantomData;

use crate::{
    ContextBinding,
    ContextKey,
    ContextValue,
    Mutable,
    Owned,
    Shared,
};

/// A binding that can supply an argument from a borrowed context entry.
pub trait FieldBinding: ContextBinding {
    fn read<'a, 'value>(value: &'a mut Self::Value<'value>) -> Self::Value<'a>
    where
        'value: 'a;
}

impl<T: Copy + 'static> FieldBinding for Owned<T> {
    #[inline]
    fn read<'a, 'value>(value: &'a mut T) -> T
    where
        'value: 'a,
    {
        *value
    }
}

impl<T: ?Sized + 'static> FieldBinding for Shared<T> {
    #[inline]
    fn read<'a, 'value>(value: &'a mut &'value T) -> &'a T
    where
        'value: 'a,
    {
        value
    }
}

impl<T: ?Sized + 'static> FieldBinding for Mutable<T> {
    #[inline]
    fn read<'a, 'value>(value: &'a mut &'value mut T) -> &'a mut T
    where
        'value: 'a,
    {
        value
    }
}

pub struct Entry<'a, 'value, K: ContextKey, Tail> {
    value: &'a mut ContextValue<'value, K>,
    tail: Tail,
}

#[inline]
pub fn entry<'a, 'value, K: ContextKey, Tail>(
    _: PhantomData<fn() -> K>,
    value: &'a mut ContextValue<'value, K>,
    tail: Tail,
) -> Entry<'a, 'value, K, Tail> {
    Entry { value, tail }
}

pub struct Here;
pub struct Later<I>(PhantomData<I>);

pub trait Take<K, Index> {
    type Value;
    type Rest;
    fn take(self) -> (Self::Value, Self::Rest);
}

impl<'a, 'value: 'a, K: ContextKey, Tail> Take<K, Here> for Entry<'a, 'value, K, Tail>
where
    K::Binding: FieldBinding,
{
    type Value = ContextValue<'a, K>;
    type Rest = Tail;

    #[inline]
    fn take(self) -> (Self::Value, Self::Rest) {
        (K::Binding::read(self.value), self.tail)
    }
}

impl<'a, 'value, K, Head: ContextKey, Tail: Take<K, I>, I> Take<K, Later<I>>
    for Entry<'a, 'value, Head, Tail>
{
    type Value = Tail::Value;
    type Rest = Entry<'a, 'value, Head, Tail::Rest>;

    #[inline]
    fn take(self) -> (Self::Value, Self::Rest) {
        let (value, tail) = self.tail.take();
        (
            value,
            Entry {
                value: self.value,
                tail,
            },
        )
    }
}

/// Select each requested binding once so multiple mutable bindings can coexist.
pub trait Select<Keys, Indices> {
    type Values;
    fn select(self) -> Self::Values;
}

impl<C> Select<(), ()> for C {
    type Values = ();

    #[inline]
    fn select(self) {}
}

impl<C, Key, Keys, Index, Indices> Select<(Key, Keys), (Index, Indices)> for C
where
    C: Take<Key, Index>,
    C::Rest: Select<Keys, Indices>,
{
    type Values = (C::Value, <C::Rest as Select<Keys, Indices>>::Values);

    #[inline]
    fn select(self) -> Self::Values {
        let (value, rest) = self.take();
        (value, rest.select())
    }
}
