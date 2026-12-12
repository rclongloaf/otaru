#![deny(unused_variables)]

pub mod scaling {
    use otaru_example_context_keys::Scale;
    use otaru_example_macros::Scale;

    otaru_context::context_set!(pub Screen = Scale);

    #[otaru_context::context(Screen)]
    pub fn scaled<T: Into<u32>>(value: T) -> u32 {
        value.into() * otaru_context::val!(Scale)
    }
}

pub mod spacing {
    use otaru_example_context_keys::Offset;
    use otaru_example_macros::Offset;

    otaru_context::context_set!(pub Screen = Offset);
}

pub mod other_keys {
    pub use otaru_context_facade_fixture::Scale;
    pub use otaru_context_standalone_macros::Scale;
}

#[cfg(test)]
mod tests {
    use otaru_context::{
        call,
        context,
        context_set,
        val,
        with_context,
    };
    use otaru_context_standalone_macros::inherited;
    use otaru_example_context_keys::Locale;
    use otaru_example_macros::Locale;

    mod keys {
        pub use otaru_example_context_keys::{
            Offset,
            Scale,
        };
        pub use otaru_example_macros::{
            Offset,
            Scale,
        };
    }

    use keys::Scale;

    use self::Scale as Factor;

    macro_rules! read_inherited {
        (context $env:tt key [$($key:tt)+]) => {
            otaru_context::__otaru_read_current! { context $env key [$($key)+] }
        };
    }

    context_set!(Screen = Scale + Locale);

    #[context(Screen + Factor)]
    fn caption(value: u32) -> (u32, u32, String) {
        let adjusted = with_context! {
            merge { Factor: val!(Scale) + 2 } {
                inherited!(Factor) * value
            }
        };
        (adjusted, val!(Scale), val!(Locale).to_owned())
    }

    #[test]
    fn reads_ambient_context_from_an_independent_macro() {
        let flat: fn(u32, u32, &str) -> (u32, u32, String) = caption;
        assert_eq!(flat(3, 2, "en"), (12, 2, "en".into()));

        let value = with_context! {
            new { Factor: 4 } {
                inherited! { Scale }
            }
        };
        assert_eq!(value, 4);
    }

    #[test]
    fn attribute_keeps_the_key_type_when_its_name_is_shadowed() {
        #[context(Scale)]
        fn scale() -> u32 {
            use keys::Offset as Scale;

            let _: core::marker::PhantomData<keys::Offset> = core::marker::PhantomData::<Scale>;
            val!(keys::Scale)
        }

        assert_eq!(scale(4), 4);
    }

    #[test]
    fn attribute_preserves_inner_attributes() {
        #[context(Scale)]
        fn scale() -> u32 {
            #![allow(unused_variables)]
            let unused = 0;
            val!(Scale)
        }

        assert_eq!(scale(4), 4);
    }

    #[test]
    fn scoped_bindings_keep_their_key_types_when_names_are_shadowed() {
        let result = with_context! {
            new { Scale: 4 } {
                use keys::Offset as Scale;

                let outer = val!(keys::Scale);
                let merged = with_context! {
                    merge { Scale: 7 } {
                        use keys::Scale;

                        (val!(Scale), val!(keys::Offset))
                    }
                };
                (outer, merged)
            }
        };

        assert_eq!(result, (4, (4, 7)));
    }

    #[test]
    fn context_args_allows_an_explicit_new_context() {
        #[otaru_context::context_args]
        fn run(#[otaru_context::context(Scale)] body: impl FnOnce(u32) -> u32) -> u32 {
            with_context! { new { Scale: 8 } {
                let ordinary = {
                    let body = |amount: u32| amount * 2;
                    body(3)
                };
                ordinary + call!(body(3))
            } }
        }

        assert_eq!(run(|amount, scale| amount * scale), 30);
        assert_eq!(call!(run(|amount, scale| amount * scale)), 30);
    }

    #[test]
    fn empty_function_context_allows_merge_for_a_callback() {
        #[context()]
        fn run(#[context(Scale)] body: impl FnOnce(u32) -> u32) -> u32 {
            with_context! { merge { Scale: 8 } { call!(body(3)) } }
        }

        assert_eq!(run(|amount, scale| amount * scale), 24);
    }
}
