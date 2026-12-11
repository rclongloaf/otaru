use otaru_context::{
    call,
    context,
    context_attr,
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
    #[otaru_context::context_attr(Scale)]
    fn run(#[otaru_context::context_attr(Scale)] body: impl FnOnce() -> u32) -> u32 {
        body()
    }

    let result = with_context! {
        new { Scale: 2 } {
            call!(run(|scale| scale * 3))
        }
    };

    assert_eq!(result, 6);
}

#[test]
fn deduplicates_a_key_imported_under_two_names() {
    use keys::Scale as Factor;

    #[context_attr(Scale + Factor)]
    fn scaled(value: u32) -> u32 {
        value * context!(Factor)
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
    #[context_attr(Scale + OtherScale)]
    fn values() -> (u32, u32) {
        (context!(Scale), context!(OtherScale))
    }

    let result = with_context! {
        new { Scale: 2, OtherScale: 3 } {
            with_context! { merge { OtherScale: 4 } { call!(values()) } }
        }
    };
    assert_eq!(result, (2, 4));
}
