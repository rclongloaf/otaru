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

/// Pass the Rust binding names published by an enclosing scope to a macro.
///
/// The continuation receives `@otaru_visible_locals v1 locals [..] input {..}`.
#[doc(hidden)]
#[macro_export]
macro_rules! with_visible_locals {
    (then $next:tt tail $tail:tt) => {
        __otaru_visible_locals! { v1 then $next tail $tail }
    };
}

/// Resolve the local capture plan from the DSL compiler at the emission site.
/// The continuation receives `@local_captures [..] state {...}`.
#[macro_export]
macro_rules! capture_locals {
    (plan [[$result:ident] $candidates:tt $writes:tt] then $next:tt state $state:tt) => {{
        // Resolve the names as a sibling of the emitter to keep its child
        // blocks outside the query's macro expansion stack.
        __otaru_visible_locals! {
            v1 then [$crate::__otaru_resolve_local_captures]
            tail { candidates $candidates writes $writes selector $result }
        }
        $result! { candidates $candidates then $next state $state }
    }};
}

/// Publish the names of the Rust locals supplied to an emitted block.
#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_with_visible_locals {
    ([$d:tt] locals $names:tt body {$($body:tt)*}) => {{
        #[allow(unused_macros)]
        macro_rules! __otaru_visible_locals {
            (@body $d body:tt) => { $d body };
            (v1 then [$d($d next:tt)+] tail $d tail:tt) => {
                $d($d next)+! { @otaru_visible_locals v1 locals $names input $d tail }
            };
        }
        $($body)*
    }};
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_define_locals_base {
    ([$d:tt] base $base:tt) => {
        __otaru_visible_locals! {
            v1 then [$crate::__otaru_define_locals_base] tail { [$d] base $base }
        }
    };
    (@otaru_visible_locals v1 locals [$($names:ident)*] input { [$d:tt] base [$base:ident] }) => {
        #[allow(unused_macros)]
        macro_rules! $base {
            (add [$d($d new:ident)*] then $d next:tt tail $d tail:tt) => {
                $crate::__otaru_finish_visible_locals! {
                    then $d next tail $d tail locals [$($names)* $d($d new)*]
                }
            };
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_add_visible_locals {
    (@otaru_visible_locals v1 locals $names:tt input {
        base [$base:ident] then $next:tt tail $tail:tt
    }) => {
        $base! { add $names then $next tail $tail }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_with_added_locals {
    (locals $names:tt body $body:tt) => {
        $crate::with_visible_locals! {
            then [$crate::__otaru_with_added_locals] tail { add $names body $body }
        }
    };
    (@otaru_visible_locals v1 locals [$($outer:ident)*] input {
        add [$($names:ident)*] body $body:tt
    }) => {
        $crate::__otaru_finish_visible_locals! {
            then [$crate::__otaru_with_added_locals] tail { publish $body }
            locals [$($outer)* $($names)*]
        }
    };
    (@otaru_visible_locals v1 locals $names:tt input { publish $body:tt }) => {
        $crate::__otaru_with_visible_locals! { [$] locals $names body $body }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __otaru_select_visible_locals {
    (then $next:tt tail $tail:tt kept $kept:tt rest []) => {
        $crate::__otaru_finish_visible_locals! { then $next tail $tail locals $kept }
    };
    (then $next:tt tail $tail:tt kept [$($kept:ident)*]
     rest [names [$($names:ident)*] $($rest:tt)*]) => {
        $crate::__otaru_select_visible_locals! {
            then $next tail $tail kept [$($kept)* $($names)*] rest [$($rest)*]
        }
    };
    (then $next:tt tail $tail:tt kept [$($kept:ident)*]
     rest [conditional $select:ident $($rest:tt)*]) => {
        $select! { then $next tail $tail kept [$($kept)*] rest [$($rest)*] }
    };
}

/// Read a key from the active context as a Rust expression.
///
/// Pass the path to the key and its companion macro. The key must have a
/// binding in the enclosing context.
#[macro_export]
macro_rules! val {
    (:: $($key:ident)::+ $(,)?) => {
        $crate::__otaru_read_current! { key [:: $($key)::+] }
    };
    ($($key:ident)::+ $(,)?) => {
        $crate::__otaru_read_current! { key [$($key)::+] }
    };
}

/// Append bindings from an explicit schema to a call.
///
/// For example, `call!(Scale, math::scaled(3))` appends the active `Scale`.
#[macro_export]
macro_rules! call {
    ($($call:tt)*) => {
        $crate::__otaru_expand_call! { support [$crate] [$($call)*] }
    };
}

/// Create a closure with a context schema such as `ctx!(Key + Set, move |arg| { ... })`.
///
/// The schema adds flat Rust parameters after the ordinary closure parameters.
/// Use `val!(Key)` in the body to read a binding supplied when the closure is called.
#[macro_export]
macro_rules! ctx {
    ($($input:tt)*) => {
        $crate::__otaru_expand_ctx! { support [$crate] [$($input)*] }
    };
}

/// Append a context schema to a callable type, as in `ctx_args!(Set, impl FnOnce(u32))`.
/// Use `lifetimes(Key)` after the schema to name a context reference's lifetime.
/// Async callbacks can use a bound such as `impl AsyncFnOnce(u32)`.
#[macro_export]
macro_rules! ctx_args {
    ($($input:tt)*) => {
        $crate::__otaru_expand_ctx_args! { support [$crate] [$($input)*] }
    };
}

/// Declare a named callable bound, as in `ctx_trait!(pub trait Body = Set, Fn(u32) + Send)`.
/// Named lifetimes and async callable bounds use the same syntax as [`ctx_args!`].
#[macro_export]
macro_rules! ctx_trait {
    ($($input:tt)*) => {
        $crate::__otaru_expand_ctx_trait! { support [$crate] [$($input)*] }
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
        $(#[allow(unused_mut)] let mut $name: $ty = $value;)*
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
macro_rules! __otaru_read_context_argument {
    (key $key:tt name $name:tt $(at $site:tt)?) => {
        $crate::with_current_context! {
            then [$crate::__otaru_read_by_id] tail { key $key name $name $(at $site)? }
        }
    };
}
