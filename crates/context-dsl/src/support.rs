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
        $(#[allow(unused_mut)] let mut $name: $ty = $crate::__protocol::render!(plan $value);)*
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
        $(#[allow(unused_mut)] let mut $name: $ty = $($value)*;)*
        $crate::with_context! {
            @bindings new $entries body { $crate::__otaru_render_plan! { render $render plan $body } }
        }
    }};
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_context_probe {
    (payload { target [$($target:tt)+] wire $wire:tt } then $next:tt state $state:tt) => {
        $($target)+! {
            @context_schema v1 then [$crate::__otaru_context_probe]
            state { wire $wire then $next state $state }
        }
    };
    (state { wire $wire:tt then $next:tt state $state:tt }
     answer { required $required:tt arguments $arguments:tt }) => {
        $crate::__otaru_contains_key! {
            key $wire keys $required then $next state $state
        }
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
    (payload { target [$($target:tt)+] function $function:tt render $render:tt args [$($args:tt)*] }) => {
        $($target)+! {
            @context_invoke then [$crate::__otaru_invoke_with_context]
            state {
                function $function args [$($crate::__otaru_render_plan! { render $render plan $args },)*] at $function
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
