# otaru-context-dsl

Connects [typed Rust context](../context/README.md) to Otaru. Enable `compiler` in a dialect factory to install `#Key`, `call`, and the DSL form of `with_context`. Enable `support` in the caller for generated code.

## Typed keys and explicit schemas

The [source checkout example](../../examples/src/bin/typed_context.rs) runs two dialects with an explicitly declared function schema. From the repository root, run:

```sh
cargo run --manifest-path examples/Cargo.toml --bin typed_context
```

It prints `ru: 6 s, ru: 12 s, ru: 6 s`. The middle call uses a local override. The caller can import `Scale` under an alias and pass it to the other dialect.

Declare the type with `#[context_key]` in a library and the companion with `declare_context_key!` in a proc-macro crate. For example, `#[context_key(Shared<str>)] pub enum Locale {}` supplies a shared string reference. Import both in the caller, or re-export them from the same module. [Declare a key](../context/README.md#declare-a-key)

`#[context(Localized + Scale)]` resolves each term through its companion. Define a reusable set with `context_set!(Localized = Locale)`, or compose sets by writing `context_set!(Screen = Localized + Scale)`. An import such as `use keys::Locale as Language` can alias the key and its companion together. `Screen + Language` keeps the first occurrence of each marker and appends exactly one ordinary Rust parameter per marker. Use `ctx_args!(Scale, impl FnOnce())` to describe a closure parameter and `call(Scale) body()` to pass its active binding. A standalone `context { … }` header opens a context around the call.

`#Key`, `with_context` and standalone block headers resolve key companions as Rust macro paths. An import such as `use keys::Locale as Language` lets `custom_dsl!(context { Language: "en" }, { #keys::Locale })` read the initial value. Inside a DSL block, `with_context { keys::Locale: "fr" } { #Language }` reads the override. The standalone header opens the first context and evaluates its initializers in the caller’s Rust scope. Use `with_context` inside the DSL to override active bindings. Each binding list accepts a key once, including when several paths refer to it.

A cross-dialect call looks up each key listed at the call site in the active context. A missing binding produces a compilation error. Editor integrations can obtain keyword positions from `compiler::dialect_metadata(&engine)` and read the declared schema from the call.

Import the keys or sets used in a schema at the call site. A qualified function path can refer to a function in another crate.

## Context and calls

Write `ctx(Scale + Offset) move |value| { value * #Scale + #Offset }` to declare a closure’s context schema. Otaru adds the context parameters after `value`, in schema order. Store the closure in a local variable, pass it directly as an argument, or append it with `with ctx(Scale + Offset) move |value| { … }`. Use the same key order in the closure, its receiving `ctx_args!` type and the eventual call. The equivalent macro in ordinary Rust is `ctx!(Scale + Offset, move |value| { … })`.

In `call(Scale) factory().run(3)`, `run` receives `Scale`. To give it to `factory` instead, write `(call(Scale) factory()).run(3)`. Trailing `.await` and `?` operate on the result, as in `call(Scale) job.run(3).await?`. A suffix such as `with` directly after the call adds an ordinary argument before the context arguments.

Write `ctx(Scale) async move |amount| { amount * #Scale }` for an async closure. Its receiving type can use `ctx_args!(Scale, impl AsyncFnOnce(u32) -> u32)`.

Import the block macro or use a qualified path. A block inside a function with `#[context]` inherits the function's context. Use ordinary Rust blocks within that DSL block.

The expressions in a `with_context` binding list use the surrounding context. The body and its calls use the overridden bindings for the listed keys.

Plugin emitters receive the operation's `payload`. They can read typed context bindings with `otaru_context::val!` or `with_current_context!`. Installing a context around a child plan makes its bindings visible to both DSL operations and independent block macros.

Plugins attach `ContextEffects::new().reads::<Key>()` to an operation that reads an enclosing binding directly. To describe a replacement for a block, import `ContextFragmentExt` and pass `Fragment::block(&body).rebinds::<Key>()` to `with_fragments`. Use `.rebinds_key(&key)` when the key is chosen at plugin registration. Each sibling fragment keeps its own context effects. The emitter installs the replacement with `with_context!`.

A plugin that retains a block can use `capture_plan` to select the active keys the block uses. The retained keys supply their snapshot types and operations through `otaru_context::ContextSnapshot`. Rust checks the types and borrows of the emitted bindings.

For `call(Scale + Offset) obj.method(value)`, capture analysis uses the schema written at the call site. It also examines the receiver and ordinary arguments for context reads. A key rebound by `with_context` inside the retained block is supplied by that block.

## Capture Rust locals

In the current source checkout, `expand_block(&engine, input)` and `declare_context_block_macro!(factory, name)` support lexical captures. A block without a header inherits the parameters and preceding `let` bindings published by `#[context]`. Bindings introduced inside the DSL are available in their generated Rust scopes, including to independently expanded nested block macros.

Use `compiler::local_capture_plan(cx, &body, write_error)` to prepare implicit Rust-local captures from the parsed body. Include the plan in the operation's emitter payload. The emitter passes it to `capture_locals!` to get the selected names in `@local_captures [...] state {...}`. This selects names against the lexical scope at expansion and reports writes to selected bindings using `write_error`.

Outside a function with `#[context]`, use `locals [name, …]` to give the compiler a list of names while inheriting any active context bindings. This example uses the `Scale` key, its companion and `custom_dsl!` from the [dialect setup](../../README.md#use-typed-context-in-a-dsl).

```rust
use app_keys::Scale;
use app_macros::{Scale, custom_dsl};
use otaru_context::with_context;

let result = with_context! { new { Scale: 2 } {
    let label = String::from("Title");
    custom_dsl!(locals [label], { (label.clone(), #Scale) })
}};
assert_eq!(result, (String::from("Title"), 2));
```

Use `locals []` when the block has no caller variables to track. Use `custom_dsl!(context { Scale: 2 }, [label], { … })` to open a context and supply names in one call. The name list after `context { … }` is optional.

### Publish the block macro through a facade

In the proc-macro crate `app-macros`, configure the engine with runtime paths exposed by the facade.

```rust
use otaru::prelude::{Engine, context_dsl};
use syn::parse_quote;

fn context_engine() -> syn::Result<Engine> {
    let mut engine = Engine::new(parse_quote!(::my_dsl::__protocol));
    context_dsl::compiler::install(&mut engine, parse_quote!(::my_dsl::__context_dsl))?;
    Ok(engine)
}

context_dsl::declare_context_block_macro!(context_engine, custom_dsl);
```

In the `my-dsl` facade, enable `support` on `otaru-context-dsl` and expose the macro along with the runtime paths used by the engine.

```rust
pub use app_macros::custom_dsl;
#[doc(hidden)]
pub use otaru_context_dsl as __context_dsl;
#[doc(hidden)]
pub use otaru_protocol as __protocol;
```

Consumers can import `my_dsl::custom_dsl` or call `my_dsl::custom_dsl!` directly. If the facade also exposes `#[context]`, see [how to provide its support path](../context/README.md#declare-a-functions-context).

[Context key contract](../context/src/lib.rs) · [Expansion protocol](../protocol/README.md)
