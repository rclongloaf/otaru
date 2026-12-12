# otaru-engine

A compile-time engine for DSLs embedded in Rust. It parses Rust blocks with registered extensions, runs ordered AST transformations, and builds plans that the dependency-free renderer can expand at the call site.

## Build a dialect

Add `otaru` to a procedural macro crate and use `otaru-protocol` in the crate that invokes the macro.

```rust
use otaru::prelude::{Engine, finish};
use syn::parse_quote;

#[proc_macro]
pub fn routes(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    finish((|| {
        let engine = Engine::new(parse_quote!(::otaru_protocol));
        let block = engine.parse_block(input.into())?;
        let plan = engine.plan_block(block, Vec::new())?;
        Ok(engine.render(&plan))
    })())
    .into()
}
```

Register prefix operations with `register_prefix`, postfix operations with `register_suffix`, and Rust AST transforms with `register_transform`. Prefix and suffix registration accept plain identifiers outside Rust's reserved syntax. A prefix can also use `#`, which the engine distinguishes from a Rust attribute. Registration rejects other punctuation such as the Rust pattern operator `@`. The parser uses the active prefix and suffix keywords to diagnose ambiguous names before the body of `if`, `while`, and `match`. Pass a registration handle to `replace_prefix` to replace a parser while preserving its graph position. Use `before(first, second)` to order handlers that share a syntax trigger or match the same expression. The graph rejects cycles. Overlapping handlers need an explicit ordering, possibly through other registrations.

## Write a plugin

- A prefix parser probes raw tokens after its trigger. Return `Ok(None)` to let another parser try. Use `ParseContext` to parse a group as a Rust expression or block with DSL extensions, or take it as raw tokens. The plugin gives its typed `Parsed` value to `Operation<T>` and exposes its Rust fragments and their local bindings separately.
- A `SuffixPlugin` parses the right operand after its keyword and rewrites it together with the preceding expression. Suffixes bind like Rust method calls and chain left to right. Group compound left operands or expressions ending in a brace with parentheses, for example `(a + b) clamp (0, 10)`. Each plugin defines its right-hand syntax. Use a delimited group for compound right operands. The rewrite runs before capture analysis, so enclosing plugins see the resulting Rust expression. Use `ParseContext::append_call_argument` if a suffix should append an argument to a Rust or DSL call.
- An `ExprTransformPlugin` sees the AST left by earlier transforms in graph order and can change it before its children are lowered. Use `after_children` to rewrite the lowered expression. When several plugins need to edit a node and then wrap the result, use `decorate`. All edits run in graph order before the wrappers are added.
- Use `CompileContext` to inspect lexical captures and compile child expressions or blocks into `Plan` values. Capture analysis reports bindings, explicit writes and syntax it cannot inspect. The plugin decides which facts prevent its transformation.
- Keep dialect configuration in `Engine::config_mut` and expansion-local data in `CompileContext::set_state`. Use typed operation annotations for facts other plugins need. A plugin installer supplies the Rust paths for its own support macros.
- Use `Predicate::test` and `choice_plan` when expansion depends on metadata resolved by a macro at the call site. To evaluate the predicate in a plugin emitter, pass `Predicate::prepare` to the protocol's `test!`. A probe calls its continuation in the same lexical scope so the renderer can combine answers from sibling queries.

An engine accepts the expansion protocol path at construction. `Engine::render` uses that path for the final plan. Lowering nested fragments reports their diagnostics within their own result.

The context extension supplies `#Key`, contextual signatures and `call path(...)`. The argument suffix extension supplies trailing `with` clauses.

[Independent dialect fixture](tests/fixtures/routes) · [Expansion protocol](../protocol/README.md) · [Context extension](../context/README.md)
