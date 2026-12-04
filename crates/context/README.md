# otaru-context

Adds typed context bindings and contextual calls to a dialect. Enable `compiler` and call `compiler::install` to register `#Key`, `call path(...)` and `with_context`. Use `declare_macros!` to export the function attribute and block macro under your chosen names. Enable `support` in the calling crate to expose helpers for the generated code.

## Register a context key

Append the following to `otaru-example-macros/src/lib.rs` from the [getting started example](../../README.md#getting-started). This installs the context plugin, registers a typed `Locale` key, and exports `#[contextual]` and `view!`.

```rust
use context::compiler::{ContextKey, contexts};
use otaru::prelude::context;

fn context_engine() -> syn::Result<Engine> {
    let mut engine = Engine::new(parse_quote!(::otaru_protocol));
    context::compiler::install(&mut engine, parse_quote!(::otaru_context))?;
    let registry = contexts(&mut engine);
    registry.register_key(ContextKey {
        name: parse_quote!(Locale),
        id: parse_quote!("dialect::Locale"),
        ty: parse_quote!(&'static str),
        lookup: parse_quote!(crate::lookup_locale),
        pass: parse_quote!(crate::copy_locale),
        save: parse_quote!(crate::copy_locale),
        restore: parse_quote!(crate::copy_locale),
    })?;
    registry.register_schema("Localized", &["Locale"])?;
    Ok(engine)
}

context::declare_macros!(context_engine, attribute_name = contextual, block_name = view);
```

In the calling crate, add `otaru-context` 0.1.0 with the `support` feature. Keep the `otaru-protocol` dependency from the quick start.

```sh
cargo add otaru-context@0.1.0 --features support
```

Add the lookup and value-passing macros to the crate root. A shared `&'static str` can use the same copy operation for passing, saving, and restoring a binding.

```rust
otaru_context::declare_context_key!(
    __locale_lookup as lookup_locale,
    Locale,
    "dialect::Locale"
);

#[macro_export]
macro_rules! copy_locale {
    ($value:ident) => {
        $value
    };
}
```

Add this function and use it in the caller's `main`. The two calls supply different values for `Locale`.

```rust
use otaru_example_macros::{contextual, view};

#[contextual(context(Localized))]
fn greeting() -> &'static str {
    view! { if #Locale == "fr" { "Bonjour" } else { "Hello" } }
}

fn main() {
    let result = view!(context { Locale: "en" }, {
        let original = call greeting();
        let translated = with_context { Locale: "fr" } { call greeting() };
        (original, translated)
    });
    assert_eq!(result, ("Hello", "Bonjour"));
}
```

The repository's [runnable context example](../../README.md#add-a-typed-context-key) uses the same API with a `Scale: u32` key.

## Context and calls

In an attributed function, use the block macro by its bare name or absolute facade path to inherit the function's context. Use ordinary Rust blocks within that DSL block. Rust resolves relative qualified macro paths with its usual rules.

The expressions in a `with_context` binding list use the surrounding context. The body and its calls use the overridden bindings for the listed keys.

A key has a visible name in the dialect and a namespaced identity for use across crates. Use the same identity in `register_key` and `declare_context_key!`. Rust checks the types and borrows of the emitted bindings. Plugins that use a key declare its identity with `uses_keys` and inspect bindings through `ContextCompile`.

Contextual functions export a companion macro. It declares the context required for a call and the schema of each contextual callback through the metadata protocol. A normal `use` can import the function and its companion together. For calls whose schema must be queried from an enclosing block, use a qualified path or a named import inside the block.

[Context key contract](src/compiler/registry.rs) · [Expansion protocol](../protocol/README.md)
