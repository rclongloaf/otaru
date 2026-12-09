#![deny(unused_variables)]

pub mod scaling {
    use otaru_context_standalone_macros::Scale;
    use otaru_example_context_keys::Scale;

    otaru_context::context_set!(pub Screen = Scale);
}

pub mod spacing {
    use otaru_context_standalone_macros::Offset;
    use otaru_example_context_keys::Offset;

    otaru_context::context_set!(pub Screen = Offset);
}

#[cfg(test)]
mod tests {
    use otaru_context::{
        context,
        context_attr,
        context_set,
        with_context,
    };
    use otaru_context_standalone_macros::{
        Locale,
        inherited,
    };
    use otaru_example_context_keys::Locale;

    mod keys {
        pub use otaru_context_standalone_macros::{
            Offset,
            Scale,
        };
        pub use otaru_example_context_keys::{
            Offset,
            Scale,
        };
    }

    use keys::Scale;

    use self::Scale as Factor;

    macro_rules! read_inherited {
        (context $env:tt key [$($key:tt)+]) => {
            $($key)+! { @read_current [$($key)+] $env }
        };
    }

    context_set!(Screen = Scale + Locale);

    #[context_attr(Screen + Factor)]
    fn caption(value: u32) -> (u32, u32, String) {
        let adjusted = with_context! {
            merge { Factor: context!(Scale) + 2 } {
                inherited!(Factor) * value
            }
        };
        (adjusted, context!(Scale), context!(Locale).to_owned())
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
        #[context_attr(Scale)]
        fn scale() -> u32 {
            use keys::Offset as Scale;

            let _: core::marker::PhantomData<keys::Offset> = core::marker::PhantomData::<Scale>;
            context!(keys::Scale)
        }

        assert_eq!(scale(4), 4);
    }

    #[test]
    fn attribute_preserves_inner_attributes() {
        #[context_attr(Scale)]
        fn scale() -> u32 {
            #![allow(unused_variables)]
            let unused = 0;
            context!(Scale)
        }

        assert_eq!(scale(4), 4);
    }

    #[test]
    fn scoped_bindings_keep_their_key_types_when_names_are_shadowed() {
        let result = with_context! {
            new { Scale: 4 } {
                use keys::Offset as Scale;

                let outer = context!(keys::Scale);
                let merged = with_context! {
                    merge { Scale: 7 } {
                        use keys::Scale;

                        (context!(Scale), context!(keys::Offset))
                    }
                };
                (outer, merged)
            }
        };

        assert_eq!(result, (4, (4, 7)));
    }
}
