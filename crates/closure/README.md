# otaru-closure

Appends arguments to Rust and DSL calls. Call `otaru::prelude::closure::install(&mut engine)` during macro compilation. Successive `with` clauses append arguments in source order.

| DSL | Rust |
| --- | --- |
| `run() with make_handler()` | `run(make_handler())` |
| `run() with { let n = 2; n + 3 }` | `run({ let n = 2; n + 3 })` |
| `apply(21) with \|n\| { n * 2 }` | `apply(21, \|n\| { n * 2 })` |

Group binary expressions to keep them in the argument, as in `run() with (a + b)`. Inline closures after `with` use a braced body.

[Plugin implementation](src/lib.rs) · [Standalone dialect example](../engine/tests/fixtures/routes)
