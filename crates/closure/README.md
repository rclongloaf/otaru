# otaru-closure

Adds trailing closures to calls in an Otaru dialect. `with { ... }` appends a zero-argument closure. `with |item| { ... }` and `with move || { ... }` append the given closure. A `with` clause requires a braced body. Multiple clauses append arguments in source order.

Call `otaru::prelude::closure::install(&mut engine)` during macro compilation. With the plugin registered, the DSL parses `apply(21) with |n| { n * 2 }` as `apply(21, |n| { n * 2 })`. The function signature determines the closure type.

[Plugin implementation](src/lib.rs) · [Standalone dialect example](../engine/tests/fixtures/routes)
