use otaru_example_context_keys::Scale;
use otaru_example_macros::{
    Scale,
    contextual,
    view,
};

mod delays {
    use super::{
        Scale,
        contextual,
    };
    use std::time::Duration;

    #[contextual(context(Scale))]
    pub fn scaled(delay: Duration) -> Duration {
        view! { delay * #Scale }
    }
}

fn main() {
    let (default, overridden, restored) = view!(context { Scale: 2 }, {
        let default = call delays::scaled(seconds 3);
        let overridden = with_context { Scale: 4 } {
            call delays::scaled(seconds 3)
        };
        let restored = call delays::scaled(seconds 3);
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
fn ordinary_rust_reads_a_typed_key() {
    #[contextual(context(Scale))]
    fn scaled(value: u32) -> u32 {
        value * otaru_context::context!(Scale)
    }

    assert_eq!(scaled(3, 2), 6);
}
