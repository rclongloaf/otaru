//! Token templates for the late, declarative part of code generation.

use std::sync::atomic::{
    AtomicUsize,
    Ordering,
};

use crate::marker::Marker;
use proc_macro2::{
    Group,
    TokenStream,
    TokenTree,
};
use quote::{
    ToTokens,
    format_ident,
    quote,
};

/// A compiled Rust fragment. The token representation is encoded only when
/// handed to a renderer, so callers can compose plans without reparsing them.
#[derive(Clone)]
pub struct Plan {
    body: PlanBody,
}

#[derive(Clone)]
enum PlanBody {
    Fragments(Vec<Piece>),
    Decision {
        predicate: TokenStream,
        yes: Box<Plan>,
        no: Box<Plan>,
    },
}

#[derive(Clone)]
enum Piece {
    Rust(TokenStream),
    Operation(Emission),
    Group(Group, Vec<Piece>),
}

#[derive(Clone)]
struct Emission {
    pub handler: syn::Path,
    pub payload: TokenStream,
}

pub(crate) struct Emissions {
    owner: usize,
    records: Vec<Emission>,
}

impl Default for Emissions {
    fn default() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        Self {
            owner: NEXT.fetch_add(1, Ordering::Relaxed),
            records: Vec::new(),
        }
    }
}

impl Emissions {
    pub fn push(&mut self, handler: syn::Path, payload: TokenStream) -> Marker {
        let marker = Marker {
            owner: self.owner,
            index: self.records.len(),
        };
        self.records.push(Emission { handler, payload });
        marker
    }
}

fn pieces(tokens: TokenStream, emissions: &Emissions) -> Vec<Piece> {
    let mut result = Vec::new();
    let mut rust = TokenStream::new();
    let mut stream = tokens.into_iter().peekable();
    while let Some(token) = stream.next() {
        if matches!(&token, TokenTree::Ident(name) if name == "__dsl_emission")
            && matches!(stream.peek(), Some(TokenTree::Punct(punct)) if punct.as_char() == '!')
        {
            let bang = stream.next().unwrap();
            let argument = stream.next();
            if let Some(emission) = argument
                .as_ref()
                .and_then(|token| marker_emission(token, emissions))
            {
                if !rust.is_empty() {
                    result.push(Piece::Rust(std::mem::take(&mut rust)));
                }
                result.push(Piece::Operation(emission.clone()));
            } else {
                rust.extend([token, bang]);
                rust.extend(argument);
            }
        } else if let TokenTree::Group(group) = &token {
            let children = pieces(group.stream(), emissions);
            if has_operations(&children) {
                if !rust.is_empty() {
                    result.push(Piece::Rust(std::mem::take(&mut rust)));
                }
                result.push(Piece::Group(group.clone(), children));
            } else {
                rust.extend([token]);
            }
        } else {
            rust.extend([token]);
        }
    }
    if !rust.is_empty() {
        result.push(Piece::Rust(rust));
    }
    result
}

fn marker_emission<'a>(argument: &TokenTree, emissions: &'a Emissions) -> Option<&'a Emission> {
    let TokenTree::Group(argument) = argument else {
        return None;
    };
    let (marker, rest) = Marker::split(argument.stream())?;
    if marker.owner != emissions.owner || !rest.is_empty() {
        return None;
    }
    emissions.records.get(marker.index)
}

#[derive(Default)]
struct Template {
    parameters: TokenStream,
    arguments: TokenStream,
    next_parameter: usize,
}

impl Template {
    // Keep source tokens in macro arguments so even an inner macro's `$`
    // tokens are forwarded as-is instead of becoming template variables.
    fn parameter(&mut self, tokens: impl ToTokens) -> TokenStream {
        let name = format_ident!("part_{}", self.next_parameter);
        self.next_parameter += 1;
        self.parameters.extend(quote!({$($#name:tt)*}));
        self.arguments.extend(quote!({#tokens}));
        quote!($($#name)*)
    }

    fn body(&mut self, parts: &[Piece]) -> TokenStream {
        parts
            .iter()
            .map(|part| match part {
                Piece::Rust(rust) => self.parameter(rust),
                Piece::Operation(Emission { handler, payload }) => {
                    let handler = self.parameter(handler);
                    let payload = self.parameter(payload);
                    quote!(#handler! { context $environment payload {#payload} })
                }
                Piece::Group(source, parts) => {
                    let mut group = Group::new(source.delimiter(), self.body(parts));
                    group.set_span(source.span());
                    TokenTree::Group(group).into()
                }
            })
            .collect()
    }
}

impl Plan {
    pub fn raw(tokens: TokenStream) -> Self {
        Self {
            body: PlanBody::Fragments(vec![Piece::Rust(tokens)]),
        }
    }

    pub fn emit(handler: syn::Path, payload: TokenStream) -> Self {
        Self {
            body: PlanBody::Fragments(vec![Piece::Operation(Emission { handler, payload })]),
        }
    }

    pub(crate) fn from_rust(tokens: TokenStream, emissions: &Emissions) -> Self {
        Self {
            body: PlanBody::Fragments(pieces(tokens, emissions)),
        }
    }

    pub(crate) fn has_emissions(&self) -> bool {
        match &self.body {
            PlanBody::Fragments(pieces) => has_operations(pieces),
            PlanBody::Decision { .. } => true,
        }
    }

    pub(crate) fn decision(predicate: TokenStream, yes: Plan, no: Plan) -> Self {
        Self {
            body: PlanBody::Decision {
                predicate,
                yes: Box::new(yes),
                no: Box::new(no),
            },
        }
    }
}

impl ToTokens for Plan {
    fn to_tokens(&self, output: &mut TokenStream) {
        let pieces = match &self.body {
            PlanBody::Fragments(pieces) => pieces,
            PlanBody::Decision { predicate, yes, no } => {
                output.extend(quote!([decision #predicate #yes #no]));
                return;
            }
        };
        if pieces.iter().any(|piece| matches!(piece, Piece::Group(..))) {
            let mut template = Template::default();
            let body = template.body(pieces);
            let Template {
                parameters,
                arguments,
                ..
            } = template;
            output.extend(quote!([template ($environment:tt #parameters) {#body} [#arguments]]));
        } else if has_operations(pieces) {
            let mut flat = TokenStream::new();
            let mut prefix = TokenStream::new();
            for part in pieces {
                match part {
                    Piece::Rust(rust) => prefix.extend(rust.clone()),
                    Piece::Operation(Emission { handler, payload }) => {
                        flat.extend(quote!(({#prefix} [#handler] {#payload})));
                        prefix = TokenStream::new();
                    }
                    Piece::Group(..) => unreachable!(),
                }
            }
            output.extend(quote!([flat #flat {#prefix}]));
        } else {
            let tokens = pieces.iter().filter_map(|piece| match piece {
                Piece::Rust(tokens) => Some(tokens),
                _ => None,
            });
            output.extend(quote!([raw {#(#tokens)*}]));
        }
    }
}

fn has_operations(parts: &[Piece]) -> bool {
    parts.iter().any(|part| !matches!(part, Piece::Rust(_)))
}
