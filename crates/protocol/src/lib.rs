//! Token protocol used by generated composition code.
#![forbid(unsafe_code)]

#[doc(hidden)]
#[macro_export]
macro_rules! render {
    (plan [decision $predicate:tt $yes:tt $no:tt]) => {
        $crate::test! {
            predicate $predicate then [$crate::__dsl_decision]
            state { yes $yes no $no }
        }
    };
    (plan [raw {$($body:tt)*}]) => {{ $($body)* }};
    (plan [flat $( ({$($prefix:tt)*} [$($emit:tt)+] $payload:tt) )* {$($tail:tt)*}]) => {{
        $( $($prefix)* $($emit)+! { payload $payload } )*
        $($tail)*
    }};
    (plan [template $parameters:tt {$($body:tt)*} [$($arguments:tt)*]]) => {{
        // Interpolate the whole Rust fragment in one expansion. Its emitter
        // calls then expand independently in their original syntax positions.
        macro_rules! __dsl_fill_template {
            $parameters => {{ $($body)* }}
        }
        __dsl_fill_template! { $($arguments)* }
    }};
}

/// Send a metadata request to a companion macro resolved at the call site.
#[macro_export]
macro_rules! query {
    (target [$($target:tt)+] topic $topic:ident then $resume:tt state $state:tt) => {
        $($target)+! { @dsl_metadata v1 $topic then $resume state $state }
    };
}

/// Evaluate a prepared predicate and hand the answer to a continuation.
#[macro_export]
macro_rules! test {
    (predicate [prepared $($plan:tt)*] then $next:tt state $state:tt) => {{
        $crate::test_items! {
            predicate [prepared $($plan)*] then [$crate::__dsl_predicate]
            state { report $next $state }
        }
    }};
    (predicate $known:tt then $next:tt state $state:tt) => {
        $crate::__dsl_predicate! { @resolve $known then $next state $state }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! test_items {
    (predicate [prepared $steps:tt $result:tt] then $next:tt state $state:tt) => {
        $crate::__dsl_predicate! { @steps steps $steps }
        $crate::__dsl_predicate! { @resolve $result then $next state $state }
    };
    (predicate $known:tt then $next:tt state $state:tt) => {
        $crate::__dsl_predicate! { @resolve $known then $next state $state }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __dsl_predicate {
    (@steps steps [ $(
        ($([probe [$probe_name:ident] [$($handler:tt)+] $payload:tt])?
         $([or [$combined:ident $first:ident $second:ident]])?
         $([configured [$name:ident $selector:ident] fallback $fallback:tt alternatives $alternatives:tt])?
         $([error [$error_name:ident] $error:tt])?)
    )* ]) => {
        $(
            $($($handler)+! { payload $payload then [$crate::__dsl_predicate]
                state { store [$probe_name] } })?
            $($first! { then [$crate::__dsl_predicate] state { or [$combined $second] } })?
            $($crate::__dsl_predicate! { @configure [$]
                names [$name $selector] fallback $fallback alternatives $alternatives
            }
            $selector! {})?
            $($crate::__dsl_predicate! { result error $error state { store [$error_name] } })?
        )*
    };
    (@resolve [reference [$name:ident]] then $next:tt state $state:tt) => {
        $name! { then $next state $state }
    };
    (@resolve [$value:ident] then [$($next:tt)+] state $state:tt) => {
        $($next)+! { result $value state $state }
    };
    (result error $error:tt state { report $next:tt $state:tt }) => { $error };
    (result $value:ident state { report [$($next:tt)+] $state:tt }) => {
        $($next)+! { result $value state $state }
    };
    (result yes state { or [$name:ident $second:ident] }) => {
        $crate::__dsl_predicate! { result yes state { store [$name] } }
    };
    (result no state { or [$name:ident $second:ident] }) => {
        $second! { then [$crate::__dsl_predicate] state { store [$name] } }
    };
    (result error $error:tt state { or [$name:ident $second:ident] }) => {
        $crate::__dsl_predicate! { result error $error state { store [$name] } }
    };
    (result $($answer:tt)+) => {
        $crate::__dsl_predicate! { @store [$] $($answer)+ }
    };
    (@store [$d:tt] $value:ident state { store [$name:ident] }) => {
        $crate::__dsl_predicate! { @define [$d] $name [$value] }
    };
    (@store [$d:tt] error $error:tt state { store [$name:ident] }) => {
        $crate::__dsl_predicate! { @define [$d] $name [error $error] }
    };
    (@define [$d:tt] $name:ident [$($answer:tt)+]) => {
        #[allow(unused_macros)]
        macro_rules! $name {
            (then [$d($d next:tt)+] state $d state:tt) => {
                $d($d next)+! { result $($answer)+ state $d state }
            }
        }
    };
    (@configure [$d:tt] names [$name:ident $selector:ident]
     fallback $fallback:tt alternatives [$( ({$($attributes:tt)*} $plan:tt) )*]) => {
        $crate::__dsl_predicate! { @selector [$d] names [$name $selector] plan $fallback }
        $(
            $crate::__dsl_predicate! { @selector [$d] names [$name $selector] plan $plan attributes {$($attributes)*} }
        )*
    };
    (@selector [$d:tt] names [$name:ident $selector:ident] plan $plan:tt
     $(attributes {$($attributes:tt)*})?) => {
        $($($attributes)*)?
        #[allow(unused_macros)]
        macro_rules! $selector {
            () => { $crate::__dsl_predicate! { @save plan $plan name [$name] } }
        }
    };
    (@save plan [prepared $steps:tt $result:tt] name $name:tt) => {
        $crate::__dsl_predicate! { @steps steps $steps }
        $crate::__dsl_predicate! { @resolve $result then [$crate::__dsl_predicate] state { store $name } }
    };
    (@save plan $known:tt name $name:tt) => {
        $crate::__dsl_predicate! { @resolve $known then [$crate::__dsl_predicate] state { store $name } }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __dsl_decision {
    (result yes state { yes $yes:tt no $no:tt }) => {
        $crate::render! { plan $yes }
    };
    (result no state { yes $yes:tt no $no:tt }) => {
        $crate::render! { plan $no }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __dsl_embed {
    (payload { plan $plan:tt }) => {
        $crate::render! { plan $plan }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __dsl_inline {
    (payload { selector [$selector:ident] original $original:tt plan $plan:tt }) => {
        $selector! { $original { $crate::render! { plan $plan } } }
    };
}
