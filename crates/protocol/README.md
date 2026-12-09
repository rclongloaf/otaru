# otaru-protocol

Dependency-free macros for rendering compiled Rust fragments and making metadata requests during expansion.

- `render! { plan … }` expands an engine plan. Plugin emitters receive `payload { … }`. A context-aware emitter can read the lexical context through `otaru-context` and install a context for its child plan.
- `query!` calls a companion macro with a topic and the path to the continuation. The companion's `@dsl_metadata v1` arm expands the continuation with `state` and `answer`. The plugin defines the answer's shape for its topic.
- `test!` evaluates a compile-time predicate. It returns `result yes` or `result no` to the continuation. A prepared predicate expands each metadata query independently and combines the answers before rendering the selected plan.

The renderer preserves the enclosing Rust syntax, including initializers that borrow from a place. A single template substitution restores a fragment's delimiters so independent emitters expand as siblings even inside one expression. Independent metadata queries also expand as siblings.

[Implementations](src/lib.rs) · [Compiler API](../engine/README.md) · [Metadata across crates](../engine/tests/fixtures/routes)
