#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_read_path {
    (payload { path $path:tt }) => {
        $crate::__otaru_read_current! { key $path }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_render_plan {
    (render [$($render:tt)+] plan $plan:tt) => {
        $($render)+! { plan $plan }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_overlay_paths {
    (payload { current $current:ident bindings $bindings:tt body $body:tt }) => {
        $crate::__otaru_bind_paths! {
            bindings $bindings support [$crate]
            duplicate "duplicate context override"
            then [$crate::__otaru_overlay_paths] state { current $current body $body }
        }
    };
    (state { current $current:ident body $body:tt }
     bind [$(($name:ident [$ty:ty] $value:tt))*] replace $entries:tt) => {{
        $(let $name: $ty = $crate::__protocol::render!(plan $value);)*
        $crate::with_context! {
            @bindings merge $entries body { $crate::__protocol::render! { plan $body } } at $current
        }
    }};
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_start_block {
    (current $current:ident bindings $bindings:tt render $render:tt body $body:tt) => {{
        $crate::__otaru_require_no_context! { $current }
        $crate::__otaru_bind_paths! {
            bindings $bindings support [$crate]
            duplicate "duplicate context binding"
            then [$crate::__otaru_start_block] state { render $render body $body }
        }
    }};
    (state { render $render:tt body $body:tt }
     bind [$( ($name:ident [$ty:ty] {$($value:tt)*}) )*] replace $entries:tt) => {{
        $(let $name: $ty = $($value)*;)*
        $crate::with_context! {
            @bindings new $entries body { $crate::__otaru_render_plan! { render $render plan $body } }
        }
    }};
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_local_call {
    (payload {
        target [$target:ident] args [$($arg:tt)*] keys [$(($key:tt $key_name:tt))*]
    }) => {
        $target(
            $($crate::__protocol::render!(plan $arg),)*
            $($crate::__otaru_read_context_argument! { key $key name $key_name },)*
        )
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_context_probe {
    (payload { target [$($target:tt)+] wire $wire:tt closures $closures:tt }
     then $next:tt state $state:tt) => {
        $($target)+! {
            @context_schema v1 then [$crate::__otaru_context_probe]
            state { wire $wire closures $closures then $next state $state }
        }
    };
    (state { wire $wire:tt closures $closures:tt then $next:tt state $state:tt }
     answer { required $required:tt arguments $arguments:tt }) => {
        $crate::__otaru_contains_key! {
            key $wire keys $required then [$crate::__otaru_context_probe]
            state { closures $closures arguments $arguments then $next state $state }
        }
    };
    (result yes state { closures $closures:tt arguments $arguments:tt
                        then [$($next:tt)+] state $state:tt }) => {
        $($next)+! { result yes state $state }
    };
    (result no state { closures $closures:tt arguments $arguments:tt
                       then $next:tt state $state:tt }) => {
        $crate::__otaru_context_probe! {
            @closures closures $closures arguments $arguments then $next state $state
        }
    };
    (result error $error:tt state { closures $closures:tt arguments $arguments:tt
                                    then [$($next:tt)+] state $state:tt }) => {
        $($next)+! { result error $error state $state }
    };
    (@closures closures [$head:tt $($rest:tt)*]
     arguments all_ordinary then $next:tt state $state:tt) => {
        $crate::__protocol::test_items! {
            predicate $head then [$crate::__otaru_context_probe]
            state { closures [$($rest)*] arguments all_ordinary then $next state $state }
        }
    };
    (@closures closures [$head:tt $($rest:tt)*]
     arguments [(ordinary) $($args:tt)*] then $next:tt state $state:tt) => {
        $crate::__protocol::test_items! {
            predicate $head then [$crate::__otaru_context_probe]
            state { closures [$($rest)*] arguments [$($args)*] then $next state $state }
        }
    };
    (@closures closures [$head:tt $($rest:tt)*]
     arguments [(callback $schema:tt) $($args:tt)*] then $next:tt state $state:tt) => {
        $crate::__otaru_context_probe! {
            @closures closures [$($rest)*] arguments [$($args)*] then $next state $state
        }
    };
    (@closures closures $closures:tt arguments $arguments:tt
     then [$($next:tt)+] state $state:tt) => {
        $($next)+! { result no state $state }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_key_probe {
    (payload { target [$($target:tt)+] wire $wire:tt } then $next:tt state $state:tt) => {
        $($target)+! { expand [$crate::__otaru_expand_key] @matches_key $wire then $next state $state }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_unshadowed_key_use {
    (payload { shadows $shadows:tt usage $usage:tt } then $next:tt state $state:tt) => {
        $crate::__protocol::test_items! {
            predicate $shadows then [$crate::__otaru_unshadowed_key_use]
            state { usage $usage then $next state $state }
        }
    };
    (result no state { usage $usage:tt then $next:tt state $state:tt }) => {
        $crate::__protocol::test_items! {
            predicate $usage then $next state $state
        }
    };
    (result yes state { usage $usage:tt then [$($next:tt)+] state $state:tt }) => {
        $($next)+! { result no state $state }
    };
    (result error $error:tt state { usage $usage:tt then [$($next:tt)+] state $state:tt }) => {
        $($next)+! { result error $error state $state }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_invoke {
    (payload { target [$($target:tt)+] function $function:tt render $render:tt facade $facade:tt args $args:tt }) => {
        $($target)+! {
            @context_invoke then [$crate::__otaru_invoke]
            state { target [$($target)+] function $function render $render
                    facade $facade args $args }
        }
    };
    (state { target $target:tt function $function:tt render $render:tt
             facade $facade:tt args [$($args:tt)*] }
     required $required:tt arguments all_ordinary) => {
        $crate::__otaru_invoke_with_context! {
            state {
                function $function args [$($crate::__otaru_value_argument! { render $render arg $args },)*]
                at $function
            }
            required $required arguments all_ordinary
        }
    };
    (state { target [$($target:tt)+] function $function:tt render $render:tt
             facade $facade:tt args $args:tt } required $required:tt arguments $arguments:tt) => {
        $($target)+!(@otaru_call function $function render $render facade $facade args $args)
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_value_argument {
    (render [$($render:tt)+] arg [value $body:tt]) => {
        $($render)+! { plan $body }
    };
    (render [$($render:tt)+] arg [closure [$($prefix:tt)*] [$($params:tt)*]
                                                  [$($output:tt)*] $body:tt]) => {
        $($prefix)* |$($params)*| $($output)* { $($render)+! { plan $body } }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_callback_argument {
    (render [$($render:tt)+] schema $schema:tt arg [value $body:tt]) => {
        $($render)+! { plan $body }
    };
    (
        render $render:tt
        schema [$( ($key:tt [$name:ident] $marker:tt) )*]
        arg [closure [$($prefix:tt)*] [$($params:tt)*] [$($output:tt)*] $body:tt]
    ) => {
        $($prefix)* |$($params)* $($name,)*| $($output)* {
            $crate::with_context! {
                @bindings new [$( ($key [$name] $marker) )*]
                body { $crate::__otaru_render_plan! { render $render plan $body } }
            }
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_wire_probe {
    (payload { key $key:tt keys $keys:tt } then $next:tt state $state:tt) => {
        $crate::__otaru_contains_key! { key $key keys $keys then $next state $state }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_callback_key_use {
    (payload { enabled $enabled:tt usage $usage:tt } then $next:tt state $state:tt) => {
        $crate::__protocol::test_items! {
            predicate $enabled then [$crate::__otaru_callback_key_use]
            state { usage $usage then $next state $state }
        }
    };
    (result yes state { usage $usage:tt then $next:tt state $state:tt }) => {
        $crate::__protocol::test_items! { predicate $usage then $next state $state }
    };
    (result no state { usage $usage:tt then [$($next:tt)+] state $state:tt }) => {
        $($next)+! { result no state $state }
    };
    (result error $error:tt state { usage $usage:tt then [$($next:tt)+] state $state:tt }) => {
        $($next)+! { result error $error state $state }
    };
}

/// Select the active bindings used by a captured body.
#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_capture_context {
    (captures [] then [$($next:tt)+] state $state:tt) => {
        $($next)+! { @captured $state [] }
    };
    (captures $captures:tt then $next:tt state $state:tt) => {
        $crate::with_current_context! {
            then [$crate::__otaru_capture_context] tail { captures $captures then $next state $state }
        }
    };
    (context $env:tt captures [$test:tt $excluded:tt] then $next:tt state $state:tt) => {{
        $crate::__otaru_capture_records! {
            context $env predicate $test excluded $excluded then [$crate::__otaru_capture_context]
            args { then $next state $state }
        }
    }};
    (entries [$(($choice:ident $test:tt $entry:tt))*] then $next:tt state $state:tt) => {
        $($crate::__protocol::test_items! {
            predicate $test then [$crate::__otaru_capture_context] state { choice $choice }
        })*
        $crate::__otaru_capture_context! {
            @collect rest [$(($choice $entry))*] kept [] then $next state $state
        }
    };
    (result error $error:tt state { choice $choice:ident }) => { $error };
    (result $answer:ident state { choice $choice:ident }) => {
        $crate::__otaru_capture_context! { @choice [$] $choice $answer }
    };
    (@choice [$d:tt] $choice:ident $answer:ident) => {
        macro_rules! $choice {
            ($d($d state:tt)*) => {
                $crate::__otaru_capture_context! { $answer $d($d state)* }
            };
        }
    };
    (@collect rest [] kept $kept:tt then [$($next:tt)+] state $state:tt) => {
        $($next)+! { @captured $state $kept }
    };
    (@collect rest [($choice:ident $entry:tt) $($rest:tt)*]
     kept $kept:tt then $next:tt state $state:tt) => {
        $choice! { entry $entry rest [$($rest)*] kept $kept then $next state $state }
    };
    (yes entry $entry:tt rest $rest:tt kept [$($kept:tt)*] then $next:tt state $state:tt) => {
        $crate::__otaru_capture_context! {
            @collect rest $rest kept [$($kept)* $entry] then $next state $state
        }
    };
    (no entry $entry:tt rest $rest:tt kept $kept:tt then $next:tt state $state:tt) => {
        $crate::__otaru_capture_context! {
            @collect rest $rest kept $kept then $next state $state
        }
    };
}
