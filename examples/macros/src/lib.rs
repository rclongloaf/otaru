#![forbid(unsafe_code)]

mod plugins;

use otaru::prelude::{
    Engine,
    closure,
    context_dsl,
    finish,
};
use plugins::{
    By,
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

fn typed_engine() -> Result<Engine> {
    let mut engine = engine()?;
    context_dsl::compiler::install(&mut engine, parse_quote!(::otaru_context_dsl))?;
    Ok(engine)
}

context_dsl::declare_macros!(
    typed_engine,
    attribute_name = contextual,
    block_name = view,
    schema_resolver = __contextual_schema,
    macro_crate = ::otaru_example_macros,
);

#[proc_macro]
pub fn inherited_view(input: TokenStream) -> TokenStream {
    finish((|| {
        let engine = typed_engine()?;
        let block = engine.parse_block(input.into())?;
        let plan = engine.plan_block(block, Vec::new())?;
        let protocol = engine.protocol();
        Ok(parse_quote!(#protocol::render! { plan #plan }))
    })())
    .into()
}

context_dsl::declare_macros!(
    typed_engine,
    attribute_name = typed,
    block_name = typed_view,
    schema_resolver = __typed_schema,
    macro_crate = ::otaru_example_macros,
);

context_dsl::declare_macros!(
    typed_engine,
    attribute_name = localized,
    block_name = localized_view,
    schema_resolver = __localized_schema,
    macro_crate = ::otaru_example_macros,
);

otaru_context::declare_key_macros!(
    Scale = otaru_example_context_keys::Scale,
    Locale = otaru_example_context_keys::Locale,
    Offset = otaru_example_context_keys::Offset,
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_metadata_uses_the_installed_plugins() {
        let engine = typed_engine().unwrap();
        let metadata = context_dsl::compiler::dialect_metadata(&engine).unwrap();
        assert_eq!(metadata.version, 1);
        assert!(metadata.keywords.iter().any(|entry| entry.keyword == "by"
            && entry.position == otaru::prelude::KeywordPosition::ArgumentSuffix));
    }
}
