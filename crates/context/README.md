# otaru-context

Typed context bindings for Rust. Use `context_key` to define a key, `context` to declare a function's context, `val!` to read a binding, `with_context!` to set bindings for a block, and `call!` to pass them to a function.

```toml
[dependencies]
otaru-context = "0.6"
```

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

`#[context]` uses `::otaru_context` by default. If you rename the dependency or import the attribute through a facade without a direct `otaru-context` dependency, pass the path to its runtime with `support`. For example, a facade can expose `pub use otaru_context as __context_support;` and consumers can write `#[context(support = ::my_dsl::__context_support, Scale)]`. A facade can also provide an attribute wrapper that supplies this path for its users.

Use `call!` to pass the active bindings in schema order. For example, inside a scope containing `Locale` and `Scale`, `call!(Screen, caption(3))` supplies both context arguments. Function paths, aliases, methods, closure fields, and explicit type arguments work in `call!`. The call lists the keys to pass in the same order as the receiving signature. `#[context]` also accepts methods and trait method declarations.

## Return a context borrow

If a function takes several references, name the context lifetime when its result borrows from a particular binding. `lifetimes(Locale)` adds `'locale` to the signature and gives that lifetime to the generated `Locale` parameter. The key can be part of a set.

```rust,ignore
use otaru_context::{call, context, val, with_context};
use crate::keys::Locale;

#[context(Locale, lifetimes(Locale))]
fn current_locale(_: &str) -> &'locale str {
    val!(Locale)
}

let locale = String::from("ru");
let result = with_context! { new { Locale: locale.as_str() } {
    let fallback = String::from("en");
    call!(Locale, current_locale(&fallback))
} };
assert_eq!(result, "ru");
```

Use `lifetimes(Locale = 'a)` to use a lifetime already declared in the surrounding signature or `impl`. Only `Shared` and `Mutable` keys have a borrow lifetime. The same option works in callable types and named callback traits. For example, `ctx_args!(Locale, lifetimes(Locale), fn(&str) -> &'locale str)` adds a `for<'locale>` binder to the pointer type and lets the callback return the `Locale` reference.

## Pass context to a callback

Use `ctx_args!` in the parameter type and `ctx!` to create the closure. Open a context around the call with `with_context! { new … }`. Use `#[context()]` to open an empty context at the start of the function and add bindings with `merge`.

```rust,ignore
use otaru_context::{call, ctx, ctx_args, val, with_context};
use crate::keys::Scale;

fn run(body: ctx_args!(Scale, impl FnOnce(u32) -> u32)) -> u32 {
    with_context! { new { Scale: 8 } { call!(Scale, body(3)) } }
}

let body = ctx!(Scale, |amount| { amount * val!(Scale) });
assert_eq!(run(body), 24);
```

In a [DSL block](../context-dsl/README.md#context-and-calls), create the closure with `ctx(Scale) |amount| { amount * #Scale }` and call it with `call(Scale) body(3)`.

For async closures, use `ctx!(Scale, async move |amount| { amount * val!(Scale) })`. `ctx_args!(Scale, impl AsyncFnOnce(u32) -> u32)` adds the same context parameter to the async bound. Use `call!(Scale, body(3)).await` to call it. `ctx_trait!` also accepts `AsyncFn`, `AsyncFnMut`, and `AsyncFnOnce` bounds.

## Pass context to a callback field

Use `ctx_args!` inside a field type. For example, `Box<ctx_args!(Scale, dyn FnOnce(u32) -> u32)>` holds a closure with captures. When the closure has no captures, a function pointer also works:

```rust,ignore
use otaru_context::{call, ctx, ctx_args, val, with_context};
use crate::keys::Scale;

struct Job {
    body: ctx_args!(Scale, fn(u32) -> u32),
}

let job = Job { body: ctx!(Scale, |value| { value * val!(Scale) }) };
let result = with_context! { new { Scale: 2 } {
    call!(Scale, (job.body)(3))
} };
assert_eq!(result, 6);
```

Use `ctx_trait!` to keep the concrete closure type in a generic field and reuse the expanded bound:

```rust,ignore
use otaru_context::ctx_trait;
use crate::keys::Scale;

ctx_trait!(trait Body = Scale, FnOnce(u32) -> u32 + Send);

struct Job<F: Body> {
    body: F,
}
```

`Body` inherits `FnOnce(u32, u32) -> u32 + Send` for a `u32` key. Any closure that meets those bounds implements `Body` automatically. Add bounds inside `ctx_trait!` for every implementation, or use `F: Body + Send` to require `Send` at a particular use site.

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
