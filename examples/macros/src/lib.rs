#![forbid(unsafe_code)]

mod plugins;

use otaru_context::declare_context_key;
use otaru_example_context_keys::{
    Locale,
    Offset,
    Scale,
};

declare_context_key!(Locale);
declare_context_key!(Offset);
declare_context_key!(Scale);

use otaru::prelude::{
    Engine,
    closure,
    context_dsl,
    finish,
};
use plugins::{
    By,
    Clamp,
    Seconds,
    Settings,
    TraceIf,
    Twice,
};
use proc_macro::TokenStream;
use syn::{
    Result,
    parse_quote,
};

fn seconds_engine() -> Result<Engine> {
    let mut engine = Engine::new(parse_quote!(::otaru_protocol));
    engine.register_prefix(Seconds)?;
    Ok(engine)
}

fn engine() -> Result<Engine> {
    let mut engine = seconds_engine()?;
    engine.register_prefix(Twice)?;
    engine.register_suffix(By)?;
    engine.register_suffix(Clamp)?;
    closure::install(&mut engine)?;
    engine.config_mut::<Settings>().report_captures = true;

    let outer = engine.register_transform(TraceIf("outer"));
    let inner = engine.register_transform(TraceIf("inner"));
    engine.before(inner, outer)?;
    Ok(engine)
}

fn expand(input: TokenStream, engine: Result<Engine>) -> TokenStream {
    finish((|| {
        let engine = engine?;
        let block = engine.parse_block(input.into())?;
        let plan = engine.plan_block(block, Vec::new())?;
        Ok(engine.render(&plan))
    })())
    .into()
}

#[proc_macro]
pub fn seconds_expr(input: TokenStream) -> TokenStream {
    expand(input, seconds_engine())
}

#[proc_macro]
pub fn time_expr(input: TokenStream) -> TokenStream {
    expand(input, engine())
}

#[proc_macro]
pub fn via_facade(input: TokenStream) -> TokenStream {
    let engine = Engine::new(parse_quote!(crate::dialect::__protocol));
    expand(input, Ok(engine))
}

#[proc_macro]
pub fn via_wrapper(input: TokenStream) -> TokenStream {
    let engine = Engine::new(parse_quote!(crate::traced_protocol));
    expand(input, Ok(engine))
}

fn context_engine() -> syn::Result<Engine> {
    let mut engine = Engine::new(parse_quote!(::otaru_protocol));
    context_dsl::compiler::install(&mut engine, parse_quote!(::otaru_context_dsl))?;
    Ok(engine)
}

context_dsl::declare_context_block_macro!(context_engine, custom_dsl);

fn typed_engine() -> Result<Engine> {
    let mut engine = engine()?;
    context_dsl::compiler::install(&mut engine, parse_quote!(::otaru_context_dsl))?;
    engine.register_prefix(ReadsScale)?;
    Ok(engine)
}

struct ReadsScale;

impl otaru::prelude::PrefixPlugin for ReadsScale {
    type Parsed = syn::Block;

    fn keyword(&self) -> &'static str {
        "reads_scale"
    }

    fn block_form(&self) -> bool {
        true
    }

    fn parse(
        &self,
        input: syn::parse::ParseStream<'_>,
        cx: &otaru::prelude::ParseContext<'_>,
    ) -> Result<Option<otaru::prelude::Operation<Self::Parsed>>> {
        cx.block(input)
            .map(otaru::prelude::Operation::new)
            .map(Some)
    }

    fn lower(
        &self,
        body: Self::Parsed,
        cx: &mut otaru::prelude::CompileContext<'_>,
    ) -> Result<syn::Expr> {
        use context_dsl::compiler::{
            ContextCompile,
            ContextKeyRef,
        };
        use otaru::prelude::Plan;

        let key = ContextKeyRef::of::<Scale>(parse_quote!(Scale));
        let predicate = cx.context_use(&parse_quote!(#body), &key);
        let plan = cx.choice_plan(
            predicate,
            Plan::raw(parse_quote!(true)),
            Plan::raw(parse_quote!(false)),
        );
        cx.embed(plan)
    }
}

context_dsl::declare_context_block_macro!(typed_engine, inherited_view);
context_dsl::declare_context_block_macro!(typed_engine, typed_view);
context_dsl::declare_context_block_macro!(typed_engine, localized_view);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_metadata_uses_the_installed_plugins() {
        let engine = typed_engine().unwrap();
        let metadata = context_dsl::compiler::dialect_metadata(&engine).unwrap();
        assert_eq!(metadata.version, 1);
        assert!(metadata.keywords.iter().any(|entry| entry.keyword == "by"
            && entry.position == otaru::prelude::KeywordPosition::Suffix));
    }

    #[test]
    fn context_calls_require_an_explicit_schema() {
        let engine = typed_engine().unwrap();
        let Err(error) = engine.parse_block("call scaled(3)".parse().unwrap()) else {
            panic!("expected an explicit schema diagnostic");
        };
        assert!(error.to_string().contains("call(Key + Set)"));
    }
}
