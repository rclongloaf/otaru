use proc_macro2::{
    Ident,
    TokenStream,
};
use quote::quote;
use syn::Path;

use crate::CompileContext;

/// A compile-time condition which may depend on metadata from other macros.
#[derive(Clone, Default)]
pub struct Predicate {
    always: bool,
    tests: Vec<Test>,
}

#[derive(Clone)]
enum Test {
    Probe {
        handler: Path,
        payload: TokenStream,
        identity: Option<String>,
    },
    Configured {
        alternatives: Vec<(TokenStream, Predicate)>,
        fallback: Predicate,
    },
    Error(TokenStream),
}

impl Test {
    fn identity(&self) -> Option<&str> {
        match self {
            Self::Probe { identity, .. } => identity.as_deref(),
            _ => None,
        }
    }

    fn emit(&self, cx: &CompileContext<'_>, name: &Ident) -> TokenStream {
        match self {
            Self::Probe {
                handler, payload, ..
            } => quote!(([probe [#name] [#handler] {#payload}])),
            Self::Configured {
                alternatives,
                fallback,
            } => {
                let selector = cx.fresh_ident("configured_predicate");
                let fallback = fallback.prepare(cx);
                let alternatives = alternatives.iter().map(|(attrs, test)| {
                    let test = test.prepare(cx);
                    quote!(({#attrs} #test))
                });
                quote!(([configured [#name #selector] fallback #fallback alternatives [#(#alternatives)*]]))
            }
            Self::Error(error) => quote!(([error [#name] {#error}])),
        }
    }
}

impl Predicate {
    pub fn known(value: bool) -> Self {
        Self {
            always: value,
            tests: Vec::new(),
        }
    }

    /// The handler takes `context`, `payload`, `then` and `state` and
    /// invokes the continuation in the same lexical scope.
    pub fn test(handler: Path, payload: TokenStream) -> Self {
        Self::single(Test::Probe {
            handler,
            payload,
            identity: None,
        })
    }

    /// Reuse a test with an equivalent identity within the same disjunction.
    pub fn test_once(handler: Path, payload: TokenStream, identity: String) -> Self {
        Self::single(Test::Probe {
            handler,
            payload,
            identity: Some(identity),
        })
    }

    /// Select a predicate with Rust configuration attributes.
    pub fn configured(alternatives: Vec<(TokenStream, Self)>, fallback: Self) -> Self {
        Self::single(Test::Configured {
            alternatives,
            fallback,
        })
    }

    /// Report a diagnostic if evaluation reaches this test.
    pub fn error(diagnostic: TokenStream) -> Self {
        Self::single(Test::Error(diagnostic))
    }

    fn single(test: Test) -> Self {
        Self {
            always: false,
            tests: vec![test],
        }
    }

    pub fn known_value(&self) -> Option<bool> {
        (self.always || self.tests.is_empty()).then_some(self.always)
    }

    pub fn or(&mut self, other: Self) {
        if other.always {
            *self = Self::known(true);
        } else if !self.always {
            for test in other.tests {
                if test
                    .identity()
                    .is_none_or(|id| !self.tests.iter().any(|other| other.identity() == Some(id)))
                {
                    self.tests.push(test);
                }
            }
        }
    }

    /// Prepare independent expansion steps and a reference to their result.
    /// No step expands the rest of the sequence.
    pub fn prepare(&self, cx: &CompileContext<'_>) -> TokenStream {
        match self.known_value() {
            Some(true) => quote!([yes]),
            Some(false) => quote!([no]),
            None => {
                let mut steps = TokenStream::new();
                let mut result = None;
                for test in &self.tests {
                    let name = cx.fresh_ident("predicate");
                    steps.extend(test.emit(cx, &name));
                    result = Some(if let Some(previous) = result {
                        let combined = cx.fresh_ident("combined_predicate");
                        steps.extend(quote!(([or [#combined #previous #name]])));
                        combined
                    } else {
                        name
                    });
                }
                quote!([prepared [#steps] [reference [#result]]])
            }
        }
    }
}
