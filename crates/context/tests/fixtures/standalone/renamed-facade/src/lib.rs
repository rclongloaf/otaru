#[cfg(test)]
mod tests {

    use otaru_example_context_keys::Scale;
    use otaru_example_macros::Scale;
    use renamed_otaru::prelude::context::{
        Owned,
        context_attr,
        context_key,
    };

    #[context_attr(support = ::renamed_otaru::prelude::context, Scale)]
    fn scale() -> u32 {
        renamed_otaru::prelude::context::context!(Scale)
    }

    #[test]
    fn accepts_an_explicit_support_path_for_a_renamed_facade() {
        assert_eq!(scale(4), 4);
    }

    #[test]
    fn declares_a_key_through_a_renamed_facade() {
        #[context_key(Owned<u32>, support = ::renamed_otaru::prelude::context)]
        struct Local;

        fn check_binding<K: renamed_otaru::prelude::context::ContextKey<Binding = Owned<u32>>>() {}
        check_binding::<Local>();
    }
}
