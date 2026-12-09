#[cfg(test)]
mod tests {
    use otaru_context_standalone_macros::Scale;
    use otaru_example_context_keys::Scale;
    use renamed_otaru::prelude::context::context_attr;

    #[context_attr(support = ::renamed_otaru::prelude::context, Scale)]
    fn scale() -> u32 {
        renamed_otaru::prelude::context::context!(Scale)
    }

    #[test]
    fn accepts_an_explicit_support_path_for_a_renamed_facade() {
        assert_eq!(scale(4), 4);
    }
}
