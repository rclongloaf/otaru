use otaru_context::{
    call,
    context,
    val,
    with_context,
};
use otaru_context_standalone::other_keys::Scale as OtherScale;
use otaru_context_standalone::scaling::scaled as apply_scale;

mod keys {
    pub use otaru_example_context_keys::Scale;
    pub use otaru_example_macros::Scale;
}

use keys::Scale;

#[test]
fn calls_a_contextual_function_by_absolute_path_and_alias() {
    let results = with_context! {
        new { Scale: 2 } {
            let original = call!(::otaru_context_standalone::scaling::scaled::<u32>(3));
            let overridden = with_context! {
                merge { Scale: 4 } {
                    call!(apply_scale(3_u8))
                }
            };
            (original, overridden, call!(apply_scale(3_u8)))
        }
    };

    assert_eq!(results, (6, 12, 6));
}

#[test]
fn calls_a_function_that_takes_a_contextual_callback() {
    #[otaru_context::context(Scale)]
    fn run(#[otaru_context::context(Scale)] body: impl FnOnce() -> u32) -> u32 {
        call!(body())
    }

    let result = with_context! {
        new { Scale: 2 } {
            call!(run(|scale| scale * 3))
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
            let original = call!(scaled(3));
            let overridden = with_context! { merge { Scale: 4 } { call!(scaled(3)) } };
            (original, overridden, call!(scaled(3)))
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
            with_context! { merge { OtherScale: 4 } { call!(values()) } }
        }
    };
    assert_eq!(result, (2, 4));
}

#[test]
fn calls_a_contextual_field_by_key_type() {
    use otaru_context::context_fields;

    #[context_fields]
    struct Job<F: Fn(u32) -> u32> {
        #[context(Scale)]
        body: F,
    }

    let job = Job {
        body: |value, scale| value * scale,
    };
    let result = with_context! {
        new { OtherScale: 10, Scale: 2 } {
            let outer = call!((job.body)(3));
            let inner = with_context! { merge { Scale: 4 } { call!((job.body)(3)) } };
            (outer, inner, call!((job.body)(3)))
        }
    };
    assert_eq!(result, (6, 12, 6));
}
