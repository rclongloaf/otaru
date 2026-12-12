# otaru-context-dsl

Connects [typed Rust context](../context/README.md) to Otaru. Enable `compiler` in a dialect factory to install `#Key`, `call`, and the DSL form of `with_context`. Enable `support` in the caller for generated code.

## Typed keys and explicit schemas

The [source checkout example](../../examples/src/bin/typed_context.rs) runs two dialects with an explicitly declared function schema. From the repository root, run:

```sh
cargo run --manifest-path examples/Cargo.toml --bin typed_context
```

It prints `ru: 6 s, ru: 12 s, ru: 6 s`. The middle call uses a local override. The caller can import `Scale` under an alias and pass it to the other dialect.

Declare the type with `#[context_key]` in a library and the companion with `declare_context_key!` in a proc-macro crate. For example, `#[context_key(Shared<str>)] pub enum Locale {}` supplies a shared string reference. Import both in the caller, or re-export them from the same module. [Declare a key](../context/README.md#declare-a-key)

`#[context(Localized + Scale)]` resolves each term through its companion. Define a reusable set with `context_set!(Localized = Locale)`, or compose sets by writing `context_set!(Screen = Localized + Scale)`. An import such as `use keys::Locale as Language` can alias the key and its companion together. `Screen + Language` keeps the first occurrence of each marker and appends exactly one ordinary Rust parameter per marker. Use `#[context_args]` to declare callback schemas and open a context around the call with a `context { … }` DSL header or a Rust `with_context! { new … }` block. Use `#[context()]` to start the function with an empty context. A parameter such as `#[context(Scale)] body: impl FnOnce()` declares a separate schema and receives active values at `call body()`. `call` appends the callee’s context arguments.

`#Key`, `with_context` and standalone block headers resolve key companions as Rust macro paths. An import such as `use keys::Locale as Language` lets `custom_dsl!(context { Language: "en" }, { #keys::Locale })` read the initial value. Inside a DSL block, `with_context { keys::Locale: "fr" } { #Language }` reads the override. The standalone header opens the first context and evaluates its initializers in the caller’s Rust scope. Inside an active context, omit the header and apply overrides with `with_context`. Each binding list accepts a key once, including when several paths refer to it.

A cross-dialect call looks up each declared key in the active context. A missing binding produces a compilation error. Public keys supply the same identity to the compiler plugin and to the caller's companion macro. Editor integrations can obtain keyword positions from `compiler::dialect_metadata(&engine)` and query a function companion for its schema.

Use paths to publicly re-exported keys or sets in the schemas of contextual callbacks called from other crates. A path starting with `crate::` resolves in the crate that defines the contextual function.

## Context and calls

Write `ctx(Scale + Offset) move |value| { value * #Scale + #Offset }` to declare a closure’s context schema. Otaru adds the context parameters after `value`, in schema order. Store the closure in a local variable, pass it directly as an argument, or append it with `with ctx(Scale + Offset) move |value| { … }`. Use the same key order in the closure and in the receiving parameter’s `#[context(...)]`. The equivalent macro in ordinary Rust is `ctx!(Scale + Offset, move |value| { … })`.

Import the block macro or use a qualified path. A block inside a function with `#[context]` inherits the function's context. Use ordinary Rust blocks within that DSL block.

The expressions in a `with_context` binding list use the surrounding context. The body and its calls use the overridden bindings for the listed keys.

Plugin emitters receive the operation's `payload`. They can read lexical bindings with `otaru_context::val!` or `with_current_context!`. Installing a context around a child plan makes its bindings visible to both DSL operations and independent block macros.

Plugins attach `ContextEffects::new().reads::<Key>()` to an operation that reads an enclosing binding directly. To describe a replacement for a block, import `ContextFragmentExt` and pass `Fragment::block(&body).rebinds::<Key>()` to `with_fragments`. Use `.rebinds_key(&key)` when the key is chosen at plugin registration. Each sibling fragment keeps its own context effects. The emitter installs the replacement with `with_context!`.

A plugin that retains a block can use `capture_plan` to select the active keys the block uses. The retained keys supply their snapshot types and operations through `otaru_context::ContextSnapshot`. Rust checks the types and borrows of the emitted bindings.

Contextual functions export a companion macro. It declares the context required for a call and the schema of each contextual callback through the metadata protocol. A normal `use` can import the function and its companion together. For calls whose schema must be queried from an enclosing block, use a qualified path or a named import inside the block.

[Context key contract](../context/src/lib.rs) · [Expansion protocol](../protocol/README.md)
