use otaru_context::{
    call,
    context,
    ctx_args,
    val,
    with_context,
};
use otaru_context_standalone::other_keys::Scale as OtherScale;
use otaru_context_standalone::scaling::scaled as apply_scale;

mod keys {
    pub use otaru_context_facade_fixture::Slots;
    pub use otaru_context_standalone_macros::Slots;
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
    Scale,
    Slots,
};

#[test]
fn calls_a_contextual_function_by_absolute_path_and_alias() {
    let results = with_context! {
        new { Scale: 2 } {
            let original = call!(Scale, ::otaru_context_standalone::scaling::scaled::<u32>(3));
            let overridden = with_context! {
                merge { Scale: 4 } {
                    call!(Scale, apply_scale(3_u8))
                }
            };
            (original, overridden, call!(Scale, apply_scale(3_u8)))
        }
    };

    assert_eq!(results, (6, 12, 6));
}

#[test]
fn calls_a_function_that_takes_a_contextual_callback() {
    #[otaru_context::context(Scale)]
    fn run(body: ctx_args!(Scale, impl FnOnce() -> u32)) -> u32 {
        call!(Scale, body())
    }

    let result = with_context! {
        new { Scale: 2 } {
            call!(Scale, run(|scale| scale * 3))
        }
    };

    assert_eq!(result, 6);
}

#[test]
fn ctx_macro_appends_flat_keys_and_preserves_move_captures() {
    use keys::Scale as Factor;
    use otaru_context::ctx;

    otaru_context::context_set!(Both = Scale + OtherScale);

    let offset = Box::new(1);
    let multiply = ctx!(Both + Factor, move |amount: u32| {
        amount * val!(Factor) + val!(OtherScale) + *offset
    });

    assert_eq!(multiply(3, 2, 4), 11);
}

#[test]
fn deduplicates_a_key_imported_under_two_names() {
    use keys::Scale as Factor;

    #[context(Scale + Factor)]
    fn scaled(value: u32) -> u32 {
        value * val!(Factor)
    }

    let result = with_context! {
        new { Factor: 2 } {
            let original = call!(Scale + Factor, scaled(3));
            let overridden = with_context! { merge { Scale: 4 } { call!(Scale + Factor, scaled(3)) } };
            (original, overridden, call!(Scale + Factor, scaled(3)))
        }
    };
    assert_eq!(result, (6, 12, 6));
}

#[test]
fn identical_key_names_in_different_crates_keep_separate_bindings() {
    #[context(Scale + OtherScale)]
    fn values() -> (u32, u32) {
        (val!(Scale), val!(OtherScale))
    }

    let result = with_context! {
        new { Scale: 2, OtherScale: 3 } {
            with_context! { merge { OtherScale: 4 } { call!(Scale + OtherScale, values()) } }
        }
    };
    assert_eq!(result, (2, 4));
}

#[test]
fn calls_a_contextual_field_by_key_type() {
    struct Job {
        body: Box<ctx_args!(Scale, dyn Fn(u32) -> u32)>,
    }

    let job = Job {
        body: Box::new(|value, scale| value * scale),
    };
    let result = with_context! {
        new { OtherScale: 10, Scale: 2 } {
            let outer = call!(Scale, (job.body)(3));
            let inner = with_context! { merge { Scale: 4 } { call!(Scale, (job.body)(3)) } };
            (outer, inner, call!(Scale, (job.body)(3)))
        }
    };
    assert_eq!(result, (6, 12, 6));
}

#[test]
fn a_method_and_a_callback_reborrow_the_same_mutable_binding() {
    use otaru_context::ctx;

    trait Append {
        #[context(Slots)]
        fn append(&self, value: u32);
    }

    struct Log;
    impl Append for Log {
        #[context(Slots)]
        fn append(&self, value: u32) {
            val!(Slots).push(value);
        }
    }
    impl Log {
        #[context(Slots)]
        fn len(&self) -> usize {
            val!(Slots).len()
        }
    }

    fn repeat(mut body: ctx_args!(Slots, impl FnMut(u32)), log: &mut Vec<u32>) {
        with_context! { new { Slots: log } {
            call!(Slots, Log.append(1));
            call!(Slots, body(2));
            call!(Slots, body(3));
            assert_eq!(call!(Slots, Log.len()), 3);
        } }
    }

    let mut log = Vec::new();
    repeat(
        ctx!(Slots, |value| {
            val!(Slots).push(value);
        }),
        &mut log,
    );
    assert_eq!(log, [1, 2, 3]);
}

