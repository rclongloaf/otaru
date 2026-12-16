//! Opening a typed context alone does not publish Rust locals.
//!
//! ```compile_fail
//! use renamed_otaru::prelude::context::with_context;
//!
//! with_context! { new {} {
//!     let label = "title";
//!     dialect::lexical! { captures { label } }
//! }};
//! ```
//!
//! A write to a local selected by automatic capture is rejected at the use site.
//!
//! ```compile_fail
//! use renamed_otaru::prelude::context::context;
//!
//! #[context(support = ::renamed_otaru::prelude::context)]
//! fn write_capture(mut label: u32) {
//!     dialect::lexical! { captures { label += 1; } };
//! }
//! ```

#[doc(hidden)]
pub use renamed_otaru::prelude::context::capture_locals as __capture_locals;

#[doc(hidden)]
#[macro_export]
macro_rules! __capture_names {
    (payload { plan $plan:tt }) => {
        $crate::__capture_locals! {
            plan $plan then [$crate::__capture_names] state {}
        }
    };
    (@local_captures [$($name:ident)*] state {}) => {
        &[$(::core::stringify!($name),)*] as &[&str]
    };
}

#[cfg(test)]
mod tests {

    use otaru_example_context_keys::Scale;
    use otaru_example_macros::Scale;
    use renamed_otaru::prelude::context::{
        Owned,
        context,
        context_key,
    };

    #[context(support = ::renamed_otaru::prelude::context, Scale)]
    fn scale() -> u32 {
        renamed_otaru::prelude::context::val!(Scale)
    }

    #[test]
    fn accepts_an_explicit_support_path_for_a_renamed_facade() {
        assert_eq!(scale(4), 4);
    }

    #[test]
    fn declares_a_key_through_a_renamed_facade() {
        #[context_key(Owned<u32>, support = ::renamed_otaru::prelude::context)]
        struct Local;

        fn check_binding<K: renamed_otaru::prelude::context::ContextKey<Binding = Owned<u32>>>() {}
        check_binding::<Local>();
    }
}
