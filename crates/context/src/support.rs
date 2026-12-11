/// Pass the enclosing Otaru context to a macro that consumes its bindings.
///
/// The continuation receives `context [..]` followed by the tokens in
/// `tail`. Use this from an expansion inside a contextual function,
/// a standalone context block, or a `with_context` body.
#[macro_export]
macro_rules! with_current_context {
    (then $next:tt tail $tail:tt) => {
        __otaru_current_context! { v1 then $next tail $tail }
    };
}

/// Read a key from the active context as a Rust expression.
///
/// Pass the path to the key and its companion macro. The key must have a
/// binding in the enclosing context.
#[macro_export]
macro_rules! context {
    (:: $($key:ident)::+ $(,)?) => {
        $crate::__otaru_read_current! { key [:: $($key)::+] }
    };
    ($($key:ident)::+ $(,)?) => {
        $crate::__otaru_read_current! { key [$($key)::+] }
    };
}

/// Call a `#[context_attr]` function with bindings from the active context.
///
/// Pass a function call such as `call!(math::scaled(3))`. The macro appends
/// one Rust argument per context key in the function's schema.
#[macro_export]
macro_rules! call {
    ($($call:tt)*) => {
        $crate::__otaru_expand_call! { support [$crate] call [$($call)*] }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_invoke_with_context {
    (state { function [$($function:tt)+] args [$($arg:expr),* $(,)?] at $site:tt }
     required [$(($key:tt $name:tt))*] arguments $arguments:tt) => {
        $($function)+(
            $($arg,)*
            $($crate::__otaru_read_context_argument! { key $key name $name at $site },)*
        )
    };
}

/// Run a Rust block with typed context bindings.
///
/// `new` opens the first context. `merge` extends an active context.
/// The initializers use the enclosing scope and run in source order.
///
/// ```compile_fail,E0659
/// use otaru_context::with_context;
/// with_context! { new {} { with_context! { new {} { () } } } };
/// ```
///
/// ```compile_fail
/// use otaru_context::with_context;
/// with_context! { merge {} { () } };
/// ```
#[macro_export]
macro_rules! with_context {
    ($mode:ident $bindings:tt $body:tt) => {
        $crate::__otaru_expand_context_scope! {
            mode $mode support [$crate] bindings $bindings body $body
        }
    };
    (@bindings new $bindings:tt body $body:tt) => {
        $crate::__otaru_with_context_body! { context $bindings body $body }
    };
    (@bindings merge $bindings:tt body $body:tt) => {
        $crate::with_context! { @bindings merge $bindings body $body at __otaru_current_context }
    };
    (@bindings merge $bindings:tt body $body:tt at $current:ident) => {
        $current! {
            v1 then [$crate::__otaru_merge_current_context] tail { replace $bindings body $body }
        }
    };
    (@without lookup $lookup:tt body $body:tt) => {
        $crate::with_current_context! {
            then [$crate::__otaru_hide_context_key] tail { lookup $lookup body $body }
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_read_current {
    (key $key:tt) => {
        $crate::with_current_context! {
            then [$crate::__otaru_read_current] tail { key $key }
        }
    };
    (context $env:tt key [$($key:tt)+]) => {
        $($key)+! { expand [$crate::__otaru_expand_key] @read_current [$($key)+] $env }
    };

}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_current_record {
    (lookup $lookup:tt then $next:tt state $state:tt) => {
        $crate::with_current_context! {
            then [$crate::__otaru_current_record]
            tail { lookup $lookup then $next state $state }
        }
    };
    (context $env:tt lookup $lookup:tt then $next:tt state $state:tt) => {
        $crate::__otaru_lookup! { $lookup @record $env then $next state $state }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_merge_current_context {
    (context $env:tt replace $entries:tt body $body:tt) => {
        $crate::__otaru_merge_context! {
            context $env replace $entries then [$crate::__otaru_with_context_body]
            args { body $body }
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_hide_context_key {
    (context $env:tt lookup $lookup:tt body $body:tt) => {
        $crate::__otaru_lookup! {
            $lookup @remove $env kept [] then [$crate::__otaru_hide_context_key]
            args { body $body }
        }
    };
    (context $env:tt payload { body $body:tt }) => {
        $crate::with_context! { @bindings new $env body $body }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_with_context_body {
    (context $env:tt body $body:tt) => {
        $crate::__otaru_install_context! {
            bindings $env then [$crate::__otaru_define_current_context] body $body
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_empty_root_probe {
    (@check_root) => {};
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_require_no_context {
    ($current:ident) => {{
        // A lexical provider conflicts with this local fallback. Keep the
        // import in the probe, before the new provider is installed.
        #[allow(unused_imports)]
        use $crate::__otaru_empty_root_probe as $current;
        $current! { @check_root }
    }};
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_define_current_context {
    ([$d:tt] context $env:tt body {$($body:tt)*}) => {
        #[allow(unused_macros)]
        macro_rules! __otaru_current_context {
            (@check_root) => {};
            (v1 then [$d($d next:tt)+] tail {$d($d tail:tt)*}) => {
                $d($d next)+! { context $env $d($d tail)* }
            };
        }
        $($body)*
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_lookup {
    ([$($lookup:tt)+] @$op:ident $($input:tt)*) => {
        $($lookup)+! { expand [$crate::__otaru_expand_key] @$op [$($lookup)+] $($input)* }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_with_binding {
    (lookup $lookup:tt then $next:tt state $state:tt) => {
        $crate::__otaru_current_record! {
            lookup $lookup then [$crate::__otaru_with_binding] state { lookup $lookup then $next state $state }
        }
    };
    (@selected { lookup $lookup:tt then [$($next:tt)+] state $state:tt }
     [($id:tt $local:tt $witness:tt)]) => {
        $($next)+! { binding $local state $state }
    };
    (@selected { lookup [$($lookup:tt)+] then $next:tt state $state:tt } []) => {
        ::core::compile_error!(::core::concat!("missing context key ", ::core::stringify!($($lookup)+)))
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_merge_context {
    (context $env:tt replace $entries:tt then $next:tt args $args:tt) => {
        $crate::__otaru_merge_records! {
            context $env replace $entries then $next args $args
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_bind_paths {
    (bindings $bindings:tt support $support:tt duplicate $duplicate:literal then $next:tt state $state:tt) => {
        $crate::__otaru_bind_paths! {
            @next $bindings support $support duplicate $duplicate
            then $next state $state seen [] bind [] replace []
        }
    };
    (@next [] support $support:tt duplicate $duplicate:literal then [$($next:tt)+] state $state:tt
     seen $seen:tt bind $bind:tt replace $replace:tt) => {
        $($next)+! { state $state bind $bind replace $replace }
    };
    (@next [([$($path:tt)+] $local:tt $value:tt) $($rest:tt)*]
     support $support:tt duplicate $duplicate:literal then $next:tt state $state:tt
     seen $seen:tt bind $bind:tt replace $replace:tt) => {
        $($path)+! {
            expand [$crate::__otaru_expand_key]
            @bind_key [$($path)+] $support $seen $duplicate then [$crate::__otaru_bind_paths]
            state {
                local $local value $value rest [$($rest)*] support $support duplicate $duplicate
                then $next state $state seen $seen bind $bind replace $replace
            }
        }
    };
    (key ($id:tt $ty:tt $marker:tt) state {
        local [$local:ident] value $value:tt rest $rest:tt support $support:tt duplicate $duplicate:literal
        then $next:tt state $state:tt seen [$($seen:tt)*]
        bind [$($bind:tt)*] replace [$($replace:tt)*]
     }) => {
        $crate::__otaru_bind_paths! {
            @next $rest support $support duplicate $duplicate then $next state $state
            seen [$($seen)* $id] bind [$($bind)* ($local $ty $value)]
            replace [$($replace)* ($id [$local] $marker)]
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_rust_context_body {
    (state { mode $mode:ident current $current:ident body $body:tt }
     bind [$(($name:ident [$ty:ty] {$value:expr}))*] replace $entries:tt) => {{
        $(let $name: $ty = $value;)*
        $crate::__otaru_rust_context_body! { @$mode $current entries $entries body $body }
    }};
    (@new $current:ident entries $entries:tt body $body:tt) => {{
        $crate::__otaru_require_no_context! { $current }
        $crate::with_context! { @bindings new $entries body $body }
    }};
    (@merge $current:ident entries $entries:tt body $body:tt) => {
        $crate::with_context! { @bindings merge $entries body $body at $current }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_resolve_schemas {
    (pending [] resolved $resolved:tt then [$($next:tt)+] state $state:tt) => {
        $($next)+! { schemas $resolved state $state }
    };
    (pending [$first:tt $($rest:tt)*] resolved $resolved:tt then $next:tt state $state:tt) => {
        $crate::__otaru_resolve_schemas! {
            @terms $first keys [] pending [$($rest)*] resolved $resolved then $next state $state
        }
    };
    (@terms [] keys $keys:tt pending $pending:tt resolved [$($resolved:tt)*]
     then $next:tt state $state:tt) => {
        $crate::__otaru_resolve_schemas! {
            pending $pending resolved [$($resolved)* $keys] then $next state $state
        }
    };
    (@terms [[$($path:tt)+] $($rest:tt)*] keys $keys:tt pending $pending:tt resolved $resolved:tt
     then $next:tt state $state:tt) => {
        $($path)+! {
            @context_keys v2 then [$crate::__otaru_resolve_schemas]
            state {
                path [$($path)+] terms [$($rest)*] keys $keys pending $pending
                resolved $resolved then $next state $state
            }
        }
    };
    (state { path $path:tt terms $terms:tt keys [$($keys:tt)*] pending $pending:tt
             resolved $resolved:tt then $next:tt state $state:tt }
     answer [$(($id:tt $layout:ident))*]) => {
        $crate::__otaru_resolve_schemas! {
            @terms $terms keys [$($keys)* $(($path $id $layout))*] pending $pending
            resolved $resolved then $next state $state
        }
    };
}

/// Declare a reusable set of context keys from keys and other sets.
#[macro_export]
macro_rules! context_set {
    (pub $name:ident = $($terms:tt)+) => {
        $crate::__otaru_context_set! { @split [pub] $name [] [] $($terms)+ }
    };
    ($name:ident = $($terms:tt)+) => {
        $crate::__otaru_context_set! { @split [] $name [] [] $($terms)+ }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_context_set {
    (@split $vis:tt $name:ident [$($terms:tt)*] [$($term:tt)+] + $($rest:tt)+) => {
        $crate::__otaru_context_set! { @split $vis $name [$($terms)* [$($term)+]] [] $($rest)+ }
    };
    (@split $vis:tt $name:ident $terms:tt $term:tt ;) => {
        $crate::__otaru_context_set! { @split $vis $name $terms $term }
    };
    (@split $vis:tt $name:ident [$($terms:tt)*] [$($term:tt)+]) => {
        $crate::__otaru_resolve_schemas! {
            pending [[$($terms)* [$($term)+]]] resolved []
            then [$crate::__otaru_context_set] state { $vis $name }
        }
    };
    (@split $vis:tt $name:ident $terms:tt [$($term:tt)*] $token:tt $($tail:tt)*) => {
        $crate::__otaru_context_set! { @split $vis $name $terms [$($term)* $token] $($tail)* }
    };
    (schemas [$keys:tt] state { $vis:tt $name:ident }) => {
        $crate::__otaru_define_context_set! {
            support [$crate] keys $keys visibility $vis name $name
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_context_host {
    (support $support:tt name $name:tt visible $visible:tt callbacks [] body $body:tt) => { $body };
    ($($input:tt)*) => { $crate::__otaru_expand_context_host! { $($input)* } };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_callback_call {
    (arity $arity:literal keys [$(($key:tt $name:tt))*] call [$target:ident($($arg:expr),* $(,)?)]) => {
        $target($($arg,)* $($crate::__otaru_read_context_argument! { key $key name $name },)*)
    };
    (payload {arity $arity:literal keys [$(($key:tt $name:tt))*] target [$target:ident]
              arguments [$($arg:tt)*] render $render:tt}) => {
        $target($($crate::__otaru_callback_call! { @argument $render $arg },)* $($crate::__otaru_read_context_argument! { key $key name $name },)*)
    };
    (@argument [$($render:tt)+] $arg:tt) => {
        $($render)+! { plan $arg }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_read_context_argument {
    (key $key:tt name $name:tt $(at $site:tt)?) => {
        $crate::with_current_context! {
            then [$crate::__otaru_read_by_id] tail { key $key name $name $(at $site)? }
        }
    };
}
