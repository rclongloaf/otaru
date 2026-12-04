use otaru_example_macros::{
    contextual,
    view,
};

otaru_context::declare_context_key!(__scale_lookup as lookup_scale, Scale, "time::Scale");

#[macro_export]
macro_rules! copy_scale {
    ($value:ident) => {
        $value
    };
}

mod delays {
    use super::contextual;
    use std::time::Duration;

    #[contextual(context(Scaled))]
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
