# otaru-context

Typed context bindings for Rust. Use `context_attr` to declare a function's context, `context!` to read a binding, and `with_context!` to set bindings for a block. Add `otaru-context` with its default features to use these macros.

## Declare a key

Implement `ContextKey` for a Rust marker in a shared library. Choose `Owned<T>` for a value, `Shared<T>` for `&T`, or `Mutable<T>` for `&mut T`. Reading a mutable binding through `context!` reborrows the active reference. For other lifetime-dependent value types, implement `ContextBinding`.

```rust
use otaru_context::{ContextKey, Owned};

pub enum Scale {}

impl ContextKey for Scale {
    type Binding = Owned<u32>;
}
```

In the proc-macro crate that exports companion macros, enable the `key-macros` feature and declare a companion for each marker.

```rust,ignore
otaru_context::declare_key_macros!(Scale = shared_keys::Scale);
```

Import the marker and its companion macro under the same name in the calling crate. A Rust alias can rename both together. See the [standalone example](tests/fixtures/standalone/src/lib.rs) for key imports and use from a separate block macro.

## Declare a function's context

The attribute accepts typed keys and reusable sets joined by `+`. It appends one ordinary Rust parameter per key in first-appearance order. The attribute is exported as `context_attr` by `otaru_context` and as `context` by `otaru_context_macros`.

```rust,ignore
use otaru_context::{context, context_attr, context_set};

context_set!(Screen = Locale + Scale);

#[context_attr(Screen + Locale)]
fn caption(seconds: u64) -> String {
    let delay = seconds * u64::from(context!(Scale));
    let locale = context!(Locale);
    format!("{locale}: {delay} s")
}

assert_eq!(caption(3, "en", 2), "en: 6 s");
```

The generated parameters use the key's value type, available as `ContextValue<'ctx, Key>`. `Shared` and `Mutable` generate ordinary reference parameters that use Rust's lifetime elision rules.

## Read context in ordinary Rust

`otaru_context::context!(Key)` expands to a read of the active binding. Import the marker and its companion macro together to use a short name or alias. Qualified paths such as `context!(crate::keys::Scale)` work as well.

```rust,ignore
use otaru_context::{context, context_attr};
use crate::keys::Scale as Factor;

#[context_attr(Factor)]
fn scaled(value: u32) -> u32 {
    value * context!(Factor)
}

assert_eq!(scaled(3, 2), 6);
```

In a `with_context` body the expression reads the overridden value. The next read outside the body uses the enclosing binding.

## Set context in ordinary Rust

Use `with_context!` with an explicit mode and a Rust block. `new` starts with just the listed keys. `merge` keeps the enclosing bindings and gives the listed values precedence.

```rust,ignore
use otaru_context::{context, with_context};
use crate::keys::Scale;

let values = with_context! {
    new { Scale: 2 } {
        let inside = with_context! {
            merge { Scale: context!(Scale) * 2 } {
                context!(Scale)
            }
        };
        (inside, context!(Scale))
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