#[test]
fn a_named_signature_keeps_additional_bounds_and_flat_parameters() {
    use otaru_context::{
        ctx,
        ctx_trait,
    };

    otaru_context::context_set!(Both = Scale + OtherScale);
    otaru_context::context_set!(Inputs = Both + Slots);
    ctx_trait!(trait Body = Inputs + Both, FnOnce(u32) -> u32 + Send + 'static);

    struct Job<F: Body> {
        body: F,
    }

    let extra = Box::new(1);
    let body = ctx!(Inputs + Scale, move |amount| {
        val!(Slots).push(amount);
        amount * val!(Scale) + val!(OtherScale) + *extra
    });
    let job = Job { body };
    let mut log = Vec::new();
    let value = with_context! { new { Scale: 2, OtherScale: 4, Slots: &mut log } {
        call!(Inputs + Slots, (job.body)(3))
    } };
    assert_eq!(value, 11);
    assert_eq!(log, [3]);
}

#[test]
fn type_macro_works_for_function_pointers_and_borrowed_callback_types() {
    let body: ctx_args!(Scale, fn(u32) -> u32) = |value, scale| value * scale;
    assert_eq!(body(3, 2), 6);

    let mut total = 0;
    let mut add = |value, scale| {
        total += value * scale;
    };
    let body: &mut ctx_args!(Scale, dyn FnMut(u32) + '_) = &mut add;
    assert_eq!(
        with_context! { new { Scale: 2 } { call!(Scale, body(3)); total } },
        6
    );
}

#[test]
fn a_method_can_return_a_borrow_from_a_key_inside_a_set() {
    use keys::Locale as Language;

    otaru_context::context_set!(Screen = Scale + keys::Locale);

    trait Label {
        #[context(Screen, lifetimes(Language))]
        fn label(&self, fallback: &str) -> &'language str;
    }

    struct Widget;
    impl Label for Widget {
        #[context(Screen, lifetimes(keys::Locale = 'text))]
        fn label<'text>(&self, _: &str) -> &'text str {
            val!(Language)
        }
    }

    let locale = String::from("ru");
    let label = with_context! { new { Language: locale.as_str(), Scale: 2 } {
        let fallback = String::from("en");
        call!(Screen, Widget.label(&fallback))
    } };
    assert_eq!(label, "ru");
}

#[test]
fn callback_lifetimes_can_return_mutable_context_or_share_an_explicit_lifetime() {
    use keys::Locale;
    use otaru_context::{
        ctx,
        ctx_trait,
    };

    otaru_context::context_set!(Inputs = Locale + Slots);
    type TakeSlots = ctx_args!(
        Inputs,
        lifetimes(Slots),
        for<'label> fn(&'label str) -> &'slots mut Vec<u32>
    );
    ctx_trait!(trait Read = Inputs, lifetimes(Locale = 'a, Slots = 'a), for<'a> FnOnce() -> &'a str);

    fn accept(body: impl Read) -> usize {
        let mut log = Vec::new();
        with_context! { new { Locale: "ru", Slots: &mut log } { call!(Inputs, body()).len() } }
    }

    let take: TakeSlots = ctx!(Inputs, |_: &str| val!(Slots));
    let mut log = Vec::new();
    with_context! { new { Locale: "ru", Slots: &mut log } {
        call!(Inputs, take("first")).push(1);
        call!(Inputs, take("second")).push(2);
    } }
    assert_eq!(log, [1, 2]);
    assert_eq!(accept(ctx!(Inputs, || val!(Locale))), 2);
}

#[test]
fn async_callbacks_can_return_a_context_borrow() {
    use keys::Locale;
    use otaru_context::{
        ctx,
        ctx_trait,
    };
    use std::{
        pin::pin,
        task::{
            Context,
            Poll,
            Waker,
        },
    };

    ctx_trait!(trait Read = Locale, lifetimes(Locale), AsyncFnOnce() -> &'locale str);

    #[context(Locale, lifetimes(Locale))]
    async fn read(body: impl Read) -> &'locale str {
        call!(Locale, body()).await
    }

    async fn run(locale: &str) -> &str {
        with_context! { new { Locale: locale } {
            call!(Locale, read(ctx!(Locale, async || val!(Locale)))).await
        } }
    }

    let locale = String::from("ru");
    let mut future = pin!(run(&locale));
    assert_eq!(
        future
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop())),
        Poll::Ready("ru")
    );
}
