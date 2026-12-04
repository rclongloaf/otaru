/// Declare a lookup macro for a registered context key.
///
/// Re-export the lookup from the facade used by the dialect, and register its
/// path and the corresponding Rust type on the compiler side.
#[macro_export]
macro_rules! declare_context_key {
    ($implementation:ident as $name:ident, $key:tt, $id:tt) => {
        $crate::__otaru_declare_lookup! { [$] $implementation $key $id }
        #[doc(hidden)]
        pub use $implementation as $name;
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_declare_lookup {
    ([$d:tt] $name:ident $key:tt $id:tt) => {
        #[doc(hidden)]
        #[macro_export]
        macro_rules! $name {
            (@in_schema $d via:tt [$id $d($d rest:tt)*]
             then [$d($d next:tt)+] state $d state:tt) => {
                $d($d next)+! { result yes state $d state }
            };
            (@in_schema [$d($d via:tt)+] [$d head:literal $d($d rest:tt)*]
             then $d next:tt state $d state:tt) => {
                $d($d via)+! { @in_schema [$d($d via)+] [$d($d rest)*] then $d next state $d state }
            };
            (@in_schema $d via:tt [] then [$d($d next:tt)+] state $d state:tt) => {
                $d($d next)+! { result no state $d state }
            };
            (@read $d via:tt [($id [$d name:ident] [$d($d pass:tt)+] $d save:tt $d restore:tt)
                             $d($d rest:tt)*]) => { $d($d pass)+!($d name) };
            (@read [$d($d via:tt)+] [$d head:tt $d($d rest:tt)*]) => {
                $d($d via)+! { @read [$d($d via)+] [$d($d rest)*] }
            };
            (@read $d via:tt []) => {
                ::core::compile_error!(::core::concat!("missing context key ", ::core::stringify!($key)))
            };
            (@record $d via:tt [($id $d name:tt $d pass:tt $d save:tt $d restore:tt) $d($d rest:tt)*]
             then [$d($d next:tt)+] state $d state:tt) => {
                $d($d next)+! { @selected $d state [($id $d name $d pass $d save $d restore)] }
            };
            (@record [$d($d via:tt)+] [$d head:tt $d($d rest:tt)*]
             then $d next:tt state $d state:tt) => {
                $d($d via)+! { @record [$d($d via)+] [$d($d rest)*] then $d next state $d state }
            };
            (@record $d via:tt [] then [$d($d next:tt)+] state $d state:tt) => {
                $d($d next)+! { @selected $d state [] }
            };
            (@remove $d via:tt [($id $d name:tt $d pass:tt $d save:tt $d restore:tt) $d($d rest:tt)*]
             kept [$d($d kept:tt)*] then [$d($d next:tt)+] args $d args:tt) => {
                $d($d next)+! { context [$d($d kept)* $d($d rest)*] payload $d args }
            };
            (@remove [$d($d via:tt)+] [$d head:tt $d($d rest:tt)*]
             kept [$d($d kept:tt)*] then $d next:tt args $d args:tt) => {
                $d($d via)+! {
                    @remove [$d($d via)+] [$d($d rest)*]
                    kept [$d($d kept)* $d head] then $d next args $d args
                }
            };
            (@remove $d via:tt [] kept $d kept:tt then [$d($d next:tt)+] args $d args:tt) => {
                $d($d next)+! { context $d kept payload $d args }
            };
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_read {
    (context $env:tt payload { lookup [$($lookup:tt)+] }) => {
        $($lookup)+! { @read [$($lookup)+] $env }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_shared {
    ($name:ident) => {
        $name
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_mut {
    ($name:ident) => {
        &mut *$name
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_borrow_saved {
    ($name:ident) => {
        &$name
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_no_snapshot {
    ($name:ident) => {
        ::core::compile_error!("this context key cannot be retained across a scope")
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_overlay {
    (context $env:tt payload { bind [$( ($name:ident [$ty:ty] $value:tt) )*]
                               replace $entries:tt body $body:tt }) => {{
        $(let $name: $ty = $crate::__protocol::render!(context $env plan $value);)*
        $crate::__otaru_overlay!(@merge $env [] $entries $body)
    }};
    (@merge [$($env:tt)*] [$($added:tt)*] [] $body:tt) => {
        $crate::__protocol::render!(context [$($added)* $($env)*] plan $body)
    };
    (@merge $env:tt [$($added:tt)*] [([$($lookup:tt)+] $entry:tt) $($rest:tt)*] $body:tt) => {
        $($lookup)+! {
            @remove [$($lookup)+] $env kept [] then [$crate::__otaru_overlay]
            args { added [$($added)* $entry] rest [$($rest)*] body $body }
        }
    };
    (context $env:tt payload { added $added:tt rest $rest:tt body $body:tt }) => {
        $crate::__otaru_overlay!(@merge $env $added $rest $body)
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_local_call {
    (context $env:tt payload {
        target [$target:ident] args [$($arg:tt)*] lookups [$( [$($get:tt)+] )*]
    }) => {
        $target(
            $($crate::__protocol::render!(context $env plan $arg),)*
            $($crate::__otaru_read! { context $env payload { lookup [$($get)+] } },)*
        )
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_context_probe {
    (context $env:tt payload { target $target:tt lookup $lookup:tt closures $closures:tt }
     then $next:tt state $state:tt) => {
        $crate::__protocol::query! {
            target $target topic context_schema then [$crate::__otaru_context_probe]
            state { context $env lookup $lookup closures $closures then $next state $state }
        }
    };
    (state { context $env:tt lookup [$($lookup:tt)+] closures $closures:tt then $next:tt state $state:tt }
     answer { required $required:tt arguments $arguments:tt }) => {
        $($lookup)+! {
            @in_schema [$($lookup)+] $required then [$crate::__otaru_context_probe]
            state { context $env closures $closures arguments $arguments then $next state $state }
        }
    };
    (result yes state { context $env:tt closures $closures:tt arguments $arguments:tt
                        then [$($next:tt)+] state $state:tt }) => {
        $($next)+! { result yes state $state }
    };
    (result no state { context $env:tt closures $closures:tt arguments $arguments:tt
                       then $next:tt state $state:tt }) => {
        $crate::__otaru_context_probe! {
            @closures context $env closures $closures arguments $arguments then $next state $state
        }
    };
    (result error $error:tt state { context $env:tt closures $closures:tt arguments $arguments:tt
                                    then [$($next:tt)+] state $state:tt }) => {
        $($next)+! { result error $error state $state }
    };
    (@closures context $env:tt closures [$head:tt $($rest:tt)*]
     arguments [(ordinary) $($args:tt)*] then $next:tt state $state:tt) => {
        $crate::__protocol::test_items! {
            context $env predicate $head then [$crate::__otaru_context_probe]
            state { context $env closures [$($rest)*] arguments [$($args)*] then $next state $state }
        }
    };
    (@closures context $env:tt closures [$head:tt $($rest:tt)*]
     arguments [(callback $schema:tt) $($args:tt)*] then $next:tt state $state:tt) => {
        $crate::__otaru_context_probe! {
            @closures context $env closures [$($rest)*] arguments [$($args)*] then $next state $state
        }
    };
    (@closures context $env:tt closures $closures:tt arguments $arguments:tt
     then [$($next:tt)+] state $state:tt) => {
        $($next)+! { result no state $state }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_invoke {
    (context $env:tt payload { target [$($target:tt)+] function $function:tt render $render:tt facade $facade:tt args $args:tt }) => {
        $($target)+!(@otaru_call context $env function $function render $render facade $facade args $args)
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_value_argument {
    (context $env:tt render [$($render:tt)+] arg [value $body:tt]) => {
        $($render)+! { context $env plan $body }
    };
    (context $env:tt render [$($render:tt)+] arg [closure [$($prefix:tt)*] [$($params:tt)*]
                                                  [$($output:tt)*] $body:tt]) => {
        $($prefix)* |$($params)*| $($output)* { $($render)+! { context $env plan $body } }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_callback_argument {
    (context $env:tt render [$($render:tt)+] schema $schema:tt arg [value $body:tt]) => {
        $($render)+! { context $env plan $body }
    };
    (
        context $env:tt render [$($render:tt)+]
        schema [$( ($key:tt [$name:ident] $pass:tt $save:tt $restore:tt) )*]
        arg [closure [$($prefix:tt)*] [$($params:tt)*] [$($output:tt)*] $body:tt]
    ) => {
        $($prefix)* |$($params)* $($name,)*| $($output)* {
            $($render)+! {
                context [$( ($key [$name] $pass $save $restore) )*]
                plan $body
            }
        }
    };
}

/// Resolve which lexical context records a generated fragment must retain.
#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_capture_context {
    (context $env:tt captures $captures:tt then $next:tt state $state:tt) => {
        $crate::__otaru_capture_context! {
            @collect context $env rest $captures kept [] then $next state $state
        }
    };
    (@collect context $env:tt rest [] kept $kept:tt then [$($next:tt)+] state $state:tt) => {
        $($next)+! { @captured $state $kept }
    };
    (@collect context $env:tt rest [([$($lookup:tt)+] $test:tt) $($rest:tt)*]
     kept $kept:tt then $next:tt state $state:tt) => {
        $crate::__protocol::test! {
            context $env predicate $test then [$crate::__otaru_capture_context]
            state { context $env lookup [$($lookup)+] rest [$($rest)*] kept $kept then $next state $state }
        }
    };
    (result no state {
        context $env:tt lookup $lookup:tt rest $rest:tt kept $kept:tt then $next:tt state $state:tt
    }) => {
        $crate::__otaru_capture_context! { @collect context $env rest $rest kept $kept then $next state $state }
    };
    (result yes state {
        context $env:tt lookup [$($lookup:tt)+] rest $rest:tt kept $kept:tt then $next:tt state $state:tt
    }) => {
        $($lookup)+! {
            @record [$($lookup)+] $env then [$crate::__otaru_capture_context]
            state { context $env rest $rest kept $kept then $next state $state }
        }
    };
    (@selected { context $env:tt rest $rest:tt kept [$($kept:tt)*] then $next:tt state $state:tt }
     [$($record:tt)*]) => {
        $crate::__otaru_capture_context! {
            @collect context $env rest $rest kept [$($kept)* $($record)*] then $next state $state
        }
    };
}
