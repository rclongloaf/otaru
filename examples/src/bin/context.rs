use std::time::Duration;

#[cfg(test)]
use otaru_context::context;
use otaru_context::context_attr;
use otaru_example_context_keys::Scale;
use otaru_example_macros::{
    Scale,
    custom_dsl,
};

mod delays {
    use super::{
        Scale,
        context_attr,
        custom_dsl,
    };
    use std::time::Duration;

    #[context_attr(Scale)]
    pub fn scaled(delay: Duration) -> Duration {
        custom_dsl! { delay * #Scale }
    }
}

fn main() {
    let delay = Duration::from_secs(3);
    let (default, overridden, restored) = custom_dsl!(context { Scale: 2 }, {
        let default = call delays::scaled(delay);
        let overridden = with_context { Scale: 4 } {
            call delays::scaled(delay)
        };
        let restored = call delays::scaled(delay);
        (default, overridden, restored)
    });

    assert_eq!(
        (default.as_secs(), overridden.as_secs(), restored.as_secs()),
        (6, 12, 6)
    );
    println!(
        "{} s, {} s, {} s",
        default.as_secs(),
        overridden.as_secs(),
        restored.as_secs()
    );
}

#[test]
fn rust_and_dsl_calls_use_the_same_context_schema() {
    #[context_attr(Scale)]
    fn scaled(value: u32) -> u32 {
        value * context!(Scale)
    }

    assert_eq!(scaled(3, 2), 6);
    let result = custom_dsl!(context { Scale: 2 }, {
        call scaled(3)
    });
    assert_eq!(result, 6);
}
