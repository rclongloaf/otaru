otaru_context::declare_context_key!(otaru_context_facade_fixture::Scale);

use proc_macro::TokenStream;
use quote::quote;

#[proc_macro]
pub fn inherited(input: TokenStream) -> TokenStream {
    let key: proc_macro2::TokenStream = input.into();
    quote! {
        ::otaru_context::with_current_context! {
            then [read_inherited] tail { key [#key] }
        }
    }
    .into()
}

otaru_context::declare_context_key!(otaru_context_facade_fixture::Slots);

fn lexical_engine() -> syn::Result<otaru_engine::Engine> {
    let mut engine =
        otaru_engine::Engine::new(syn::parse_quote!(::renamed_otaru::prelude::protocol));
    otaru_context_dsl::compiler::install(
        &mut engine,
        syn::parse_quote!(::renamed_otaru::prelude::context_dsl),
    )?;
    engine.register_prefix(Captures)?;
    Ok(engine)
}

otaru_context_dsl::declare_context_block_macro!(lexical_engine, lexical);

struct Captures;

impl otaru_engine::PrefixPlugin for Captures {
    type Parsed = syn::Block;

    fn keyword(&self) -> &'static str {
        "captures"
    }

    fn block_form(&self) -> bool {
        true
    }

    fn parse(
        &self,
        input: syn::parse::ParseStream<'_>,
        cx: &otaru_engine::ParseContext<'_>,
    ) -> syn::Result<Option<otaru_engine::Operation<Self::Parsed>>> {
        Ok(Some(otaru_engine::Operation::new(cx.block(input)?)))
    }

    fn lower(
        &self,
        body: Self::Parsed,
        cx: &mut otaru_engine::CompileContext<'_>,
    ) -> syn::Result<syn::Expr> {
        let plan =
            otaru_context_dsl::compiler::local_capture_plan(cx, &body, "cannot mutate a capture")?;
        cx.emit(
            &syn::parse_quote!(::otaru_context_renamed_facade_fixture::__capture_names),
            quote!(plan #plan),
        )
    }
}

#[cfg(test)]
#[test]
fn automatic_capture_rejects_an_opaque_macro_while_planning() {
    let result = otaru_context_dsl::frontend::expand_block(
        &lexical_engine().unwrap(),
        quote! { captures { opaque!(label) } },
    );
    assert!(
        result
            .unwrap_err()
            .to_string()
            .contains("automatic captures cannot inspect this macro; supply explicit inputs")
    );
}
