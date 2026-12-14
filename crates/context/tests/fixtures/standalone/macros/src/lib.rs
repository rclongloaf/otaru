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
