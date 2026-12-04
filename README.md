# Otaru

[English](#user-content-readme-en) · [Русский](#user-content-readme-ru)

<details name="otaru-readme-language" lang="en" open>
<summary>English</summary>

<a id="readme-en"></a>

Otaru lets Rust procedural macros accept custom syntax inside ordinary Rust blocks. Plugins can inspect the bindings visible to the engine and generate Rust expressions.

```rust
seconds_expr! { seconds 2 + seconds 3 }
```

The expression returns a five-second `Duration`. The plugin supplies `seconds`, and Rust supplies the usual `+`. Run the ready-made example from a clone on Rust 1.95 or newer.

```sh
cargo run --manifest-path examples/Cargo.toml --bin seconds
```

<a id="quick-start"></a>

## Getting started

The complete setup uses two crates. The first defines the procedural macro. The second calls it and provides the expansion protocol.

### Create the macro crate

From an empty directory, run the following commands.

```sh
cargo new --lib otaru-example-macros
cd otaru-example-macros
cargo add otaru@0.2.0 --no-default-features --features compiler
cargo add syn@3
```

Append this section to `otaru-example-macros/Cargo.toml`.

```toml
[lib]
proc-macro = true
```

<a id="add-your-own-plugin"></a>

Put the following code in `otaru-example-macros/src/lib.rs`.

```rust
use otaru::prelude::{CompileContext, Engine, Operation, ParseContext, Plugin, finish};
use proc_macro::TokenStream;
use syn::{Expr, LitInt, Result, parse::ParseStream, parse_quote};

pub(crate) struct Seconds;
struct DurationLiteral;

impl Plugin for Seconds {
    type Parsed = LitInt;

    fn keyword(&self) -> &'static str {
        "seconds"
    }

    fn parse(
        &self,
        input: ParseStream<'_>,
        _: &ParseContext<'_>,
    ) -> Result<Option<Operation<LitInt>>> {
        let literal = input.parse::<LitInt>()?;
        Ok(Some(Operation::new(literal).annotate(DurationLiteral)))
    }

    fn lower(&self, literal: LitInt, _: &mut CompileContext<'_>) -> Result<Expr> {
        let seconds = literal.base10_parse::<u64>()?;
        Ok(parse_quote!(::core::time::Duration::from_secs(#seconds)))
    }
}

fn seconds_engine() -> Result<Engine> {
    let mut engine = Engine::new(parse_quote!(::otaru_protocol));
    engine.register_prefix(Seconds)?;
    Ok(engine)
}

fn expand(input: TokenStream, engine: Result<Engine>) -> TokenStream {
    finish((|| {
        let engine = engine?;
        let block = engine.parse_block(input.into())?;
        let plan = engine.plan_block(block, Vec::new())?;
        Ok(engine.render(&plan, Default::default()))
    })())
    .into()
}

#[proc_macro]
pub fn seconds_expr(input: TokenStream) -> TokenStream {
    expand(input, seconds_engine())
}
```

### How the macro uses Otaru

`register_prefix(Seconds)` attaches the plugin to the keyword returned by `Plugin::keyword`. When the engine sees `seconds`, it calls `Plugin::parse` with the remaining tokens. `Operation::new(literal)` stores the parsed `LitInt` and `annotate(DurationLiteral)` attaches a marker other plugins can read. A parser that shares a keyword can return `Ok(None)` to let the next parser try, or return an error for invalid input.

The engine clones the stored `Parsed` value for `Plugin::lower`. This example checks that the integer fits in a `u64` and uses `syn::parse_quote!` to build the Rust expression `Duration::from_secs(...)`. At the macro boundary, `finish` turns a successful result into output tokens or a `syn::Error` into a `compile_error!` invocation.

The **expansion protocol** is the format the engine uses to pass a compiled plan to the macros that expand it. `parse_block` turns the input tokens into a `ParsedBlock`, and `plan_block` compiles that block into a `Plan`. `Engine::render` takes the plan and initial context bindings and emits a call to `::otaru_protocol::render!`. That macro expands the plan in the caller. Here the resulting Rust code adds two `Duration::from_secs` values. [Generated call and protocol paths](#expansion-protocol)

`Engine::new` takes the path to those macros as it will appear in the caller. That's why the calling crate below depends on `otaru-protocol`. The two empty inputs in the example are the list of visible outer names passed to `plan_block` and the initial context bindings passed to `render`. [Engine setup](examples/macros/src/lib.rs) · [Expansion protocol](crates/protocol/README.md)

### Create the calling crate

From `otaru-example-macros`, create a sibling project.

```sh
cd ..
cargo new demo
cd demo
cargo add otaru-example-macros --path ../otaru-example-macros
cargo add otaru-protocol@0.2.0
```

Replace `demo/src/main.rs`.

```rust
use otaru_example_macros::seconds_expr;

fn main() {
    let delay = seconds_expr! { seconds 2 + seconds 3 };
    assert_eq!(delay.as_secs(), 5);
    println!("{} s", delay.as_secs());
}
```

Run `cargo run` from `demo`. It prints `5 s`. [Caller source](examples/src/bin/seconds.rs)

To add context to this project, follow the guide for both the macro crate and the caller. [Register a context key](crates/context/README.md#register-a-context-key)

For `twice`, call suffixes, and transforms, the repository's `time_expr!` macro adds extensions to `seconds_engine()`. Each section shows the relevant implementation and links to the full code.

## Compile a nested block and inspect its captures

Run `cargo run --manifest-path examples/Cargo.toml --bin captures`. `twice` evaluates its body once and adds the result to itself. It can contain other DSL operations, including `seconds`.

```rust
let (from_outer, from_literal) = time_expr! {
    let delay = seconds 2;
    (twice { delay + seconds 1 }, twice { seconds 2 })
};
```

### From a nested block to an expression

`Twice` implements `Plugin<Parsed = Block>`. Returning `true` from `block_form` gives the operation the statement syntax of a braced Rust block. `ParseContext::block(input)` reads the braced input as a `syn::Block` and recognizes nested DSL operations. `Fragment::block(&body)` describes that block for analysis, and `with_fragments` attaches it to the operation so an enclosing plugin can inspect the nested Rust code.

In `lower`, the body goes from `syn::Block` to `Plan` to `syn::Expr`.

- `cx.block_plan(body)` takes the parsed `syn::Block`, lowers its nested operations in the current compilation context, and returns a `Plan` or an error.
- `cx.embed(plan)` turns that `Plan` into a `syn::Expr` that can be interpolated into the Rust expression returned by `lower`. The expansion protocol renders the nested plan at that position.
- `cx.fresh_ident("twice_value")` generates an identifier for the temporary variable. The generated Rust evaluates the body once, stores the result, and adds that value to itself.

```rust
impl Plugin for Twice {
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
        if !input.peek(syn::token::Brace) {
            return Ok(None);
        }
        let body = cx.block(input)?;
        let fragment = Fragment::block(&body);
        Ok(Some(Operation::new(body).with_fragments([fragment])))
    }

    fn lower(&self, body: Block, cx: &mut CompileContext<'_>) -> Result<Expr> {
        if cx
            .engine()
            .config::<Settings>()
            .is_some_and(|settings| settings.report_captures)
        {
            report_captures(&body, cx)?;
        }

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

### Captures, settings, and operation metadata

- `engine.config_mut::<Settings>()` gets or creates the dialect's settings. `lower` reads them with `cx.engine().config::<Settings>()` and uses `report_captures` to decide whether to report during compilation.
- `cx.captures(body)` analyzes the block for visible outer bindings, explicit writes, and syntax the analysis cannot inspect. `require_complete()?` returns an error if the report contains such a diagnostic.
- `cx.state::<BlocksSeen>()` reads the counter, and `cx.set_state(BlocksSeen(count))` saves it for the rest of the same macro expansion.
- `cx.parsed_operation(&expr.mac)` retrieves the operation represented by a nested macro node. `annotation::<DurationLiteral>()` looks for the marker attached by `Seconds::parse`.

```rust
fn report_captures(body: &Block, cx: &mut CompileContext<'_>) -> Result<()> {
    let captures = cx.captures(body).require_complete()?;
    let names: Vec<_> = captures.bindings.iter().map(ToString::to_string).collect();

    let count = cx.state::<BlocksSeen>().map_or(1, |state| state.0 + 1);
    cx.set_state(BlocksSeen(count));
    eprintln!("twice #{count} captures {names:?}");

    if let Some(Stmt::Expr(Expr::Macro(expr), None)) = body.stmts.last()
        && cx
            .parsed_operation(&expr.mac)
            .is_some_and(|operation| operation.annotation::<DurationLiteral>().is_some())
    {
        eprintln!("twice #{count} ends in a seconds literal");
    }
    Ok(())
}
```

`delay` is declared inside `time_expr!`, in the scope enclosing the first `twice` block. That makes it visible to `cx.captures(body)` as an outer binding of that block. Names from outside the entire `time_expr!` invocation are available to capture analysis when the macro frontend supplies them explicitly in the second argument to `Engine::plan_block`.

The second `twice` block has an empty capture list and a `DurationLiteral` marker on its tail operation. [Capture and annotation code](examples/macros/src/plugins.rs) · [Caller](examples/src/bin/captures.rs)

## Append arguments after a call

Run `cargo run --manifest-path examples/Cargo.toml --bin suffixes`. `register_suffix(By)` registers a handler for the keyword `By::keyword()` returns. `closure::install(&mut engine)` registers Otaru's built-in `with` handler.

```rust
let scaled = time_expr! { multiply(seconds 2) by 3 };
let adjusted = time_expr! { adjust(seconds 2) with |delay| { delay + seconds 1 } };
```

The `ArgumentSuffix` parser for `by` receives the tokens after the keyword. `Ok(Some(expr))` appends an argument to the call, `Ok(None)` lets another handler try, and `Err(error)` reports invalid input. Here `expr` is an integer. The same mechanism lets `with` append a closure whose body contains DSL syntax. [Suffix implementation](examples/macros/src/plugins.rs) · [Caller](examples/src/bin/suffixes.rs)

```rust
impl ArgumentSuffix for By {
    fn keyword(&self) -> &'static str {
        "by"
    }

    fn parse(&self, input: ParseStream<'_>, _: &ParseContext<'_>) -> Result<Option<Expr>> {
        let factor = input.parse::<LitInt>()?;
        Ok(Some(parse_quote!(#factor)))
    }
}
```

## Rewrite an expression and set plugin order

Run `cargo run --manifest-path examples/Cargo.toml --bin transforms`. Both instances of `TraceIf` implement `ExprTransform`. `name()` provides a label for diagnostics, `accepts` checks whether the current expression is an `Expr::If`, and `transform` can edit it or schedule a rewrite. In this example, `cx.after_children` schedules a closure that receives the lowered expression and a mutable `CompileContext`. The closure returns the new expression with tracing added.

```rust
impl ExprTransform for TraceIf {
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

Each `register_transform` call returns a `PluginId`. `engine.before(inner, outer)` uses those handles to make `inner` run first even though it was registered second.

```rust
let outer = engine.register_transform(TraceIf("outer"));
let inner = engine.register_transform(TraceIf("inner"));
engine.before(inner, outer)?;
```

Both transforms match the same expression, so the graph must establish their relative order. A reverse edge here would create a cycle and return an error. The second rewrite wraps the first, so at runtime the outer wrapper prints first, then the inner one. [Order configuration](examples/macros/src/lib.rs) · [Caller](examples/src/bin/transforms.rs)

<a id="use-context"></a>

## Add a typed context key

Run `cargo run --manifest-path examples/Cargo.toml --bin context`. Here `context_engine()` starts with `engine()` from the repository's example macros, which already registers `seconds` and the other extensions. It then adds context support.

- `context::compiler::install` registers `#Key`, `call`, and `with_context` and takes the path to their support macros in the caller.
- `contexts(&mut engine)` returns the engine's context registry. `register_key` defines the name, identity, Rust type, and support macros for `Scale`. `register_schema` names the list of keys a function receives.
- `context::declare_macros!` uses this engine factory to export the `#[contextual]` attribute and the `view!` block macro.

The caller enables the `support` feature and uses `declare_context_key!` to export the lookup macro for the same key ID. [Compiler setup](examples/macros/src/lib.rs) · [Caller and lookup](examples/src/bin/context.rs)

```rust
fn context_engine() -> Result<Engine> {
    use context::compiler::{
        ContextKey,
        contexts,
    };

    let mut engine = engine()?;
    context::compiler::install(&mut engine, parse_quote!(::otaru_context))?;
    let registry = contexts(&mut engine);
    registry.register_key(ContextKey {
        name: parse_quote!(Scale),
        id: parse_quote!("time::Scale"),
        ty: parse_quote!(u32),
        lookup: parse_quote!(crate::lookup_scale),
        pass: parse_quote!(crate::copy_scale),
        save: parse_quote!(crate::copy_scale),
        restore: parse_quote!(crate::copy_scale),
    })?;
    registry.register_schema("Scaled", &["Scale"])?;
    Ok(engine)
}

context::declare_macros!(
    context_engine,
    attribute_name = contextual,
    block_name = view
);
```

The function marked with `#[contextual(context(Scaled))]` reads `#Scale`. The lookup uses the same key ID as registration. The `pass` macro supplies the current value, `save` makes a snapshot for later use, and `restore` produces a value from that snapshot. Since `u32` is `Copy`, the example uses `copy_scale!` for all three.

```rust
#[contextual(context(Scaled))]
pub fn scaled(delay: Duration) -> Duration {
    view! { delay * #Scale }
}
```

A `call` supplies the current scale as an extra Rust argument. Inside `with_context`, the nested block sees the override. The example prints `6 s, 12 s, 6 s`.

```rust
let (default, overridden, restored) = view!(context { Scale: 2 }, {
    let default = call delays::scaled(seconds 3);
    let overridden = with_context { Scale: 4 } {
        call delays::scaled(seconds 3)
    };
    let restored = call delays::scaled(seconds 3);
    (default, overridden, restored)
});
```

## Expansion protocol

### What the renderer receives

A procedural macro can return another macro invocation. Otaru uses this to compile a DSL block in two steps. The engine builds a token plan, then Rust expands the generated call to `render!` in the calling crate. A plan states what code to emit and can contain decisions that will be resolved during that expansion.

For an expression such as `2 + 3`, the generated invocation at the standard protocol path looks like this. The example runs this invocation directly.

```rust
let direct = ::otaru_protocol::render! { context [] plan [raw { 2 + 3 }] };
```

`context []` is the empty context passed to the renderer. `plan [raw { ... }]` carries Rust tokens that `render!` puts into the resulting block. The expression evaluates to `5`. For a nested operation, the plan can tell the renderer to call a support macro. For a conditional plan, the renderer can choose between two fragments. All of these expansions happen during Rust compilation.

### Why the engine takes a path

`Engine::new` takes the path Rust will use to resolve the generated macro calls **in the calling crate**. Normally it is `::otaru_protocol`. A dialect can also re-export the same macros through its facade. This lets users of the facade import the dialect as a single dependency. The example uses a module as that facade.

```rust
mod dialect {
    pub use otaru_protocol as __protocol;
}
```

The procedural macro points the engine at that module's re-export.

```rust
#[proc_macro]
pub fn via_facade(input: TokenStream) -> TokenStream {
    let engine = Engine::new(parse_quote!(crate::dialect::__protocol));
    expand(input, Ok(engine))
}
```

```rust
let facade = via_facade! { 2 + 3 };
```

This generates a call to `crate::dialect::__protocol::render!` and produces the same result. The re-export is also useful when the dialect chooses where to expose its support macros. [Macro implementation](examples/macros/src/lib.rs) · [Caller](examples/src/bin/protocol.rs)

### Use a different `render!`

A dialect can supply a compatible macro at the chosen path. For example, a wrapper can add tracing to a generated block and pass the same context and plan to the standard renderer.

```rust
#[macro_export]
macro_rules! traced_render {
    (context $env:tt plan $plan:tt) => {{
        eprintln!("wrapper rendered a block");
        ::otaru_protocol::render! { context $env plan $plan }
    }};
}

mod traced_protocol {
    pub use crate::traced_render as render;
}
```

```rust
#[proc_macro]
pub fn via_wrapper(input: TokenStream) -> TokenStream {
    let engine = Engine::new(parse_quote!(crate::traced_protocol));
    expand(input, Ok(engine))
}
```

```rust
let wrapped = via_wrapper! { 2 + 3 };
```

Run `cargo run --manifest-path examples/Cargo.toml --bin protocol`. The wrapper adds the runtime message `wrapper rendered a block`. All three expressions still evaluate to `5`.

The wrapper in this example handles the outer `render!` call. An engine whose plugins use `CompileContext::embed` also emits calls to `__dsl_embed!` to render a nested plan with the current context. A drop-in implementation must provide the entry points used by the engine and selected plugins, and accept the format of the plans they produce. A new plan format would also require changes to the engine's plan generation. [Protocol macro definitions](crates/protocol/src/lib.rs) · [Runnable example](examples/src/bin/protocol.rs)

### Choose emitted code using another crate's metadata

Run `cargo run --manifest-path examples/Cargo.toml --bin metadata`. This example uses the routes dialect and two imported handlers. `get_route` checks the HTTP method declared by a handler's companion macro.

```rust
let methods = routes! { (get_route [live], get_route [update]) };
```

In `impl Plugin for GetRoute`, `Predicate::test` builds a condition from a probe macro path and the tokens to pass it. `Plan::raw` wraps ready-to-emit Rust tokens such as `true` or `false` in a plan. `cx.choice_plan` takes the condition and both plans, and the renderer can select the branch when it resolves the probe in the calling crate. `embed` places that choice in the expression returned by `lower`. The probe also resolves for `live`, an import alias. The example prints `(true, false)`. [Lowering code](crates/engine/tests/fixtures/routes/macros/src/lib.rs) · [Caller and metadata probe](examples/src/bin/metadata.rs)

```rust
fn lower(&self, target: Self::Parsed, cx: &mut CompileContext) -> Result<Expr> {
    let predicate = Predicate::test(parse_quote!(crate::is_get), quote!(target [#target]));
    cx.embed(cx.choice_plan(predicate, Plan::raw(quote!(true)), Plan::raw(quote!(false))))
}
```

## Crates

The compiler and plugin API is available through `otaru::prelude`. Procedural macro crates can enable `compiler`, while callers depend on `otaru-protocol` and on `otaru-context` with `support` when generated code uses context keys. [Engine API](crates/engine/README.md) · [Expansion protocol](crates/protocol/README.md) · [Context API](crates/context/README.md)

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE).

</details>

<details name="otaru-readme-language" lang="ru">
<summary>Русский</summary>

<a id="readme-ru"></a>

Otaru помогает процедурным макросам разбирать свой синтаксис внутри обычных блоков Rust. Плагины могут анализировать видимые движку связывания и генерировать выражения Rust.

```rust
seconds_expr! { seconds 2 + seconds 3 }
```

Выражение возвращает `Duration` на пять секунд. Плагин добавляет `seconds`, а `+` остаётся обычным оператором Rust. Готовый пример можно запустить из клона репозитория на Rust 1.95 или новее.

```sh
cargo run --manifest-path examples/Cargo.toml --bin seconds
```

<a id="быстрый-старт"></a>
<a id="как-начать"></a>

## Первые шаги

Для полной настройки нужны два крейта. Первый определяет процедурный макрос. Второй вызывает его и подключает протокол раскрытия.

### Создайте крейт макроса

В пустой папке выполните эти команды.

```sh
cargo new --lib otaru-example-macros
cd otaru-example-macros
cargo add otaru@0.2.0 --no-default-features --features compiler
cargo add syn@3
```

Добавьте секцию в `otaru-example-macros/Cargo.toml`.

```toml
[lib]
proc-macro = true
```

<a id="как-добавить-свой-плагин"></a>

Поместите этот код в `otaru-example-macros/src/lib.rs`.

```rust
use otaru::prelude::{CompileContext, Engine, Operation, ParseContext, Plugin, finish};
use proc_macro::TokenStream;
use syn::{Expr, LitInt, Result, parse::ParseStream, parse_quote};

pub(crate) struct Seconds;
struct DurationLiteral;

impl Plugin for Seconds {
    type Parsed = LitInt;

    fn keyword(&self) -> &'static str {
        "seconds"
    }

    fn parse(
        &self,
        input: ParseStream<'_>,
        _: &ParseContext<'_>,
    ) -> Result<Option<Operation<LitInt>>> {
        let literal = input.parse::<LitInt>()?;
        Ok(Some(Operation::new(literal).annotate(DurationLiteral)))
    }

    fn lower(&self, literal: LitInt, _: &mut CompileContext<'_>) -> Result<Expr> {
        let seconds = literal.base10_parse::<u64>()?;
        Ok(parse_quote!(::core::time::Duration::from_secs(#seconds)))
    }
}

fn seconds_engine() -> Result<Engine> {
    let mut engine = Engine::new(parse_quote!(::otaru_protocol));
    engine.register_prefix(Seconds)?;
    Ok(engine)
}

fn expand(input: TokenStream, engine: Result<Engine>) -> TokenStream {
    finish((|| {
        let engine = engine?;
        let block = engine.parse_block(input.into())?;
        let plan = engine.plan_block(block, Vec::new())?;
        Ok(engine.render(&plan, Default::default()))
    })())
    .into()
}

#[proc_macro]
pub fn seconds_expr(input: TokenStream) -> TokenStream {
    expand(input, seconds_engine())
}
```

### Как макрос использует Otaru

`register_prefix(Seconds)` привязывает плагин к ключевому слову, которое возвращает `Plugin::keyword`. Когда движок встречает `seconds`, он передаёт оставшиеся токены в `Plugin::parse`. `Operation::new(literal)` сохраняет разобранный `LitInt`, а `annotate(DurationLiteral)` добавляет метку, которую может прочитать другой плагин. Если ключевое слово общее для нескольких обработчиков, парсер может вернуть `Ok(None)`, чтобы движок попробовал следующий, или сообщить об ошибке ввода.

Движок клонирует сохранённое значение типа `Parsed` для `Plugin::lower`. В примере этот метод проверяет, что число помещается в `u64`, и собирает выражение `Duration::from_secs(...)` через `syn::parse_quote!`. На выходе из процедурного макроса `finish` возвращает токены при успехе и превращает `syn::Error` в вызов `compile_error!` при ошибке.

**Протокол раскрытия** задаёт формат, в котором движок передаёт скомпилированный план макросам раскрытия. `parse_block` разбирает входные токены в `ParsedBlock`, а `plan_block` компилирует этот блок в `Plan`. `Engine::render` принимает план и начальные связывания контекста и генерирует вызов `::otaru_protocol::render!`. Этот макрос разворачивает план в вызывающем крейте. Здесь получится сложение двух значений из `Duration::from_secs`. [Сгенерированный вызов и пути к протоколу](#протокол-раскрытия)

В `Engine::new` передаётся путь к этим макросам в вызывающем крейте. Поэтому крейту, который вызывает `seconds_expr!`, нужна зависимость от `otaru-protocol`. В этом примере список видимых внешних имён для `plan_block` и начальные связывания контекста для `render` пусты. [Настройка движка](examples/macros/src/lib.rs) · [Протокол раскрытия](crates/protocol/README.md)

### Создайте вызывающий крейт

Из папки `otaru-example-macros` создайте рядом исполняемый крейт.

```sh
cd ..
cargo new demo
cd demo
cargo add otaru-example-macros --path ../otaru-example-macros
cargo add otaru-protocol@0.2.0
```

Замените содержимое `demo/src/main.rs`.

```rust
use otaru_example_macros::seconds_expr;

fn main() {
    let delay = seconds_expr! { seconds 2 + seconds 3 };
    assert_eq!(delay.as_secs(), 5);
    println!("{} s", delay.as_secs());
}
```

Запустите `cargo run` из папки `demo`. Программа выведет `5 s`. [Вызывающий код](examples/src/bin/seconds.rs)

Чтобы добавить контекст в созданный проект, пройдите настройку крейта макроса и вызывающего крейта. [Регистрация ключа контекста](crates/context/README.md#register-a-context-key)

Для `twice`, суффиксов вызова и трансформаций используется макрос `time_expr!` из репозитория. Он добавляет расширения к `seconds_engine()`. Дальше показаны относящиеся к каждой теме методы, а полный код доступен по ссылкам.

## Скомпилируйте вложенный блок и посмотрите захваты

Запустите `cargo run --manifest-path examples/Cargo.toml --bin captures`. Операция `twice` вычисляет тело один раз и складывает результат с собой. В теле можно использовать другие операции DSL, в том числе `seconds`.

```rust
let (from_outer, from_literal) = time_expr! {
    let delay = seconds 2;
    (twice { delay + seconds 1 }, twice { seconds 2 })
};
```

### Как вложенный блок превращается в выражение

`Twice` реализует `Plugin<Parsed = Block>`. Когда `block_form` возвращает `true`, для операции действует тот же синтаксис инструкции, что и у блока Rust в фигурных скобках. `ParseContext::block(input)` разбирает содержимое скобок в `syn::Block` и распознаёт вложенные операции DSL. `Fragment::block(&body)` описывает этот блок для анализа, а `with_fragments` добавляет его к операции, чтобы плагин, обрабатывающий внешний блок, мог заглянуть во вложенный код.

В `lower` тело проходит путь `syn::Block → Plan → syn::Expr`.

- `cx.block_plan(body)` принимает разобранный `syn::Block`, компилирует вложенные операции в текущем контексте и возвращает `Plan` или ошибку.
- `cx.embed(plan)` превращает `Plan` в `syn::Expr`, который можно подставить в возвращаемое выражение Rust. Протокол раскрывает вложенный план именно в этой позиции.
- `cx.fresh_ident("twice_value")` создаёт имя для временной переменной. Сгенерированный Rust один раз вычисляет тело, сохраняет результат и складывает это значение с собой.

```rust
impl Plugin for Twice {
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
        if !input.peek(syn::token::Brace) {
            return Ok(None);
        }
        let body = cx.block(input)?;
        let fragment = Fragment::block(&body);
        Ok(Some(Operation::new(body).with_fragments([fragment])))
    }

    fn lower(&self, body: Block, cx: &mut CompileContext<'_>) -> Result<Expr> {
        if cx
            .engine()
            .config::<Settings>()
            .is_some_and(|settings| settings.report_captures)
        {
            report_captures(&body, cx)?;
        }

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

### Захваты, настройки и метаданные операции

- `engine.config_mut::<Settings>()` возвращает или создаёт настройки диалекта. В `lower` вызов `cx.engine().config::<Settings>()` читает флаг `report_captures`, который включает вывод при компиляции.
- `cx.captures(body)` собирает видимые внешние имена, явные записи и диагностики для непрозрачного синтаксиса. `require_complete()?` возвращает ошибку, если в отчёте есть такая диагностика.
- `cx.state::<BlocksSeen>()` читает счётчик, а `cx.set_state(BlocksSeen(count))` сохраняет его до конца текущего раскрытия макроса.
- `cx.parsed_operation(&expr.mac)` находит операцию по вложенному узлу вызова макроса. `annotation::<DurationLiteral>()` проверяет метку, которую оставил `Seconds::parse`.

```rust
fn report_captures(body: &Block, cx: &mut CompileContext<'_>) -> Result<()> {
    let captures = cx.captures(body).require_complete()?;
    let names: Vec<_> = captures.bindings.iter().map(ToString::to_string).collect();

    let count = cx.state::<BlocksSeen>().map_or(1, |state| state.0 + 1);
    cx.set_state(BlocksSeen(count));
    eprintln!("twice #{count} captures {names:?}");

    if let Some(Stmt::Expr(Expr::Macro(expr), None)) = body.stmts.last()
        && cx
            .parsed_operation(&expr.mac)
            .is_some_and(|operation| operation.annotation::<DurationLiteral>().is_some())
    {
        eprintln!("twice #{count} ends in a seconds literal");
    }
    Ok(())
}
```

`delay` объявлен внутри `time_expr!`, в области видимости вокруг первого блока `twice`. Поэтому `cx.captures(body)` видит его как внешнее связывание для этого блока. Имена из Rust-кода за пределами всего вызова `time_expr!` доступны анализу, когда макрос явно передаёт их вторым аргументом в `Engine::plan_block`.

У второго блока `twice` список захватов пуст, а у последней операции есть метка `DurationLiteral`. [Код анализа и аннотаций](examples/macros/src/plugins.rs) · [Вызывающий код](examples/src/bin/captures.rs)

## Добавьте аргумент после вызова

Запустите `cargo run --manifest-path examples/Cargo.toml --bin suffixes`. `register_suffix(By)` регистрирует обработчик для слова, которое возвращает `By::keyword()`. `closure::install(&mut engine)` регистрирует встроенный обработчик `with`.

```rust
let scaled = time_expr! { multiply(seconds 2) by 3 };
let adjusted = time_expr! { adjust(seconds 2) with |delay| { delay + seconds 1 } };
```

Парсер `ArgumentSuffix` для `by` получает токены после ключевого слова. `Ok(Some(expr))` добавляет аргумент к вызову, `Ok(None)` даёт попробовать другому обработчику, а `Err(error)` сообщает об ошибке ввода. Здесь `expr` — целое число. Через тот же механизм `with` передаёт замыкание, в теле которого работает DSL. [Реализация суффикса](examples/macros/src/plugins.rs) · [Вызывающий код](examples/src/bin/suffixes.rs)

```rust
impl ArgumentSuffix for By {
    fn keyword(&self) -> &'static str {
        "by"
    }

    fn parse(&self, input: ParseStream<'_>, _: &ParseContext<'_>) -> Result<Option<Expr>> {
        let factor = input.parse::<LitInt>()?;
        Ok(Some(parse_quote!(#factor)))
    }
}
```

## Преобразуйте выражение и задайте порядок плагинов

Запустите `cargo run --manifest-path examples/Cargo.toml --bin transforms`. Обе регистрации `TraceIf` реализуют `ExprTransform`. Метод `name()` задаёт имя для диагностики, `accepts` проверяет, что текущее выражение — `Expr::If`, а `transform` может изменить его или запланировать преобразование. В примере `cx.after_children` принимает замыкание, которое получит уже скомпилированное выражение и изменяемый `CompileContext`. Замыкание возвращает новое выражение с трассировкой.

```rust
impl ExprTransform for TraceIf {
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

Каждый вызов `register_transform` возвращает `PluginId`. `engine.before(inner, outer)` принимает эти идентификаторы и задаёт, что `inner` применяется первым, хотя зарегистрирован вторым.

```rust
let outer = engine.register_transform(TraceIf("outer"));
let inner = engine.register_transform(TraceIf("inner"));
engine.before(inner, outer)?;
```

Обе трансформации подходят одному выражению, поэтому граф должен задавать их порядок. Обратная связь создала бы цикл, и движок вернул бы ошибку. Вторая трансформация оборачивает результат первой, поэтому во время выполнения первой печатается метка `outer`, затем `inner`. [Настройка порядка](examples/macros/src/lib.rs) · [Вызывающий код](examples/src/bin/transforms.rs)

<a id="как-работать-с-контекстом"></a>

## Добавьте типизированный ключ контекста

Запустите `cargo run --manifest-path examples/Cargo.toml --bin context`. Здесь `context_engine()` использует `engine()` из крейта примеров, где уже зарегистрированы `seconds` и другие расширения. Затем он добавляет поддержку контекста.

- `context::compiler::install` регистрирует `#Key`, `call` и `with_context` и принимает путь к их вспомогательным макросам в вызывающем крейте.
- `contexts(&mut engine)` возвращает реестр ключей и схем этого движка. `register_key` задаёт имя, идентификатор, тип Rust и вспомогательные макросы для `Scale`. `register_schema` даёт имя набору ключей, которые получит функция.
- `context::declare_macros!` использует функцию настройки движка и экспортирует атрибут `#[contextual]` и блочный макрос `view!`.

Вызывающий крейт включает фичу `support` и экспортирует макрос поиска с тем же идентификатором ключа через `declare_context_key!`. [Настройка компилятора](examples/macros/src/lib.rs) · [Вызывающий код и поиск ключа](examples/src/bin/context.rs)

```rust
fn context_engine() -> Result<Engine> {
    use context::compiler::{
        ContextKey,
        contexts,
    };

    let mut engine = engine()?;
    context::compiler::install(&mut engine, parse_quote!(::otaru_context))?;
    let registry = contexts(&mut engine);
    registry.register_key(ContextKey {
        name: parse_quote!(Scale),
        id: parse_quote!("time::Scale"),
        ty: parse_quote!(u32),
        lookup: parse_quote!(crate::lookup_scale),
        pass: parse_quote!(crate::copy_scale),
        save: parse_quote!(crate::copy_scale),
        restore: parse_quote!(crate::copy_scale),
    })?;
    registry.register_schema("Scaled", &["Scale"])?;
    Ok(engine)
}

context::declare_macros!(
    context_engine,
    attribute_name = contextual,
    block_name = view
);
```

Функция с `#[contextual(context(Scaled))]` читает `#Scale`. Макрос поиска использует тот же идентификатор ключа, что и при регистрации. Макрос из поля `pass` передаёт текущее значение, `save` делает снимок для дальнейшего использования, а `restore` получает значение из снимка. Тип `u32` реализует `Copy`, поэтому в примере для всех трёх операций используется `copy_scale!`.

```rust
#[contextual(context(Scaled))]
pub fn scaled(delay: Duration) -> Duration {
    view! { delay * #Scale }
}
```

Выражение `call` передаёт текущий масштаб дополнительным аргументом Rust. Внутри `with_context` действует новое значение. Пример выведет `6 s, 12 s, 6 s`.

```rust
let (default, overridden, restored) = view!(context { Scale: 2 }, {
    let default = call delays::scaled(seconds 3);
    let overridden = with_context { Scale: 4 } {
        call delays::scaled(seconds 3)
    };
    let restored = call delays::scaled(seconds 3);
    (default, overridden, restored)
});
```

## Протокол раскрытия

### Что получает `render!`

Процедурный макрос может вернуть вызов другого макроса. Otaru использует это для двух этапов работы. Сначала движок собирает план из токенов. Затем Rust раскрывает сгенерированный вызов `render!` в вызывающем крейте. План описывает, какой код нужно сгенерировать, и может содержать решения, которые принимаются во время этого раскрытия.

Для выражения `2 + 3` вызов со стандартным путём к протоколу выглядит так. В примере этот вызов выполняется напрямую.

```rust
let direct = ::otaru_protocol::render! { context [] plan [raw { 2 + 3 }] };
```

`context []` — пустой контекст для раскрытия. `plan [raw { ... }]` содержит токены Rust, которые `render!` вставляет в итоговый блок. Выражение вычисляется в `5`. Для вложенной операции план может указать вспомогательный макрос, а для условного плана раскрытие может выбрать один из двух фрагментов. Все эти раскрытия происходят при компиляции Rust.

### Зачем передавать путь в движок

`Engine::new` получает путь, по которому Rust найдёт сгенерированные вызовы макросов **в вызывающем крейте**. Обычно это `::otaru_protocol`. Диалект может переэкспортировать те же макросы через свой фасад. Тогда приложению достаточно подключить фасад как одну зависимость. В примере роль фасада играет модуль.

```rust
mod dialect {
    pub use otaru_protocol as __protocol;
}
```

Процедурный макрос передаёт движку путь к этому переэкспорту.

```rust
#[proc_macro]
pub fn via_facade(input: TokenStream) -> TokenStream {
    let engine = Engine::new(parse_quote!(crate::dialect::__protocol));
    expand(input, Ok(engine))
}
```

```rust
let facade = via_facade! { 2 + 3 };
```

Движок генерирует вызов `crate::dialect::__protocol::render!`, и результат снова равен `5`. Это даёт автору диалекта возможность выбирать, где будут доступны вспомогательные макросы. [Реализация макроса](examples/macros/src/lib.rs) · [Вызывающий код](examples/src/bin/protocol.rs)

### Как подставить свой `render!`

По заданному пути можно разместить свой совместимый макрос. Например, обёртка может добавить трассировку в сгенерированный блок и передать тот же контекст и план стандартному макросу.

```rust
#[macro_export]
macro_rules! traced_render {
    (context $env:tt plan $plan:tt) => {{
        eprintln!("wrapper rendered a block");
        ::otaru_protocol::render! { context $env plan $plan }
    }};
}

mod traced_protocol {
    pub use crate::traced_render as render;
}
```

```rust
#[proc_macro]
pub fn via_wrapper(input: TokenStream) -> TokenStream {
    let engine = Engine::new(parse_quote!(crate::traced_protocol));
    expand(input, Ok(engine))
}
```

```rust
let wrapped = via_wrapper! { 2 + 3 };
```

Запустите `cargo run --manifest-path examples/Cargo.toml --bin protocol`. Обёртка добавляет сообщение `wrapper rendered a block` при выполнении сгенерированного кода. Все три выражения по-прежнему дают `5`.

В этом примере обёртка обрабатывает внешний вызов `render!`. Движок с плагинами, которые используют `CompileContext::embed`, также генерирует вызовы `__dsl_embed!`. Этот макрос раскрывает вложенный план в текущем контексте. Совместимая реализация должна предоставить макросы, которые вызывают движок и выбранные плагины, и понимать формат их планов. Новый формат потребует изменить и генерацию планов в движке. [Макросы протокола](crates/protocol/src/lib.rs) · [Запускаемый пример](examples/src/bin/protocol.rs)

### Выберите код по метаданным из другого крейта

Запустите `cargo run --manifest-path examples/Cargo.toml --bin metadata`. Этот пример использует диалект routes и два импортированных обработчика. Операция `get_route` проверяет HTTP-метод, объявленный сопутствующим макросом обработчика.

```rust
let methods = routes! { (get_route [live], get_route [update]) };
```

В `impl Plugin for GetRoute` вызов `Predicate::test` строит условие из пути к проверочному макросу и токенов, которые нужно ему передать. `Plan::raw` оборачивает готовые Rust-токены, например `true` или `false`, в план. `cx.choice_plan` принимает условие и два плана. Макрос раскрытия может выбрать ветку после проверки в вызывающем крейте. `embed` вставляет этот выбор в выражение, которое возвращает `lower`. Проверка работает и для `live`, импортированного под другим именем. Пример выведет `(true, false)`. [Код генерации](crates/engine/tests/fixtures/routes/macros/src/lib.rs) · [Вызывающий код и запрос метаданных](examples/src/bin/metadata.rs)

```rust
fn lower(&self, target: Self::Parsed, cx: &mut CompileContext) -> Result<Expr> {
    let predicate = Predicate::test(parse_quote!(crate::is_get), quote!(target [#target]));
    cx.embed(cx.choice_plan(predicate, Plan::raw(quote!(true)), Plan::raw(quote!(false))))
}
```

## Крейты

API компилятора и плагинов доступен через `otaru::prelude`. Крейту процедурного макроса нужна фича `compiler`, вызывающему крейту — `otaru-protocol`, а если сгенерированный код использует контекстные ключи, ещё `otaru-context` с фичей `support`. [API движка](crates/engine/README.md) · [Протокол раскрытия](crates/protocol/README.md) · [API контекста](crates/context/README.md)

Доступно по лицензии [MIT](LICENSE-MIT) или [Apache-2.0](LICENSE-APACHE) на выбор.

</details>
