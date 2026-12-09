#[cfg(test)]
mod tests {
    use otaru::prelude::context::context_attr;
    use otaru_context_standalone_macros::Scale;
    use otaru_example_context_keys::Scale;

    #[context_attr(Scale)]
    fn scale() -> u32 {
        otaru::prelude::context::context!(Scale)
    }

    #[test]
    fn uses_the_facade_as_the_default_support_path() {
        assert_eq!(scale(4), 4);
    }
}
