# otaru-context-dsl

Connects [typed Rust context](../context/README.md) to Otaru. Enable `compiler` in a dialect factory to install `#Key`, `call`, and the DSL form of `with_context`. Enable `support` in the caller for generated code.

## Typed keys and explicit schemas

The [source checkout example](../../examples/src/bin/typed_context.rs) runs two dialects with an explicitly declared function schema. From the repository root, run:

```sh
cargo run --manifest-path examples/Cargo.toml --bin typed_context
```

It prints `ru: 6 s, ru: 12 s, ru: 6 s`. The middle call uses a local override. The caller can import `Scale` under an alias and pass it to the other dialect.

1. Define the marker and its binding in a [shared Rust crate](../../examples/context-keys/src/lib.rs). For example, `type Binding = Shared<str>` gives the key a shared string reference.
2. Export a companion for each key with `otaru_context::declare_key_macros!`. The companion uses the binding declared by the key.
3. [Install the extension](../../examples/macros/src/lib.rs) in the engine factory. Export a dialect-specific attribute and block with `declare_macros!`, specifying `schema_resolver` and `macro_crate`.

The attribute accepts `context(Localized + Scale)` and resolves each term through its companion. Define a reusable set with `context_set!(Localized = Locale)`, or compose sets by writing `context_set!(Screen = Localized + Scale)`. An import such as `use keys::Locale as Language` can alias the key and its companion together. `Screen + Language` keeps the first occurrence of each marker and appends exactly one ordinary Rust parameter per marker. Use `context()` to declare an empty schema. Contextual callback parameters also use an explicit schema.

`#Key`, `with_context` and standalone block headers resolve key companions as Rust macro paths. An import such as `use keys::Locale as Language` lets `view!(context { Language: "en" }, { #keys::Locale })` read the initial value. Inside a DSL block, `with_context { keys::Locale: "fr" } { #Language }` reads the override. The standalone header resolves paths and evaluates its initializers in the caller's scope. Each binding list accepts a key once, including when several paths refer to it.

A cross-dialect call looks up each declared key in the active context. A missing binding produces a compilation error. Numeric transport tokens belong to the compiler build. Editor integrations can obtain keyword positions from `compiler::dialect_metadata(&engine)` and query a function companion for its schema.

Use paths to publicly re-exported keys or sets in the schemas of contextual callbacks called from other crates. A path starting with `crate::` resolves in the crate that defines the contextual function.

## Context and calls

In an attributed function, use the block macro by its bare name or absolute facade path to inherit the function's context. Use ordinary Rust blocks within that DSL block. Rust resolves relative qualified macro paths with its usual rules.

The expressions in a `with_context` binding list use the surrounding context. The body and its calls use the overridden bindings for the listed keys.

Plugin emitters receive the operation's `payload`. They can read lexical bindings with `otaru_context::context!` or `with_current_context!`. Installing a context around a child plan makes its bindings visible to both DSL operations and independent block macros.

Plugins attach `ContextEffects` to a parsed operation. Use `reads::<Key>()` for direct reads of the enclosing binding and `rebinds_in::<Key>(index)` for a replacement installed around one fragment. The index is zero-based in the order passed to `with_fragments`. Each sibling fragment keeps its own context effects. The emitter installs the replacement with `with_context!`.

A plugin that retains a block can use `capture_plan` to select the active keys the block uses. The retained keys supply their snapshot types and operations through `otaru_context::ContextSnapshot`. Rust checks the types and borrows of the emitted bindings.

Contextual functions export a companion macro. It declares the context required for a call and the schema of each contextual callback through the metadata protocol. A normal `use` can import the function and its companion together. For calls whose schema must be queried from an enclosing block, use a qualified path or a named import inside the block.

[Context key contract](../context/src/lib.rs) · [Expansion protocol](../protocol/README.md)
