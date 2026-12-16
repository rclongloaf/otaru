# Otaru

[English](#user-content-readme-en) · [Русский](#user-content-readme-ru)

<details name="otaru-readme-language" lang="en" open>
<summary>English</summary>

<a id="readme-en"></a>

Otaru simplifies declaring and passing function parameters through context and provides a customizable engine for building DSLs in Rust.

```rust
#[context(Scale)]
fn scaled(value: u32) -> u32 {
    value * val!(Scale)
}

let result = custom_dsl!(context { Scale: 2 }, {
    call(Scale) scaled(3)
});
assert_eq!(result, 6);
```

The function declares that it needs a `u32` context value named `Scale` and reads it with `val!`. In this example, `call` is part of `custom_dsl!` and supplies `Scale: 2` from the block. [Runnable example](examples/src/bin/context.rs) · [Set up `custom_dsl!`](#use-typed-context-in-a-dsl)

[Context](#context) · [DSL plugins](#dsl-plugins) · [Crates](#crates)

The examples require Rust 1.95 or newer.

<a id="typed-context-in-rust"></a>

## Context

A context is a set of typed values available within a function or block. Otaru provides tools for declaring and passing ordered sets of function arguments.

### Declare and import context keys

Create two separate crates, `app-keys` and `app-macros`. You can choose your own names.

The two crates let Cargo build everything in dependency order. When Rust expands `#[context]`, the attribute needs to know which parameters to add to the function. It gets that information by calling the key's macro from `app-macros`. That macro needs the compiled key type from `app-keys`, so Cargo builds `app-keys` first, then `app-macros`, followed by the crate that uses the keys.

`app` is the crate that uses the key.

#### Key type

Add the dependency to `app-keys/Cargo.toml`.

```toml
[dependencies]
otaru-context = "0.7"
```

Declare the first key in `app-keys`. Its binding determines how functions receive its value.

- `Owned<T>` passes a value of type `T`.
- `Shared<T>` passes a shared reference `&T`.
- `Mutable<T>` passes a mutable reference `&mut T`.

```rust
use otaru_context::{Owned, context_key};

#[context_key(Owned<u32>)]
pub enum Scale {}
```

#### Companion macro

Set up the proc-macro crate and its dependencies in `app-macros/Cargo.toml`. The `key-macros` feature provides `declare_context_key!`.

```toml
[lib]
proc-macro = true

[dependencies]
app-keys = { path = "../app-keys" }
otaru-context = { version = "0.7", default-features = false, features = ["key-macros"] }
```

At the root of `app-macros/src/lib.rs`, declare the companion macro. It has the same name as its key type, so `Scale` gets a macro called `Scale!`.

```rust
use app_keys::Scale;
use otaru_context::declare_context_key;

declare_context_key!(Scale);
```

<a id="import-a-key-and-its-companion-together"></a>

#### Import the type and the companion

Add the dependencies to the `Cargo.toml` of the crate where you'll use the key.

```toml
[dependencies]
app-keys = { path = "../app-keys" }
app-macros = { path = "../app-macros" }
otaru-context = "0.7"
```

In `app/src/main.rs`, define a `keys` module that re-exports the type and its companion. The same `use crate::keys::Scale;` brings both names into scope in any module in `app`.

```rust
mod keys {
    pub use app_keys::Scale;
    pub use app_macros::Scale;
}
```

<a id="read-a-context-value"></a>

### Make your first contextual call

In `app/src/main.rs`, add the imports, the function, and its call after the `keys` module. `with_context!` sets `Scale` to `2` for the block, and `val!(Scale)` reads that value in the function.

```rust
use crate::keys::Scale;
use otaru_context::{call, context, val, with_context};

#[context(Scale)]
fn scaled(value: u32) -> u32 {
    value * val!(Scale)
}

fn main() {
    let result = with_context! {
        new { Scale: 2 } {
            call!(Scale, scaled(3))
        }
    };
    assert_eq!(result, 6);
}
```

`#[context(Scale)]` adds a regular `u32` parameter at the end of `scaled`'s parameter list. `call!(Scale, scaled(3))` passes the current value of `Scale` as that argument, so the call in the example is equivalent to `scaled(3, 2)`. If a required key is missing, the call fails at compile time. [Context examples](crates/context/README.md)

### Combine schemas

A schema is the list of keys a function requests. Give a reusable set a name with `context_set!` and combine sets and keys with `+`.

Add `Locale` (`Shared<str>`) and `Offset` (`Owned<u32>`) the same way as `Scale`.

```rust
use crate::keys::{Locale, Offset, Scale};
use otaru_context::{call, context, val, context_set, with_context};

context_set!(Screen = Scale + Locale);

#[context(Screen + Offset)]
fn caption(value: u32) -> String {
    let adjusted = value * val!(Scale) + val!(Offset);
    format!("{}: {adjusted}", val!(Locale))
}

fn main() {
    let result = with_context! {
        new { Scale: 2, Locale: "en", Offset: 1 } { call!(Screen + Offset, caption(3)) }
    };
    assert_eq!(result, "en: 7");
}
```

A key that appears more than once in a schema adds a single parameter. Parameters follow the order in which the keys first appear. [Reusable and exported sets](crates/context/tests/fixtures/standalone/tests/public_sets.rs)

### Create and override a context

`with_context!` has two modes.

- `new` starts a context with the listed keys. Use it where no context has been set up yet.
- `merge` adds keys to the current context or temporarily overrides their values. Use it in a `with_context!` block or a function with `#[context]`, where a context is already available.

Try this in `main` from the first example.

```rust
let values = with_context! {
    new { Scale: 2 } {
        let before = call!(Scale, scaled(3));
        let inside = with_context! {
            merge { Scale: 4 } { call!(Scale, scaled(3)) }
        };
        (before, inside, call!(Scale, scaled(3)))
    }
};
assert_eq!(values, (6, 12, 6));
```

After the `merge` block, `Scale` is `2` again. Other keys keep their values inside the block. Each key can be set once in a binding list, even when it is available under several names. [Scoped bindings](crates/context/README.md#set-context-in-ordinary-rust)

### Context in closures

#### Pass context to a closure parameter

Write the closure’s parameter type with `ctx_args!` and create the closure with `ctx!`. `call!(Scale, body(3))` supplies the active `Scale` as an extra argument. Open a context around the call with `with_context!`, or put `#[context(Scale)]` on the function if it receives the binding from its caller. [Context for closure parameters](crates/context/README.md#pass-context-to-a-callback)

```rust
use crate::keys::Scale;
use otaru_context::{call, ctx, ctx_args, val, with_context};

fn run(body: ctx_args!(Scale, impl FnOnce(u32) -> u32)) -> u32 {
    with_context! { new { Scale: 2 } { call!(Scale, body(3)) } }
}

fn main() {
    let body = ctx!(Scale, |value| { value * val!(Scale) });
    assert_eq!(run(body), 6);
}
```

#### Pass context to a closure stored in a struct

Use `ctx_args!` in the field type. At `call!(Scale, (job.body)(3))`, the closure receives `3` as `value` and reads the active `Scale` through `val!(Scale)`. The function pointer in this example holds a closure without captures. [Closure field API](crates/context/README.md#pass-context-to-a-callback-field)

```rust
use crate::keys::Scale;
use otaru_context::{call, ctx, ctx_args, val, with_context};

struct Job {
    body: ctx_args!(Scale, fn(u32) -> u32),
}

fn main() {
    let job = Job { body: ctx!(Scale, |value| { value * val!(Scale) }) };
    let result = with_context! {
        new { Scale: 2 } { call!(Scale, (job.body)(3)) }
    };
    assert_eq!(result, 6);
}
```

If the struct stores the closure as a type parameter `F`, declare a named bound with `ctx_trait!(trait Body = Scale, FnOnce(u32) -> u32)` and use `F: Body`. For an async closure parameter, use `ctx_args!(Scale, impl AsyncFnOnce(u32) -> u32)`, create the closure with `ctx!(Scale, async move |value| { … })`, and call it with `call!(Scale, body(3)).await`.

### Context lifetimes

When a function takes several references and returns one from the context, use `lifetimes(Key)` to name that key’s lifetime. Here `lifetimes(Locale)` adds `'locale` to the signature. The returned region borrows from `Locale` and stays valid after `prefix` goes out of scope.

```rust
use crate::keys::Locale;
use otaru_context::{call, context, val, with_context};

#[context(Locale, lifetimes(Locale))]
fn locale_region(prefix: &str) -> Option<&'locale str> {
    val!(Locale).strip_prefix(prefix)
}

fn main() {
    let locale = String::from("en-US");
    let region = with_context! {
        new { Locale: locale.as_str() } {
            let prefix = String::from("en-");
            call!(Locale, locale_region(&prefix))
        }
    };
    assert_eq!(region, Some("US"));
}
```

Use `lifetimes(Locale = 'a)` to reuse a lifetime already declared in the signature. The option works for `Shared` and `Mutable` keys, including keys within a set. Use the same option in `ctx_args!` and `ctx_trait!` when a closure returns a context reference. [Context borrow examples](crates/context/README.md#return-a-context-borrow)

<a id="share-context-with-another-macro"></a>

### Context in other macros

`with_current_context!` passes the active bindings as `context [...]` to the macro named in `then`. Use `tail` to forward additional tokens. This example checks whether the list of bindings is empty. [How to inherit context in a macro](crates/context/README.md#inherit-context-in-a-block-macro)

```rust
use crate::keys::Scale;
use otaru_context::{with_context, with_current_context};

macro_rules! has_context_values {
    () => {
        with_current_context! { then [has_context_values] tail {} }
    };
    (context []) => { false };
    (context [$($binding:tt)+]) => { true };
}

fn main() {
    assert!(with_context! {
        new { Scale: 2 } { has_context_values!() }
    });
}
```

<a id="dsl-plugins-in-rust-blocks"></a>

## DSL plugins

<a id="quick-start"></a>
<a id="getting-started"></a>

### Your first plugin

Build `custom_dsl!`, a macro that understands `seconds 2 + seconds 3` and returns a five-second `Duration`.

Create `app-macros` for the procedural macro and `app` to call it. In `app-macros/Cargo.toml`, enable procedural macros and add the engine and parser.

```toml
[lib]
proc-macro = true

[dependencies]
otaru = { version = "0.7", default-features = false, features = ["compiler"] }
syn = { version = "3", features = ["full"] }
```

In `app/Cargo.toml`, add the macro crate and the expansion protocol.

```toml
[dependencies]
app-macros = { path = "../app-macros" }
otaru-protocol = "0.7"
```

<a id="create-the-macro-crate"></a>
<a id="add-your-own-plugin"></a>

Define the `Seconds` plugin and the `custom_dsl` function in `app-macros/src/lib.rs`. The `#[proc_macro]` attribute exports the function as the `custom_dsl!` macro.

```rust
use otaru::prelude::{CompileContext, Engine, Operation, ParseContext, PrefixPlugin, finish};
use proc_macro::TokenStream;
use syn::{Expr, LitInt, Result, parse::ParseStream, parse_quote};

struct Seconds;

impl PrefixPlugin for Seconds {
    type Parsed = LitInt;

    fn keyword(&self) -> &'static str {
        "seconds"
    }

    fn parse(
        &self,
        input: ParseStream<'_>,
        _: &ParseContext<'_>,
    ) -> Result<Option<Operation<LitInt>>> {
        Ok(Some(Operation::new(input.parse()?)))
    }

    fn lower(&self, literal: LitInt, _: &mut CompileContext<'_>) -> Result<Expr> {
        let seconds = literal.base10_parse::<u64>()?;
        Ok(parse_quote!(::core::time::Duration::from_secs(#seconds)))
    }
}

#[proc_macro]
pub fn custom_dsl(input: TokenStream) -> TokenStream {
    finish((|| {
        let mut engine = Engine::new(parse_quote!(::otaru_protocol));
        engine.register_prefix(Seconds)?;
        let block = engine.parse_block(input.into())?;
        let plan = engine.plan_block(block, Vec::new())?;
        Ok(engine.render(&plan))
    })())
    .into()
}
```

<a id="create-the-calling-crate"></a>

#### Call the macro

Add the macro call to `app/src/main.rs`.

```rust
use app_macros::custom_dsl;

fn main() {
    let delay = custom_dsl! { seconds 2 + seconds 3 };
    assert_eq!(delay.as_secs(), 5);
}
```

The plugin supplies each `Duration` and Rust evaluates the addition. [Example macro crate](examples/macros/src/lib.rs) · [Caller](examples/src/bin/seconds.rs)

#### How the macro uses Otaru

`Engine` holds the DSL settings and registered plugins. `custom_dsl!` creates an engine when it expands. `Engine::new(parse_quote!(::otaru_protocol))` tells it where to find the expansion protocol in the calling crate. The `otaru-protocol` crate provides the `render!` macro that expands a plan at the call site.

`register_prefix(Seconds)` registers the plugin under the word returned by `keyword()`. Its `parse` reads the number after `seconds`, and `lower` turns it into `Duration::from_secs(...)`. Return `Ok(None)` from `parse` to let another plugin try the same input.

In `custom_dsl! { seconds 2 + seconds 3 }`, the block is the code inside the braces.

1. `parse_block` parses input tokens as a block that can mix Rust syntax with extensions from registered plugins. In the example, it recognizes `seconds 2` and `seconds 3` as plugin operations and `+` as Rust addition.
2. `plan_block` applies the plugins to the parsed block and builds a plan describing the code to emit. Here it calls `Seconds::lower` for both operations, producing a plan with two `Duration::from_secs` calls and `+` between them.
3. `render` produces the tokens returned to the compiler. It wraps the plan in a call to the protocol's `render!` macro. In this example, `::otaru_protocol::render!` expands to the equivalent of the Rust expression below. [Engine guide](crates/engine/README.md) · [Expansion protocol](#expansion-protocol)

```rust,ignore
::core::time::Duration::from_secs(2) + ::core::time::Duration::from_secs(3)
```

The following examples extend the same `custom_dsl!` macro. Add each registration before `parse_block`.

<a id="append-arguments-after-a-call"></a>

### Suffix plugin

Add `value clamp (0, 10)` to constrain a value to the given range. The syntax expands to `value.clamp(0, 10)`. Implement `SuffixPlugin` for `Clamp` in `app-macros/src/lib.rs`.

```rust
use otaru::prelude::SuffixPlugin;
use syn::{Token, punctuated::Punctuated};

struct Clamp;

impl SuffixPlugin for Clamp {
    type Parsed = Punctuated<Expr, Token![,]>;

    fn keyword(&self) -> &'static str {
        "clamp"
    }

    fn parse(&self, input: ParseStream<'_>, cx: &ParseContext<'_>) -> Result<Option<Self::Parsed>> {
        let bounds = cx.call_arguments(input)?;
        if bounds.len() != 2 {
            return Err(input.error("clamp expects two bounds"));
        }
        Ok(Some(bounds))
    }

    fn lower(&self, left: Expr, bounds: Self::Parsed, _: &ParseContext<'_>) -> Result<Expr> {
        Ok(parse_quote!((#left).clamp(#bounds)))
    }
}
```

`parse` reads the two bounds as parenthesized arguments. `lower` turns the left operand and the bounds into a Rust method call.

Register `Clamp` in `custom_dsl!`.

```rust
engine.register_suffix(Clamp)?;
```

Try the suffix in `app/src/main.rs`.

```rust
use app_macros::custom_dsl;

fn main() {
    let value = 8_i32;
    let clamp_operand = custom_dsl! { 7 + value clamp (0, 10) };
    let clamp_sum = custom_dsl! { (7 + value) clamp (0, 10) };
    assert_eq!((clamp_operand, clamp_sum), (15, 10));
}
```

[Full source example](examples/src/bin/suffixes.rs)

<a id="rewrite-an-expression-and-set-plugin-order"></a>

### Expression transform plugin

Add `TraceIf` to `app-macros/src/lib.rs` to print a label before evaluating a Rust `if` expression. Its `accepts` selects `if` expressions, and `after_children` wraps them after the nested DSL has been lowered.

```rust
use otaru::prelude::{ExprTransformPlugin, TransformContext};

struct TraceIf(&'static str);

impl ExprTransformPlugin for TraceIf {
    fn name(&self) -> &'static str {
        self.0
    }

    fn accepts(&self, expr: &Expr, _: &CompileContext<'_>) -> bool {
        matches!(expr, Expr::If(_))
    }

    fn transform(&self, _: &mut Expr, cx: &mut TransformContext<'_, '_>) -> Result<()> {
        let label = self.0;
        cx.after_children(move |expr, _| {
            Ok(parse_quote!({
                ::std::eprintln!("{}", #label);
                #expr
            }))
        });
        Ok(())
    }
}
```

Register two instances of `TraceIf` in `custom_dsl!`. Both apply to the same `if`, so the engine needs an explicit order. `engine.before(inner, outer)` applies the `inner` wrapper first, then wraps its result with `outer`.

```rust
let outer = engine.register_transform(TraceIf("outer"));
let inner = engine.register_transform(TraceIf("inner"));
engine.before(inner, outer)?;
```

Replace the body of `main` in `app/src/main.rs`.

```rust
let delay = custom_dsl! { if true { seconds 2 } else { seconds 1 } };
assert_eq!(delay.as_secs(), 2);
```

When you run the app, `outer` prints first because its wrapper runs before the expression inside it. The engine rejects cyclic ordering rules. [Full source example](examples/src/bin/transforms.rs)

<a id="compile-a-nested-block-and-inspect-its-captures"></a>

### Nested blocks and captures

Add `Twice` to `app-macros/src/lib.rs` and register it with `engine.register_prefix(Twice)?;` in `custom_dsl!`. The plugin evaluates its block once and adds the result to itself.

<a id="from-a-nested-block-to-an-expression"></a>

```rust
use otaru::prelude::Fragment;
use syn::Block;

struct Twice;

impl PrefixPlugin for Twice {
    type Parsed = Block;

    fn keyword(&self) -> &'static str {
        "twice"
    }

    fn block_form(&self) -> bool {
        true
    }

    fn parse(
        &self,
        input: ParseStream<'_>,
        cx: &ParseContext<'_>,
    ) -> Result<Option<Operation<Block>>> {
        let body = cx.block(input)?;
        let fragment = Fragment::block(&body);
        Ok(Some(Operation::new(body).with_fragments([fragment])))
    }

    fn lower(&self, body: Block, cx: &mut CompileContext<'_>) -> Result<Expr> {
        let captures = cx.captures(&body).require_complete()?;
        eprintln!("twice captures {:?}", captures.bindings);

        let result = cx.fresh_ident("twice_value");
        let plan = cx.block_plan(body)?;
        let value = cx.embed(plan)?;
        Ok(parse_quote!({
            let #result = { #value };
            #result + #result
        }))
    }
}
```

Try this in `main`. The plugin reports that the first body captures `delay` and the second captures no locals.

```rust
let (from_outer, from_literal) = custom_dsl! {
    let delay = seconds 2;
    (twice { delay + seconds 1 }, twice { seconds 2 })
};
assert_eq!((from_outer.as_secs(), from_literal.as_secs()), (6, 4));
```

`cx.block(input)` parses nested DSL operations. The `Fragment` lets other plugins inspect the body.

`block_plan` processes the nested operations and returns a `Plan`. A plan can contain ready-made Rust code, macro calls that generate parts of it, and alternative fragments selected during macro expansion. A plugin can pass this plan to another macro so that it expands the block after setting up the required context bindings.

`embed` turns a plan into an expression that passes it to `render!` during macro expansion. `Twice` inserts that expression at `#value` in the generated code. [Full source example](examples/macros/src/plugins.rs)

#### Captures, settings, and operation metadata

- Use `cx.captures(&body)` to check reads and writes to locals already known to the engine. When using the engine directly, pass names from outside the invocation to `plan_block`. A context-aware plugin can also [resolve captures in its emitter](#capture-rust-locals-from-a-dsl-block).
- Store dialect settings with `engine.config_mut::<Settings>()` and expansion-local data with `cx.set_state(...)`. For example, a setting can switch capture reporting on and state can count the compiled `twice` blocks.
- Attach typed information to an operation with `Operation::annotate(...)` and inspect it in another plugin with `cx.parsed_operation(...)`. Use `engine.keyword_metadata()` to list keywords and their syntax positions for an editor. [Engine guide](crates/engine/README.md#write-a-plugin)

### Expansion protocol

#### What the renderer receives

The engine produces a token plan, and Rust expands the generated `render!` call in the caller. A plan can contain ready-made Rust, an emitter call for a plugin, or a decision that depends on a companion macro. Emitters receive `payload { … }` and can render child plans. Try calling the renderer directly inside your application's `main`.

```rust
let direct = ::otaru_protocol::render! { plan [raw { 2 + 3 }] };
assert_eq!(direct, 5);
```

#### Why the engine takes a path

The engine looks up the protocol in the calling crate. To give it a path through your own facade, add this module at the top level of `app/src/main.rs`.

```rust
mod dialect {
    pub use otaru_protocol as __protocol;
}
```

Use that path when configuring the engine for `custom_dsl!` so its calls in `app` use the facade.

```rust
let mut engine = Engine::new(parse_quote!(crate::dialect::__protocol));
```

#### Use a different `render!`

Add this wrapper at the top level of `app/src/main.rs`. It traces the outer `render!` call and re-exports the other protocol macros.

```rust
#[macro_export]
macro_rules! traced_render {
    (plan $plan:tt) => {{
        eprintln!("wrapper rendered a block");
        ::otaru_protocol::render! { plan $plan }
    }};
}

mod traced_protocol {
    pub use crate::traced_render as render;
    pub use otaru_protocol::*;
}
```

Use `crate::traced_protocol` as the path in `Engine::new` for `custom_dsl!`, then try this in `main`.

```rust
assert_eq!(app_macros::custom_dsl! { 2 + 3 }, 5);
```

Running the app prints `wrapper rendered a block`. [Full source example](examples/src/bin/protocol.rs)

<a id="choose-emitted-code-using-another-crates-metadata"></a>

#### Choose emitted code using metadata

A plugin can pass two plans and a condition to `choice_plan`. When the condition depends on information available at the DSL call site, Otaru defers the choice until `render!` expands there. In this example, the condition queries a companion macro for metadata, and the renderer expands the plan that matches the reply.

Add a `badge` operation to `custom_dsl!` to label new articles. First, declare two companion macros at the top level of `app/src/main.rs`. Each represents an article and reports whether it is new.

```rust
macro_rules! intro {
    (@dsl_metadata v1 is_new then [$($next:tt)+] state $state:tt) => {
        $($next)+! { state $state answer yes }
    };
}

macro_rules! guide {
    (@dsl_metadata v1 is_new then [$($next:tt)+] state $state:tt) => {
        $($next)+! { state $state answer no }
    };
}
```

- `@dsl_metadata v1 is_new` is a version 1 metadata request about whether the article is new.
- `then` gives the path to the macro that receives `answer yes` or `answer no`.
- `state` carries the data needed to continue the query, such as where to send the final result. The companion forwards it unchanged.

Add `quote` to `app-macros/Cargo.toml`.

```toml
[dependencies]
quote = "1"
```

Add the prefix plugin to `app-macros/src/lib.rs`.

```rust
use otaru::prelude::{Plan, Predicate};
use quote::quote;

struct Badge;

impl PrefixPlugin for Badge {
    type Parsed = syn::Path;

    fn keyword(&self) -> &'static str {
        "badge"
    }

    fn parse(
        &self,
        input: ParseStream<'_>,
        _: &ParseContext<'_>,
    ) -> Result<Option<Operation<Self::Parsed>>> {
        let target = input.call(syn::Path::parse_mod_style)?;
        Ok(Some(Operation::new(target)))
    }

    fn lower(&self, target: Self::Parsed, cx: &mut CompileContext<'_>) -> Result<Expr> {
        let is_new = Predicate::test(parse_quote!(crate::is_new), quote!(target [#target]));
        let new_badge = Plan::raw(quote!("NEW"));
        let no_badge = Plan::raw(quote!(""));
        cx.embed(cx.choice_plan(is_new, new_badge, no_badge))
    }
}
```

Register it with `engine.register_prefix(Badge)?;` in `custom_dsl!`. Then define the query macro `is_new!` at the top level of `app/src/main.rs`.

```rust
#[macro_export]
macro_rules! is_new {
    (payload { target $target:tt } then $next:tt state $state:tt) => {
        ::otaru_protocol::query! {
            target $target topic is_new then [$crate::is_new]
            state { then $next state $state }
        }
    };
    (state { then [$($next:tt)+] state $state:tt } answer $answer:ident) => {
        $($next)+! { result $answer state $state }
    };
}
```

`is_new!` asks the companion named in the `badge` operation for its `is_new` metadata and passes the reply to Otaru as `result yes` or `result no`.

Try both forms in `main`. `badge intro` expands to `"NEW"` because `intro!` answers `yes`. `badge guide` expands to `""` because `guide!` answers `no`.

```rust
let badges = app_macros::custom_dsl! { (badge intro, badge guide) };
assert_eq!(badges, ("NEW", ""));
```

[Expansion protocol](crates/protocol/README.md) · [Cross-crate metadata example](crates/engine/tests/fixtures/routes)

### Ready-to-use plugins

Otaru includes an argument suffix and a set of plugins for working with typed context in a DSL.

#### Append an argument with `with`

The `with` suffix adds a value or closure as the preceding call’s last argument. To add it to [the first macro example](#your-first-plugin), import `otaru::prelude::closure` in `app-macros/src/lib.rs` and install the plugin before `parse_block`.

```rust
closure::install(&mut engine)?;
```

In `app/src/main.rs`, the two `with` clauses supply the second and third arguments to `total_delay`.

```rust
use app_macros::custom_dsl;
use std::time::Duration;

fn total_delay(initial: Duration, retry: Duration, cleanup: Duration) -> Duration {
    initial + retry + cleanup
}

fn main() {
    let delay = custom_dsl! {
        total_delay(seconds 2) with (seconds 1 + seconds 1) with {
            let grace_period = seconds 1;
            grace_period * 2
        }
    };
    assert_eq!(delay.as_secs(), 6);
}
```

[Full source example](examples/src/bin/suffixes.rs)

<a id="use-context"></a>
<a id="use-typed-context-in-a-dsl"></a>

#### Read, override, and pass context

Reuse the key and companion from the context setup. Add the DSL runtime to `app` so it can resolve the macros emitted by `custom_dsl!`. [Declare a context key](#declare-and-import-context-keys)

```toml
[dependencies]
otaru-context-dsl = { version = "0.7", features = ["support"] }
```

Install the context plugins in `app-macros/src/lib.rs`. `install` registers `#Key` to read a value, `with_context` to override bindings inside a block, and `call` to pass active values to a function.

Define `custom_dsl!` with `#[proc_macro]` and pass its input to `expand_block`. A `context { … }` header opens a context. A block without a header inherits the scope published by `#[context]`.

```rust
use otaru::prelude::{Engine, context_dsl, finish};
use proc_macro::TokenStream;
use syn::parse_quote;

fn context_engine() -> syn::Result<Engine> {
    let mut engine = Engine::new(parse_quote!(::otaru_protocol));
    context_dsl::compiler::install(&mut engine, parse_quote!(::otaru_context_dsl))?;
    Ok(engine)
}

#[proc_macro]
pub fn custom_dsl(input: TokenStream) -> TokenStream {
    finish(context_engine().and_then(|engine| {
        context_dsl::frontend::expand_block(&engine, input.into())
    }))
    .into()
}
```

`context_dsl::declare_context_block_macro!(context_engine, custom_dsl)` generates the same definition. You can [re-export the macro through a facade](crates/context-dsl/README.md#publish-the-block-macro-through-a-facade).

Try a temporary override in `app/src/main.rs`.

```rust
use app_keys::Scale;
use app_macros::{Scale, custom_dsl};
use otaru_context::context;

#[context(Scale)]
fn scaled(value: u32) -> u32 {
    custom_dsl! { value * #Scale }
}

fn main() {
    let values = custom_dsl!(context { Scale: 2 }, {
        let original = call(Scale) scaled(3);
        let overridden = with_context { Scale: 4 } { call(Scale) scaled(3) };
        (original, overridden, call(Scale) scaled(3))
    });
    assert_eq!(values, (6, 12, 6));
}
```

The `context { … }` header opens the first context. After the `with_context` block, `Scale` is back to its original value. [DSL context guide](crates/context-dsl/README.md) · [Full source example](examples/src/bin/context.rs)

In `call(Scale) factory().run(3)`, `run` receives `Scale`. Use `(call(Scale) factory()).run(3)` when `factory` needs the context. Trailing `.await` and `?` operate on the selected call’s result.

#### Give a closure its own context

Add this function to `app/src/main.rs`. `ctx_args!` adds `Scale` to the parameter type. The DSL header opens a context, and `call(Scale) body()` passes the active value to the closure.

```rust
use otaru_context::ctx_args;

fn run(body: ctx_args!(Scale, impl FnOnce() -> u32)) -> u32 {
    custom_dsl!(context { Scale: 8 }, { call(Scale) body() })
}
```

In `main`, give the closure an explicit schema with `ctx(Scale)`. It reads the value supplied by `run` when `run` calls it. Use `call` on a function when that function itself needs context arguments. The `locals []` header declares that this DSL block needs no names from the caller.

```rust
assert_eq!(custom_dsl!(locals [], { run(ctx(Scale) || { #Scale }) }), 8);
```

An async closure uses `ctx(Scale) async move |value| { … }` and an `AsyncFn` family bound in its parameter type.

#### Capture Rust locals from a DSL block

Inside `#[context]`, a block without a header inherits the names of visible parameters and preceding `let` bindings. For example, a plugin analyzing `value` in `scaled` can build a `local_capture_plan` and resolve it with `capture_locals!` in its emitter. The engine compiles the DSL once and the emitter resolves the captures in the generated Rust.

In an ordinary Rust scope, use `locals [name, …]` to publish names and inherit any active typed bindings, or `context { … }, [name, …]` to publish names and open a context. [Example with `with_context!`](crates/context-dsl/README.md#capture-rust-locals)

#### Describe context effects in a plugin

When your plugin reads context itself, attach `ContextEffects::new().reads::<Scale>()` to the operation with `Operation::annotate`. If the plugin provides a new `Locale` for a block, register it as `Fragment::block(&body).rebinds::<Locale>()` with `ContextFragmentExt` in scope. Wrap that block in `with_context!` when emitting it. If the compiler plugin names a key as a Rust type, export that key from a library used by the plugin and the application.

Use `capture_plan` to find which bindings a plugin needs to save for deferred execution. A key implements `ContextSnapshot` when it can be saved and restored. [Context effects API](crates/context-dsl/src/compiler.rs) · [Snapshot trait](crates/context/src/lib.rs)

## Crates

| Crate | Use |
| --- | --- |
| `otaru` | Facade with the compiler API in `otaru::prelude` |
| [`otaru-context`](crates/context/README.md) | Typed contexts for ordinary Rust and independent macros |
| [`otaru-context-macros`](crates/context-macros/src/lib.rs) | Proc macros that implement the shared context attribute and bindings |
| [`otaru-context-dsl`](crates/context-dsl/README.md) | Context syntax, contextual calls, and capture analysis for DSLs |
| [`otaru-engine`](crates/engine/README.md) | Plugin registration, parsing, and plan generation |
| [`otaru-closure`](crates/closure/src/lib.rs) | The trailing `with` clause |
| [`otaru-protocol`](crates/protocol/README.md) | Rendering plans and querying companion metadata |

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE).

</details>

<details name="otaru-readme-language" lang="ru">
<summary>Русский</summary>

<a id="readme-ru"></a>

Otaru упрощает объявление и передачу параметров функций через контекст, а также предоставляет настраиваемый движок для создания DSL в Rust.

```rust
#[context(Scale)]
fn scaled(value: u32) -> u32 {
    value * val!(Scale)
}

let result = custom_dsl!(context { Scale: 2 }, {
    call(Scale) scaled(3)
});
assert_eq!(result, 6);
```

Функция объявляет, что ей нужен ключ `Scale` со значением типа `u32`, и читает его через `val!`. Команда `call` внутри `custom_dsl!` сама передаёт функции значение `Scale: 2` из блока. [Запускаемый пример](examples/src/bin/context.rs) · [Настройка `custom_dsl!`](#используйте-типизированный-контекст-в-dsl)

[Контекст](#контекст) · [DSL-плагины](#dsl-плагины) · [Крейты](#крейты)

Для запуска примеров нужен Rust 1.95 или новее.

<a id="контекст-в-обычном-rust"></a>

## Контекст

Контекст — это набор типизированных значений, доступных внутри функции или блока. Otaru предоставляет инструменты, которые упрощают объявление и передачу упорядоченных наборов аргументов функций.

### Объявление и импорт ключей контекста

Создайте два отдельных крейта `app-keys` и `app-macros`. Это названия для примера, вы можете выбрать свои.

Два отдельных крейта нужны из-за порядка сборки. При раскрытии `#[context]` нужно определить, какие параметры добавить в функцию. Для этого атрибут вызывает макрос ключа из крейта `app-macros`. Этому макросу нужен уже скомпилированный тип ключа из `app-keys`, поэтому Cargo сначала собирает `app-keys`, затем `app-macros` и только после них крейт, где используются ключи.

`app` — крейт, в котором будет использоваться ключ.

#### Тип ключа

Добавьте зависимость в `app-keys/Cargo.toml`.

```toml
[dependencies]
otaru-context = "0.7"
```

Объявите первый ключ в `app-keys`. Тип привязки определяет, в каком виде функция получит значение ключа.

- `Owned<T>` передаёт значение типа `T`.
- `Shared<T>` передаёт общую ссылку `&T`.
- `Mutable<T>` передаёт изменяемую ссылку `&mut T`.

```rust
use otaru_context::{Owned, context_key};

#[context_key(Owned<u32>)]
pub enum Scale {}
```

#### Макрос-компаньон

Укажите настройки крейта процедурных макросов и его зависимости в `app-macros/Cargo.toml`. Фича `key-macros` подключает `declare_context_key!`.

```toml
[lib]
proc-macro = true

[dependencies]
app-keys = { path = "../app-keys" }
otaru-context = { version = "0.7", default-features = false, features = ["key-macros"] }
```

В корне `app-macros/src/lib.rs` объявите макрос-компаньон. Он называется так же, как тип ключа. В этом примере для `Scale` создаётся `Scale!`.

```rust
use app_keys::Scale;
use otaru_context::declare_context_key;

declare_context_key!(Scale);
```

<a id="импортируйте-ключ-и-компаньон-вместе"></a>

#### Импорт типа и компаньона

Добавьте зависимости в `Cargo.toml` крейта, в котором будете использовать ключ.

```toml
[dependencies]
app-keys = { path = "../app-keys" }
app-macros = { path = "../app-macros" }
otaru-context = "0.7"
```

В `app/src/main.rs` создайте модуль `keys` и переэкспортируйте в нём тип и компаньон. В любом модуле `app` строка `use crate::keys::Scale;` импортирует оба имени.

```rust
mod keys {
    pub use app_keys::Scale;
    pub use app_macros::Scale;
}
```

<a id="прочитайте-значение-из-контекста"></a>

### Первый вызов с контекстом

В `app/src/main.rs` после модуля `keys` добавьте импорты, функцию и её вызов. `with_context!` задаёт значение `Scale: 2` для блока, а `val!(Scale)` читает это значение внутри функции.

```rust
use crate::keys::Scale;
use otaru_context::{call, context, val, with_context};

#[context(Scale)]
fn scaled(value: u32) -> u32 {
    value * val!(Scale)
}

fn main() {
    let result = with_context! {
        new { Scale: 2 } {
            call!(Scale, scaled(3))
        }
    };
    assert_eq!(result, 6);
}
```

`#[context(Scale)]` добавляет обычный параметр типа `u32` в конец списка параметров `scaled`. `call!(Scale, scaled(3))` передаёт текущий `Scale` в этот параметр, поэтому в примере вызов эквивалентен `scaled(3, 2)`. Если нужного ключа нет, компилятор отклонит вызов. [Примеры контекста](crates/context/README.md)

### Соберите схему из ключей и наборов

Схема — список ключей, которые нужны функции. `context_set!` даёт набору ключей имя, а `+` объединяет наборы и отдельные ключи.

Добавьте ключи `Locale` (`Shared<str>`) и `Offset` (`Owned<u32>`) по примеру `Scale`.

```rust
use crate::keys::{Locale, Offset, Scale};
use otaru_context::{call, context, val, context_set, with_context};

context_set!(Screen = Scale + Locale);

#[context(Screen + Offset)]
fn caption(value: u32) -> String {
    let adjusted = value * val!(Scale) + val!(Offset);
    format!("{}: {adjusted}", val!(Locale))
}

fn main() {
    let result = with_context! {
        new { Scale: 2, Locale: "en", Offset: 1 } { call!(Screen + Offset, caption(3)) }
    };
    assert_eq!(result, "en: 7");
}
```

Если ключ встречается в схеме несколько раз, Otaru добавляет для него один параметр. Порядок параметров определяется первым появлением каждого ключа. [Переиспользуемые и публичные наборы](crates/context/tests/fixtures/standalone/tests/public_sets.rs)

### Создайте контекст и переопределите привязку

У `with_context!` два режима.

- `new` создаёт контекст с перечисленными ключами. Используйте этот режим там, где контекст ещё не задан.
- `merge` добавляет ключи к текущему контексту или временно переопределяет их значения. Этот режим подходит для тела блока `with_context!` или функции с `#[context]`, где контекст уже доступен.

Попробуйте этот фрагмент в `main` из первого примера.

```rust
let values = with_context! {
    new { Scale: 2 } {
        let before = call!(Scale, scaled(3));
        let inside = with_context! {
            merge { Scale: 4 } { call!(Scale, scaled(3)) }
        };
        (before, inside, call!(Scale, scaled(3)))
    }
};
assert_eq!(values, (6, 12, 6));
```

После выхода из `merge` значение `Scale` снова равно `2`. Остальные ключи внутри блока сохраняют свои значения. В одном списке привязок каждый ключ можно задать один раз, даже если у него несколько имён. [Контекст внутри блока](crates/context/README.md#set-context-in-ordinary-rust)

### Контекст в лямбдах

#### Передайте контекст лямбде

Опишите тип параметра через `ctx_args!`, а саму лямбду создайте через `ctx!`. Вызов `call!(Scale, body(3))` передаст активное значение `Scale` дополнительным аргументом. Откройте контекст вокруг вызова через `with_context!` или поставьте `#[context(Scale)]` на функцию, если она получает привязку от вызывающего кода. [Контекст в параметрах](crates/context/README.md#pass-context-to-a-callback)

```rust
use crate::keys::Scale;
use otaru_context::{call, ctx, ctx_args, val, with_context};

fn run(body: ctx_args!(Scale, impl FnOnce(u32) -> u32)) -> u32 {
    with_context! { new { Scale: 2 } { call!(Scale, body(3)) } }
}

fn main() {
    let body = ctx!(Scale, |value| { value * val!(Scale) });
    assert_eq!(run(body), 6);
}
```

#### Передайте контекст лямбде в поле структуры

Укажите тип поля через `ctx_args!`. В вызове `call!(Scale, (job.body)(3))` лямбда получает `3` как `value` и читает активный `Scale` через `val!(Scale)`. Указатель на функцию в этом примере хранит лямбду без захватов. [Контекст в полях](crates/context/README.md#pass-context-to-a-callback-field)

```rust
use crate::keys::Scale;
use otaru_context::{call, ctx, ctx_args, val, with_context};

struct Job {
    body: ctx_args!(Scale, fn(u32) -> u32),
}

fn main() {
    let job = Job { body: ctx!(Scale, |value| { value * val!(Scale) }) };
    let result = with_context! {
        new { Scale: 2 } { call!(Scale, (job.body)(3)) }
    };
    assert_eq!(result, 6);
}
```

Если структура хранит лямбду как параметр типа `F`, объявите именованное ограничение через `ctx_trait!(trait Body = Scale, FnOnce(u32) -> u32)` и укажите `F: Body`. Для асинхронной лямбды задайте тип параметра через `ctx_args!(Scale, impl AsyncFnOnce(u32) -> u32)`, создайте лямбду через `ctx!(Scale, async move |value| { … })` и вызовите её через `call!(Scale, body(3)).await`.

### Лайфтаймы контекста

Если функция принимает несколько ссылок и возвращает ссылку из контекста, задайте имя её лайфтайма через `lifetimes(Key)`. Здесь `lifetimes(Locale)` добавляет `'locale` в сигнатуру. Результат заимствуется из `Locale` и остаётся доступен после выхода `prefix` из области видимости.

```rust
use crate::keys::Locale;
use otaru_context::{call, context, val, with_context};

#[context(Locale, lifetimes(Locale))]
fn locale_region(prefix: &str) -> Option<&'locale str> {
    val!(Locale).strip_prefix(prefix)
}

fn main() {
    let locale = String::from("en-US");
    let region = with_context! {
        new { Locale: locale.as_str() } {
            let prefix = String::from("en-");
            call!(Locale, locale_region(&prefix))
        }
    };
    assert_eq!(region, Some("US"));
}
```

Чтобы использовать уже объявленный в сигнатуре лайфтайм, напишите `lifetimes(Locale = 'a)`. Опция работает с ключами `Shared` и `Mutable`, в том числе внутри наборов. Если ссылку из контекста возвращает лямбда, эту же опцию можно указать в `ctx_args!` или `ctx_trait!`. [Примеры заимствования из контекста](crates/context/README.md#return-a-context-borrow)

<a id="передайте-контекст-другому-макросу"></a>

### Контекст в других макросах

`with_current_context!` передаёт текущие привязки в виде `context [...]` макросу, указанному в `then`. Через `tail` можно передать дополнительные токены. В этом примере макрос проверяет, есть ли привязки в списке. [Как наследовать контекст в макросе](crates/context/README.md#inherit-context-in-a-block-macro)

```rust
use crate::keys::Scale;
use otaru_context::{with_context, with_current_context};

macro_rules! has_context_values {
    () => {
        with_current_context! { then [has_context_values] tail {} }
    };
    (context []) => { false };
    (context [$($binding:tt)+]) => { true };
}

fn main() {
    assert!(with_context! {
        new { Scale: 2 } { has_context_values!() }
    });
}
```

<a id="dsl-плагины-в-блоках-rust"></a>

## DSL-плагины

<a id="быстрый-старт"></a>
<a id="как-начать"></a>
<a id="первые-шаги"></a>

### Первый плагин

Создадим макрос `custom_dsl!`, который понимает выражение `seconds 2 + seconds 3` и возвращает `Duration` в пять секунд.

Создайте `app-macros` для процедурного макроса и `app` для его вызова. В `app-macros/Cargo.toml` включите процедурные макросы и добавьте движок и парсер.

```toml
[lib]
proc-macro = true

[dependencies]
otaru = { version = "0.7", default-features = false, features = ["compiler"] }
syn = { version = "3", features = ["full"] }
```

В `app/Cargo.toml` подключите крейт макроса и протокол раскрытия.

```toml
[dependencies]
app-macros = { path = "../app-macros" }
otaru-protocol = "0.7"
```

<a id="создайте-крейт-макроса"></a>
<a id="как-добавить-свой-плагин"></a>

Объявите плагин `Seconds` и функцию `custom_dsl` в `app-macros/src/lib.rs`. Атрибут `#[proc_macro]` экспортирует функцию как макрос `custom_dsl!`.

```rust
use otaru::prelude::{CompileContext, Engine, Operation, ParseContext, PrefixPlugin, finish};
use proc_macro::TokenStream;
use syn::{Expr, LitInt, Result, parse::ParseStream, parse_quote};

struct Seconds;

impl PrefixPlugin for Seconds {
    type Parsed = LitInt;

    fn keyword(&self) -> &'static str {
        "seconds"
    }

    fn parse(
        &self,
        input: ParseStream<'_>,
        _: &ParseContext<'_>,
    ) -> Result<Option<Operation<LitInt>>> {
        Ok(Some(Operation::new(input.parse()?)))
    }

    fn lower(&self, literal: LitInt, _: &mut CompileContext<'_>) -> Result<Expr> {
        let seconds = literal.base10_parse::<u64>()?;
        Ok(parse_quote!(::core::time::Duration::from_secs(#seconds)))
    }
}

#[proc_macro]
pub fn custom_dsl(input: TokenStream) -> TokenStream {
    finish((|| {
        let mut engine = Engine::new(parse_quote!(::otaru_protocol));
        engine.register_prefix(Seconds)?;
        let block = engine.parse_block(input.into())?;
        let plan = engine.plan_block(block, Vec::new())?;
        Ok(engine.render(&plan))
    })())
    .into()
}
```

<a id="создайте-вызывающий-крейт"></a>

#### Вызовите макрос

Добавьте вызов макроса в `app/src/main.rs`.

```rust
use app_macros::custom_dsl;

fn main() {
    let delay = custom_dsl! { seconds 2 + seconds 3 };
    assert_eq!(delay.as_secs(), 5);
}
```

Плагин создаёт два значения `Duration`, которые складываются обычным оператором Rust. [Крейт с примерами макросов](examples/macros/src/lib.rs) · [Вызывающий код](examples/src/bin/seconds.rs)

#### Как макрос использует Otaru

`Engine` хранит настройки DSL и зарегистрированные плагины. `custom_dsl!` создаёт движок при раскрытии макроса. `Engine::new(parse_quote!(::otaru_protocol))` задаёт путь к протоколу раскрытия в вызывающем крейте. Крейт `otaru-protocol` предоставляет макрос `render!`, который раскрывает план в месте вызова.

`register_prefix(Seconds)` регистрирует плагин под ключевым словом из `keyword()`. Метод `parse` читает число после `seconds`, а `lower` превращает его в `Duration::from_secs(...)`. Если `parse` вернёт `Ok(None)`, движок попробует другой плагин.

В вызове `custom_dsl! { seconds 2 + seconds 3 }` блоком называется код внутри фигурных скобок.

1. `parse_block` разбирает входные токены как блок, в котором синтаксис Rust может сочетаться с расширениями зарегистрированных плагинов. В примере он распознаёт `seconds 2` и `seconds 3` как операции плагина, а `+` как оператор сложения Rust.
2. `plan_block` применяет плагины к разобранному блоку и строит план, который описывает, какой код выдать. В примере он вызывает `Seconds::lower` для обеих операций. В плане получаются два вызова `Duration::from_secs` и оператор `+` между ними.
3. `render` формирует токены, которые процедурный макрос возвращает компилятору. Он помещает план в вызов макроса `render!` из протокола. В примере `::otaru_protocol::render!` раскрывается в выражение, эквивалентное коду ниже. [Руководство по движку](crates/engine/README.md) · [Протокол раскрытия](#протокол-раскрытия)

```rust,ignore
::core::time::Duration::from_secs(2) + ::core::time::Duration::from_secs(3)
```

Следующие примеры расширяют тот же макрос `custom_dsl!`. Добавляйте регистрации плагинов перед вызовом `parse_block`.

<a id="добавьте-аргумент-после-вызова"></a>

### Суффиксный плагин

Добавим запись `value clamp (0, 10)`, чтобы ограничивать значение заданным диапазоном. Она раскрывается в `value.clamp(0, 10)`. Реализуйте `SuffixPlugin` для `Clamp` в `app-macros/src/lib.rs`.

```rust
use otaru::prelude::SuffixPlugin;
use syn::{Token, punctuated::Punctuated};

struct Clamp;

impl SuffixPlugin for Clamp {
    type Parsed = Punctuated<Expr, Token![,]>;

    fn keyword(&self) -> &'static str {
        "clamp"
    }

    fn parse(&self, input: ParseStream<'_>, cx: &ParseContext<'_>) -> Result<Option<Self::Parsed>> {
        let bounds = cx.call_arguments(input)?;
        if bounds.len() != 2 {
            return Err(input.error("clamp expects two bounds"));
        }
        Ok(Some(bounds))
    }

    fn lower(&self, left: Expr, bounds: Self::Parsed, _: &ParseContext<'_>) -> Result<Expr> {
        Ok(parse_quote!((#left).clamp(#bounds)))
    }
}
```

`parse` читает две границы в круглых скобках. `lower` собирает вызов метода Rust из левого операнда и этих границ.

В `custom_dsl!` зарегистрируйте `Clamp`.

```rust
engine.register_suffix(Clamp)?;
```

Попробуйте суффикс в `app/src/main.rs`.

```rust
use app_macros::custom_dsl;

fn main() {
    let value = 8_i32;
    let clamp_operand = custom_dsl! { 7 + value clamp (0, 10) };
    let clamp_sum = custom_dsl! { (7 + value) clamp (0, 10) };
    assert_eq!((clamp_operand, clamp_sum), (15, 10));
}
```

[Исходники полного примера](examples/src/bin/suffixes.rs)

<a id="преобразуйте-выражение-и-задайте-порядок-плагинов"></a>

### Плагин преобразования выражений

Добавьте `TraceIf` в `app-macros/src/lib.rs`, чтобы печатать метку перед вычислением выражения `if`. Метод `accepts` выбирает выражения `if`, а `after_children` оборачивает их после обработки вложенных операций DSL.

```rust
use otaru::prelude::{ExprTransformPlugin, TransformContext};

struct TraceIf(&'static str);

impl ExprTransformPlugin for TraceIf {
    fn name(&self) -> &'static str {
        self.0
    }

    fn accepts(&self, expr: &Expr, _: &CompileContext<'_>) -> bool {
        matches!(expr, Expr::If(_))
    }

    fn transform(&self, _: &mut Expr, cx: &mut TransformContext<'_, '_>) -> Result<()> {
        let label = self.0;
        cx.after_children(move |expr, _| {
            Ok(parse_quote!({
                ::std::eprintln!("{}", #label);
                #expr
            }))
        });
        Ok(())
    }
}
```

Зарегистрируйте два экземпляра `TraceIf` в `custom_dsl!`. Оба применяются к одному и тому же `if`, поэтому движку нужен явный порядок. Вызов `engine.before(inner, outer)` задаёт порядок обёрток. Сначала выражение оборачивает `inner`, затем результат оборачивает `outer`.

```rust
let outer = engine.register_transform(TraceIf("outer"));
let inner = engine.register_transform(TraceIf("inner"));
engine.before(inner, outer)?;
```

Замените тело `main` в `app/src/main.rs`.

```rust
let delay = custom_dsl! { if true { seconds 2 } else { seconds 1 } };
assert_eq!(delay.as_secs(), 2);
```

При запуске приложения первой печатается метка `outer`, потому что код внешней обёртки выполняется до выражения внутри неё. Движок отклоняет циклические правила порядка. [Исходники полного примера](examples/src/bin/transforms.rs)

<a id="скомпилируйте-вложенный-блок-и-посмотрите-захваты"></a>

### Вложенные блоки и захваты

Добавьте `Twice` в `app-macros/src/lib.rs` и зарегистрируйте его через `engine.register_prefix(Twice)?;` в `custom_dsl!`. Плагин один раз вычисляет тело и складывает результат с собой.

<a id="как-вложенный-блок-превращается-в-выражение"></a>

```rust
use otaru::prelude::Fragment;
use syn::Block;

struct Twice;

impl PrefixPlugin for Twice {
    type Parsed = Block;

    fn keyword(&self) -> &'static str {
        "twice"
    }

    fn block_form(&self) -> bool {
        true
    }

    fn parse(
        &self,
        input: ParseStream<'_>,
        cx: &ParseContext<'_>,
    ) -> Result<Option<Operation<Block>>> {
        let body = cx.block(input)?;
        let fragment = Fragment::block(&body);
        Ok(Some(Operation::new(body).with_fragments([fragment])))
    }

    fn lower(&self, body: Block, cx: &mut CompileContext<'_>) -> Result<Expr> {
        let captures = cx.captures(&body).require_complete()?;
        eprintln!("twice captures {:?}", captures.bindings);

        let result = cx.fresh_ident("twice_value");
        let plan = cx.block_plan(body)?;
        let value = cx.embed(plan)?;
        Ok(parse_quote!({
            let #result = { #value };
            #result + #result
        }))
    }
}
```

Попробуйте этот код в `main`. Плагин сообщит, что первый блок захватывает `delay`, а второй обходится без внешних переменных.

```rust
let (from_outer, from_literal) = custom_dsl! {
    let delay = seconds 2;
    (twice { delay + seconds 1 }, twice { seconds 2 })
};
assert_eq!((from_outer.as_secs(), from_literal.as_secs()), (6, 4));
```

`cx.block(input)` разбирает вложенные операции DSL. `Fragment` позволяет другим плагинам анализировать тело блока.

`block_plan` обрабатывает вложенные операции и возвращает `Plan`. В плане могут быть готовые фрагменты Rust, вызовы макросов для генерации кода и варианты кода, из которых при раскрытии выбирается нужный. Плагин может передать этот план другому макросу, чтобы тот раскрыл блок после установки нужных привязок контекста.

`embed` превращает план в выражение, которое при раскрытии передаёт его в `render!`. В `Twice` это выражение подставляется на место `#value` в генерируемом коде. [Исходники полного примера](examples/macros/src/plugins.rs)

#### Захваты, настройки и метаданные операции

- Используйте `cx.captures(&body)`, чтобы узнать, какие из уже известных движку переменных блок читает или меняет. При работе напрямую с движком передайте имена за пределами вызова в `plan_block`. Плагин с поддержкой контекста может также [уточнить захваты в эмиттере](#захватывайте-переменные-rust-из-dsl-блока).
- Храните настройки диалекта через `engine.config_mut::<Settings>()`, а данные текущего раскрытия — через `cx.set_state(...)`. Например, настройка может включать вывод захватов, а состояние — считать скомпилированные блоки `twice`.
- Добавляйте к операции типизированные сведения через `Operation::annotate(...)` и читайте их в другом плагине через `cx.parsed_operation(...)`. Для интеграции с редактором `engine.keyword_metadata()` выдаёт ключевые слова и позиции синтаксиса. [Руководство по движку](crates/engine/README.md#write-a-plugin)

### Протокол раскрытия

#### Что получает `render!`

Движок строит план из токенов, затем Rust раскрывает вызов `render!` в вызывающем крейте. План может содержать готовый Rust-код, вызов эмиттера плагина или решение, которое зависит от макроса-компаньона. Эмиттеры получают `payload { … }` и могут раскрывать вложенные планы. Попробуйте вызвать рендерер напрямую внутри `main` своего приложения.

```rust
let direct = ::otaru_protocol::render! { plan [raw { 2 + 3 }] };
assert_eq!(direct, 5);
```

#### Зачем передавать путь в движок

Движок ищет макросы протокола в вызывающем крейте. Чтобы указать путь через свой фасад, добавьте модуль на верхнем уровне `app/src/main.rs`.

```rust
mod dialect {
    pub use otaru_protocol as __protocol;
}
```

Укажите этот путь при создании движка для `custom_dsl!`, чтобы его вызовы из `app` использовали фасад.

```rust
let mut engine = Engine::new(parse_quote!(crate::dialect::__protocol));
```

#### Как подставить свой `render!`

Добавьте обёртку на верхнем уровне `app/src/main.rs`. Она выводит сообщение при внешнем вызове `render!` и переэкспортирует остальные макросы протокола.

```rust
#[macro_export]
macro_rules! traced_render {
    (plan $plan:tt) => {{
        eprintln!("wrapper rendered a block");
        ::otaru_protocol::render! { plan $plan }
    }};
}

mod traced_protocol {
    pub use crate::traced_render as render;
    pub use otaru_protocol::*;
}
```

Передайте путь `crate::traced_protocol` в `Engine::new` при настройке `custom_dsl!`, затем добавьте эту проверку в `main`.

```rust
assert_eq!(app_macros::custom_dsl! { 2 + 3 }, 5);
```

При запуске приложение выведет `wrapper rendered a block`. [Исходники полного примера](examples/src/bin/protocol.rs)

<a id="выберите-код-по-метаданным-из-другого-крейта"></a>

#### Выберите код по метаданным

Плагин может передать в `choice_plan` два плана и условие выбора. Если для проверки нужны сведения из места вызова DSL, Otaru откладывает решение до раскрытия `render!` в вызывающем крейте. В этом примере проверка запрашивает метаданные у макроса-компаньона, а `render!` раскрывает план, соответствующий ответу.

Добавим в `custom_dsl!` операцию `badge`, чтобы помечать новые статьи. Сначала объявите два макроса-компаньона на верхнем уровне `app/src/main.rs`. Каждый представляет статью и сообщает, новая ли она.

```rust
macro_rules! intro {
    (@dsl_metadata v1 is_new then [$($next:tt)+] state $state:tt) => {
        $($next)+! { state $state answer yes }
    };
}

macro_rules! guide {
    (@dsl_metadata v1 is_new then [$($next:tt)+] state $state:tt) => {
        $($next)+! { state $state answer no }
    };
}
```

- `@dsl_metadata v1 is_new` — запрос метаданных по версии `v1` протокола с темой `is_new` («новая ли статья»).
- `then` указывает путь к макросу, который получит `answer yes` или `answer no`.
- `state` хранит данные для продолжения запроса, например куда передать итог проверки. Компаньон передаёт их без изменений.

Добавьте `quote` в `app-macros/Cargo.toml`.

```toml
[dependencies]
quote = "1"
```

Добавьте префиксный плагин в `app-macros/src/lib.rs`.

```rust
use otaru::prelude::{Plan, Predicate};
use quote::quote;

struct Badge;

impl PrefixPlugin for Badge {
    type Parsed = syn::Path;

    fn keyword(&self) -> &'static str {
        "badge"
    }

    fn parse(
        &self,
        input: ParseStream<'_>,
        _: &ParseContext<'_>,
    ) -> Result<Option<Operation<Self::Parsed>>> {
        let target = input.call(syn::Path::parse_mod_style)?;
        Ok(Some(Operation::new(target)))
    }

    fn lower(&self, target: Self::Parsed, cx: &mut CompileContext<'_>) -> Result<Expr> {
        let is_new = Predicate::test(parse_quote!(crate::is_new), quote!(target [#target]));
        let new_badge = Plan::raw(quote!("NEW"));
        let no_badge = Plan::raw(quote!(""));
        cx.embed(cx.choice_plan(is_new, new_badge, no_badge))
    }
}
```

Зарегистрируйте его через `engine.register_prefix(Badge)?;` в `custom_dsl!`. Затем объявите макрос запроса `is_new!` на верхнем уровне `app/src/main.rs`.

```rust
#[macro_export]
macro_rules! is_new {
    (payload { target $target:tt } then $next:tt state $state:tt) => {
        ::otaru_protocol::query! {
            target $target topic is_new then [$crate::is_new]
            state { then $next state $state }
        }
    };
    (state { then [$($next:tt)+] state $state:tt } answer $answer:ident) => {
        $($next)+! { result $answer state $state }
    };
}
```

`is_new!` запрашивает метаданные `is_new` у компаньона, указанного после `badge`, и передаёт ответ движку как `result yes` или `result no`.

Проверьте оба вызова в `main`. `badge intro` раскрывается в `"NEW"`, потому что `intro!` отвечает `yes`. `badge guide` раскрывается в `""`, потому что `guide!` отвечает `no`.

```rust
let badges = app_macros::custom_dsl! { (badge intro, badge guide) };
assert_eq!(badges, ("NEW", ""));
```

[Протокол раскрытия](crates/protocol/README.md) · [Пример запроса метаданных из другого крейта](crates/engine/tests/fixtures/routes)

### Готовые плагины

В Otaru есть суффикс для аргументов и набор плагинов для работы с типизированным контекстом внутри DSL.

#### Передача аргумента через `with`

Суффикс `with` добавляет значение или лямбду последним аргументом предшествующего вызова. Чтобы подключить его к [первому примеру макроса](#первый-плагин), импортируйте `otaru::prelude::closure` в `app-macros/src/lib.rs` и установите плагин перед вызовом `parse_block`.

```rust
closure::install(&mut engine)?;
```

В `app/src/main.rs` два суффикса `with` передают второй и третий аргументы в `total_delay`.

```rust
use app_macros::custom_dsl;
use std::time::Duration;

fn total_delay(initial: Duration, retry: Duration, cleanup: Duration) -> Duration {
    initial + retry + cleanup
}

fn main() {
    let delay = custom_dsl! {
        total_delay(seconds 2) with (seconds 1 + seconds 1) with {
            let grace_period = seconds 1;
            grace_period * 2
        }
    };
    assert_eq!(delay.as_secs(), 6);
}
```

[Исходники полного примера](examples/src/bin/suffixes.rs)

<a id="как-работать-с-контекстом"></a>
<a id="используйте-типизированный-контекст-в-dsl"></a>

#### Чтение, переопределение и передача контекста

Возьмите ключ и макрос-компаньон из раздела об объявлении ключей. Подключите `otaru-context-dsl` в `app`, чтобы крейт мог раскрыть макросы, которые генерирует `custom_dsl!`. [Объявление ключа контекста](#объявление-и-импорт-ключей-контекста)

```toml
[dependencies]
otaru-context-dsl = { version = "0.7", features = ["support"] }
```

Подключите плагины контекста в `app-macros/src/lib.rs`. Функция `install` добавляет `#Key` для чтения значения, `with_context` для переопределения значений внутри блока и `call` для передачи активных значений в функцию.

Объявите `custom_dsl!` через `#[proc_macro]` и передайте его вход в `expand_block`. Заголовок `context { … }` открывает контекст. Блок без заголовка наследует область видимости, которую публикует `#[context]`.

```rust
use otaru::prelude::{Engine, context_dsl, finish};
use proc_macro::TokenStream;
use syn::parse_quote;

fn context_engine() -> syn::Result<Engine> {
    let mut engine = Engine::new(parse_quote!(::otaru_protocol));
    context_dsl::compiler::install(&mut engine, parse_quote!(::otaru_context_dsl))?;
    Ok(engine)
}

#[proc_macro]
pub fn custom_dsl(input: TokenStream) -> TokenStream {
    finish(context_engine().and_then(|engine| {
        context_dsl::frontend::expand_block(&engine, input.into())
    }))
    .into()
}
```

`context_dsl::declare_context_block_macro!(context_engine, custom_dsl)` генерирует такое же объявление. Макрос можно [реэкспортировать через фасад](crates/context-dsl/README.md#publish-the-block-macro-through-a-facade).

Попробуйте временно переопределить значение в `app/src/main.rs`.

```rust
use app_keys::Scale;
use app_macros::{Scale, custom_dsl};
use otaru_context::context;

#[context(Scale)]
fn scaled(value: u32) -> u32 {
    custom_dsl! { value * #Scale }
}

fn main() {
    let values = custom_dsl!(context { Scale: 2 }, {
        let original = call(Scale) scaled(3);
        let overridden = with_context { Scale: 4 } { call(Scale) scaled(3) };
        (original, overridden, call(Scale) scaled(3))
    });
    assert_eq!(values, (6, 12, 6));
}
```

Заголовок `context { … }` открывает первый контекст. После выхода из блока `with_context` значение `Scale` восстанавливается. [Руководство по контексту в DSL](crates/context-dsl/README.md) · [Исходники полного примера](examples/src/bin/context.rs)

В цепочке `call(Scale) factory().run(3)` значение `Scale` получает `run`. Если контекст нужен `factory`, напишите `(call(Scale) factory()).run(3)`. Завершающие `.await` и `?` применяются к результату выбранного вызова.

#### Задайте лямбде свою схему контекста

Добавьте эту функцию в `app/src/main.rs`. `ctx_args!` дописывает тип `Scale` к сигнатуре параметра. Заголовок DSL открывает контекст, а `call(Scale) body()` передаёт активное значение лямбде.

```rust
use otaru_context::ctx_args;

fn run(body: ctx_args!(Scale, impl FnOnce() -> u32)) -> u32 {
    custom_dsl!(context { Scale: 8 }, { call(Scale) body() })
}
```

В `main` задайте схему лямбды явно через `ctx(Scale)`. Она прочитает значение, которое `run` передаст при её вызове. Используйте `call`, когда контекстные аргументы нужны самой вызываемой функции. Заголовок `locals []` указывает, что блоку не нужны переменные вызывающей функции.

```rust
assert_eq!(custom_dsl!(locals [], { run(ctx(Scale) || { #Scale }) }), 8);
```

Для асинхронной лямбды напишите `ctx(Scale) async move |value| { … }` и укажите в типе параметра ограничение из семейства `AsyncFn`.

#### Захватывайте переменные Rust из DSL-блока

Внутри `#[context]` блок без заголовка наследует имена видимых параметров и предшествующих привязок `let`. Например, плагин, анализирующий обращение к `value` в `scaled`, может создать `local_capture_plan` и уточнить его через `capture_locals!` в эмиттере. Движок компилирует DSL за один проход, а эмиттер уточняет захваты в сгенерированном Rust.

В обычном Rust укажите `locals [имя, …]`, чтобы опубликовать имена и унаследовать доступные привязки контекста, или `context { … }, [имя, …]`, чтобы опубликовать имена и открыть контекст. [Пример с `with_context!`](crates/context-dsl/README.md#capture-rust-locals)

#### Опишите эффекты контекста в плагине

Если ваш плагин сам читает контекст, прикрепите к операции `ContextEffects::new().reads::<Scale>()` через `Operation::annotate`. Если плагин задаёт новый `Locale` для блока, импортируйте `ContextFragmentExt` и добавьте фрагмент через `Fragment::block(&body).rebinds::<Locale>()`. При генерации кода оберните этот блок в `with_context!`. Если плагин обращается к ключу как к типу Rust, экспортируйте этот ключ из общей библиотеки плагина и приложения.

Если плагин откладывает исполнение блока, `capture_plan` подскажет, какие привязки сохранить. Ключ реализует `ContextSnapshot`, если его значение можно сохранить и восстановить. [API эффектов](crates/context-dsl/src/compiler.rs) · [Трейт снимка](crates/context/src/lib.rs)

## Крейты

| Крейт | Назначение |
| --- | --- |
| `otaru` | Фасад с API компилятора в `otaru::prelude` |
| [`otaru-context`](crates/context/README.md) | Типизированный контекст в обычном Rust и независимых макросах |
| [`otaru-context-macros`](crates/context-macros/src/lib.rs) | Процедурные макросы общего атрибута и привязок |
| [`otaru-context-dsl`](crates/context-dsl/README.md) | Синтаксис контекста, контекстные вызовы и анализ захватов в DSL |
| [`otaru-engine`](crates/engine/README.md) | Регистрация плагинов, разбор и генерация планов |
| [`otaru-closure`](crates/closure/src/lib.rs) | Суффикс `with` |
| [`otaru-protocol`](crates/protocol/README.md) | Раскрытие планов и запрос метаданных у компаньонов |

Доступно по лицензии [MIT](LICENSE-MIT) или [Apache-2.0](LICENSE-APACHE) на выбор.

</details>
