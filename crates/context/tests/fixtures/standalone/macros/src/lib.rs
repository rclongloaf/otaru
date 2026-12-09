use proc_macro::TokenStream;
use quote::quote;

otaru_context::declare_key_macros!(
    Scale = otaru_example_context_keys::Scale,
    Locale = otaru_example_context_keys::Locale,
    Offset = otaru_example_context_keys::Offset,
);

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
