# otaru-context

Typed context bindings for Rust. Use `context_key` to define a key, `context` to declare a function's context, `val!` to read a binding, `with_context!` to set bindings for a block, and `call!` to pass them to a function. Add `otaru-context` with its default features to use these macros.

## Declare a key

Declare a public marker in an ordinary library crate such as `app-keys`.
Select `Owned<T>` for a value, `Shared<T>` for `&T`, or `Mutable<T>` for
`&mut T`.

```rust
use otaru_context::{Owned, context_key};

#[context_key(Owned<u32>)]
pub enum Scale {}
```

Create its companion in a crate with `[lib] proc-macro = true`. Add a dependency
on `app-keys` and enable the `key-macros` feature of `otaru-context`. Declare
the companion in that crate's `src/lib.rs`.

```rust
use app_keys::Scale;
use otaru_context::declare_context_key;

declare_context_key!(Scale);
```

The macro takes the key's declared name. A qualified path such as
`declare_context_key!(app_keys::Scale)` also works and is useful for unit structs,
whose imported constructor would otherwise share the name of the generated
procedural macro function.

Cargo builds the type library before the companion crate so the companion can
read the compiled type's `TypeId`. While expanding `#[context]` in a crate
that uses the key, Otaru queries the companion to resolve aliases and decide how
many separate Rust parameters to generate.

Import the type and the companion in the crate that uses the key. A facade
module can re-export both so a single import or alias brings them into scope.

```rust,ignore
mod keys {
    pub use app_keys::Scale;
    pub use app_macros::Scale;
}

use keys::Scale;
```

For a renamed Otaru dependency, pass `support = path::to::otaru_context` to
`#[context_key]`.

## Declare a function's context

The attribute accepts typed keys and reusable sets joined by `+`. It appends one ordinary Rust parameter per key in first-appearance order. Import it as `otaru_context::context`.

```rust,ignore
use otaru_context::{context, val, context_set};

context_set!(Screen = Locale + Scale);

#[context(Screen + Locale)]
fn caption(seconds: u64) -> String {
    let delay = seconds * u64::from(val!(Scale));
    let locale = val!(Locale);
    format!("{locale}: {delay} s")
}

assert_eq!(caption(3, "en", 2), "en: 6 s");
```

The generated parameters use the key's value type, available as `ContextValue<'ctx, Key>`. `Shared` and `Mutable` generate ordinary reference parameters that use Rust's lifetime elision rules.

Use `call!` to pass the active bindings in schema order. For example, inside a scope containing `Locale` and `Scale`, `call!(caption(3))` supplies both context arguments. Function paths, aliases, and explicit type arguments work in `call!`.

## Pass context to a callback

Put `#[context(Scale)]` on the callback parameter to declare the keys it receives. Use `#[context_args]` to declare the callback’s schema. Open a context around `call!(body(3))` with `with_context! { new … }`. The callback receives the value of `Scale` from that block. To start the function with an empty context, use `#[context()]` and add bindings with `merge`.

```rust,ignore
use otaru_context::{call, context_args, ctx, val, with_context};
use crate::keys::Scale;

#[context_args]
fn run(#[context(Scale)] body: impl FnOnce(u32) -> u32) -> u32 {
    with_context! { new { Scale: 8 } { call!(body(3)) } }
}

let body = ctx!(Scale, |amount| { amount * val!(Scale) });
assert_eq!(run(body), 24);
```

In ordinary Rust, `ctx!(Key + Set, move |args| { … })` adds context parameters in schema order. In a [DSL block](../context-dsl/README.md#context-and-calls), use `ctx(Key + Set) move |args| { … }` to read a binding by key.

## Pass context to a callback field

Mark the struct with `#[context_fields]` and the callback field with `#[context(Scale)]`. Use `call!((job.body)(3))` to pass the active context. Fields also accept schemas made of sets and keys joined by `+`.

```rust,ignore
use otaru_context::{call, context_fields, ctx, val, with_context};
use crate::keys::Scale;

#[context_fields]
struct Job {
    #[context(Scale)]
    body: fn(u32) -> u32,
}

let job = Job { body: ctx!(Scale, |value| { value * val!(Scale) }) };
let result = with_context! { new { Scale: 2 } {
    call!((job.body)(3))
} };
assert_eq!(result, 6);
```

The generated method borrows the struct for `Fn` and `FnMut` fields and takes it by value for `FnOnce`. Field calls support `Shared<T>`, `Mutable<T>`, and `Owned<T>` where `T: Copy`.

## Read context in ordinary Rust

`otaru_context::val!(Key)` expands to a read of the active binding. Import the marker and its companion macro together to use a short name or alias. Qualified paths such as `val!(crate::keys::Scale)` work as well.

```rust,ignore
use otaru_context::{context, val};
use crate::keys::Scale as Factor;

#[context(Factor)]
fn scaled(value: u32) -> u32 {
    value * val!(Factor)
}

assert_eq!(scaled(3, 2), 6);
```

In a `with_context` body the expression reads the overridden value. The next read outside the body uses the enclosing binding.

## Set context in ordinary Rust

Use `with_context!` with an explicit mode and a Rust block. Use `new` to open the first context. Use `merge` inside an active context to preserve the enclosing bindings and give the listed values precedence. An empty `#[context()]` counts as an active context.

```rust,ignore
use otaru_context::{val, with_context};
use crate::keys::Scale;

let values = with_context! {
    new { Scale: 2 } {
        let inside = with_context! {
            merge { Scale: val!(Scale) * 2 } {
                val!(Scale)
            }
        };
        (inside, val!(Scale))
    }
};
assert_eq!(values, (4, 2));
```

Both modes evaluate each initializer once, in source order, in the enclosing scope. Keys resolve through Rust paths and aliases. Each list accepts a typed key once, including when several paths refer to it. `new` can start a context in a plain Rust function. `merge` uses an active context supplied by a function attribute or an enclosing block.

Implement `ContextSnapshot` when plugins need to retain the key across executions, for example to store a borrowed string as an owned `String`.

## Inherit context in a block macro

An independent macro can emit this request:

```rust,ignore
::otaru_context::with_current_context! {
    then [my_renderer] tail { input /* emitted tokens */ }
}
```

The continuation receives the active `context [..]` followed by the tokens in `tail`. The enclosing function attribute and block macro can come from different crates. For Otaru DSL syntax and plugin APIs, see the [DSL adapter](../context-dsl/README.md).
