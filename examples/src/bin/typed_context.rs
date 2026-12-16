#[cfg(test)]
extern crate self as typed_context_example;

use otaru_context::context;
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
    use otaru_context::context;
    use std::time::Duration;

    use otaru_example_macros::typed_view;

    #[context(Scale)]
    pub fn scaled(delay: Duration) -> Duration {
        typed_view! { delay * #Scale }
    }

    #[context(Scale)]
    pub fn apply(callback: otaru_context::ctx_args!(Scale, impl Fn(u32) -> u32)) -> u32 {
        otaru_context::call!(Scale, callback(3))
    }

    #[cfg(test)]
    pub fn apply_overridden(callback: otaru_context::ctx_args!(Scale, impl Fn() -> u32)) -> u32 {
        typed_view!(context { Scale: 8 }, { call(Scale) callback() })
    }
}

#[context()]
fn no_context() -> u32 {
    3
}

#[context(Language)]
fn locale_name() -> &str {
    localized_view! { #keys::Locale }
}

#[context(Screen + Language)]
fn caption(duration: u64) -> String {
    localized_view! {
        let delay = call(Scale) delays::scaled(::core::time::Duration::from_secs(duration));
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
        let default = call(Screen) caption(3);
        let overridden = with_context { Factor: 4 } { call(Screen) caption(3) };
        let restored = call(Screen) caption(3);
        (default, overridden, restored)
    });

    assert_eq!(
        (default.as_str(), overridden.as_str(), restored.as_str()),
        ("ru: 6 s", "ru: 12 s", "ru: 6 s")
    );
    let callback = localized_view!(context { keys::Scale: 2 }, {
        call(Scale) delays::apply(ctx(Scale) |value| {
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

    #[context(Scale)]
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

    #[context(Screen + Language + keys::Scale)]
    fn shared_caption(duration: u64) -> String {
        let delay =
            typed_view! { call(Scale) delays::scaled(::core::time::Duration::from_secs(duration)) };
        let locale = localized_view! { #Language };
        format!("{locale}: {} s", delay.as_secs())
    }

    let flat: fn(u64, &str, u32) -> String = shared_caption;
    assert_eq!(flat(3, "ru", 2), "ru: 6 s");
    let overridden = localized_view!(context { keys::Scale: 2, Language: "en" }, {
        with_context { keys::Scale: 4 } { call(Screen) shared_caption(3) }
    });
    assert_eq!(overridden, "en: 12 s");
}

#[test]
fn shared_attribute_supplies_keys_to_an_independent_block() {
    use otaru_example_macros::inherited_view;

    #[context(keys::Scale + keys::Locale)]
    fn scale_with_locale() -> u32 {
        inherited_view! { #Scale }
    }

    assert_eq!(scale_with_locale(4, "en"), 4);
}

#[test]
fn shared_attribute_handles_borrowed_values_and_empty_schemas() {
    #[context(Language)]
    fn language() -> &str {
        localized_view! { #Language }
    }

    #[context()]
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
        val,
    };

    macro_rules! check {
        ($condition:meta, [$($extra:expr),*]) => {{
            #[context(Scale)]
            fn configured(#[cfg($condition)] _: (), value: u32) -> u32 {
                value * val!(Scale)
            }

            assert_eq!(configured($($extra,)* 2, 4), 8);
            assert_eq!(
                localized_view!(context { Scale: 4 }, { call(Scale) configured($($extra,)* 2) }),
                8
            );
        }};
    }

    check!(all(), [()]);
    check!(any(), []);
}

#[test]
fn call_preserves_explicit_closure_arguments() {
    use otaru_example_macros::typed_view;

    #[context(Scale)]
    fn apply(body: otaru_context::ctx_args!(Scale, impl FnOnce(u32) -> u32)) -> u32 {
        otaru_context::call!(Scale, body(3))
    }

    assert_eq!(
        typed_view!(context { Scale: 4 }, { call(Scale) apply() with |value, scale| { value * scale } }),
        12
    );
}

#[test]
fn ordinary_rust_reads_the_active_context() {
    use otaru_context::{
        context,
        val,
    };

    #[context(Scale)]
    fn scaled(value: u32) -> (u32, u32, u32) {
        use keys::Scale as Factor;

        let before = value * val!(Factor);
        let inside = localized_view! {
            with_context { keys::Scale: val!(Factor) + 1 } {
                value * val!(crate::keys::Scale)
            }
        };
        (before, inside, value * val!(Factor))
    }

    #[context(Language)]
    fn language() -> &str {
        val!(Language)
    }

    let locale = String::from("ru");
    assert_eq!(scaled(3, 2), (6, 9, 6));
    assert_eq!(language(&locale), "ru");

    let standalone = localized_view!(context { keys::Scale: 4 }, {
        val!(::typed_context_example::keys::Scale,)
    });
    assert_eq!(standalone, 4);
}

#[test]
fn ordinary_rust_creates_and_merges_contexts() {
    use keys::Scale as Factor;
    use otaru_context::{
        val,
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
                    Factor: val!(Scale) + 2,
                    Offset: val!(Factor) + 3,
                } {
                    let scale = localized_view!(locals [], { #Scale });
                    (scale, val!(Offset), val!(Language).to_owned())
                }
            };
            (merged, val!(Scale), val!(Language).to_owned())
        }
    };

    assert_eq!(results, ((4, 5, "ru".to_owned()), 2, "ru".to_owned()));
    assert_eq!(order, ["scale", "locale"]);
}

#[test]
fn independent_block_uses_standalone_and_callback_contexts() {
    use delays::apply_overridden as run;
    use otaru_example_macros::inherited_view as independent;

    let extra = Box::new(1);
    let standalone =
        localized_view!(locals [extra], { run(ctx(Scale) move || { #Scale + *extra }) });
    assert_eq!(standalone, 9);

    let scales = localized_view!(context { keys::Scale: 2 }, {
        let start = independent! { #Scale };
        let callback = delays::apply_overridden() with ctx(Scale) || { independent! { #Scale } };
        (start, callback, independent! { #Scale })
    });

    assert_eq!(scales, (2, 8, 2));
}

#[test]
fn a_new_key_can_be_bound_and_forwarded_without_engine_configuration() {
    use otaru_example_context_keys::Offset;
    use otaru_example_macros::Offset;
    use otaru_example_macros::typed_view;

    #[context(Offset)]
    fn offset(value: u32) -> u32 {
        typed_view! { value + #Offset }
    }

    let results = localized_view!(context { Offset: 2 }, {
        let outer = call(Offset) offset(3);
        let inner = with_context { Offset: 4 } { call(Offset) offset(3) };
        (outer, inner, #Offset)
    });
    assert_eq!(results, (5, 7, 2));
}

#[test]
fn a_rust_macro_inside_a_dsl_block_can_call_the_callback() {
    use otaru_example_macros::custom_dsl;

    fn run(body: otaru_context::ctx_args!(Scale, impl FnOnce() -> u32)) -> u32 {
        custom_dsl!(context { Scale: 8 }, {
            dbg!(otaru_context::call!(Scale, body()))
        })
    }

    assert_eq!(custom_dsl!(locals [], { run(ctx(Scale) || { #Scale }) }), 8);
}

#[test]
fn ctx_builds_a_standalone_closure_and_an_argument_to_a_plain_function() {
    use otaru_example_context_keys::Offset;
    use otaru_example_macros::{
        Offset,
        typed_view,
    };

    fn run(body: impl FnOnce(u32, u32, u32) -> u32) -> u32 {
        body(3, 2, 4)
    }

    let extra = Box::new(1);
    let body = typed_view!(locals [extra], {
        ctx(Scale + Offset) move |value| { value * #Scale + #Offset + *extra }
    });
    assert_eq!(run(body), 11);
    assert_eq!(
        typed_view!(locals [], { run() with ctx(Scale + Offset) |value| { value * #Scale + #Offset } }),
        10
    );
}

#[test]
fn chained_suffixes_supply_contextual_callback_arguments() {
    use otaru_example_macros::typed_view;

    #[context(Scale)]
    fn run(value: u32, body: otaru_context::ctx_args!(Scale, impl FnOnce(u32) -> u32)) -> u32 {
        otaru_context::call!(Scale, body(value))
    }

    let result = typed_view!(context { Scale: 2 }, {
        call(Scale) run() by 3 with ctx(Scale) |value| { value * #Scale }
    });
    assert_eq!(result, 6);
}

#[test]
fn dsl_calls_methods_and_fields_and_keeps_suffix_argument_order() {
    use otaru_example_macros::typed_view;

    struct Job {
        body: otaru_context::ctx_args!(Scale, fn(u32) -> u32),
    }

    impl Job {
        #[context(Scale)]
        fn run<T: Into<u32>>(&self, argument: T) -> u32 {
            otaru_context::call!(Scale, (self.body)(argument.into()))
        }
    }

    fn call(a: u32, b: u32) -> u32 {
        a + b
    }

    fn factory() -> Job {
        Job {
            body: |value, scale| value * scale,
        }
    }
    macro_rules! jobs {
        () => {
            ((factory(), factory()),)
        };
    }
    #[context(Scale)]
    fn make_values() -> [u32; 1] {
        [otaru_context::val!(Scale)]
    }

    let job = factory();
    let values = typed_view!(context { Scale: 2 }, {
        use keys::Scale as Factor;
        let method = call(Factor) job.run::<u8>() by 3_u8;
        let qualified = call(Factor) <Job>::run(&job, 3_u8);
        let field = with_context { Scale: 4 } { call(Factor) (job.body)(3) };
        let regular = call(3) by 4;
        let chained = call(Factor) factory().run::<u8>() by 3_u8;
        let indexed = call(Factor) [factory()][0].run(3_u8);
        let nested = call(Factor) jobs!().0.1.run(3_u8);
        let first = (call(Factor) make_values()).len();
        (method, qualified, field, regular, chained, indexed, nested, first)
    });
    assert_eq!(values, (6, 6, 12, 7, 6, 6, 6, 1));
}

#[test]
fn dsl_awaits_context_calls_and_passes_async_closures() {
    use otaru_context::{
        call,
        ctx_args,
        val,
    };
    use otaru_example_macros::typed_view;
    use std::{
        pin::pin,
        task::{
            Context,
            Poll,
            Waker,
        },
    };

    struct Job;
    async fn factory() -> Result<Job, ()> {
        Ok(Job)
    }
    impl Job {
        #[context(Scale)]
        async fn run(
            &self,
            body: ctx_args!(Scale, impl AsyncFnOnce(u32) -> u32),
        ) -> Result<u32, ()> {
            Ok(call!(Scale, body(val!(Scale))).await)
        }
    }

    async fn run() -> Result<(u32, u32), ()> {
        let values = typed_view!(context { Scale: 3 }, {
            let chained = call(Scale) factory().await?.run(ctx(Scale) async move |value| { value * #Scale }).await?;
            let suffix = (call(Scale) Job.run() with async move |value, scale| { value + scale }).await?;
            (chained, suffix)
        });
        Ok(values)
    }

    let mut future = pin!(run());
    assert_eq!(
        future
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop())),
        Poll::Ready(Ok((9, 6)))
    );
}

#[test]
fn dependency_analysis_uses_the_schema_at_the_call_site() {
    use otaru_example_macros::typed_view;

    let reads = typed_view!(locals [], {
        let includes_scale = reads_scale {
            use crate::Screen as Set;
            call(Set) receiver.unknown(3)
        };
        let only_locale = reads_scale { call(Locale) unknown(3) };
        let rebound = reads_scale { with_context { Scale: 4 } { call(Scale) unknown(3) } };
        let argument = reads_scale { call(Locale) unknown(#Scale) };
        (includes_scale, only_locale, rebound, argument)
    });
    assert_eq!(reads, (true, false, false, true));
}
