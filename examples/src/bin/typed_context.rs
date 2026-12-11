#[cfg(test)]
extern crate self as typed_context_example;

use otaru_context::context_attr;
use otaru_example_macros::localized_view;

mod keys {
    pub use otaru_example_context_keys::{
        Locale,
        Scale,
    };
    pub use otaru_example_macros::{
        Locale,
        Scale,
    };
}

use keys::{
    Locale,
    Locale as Language,
    Scale,
};
otaru_context::context_set!(Localized = Locale);
otaru_context::context_set!(pub Screen = Localized + Scale);

mod delays {
    use crate::keys::Scale;
    use otaru_context::context_attr;
    use std::time::Duration;

    use otaru_example_macros::typed_view;

    #[context_attr(Scale)]
    pub fn scaled(delay: Duration) -> Duration {
        typed_view! { delay * #Scale }
    }

    #[context_attr(Scale)]
    pub fn apply(#[context_attr(crate::keys::Scale)] callback: impl Fn(u32) -> u32) -> u32 {
        callback(3)
    }

    #[cfg(test)]
    #[context_attr()]
    pub fn apply_overridden(#[context_attr(crate::keys::Scale)] callback: impl Fn() -> u32) -> u32 {
        typed_view! { with_context { Scale: 8 } { callback() } }
    }
}

#[context_attr()]
fn no_context() -> u32 {
    3
}

#[context_attr(Language)]
fn locale_name() -> &str {
    localized_view! { #keys::Locale }
}

#[context_attr(Screen + Language)]
fn caption(duration: u64) -> String {
    localized_view! {
        let delay = call delays::scaled(::core::time::Duration::from_secs(duration));
        let locale = #Locale;
        format!("{locale}: {} s", delay.as_secs())
    }
}

fn main() {
    let locale = String::from("ru");
    let plain: fn() -> u32 = no_context;
    assert_eq!(plain(), 3);
    let borrow: fn(&str) -> &str = locale_name;
    assert_eq!(borrow(&locale), "ru");
    let direct: fn(u64, &str, u32) -> String = caption;
    assert_eq!(direct(3, &locale, 2), "ru: 6 s");

    let (default, overridden, restored) = localized_view!(context { keys::Scale: 2, Language: locale.as_str() }, {
        use keys::Scale as Factor;
        let default = call caption(3);
        let overridden = with_context { Factor: 4 } { call caption(3) };
        let restored = call caption(3);
        (default, overridden, restored)
    });

    assert_eq!(
        (default.as_str(), overridden.as_str(), restored.as_str()),
        ("ru: 6 s", "ru: 12 s", "ru: 6 s")
    );
    let callback = localized_view!(context { keys::Scale: 2 }, {
        call delays::apply(|value| {
            use keys::Scale as Factor;
            value * #Factor
        })
    });
    assert_eq!(callback, 6);
    println!("{default}, {overridden}, {restored}");
}

#[test]
fn typed_keys_follow_lexical_imports() {
    let values = localized_view!(context { keys::Scale: 2, Language: "en" }, {
        use keys::Locale as BlockLanguage;
        use keys::Scale as Locale;

        let before = (#BlockLanguage, #Locale);
        let inside = with_context { keys::Locale: "fr", Locale: #Locale + 1 } {
            (#BlockLanguage, #::typed_context_example::keys::Scale)
        };
        (before, inside, #keys::Locale)
    });
    assert_eq!(values, (("en", 2), ("fr", 3), "en"));
}

#[test]
fn standalone_header_resolves_keys_in_the_caller() {
    use keys::Locale as HeaderKey;

    let mut order = Vec::new();
    let result = localized_view!(context {
        HeaderKey: &{
            order.push("locale");
            String::from("en")
        },
        ::typed_context_example::keys::Scale: {
            order.push("scale");
            4
        },
    }, {
        use keys::Scale as HeaderKey;

        (#keys::Locale.to_owned(), #HeaderKey)
    });

    assert_eq!(result, (String::from("en"), 4));
    assert_eq!(order, ["locale", "scale"]);
}

#[test]
fn typed_context_flows_between_dialects() {
    main();
}

#[test]
fn independent_block_inherits_and_restores_context() {
    use otaru_example_macros::inherited_view as independent;

    #[context_attr(Scale)]
    fn scales() -> (u32, (u32, u32, u32), u32) {
        let outer = independent! { #Scale };
        let overrides = localized_view! {
            with_context { keys::Scale: independent!(#Scale) + 2 } {
                let first = independent! { #Scale };
                let nested = with_context { keys::Scale: 7 } { independent! { #Scale } };
                (first, nested, independent! { #Scale })
            }
        };
        (outer, overrides, independent! { #Scale })
    }

    assert_eq!(scales(2), (2, (4, 7, 4), 2));
}

#[test]
fn shared_attribute_composes_schemas_for_several_dialects() {
    use otaru_example_macros::typed_view;

    #[context_attr(Screen + Language + keys::Scale)]
    fn shared_caption(duration: u64) -> String {
        let delay =
            typed_view! { call delays::scaled(::core::time::Duration::from_secs(duration)) };
        let locale = localized_view! { #Language };
        format!("{locale}: {} s", delay.as_secs())
    }

    let flat: fn(u64, &str, u32) -> String = shared_caption;
    assert_eq!(flat(3, "ru", 2), "ru: 6 s");
    let overridden = localized_view!(context { keys::Scale: 2, Language: "en" }, {
        with_context { keys::Scale: 4 } { call shared_caption(3) }
    });
    assert_eq!(overridden, "en: 12 s");
}

#[test]
fn shared_attribute_supplies_keys_to_an_independent_block() {
    use otaru_example_macros::inherited_view;

    #[context_attr(keys::Scale + keys::Locale)]
    fn scale_with_locale() -> u32 {
        inherited_view! { #Scale }
    }

    assert_eq!(scale_with_locale(4, "en"), 4);
}

#[test]
fn shared_attribute_handles_borrowed_values_and_empty_schemas() {
    #[context_attr(Language)]
    fn language() -> &str {
        localized_view! { #Language }
    }

    #[context_attr()]
    fn empty() -> u32 {
        3
    }

    let locale = String::from("ru");
    assert_eq!(language(&locale), "ru");
    assert_eq!(empty(), 3);
}

#[test]
fn shared_context_calls_respect_conditional_parameters() {
    use otaru_context::{
        context,
        context_attr,
    };

    macro_rules! check {
        ($condition:meta, [$($extra:expr),*]) => {{
            #[context_attr(Scale)]
            fn configured(#[cfg($condition)] _: (), value: u32) -> u32 {
                value * context!(Scale)
            }

            assert_eq!(configured($($extra,)* 2, 4), 8);
            assert_eq!(
                localized_view!(context { Scale: 4 }, { call configured($($extra,)* 2) }),
                8
            );
        }};
    }

    check!(all(), [()]);
    check!(any(), []);
}

#[test]
fn shared_context_schema_probes_ordinary_closures() {
    #[otaru_context::context_attr()]
    fn apply(_: impl Fn(), run: impl Fn() -> u32) -> u32 {
        run()
    }

    macro_rules! result {
        (result yes state {}) => {
            true
        };
        (result no state {}) => {
            false
        };
    }

    assert_eq!(apply(|| (), || 4), 4);
    assert!(otaru_context_dsl::__otaru_context_probe! {
        payload { target [apply] wire (0 "test" "test key") closures [[no] [yes]] }
        then [result] state {}
    });
}

#[test]
fn ordinary_rust_reads_the_active_context() {
    use otaru_context::{
        context,
        context_attr,
    };

    #[context_attr(Scale)]
    fn scaled(value: u32) -> (u32, u32, u32) {
        use keys::Scale as Factor;

        let before = value * context!(Factor);
        let inside = localized_view! {
            with_context { keys::Scale: context!(Factor) + 1 } {
                value * context!(crate::keys::Scale)
            }
        };
        (before, inside, value * context!(Factor))
    }

    #[context_attr(Language)]
    fn language() -> &str {
        context!(Language)
    }

    let locale = String::from("ru");
    assert_eq!(scaled(3, 2), (6, 9, 6));
    assert_eq!(language(&locale), "ru");

    let standalone = localized_view!(context { keys::Scale: 4 }, {
        context!(::typed_context_example::keys::Scale,)
    });
    assert_eq!(standalone, 4);
}

#[test]
fn ordinary_rust_creates_and_merges_contexts() {
    use keys::Scale as Factor;
    use otaru_context::{
        context,
        with_context,
    };
    use otaru_example_context_keys::Offset;
    use otaru_example_macros::Offset;

    let mut order = Vec::new();
    let results = with_context! {
        new {
            crate::keys::Scale: { order.push("scale"); 2 },
            Language: &{ order.push("locale"); String::from("ru") },
        } {
            let merged = with_context! {
                merge {
                    Factor: context!(Scale) + 2,
                    Offset: context!(Factor) + 3,
                } {
                    let scale = localized_view! { #Scale };
                    (scale, context!(Offset), context!(Language).to_owned())
                }
            };
            (merged, context!(Scale), context!(Language).to_owned())
        }
    };

    assert_eq!(results, ((4, 5, "ru".to_owned()), 2, "ru".to_owned()));
    assert_eq!(order, ["scale", "locale"]);
}

#[test]
fn independent_block_uses_standalone_and_callback_contexts() {
    use otaru_example_macros::inherited_view as independent;

    let standalone = localized_view! { call delays::apply_overridden(|| #Scale) };
    assert_eq!(standalone, 8);

    let scales = localized_view!(context { keys::Scale: 2 }, {
        let start = independent! { #Scale };
        let callback = call delays::apply_overridden(|| independent! { #Scale });
        (start, callback, independent! { #Scale })
    });

    assert_eq!(scales, (2, 8, 2));
}

#[test]
fn a_new_key_can_be_bound_and_forwarded_without_engine_configuration() {
    use otaru_example_context_keys::Offset;
    use otaru_example_macros::Offset;
    use otaru_example_macros::typed_view;

    #[context_attr(Offset)]
    fn offset(value: u32) -> u32 {
        typed_view! { value + #Offset }
    }

    let results = localized_view!(context { Offset: 2 }, {
        let outer = call offset(3);
        let inner = with_context { Offset: 4 } { call offset(3) };
        (outer, inner, #Offset)
    });
    assert_eq!(results, (5, 7, 2));
}

#[test]
fn a_rust_macro_inside_a_dsl_block_can_call_the_callback() {
    use otaru_example_macros::custom_dsl;

    #[context_attr()]
    fn run(#[context_attr(Scale)] body: impl FnOnce() -> u32) -> u32 {
        custom_dsl! { with_context { Scale: 8 } { dbg!(body()) } }
    }

    assert_eq!(custom_dsl! { call run(|| #Scale) }, 8);
}

#[test]
fn chained_suffixes_supply_contextual_callback_arguments() {
    use otaru_example_macros::typed_view;

    #[context_attr(Scale)]
    fn run(value: u32, #[context_attr(Scale)] body: impl FnOnce(u32) -> u32) -> u32 {
        body(value)
    }

    let result = typed_view!(context { Scale: 2 }, {
        call run() by 3 with |value| { value * #Scale }
    });
    assert_eq!(result, 6);
}
