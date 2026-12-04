#![forbid(unsafe_code)]

mod plugins;

use otaru::prelude::{
    Engine,
    closure,
    context,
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
        Ok(engine.render(&plan, Default::default()))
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
