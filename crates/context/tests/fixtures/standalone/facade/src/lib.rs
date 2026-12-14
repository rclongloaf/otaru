#[otaru::prelude::context::context_key(otaru::prelude::context::Owned<u32>)]
pub struct Scale;

#[cfg(test)]
mod tests {
    use otaru::prelude::context::{
        Owned,
        context,
        context_key,
    };

    use otaru_example_context_keys::Scale;
    use otaru_example_macros::Scale;

    #[context(Scale)]
    fn scale() -> u32 {
        otaru::prelude::context::val!(Scale)
    }

    #[test]
    fn uses_the_facade_as_the_default_support_path() {
        assert_eq!(scale(4), 4);
    }

    #[test]
    fn declares_a_key_through_the_facade() {
        #[context_key(Owned<u32>)]
        struct Local;

        fn check_binding<K: otaru::prelude::context::ContextKey<Binding = Owned<u32>>>() {}
        check_binding::<Local>();
    }
}

#[otaru::prelude::context::context_key(otaru::prelude::context::Mutable<Vec<u32>>)]
pub struct Slots;
