use proc_macro2::TokenStream;
use quote::{
    ToTokens,
    quote,
};
use syn::{
    BoundLifetimes,
    Error,
    GenericParam,
    Ident,
    Lifetime,
    LifetimeParam,
    Path,
    Result,
    Token,
    Type,
    bracketed,
    ext::IdentExt,
    parenthesized,
    parse::{
        Parse,
        ParseStream,
    },
    punctuated::Punctuated,
};

use crate::schema::{
    self,
    Key,
};

#[derive(Default)]
pub(crate) struct Assignments(Punctuated<Assignment, Token![,]>);

struct Assignment {
    key: Path,
    lifetime: Option<Lifetime>,
}

impl Parse for Assignment {
    fn parse(input: ParseStream<'_>) -> Result<Self> {
        let key = input.call(Path::parse_mod_style)?;
        let lifetime = if input.peek(Token![=]) {
            input.parse::<Token![=]>()?;
            Some(input.parse()?)
        } else {
            None
        };
        Ok(Self { key, lifetime })
    }
}

impl Assignments {
    pub(crate) fn parse_option(input: ParseStream<'_>) -> Result<Option<Self>> {
        if !(input.peek(Ident) && input.peek2(syn::token::Paren))
            || input.fork().parse::<Ident>()? != "lifetimes"
        {
            return Ok(None);
        }
        input.parse::<Ident>()?;
        let content;
        parenthesized!(content in input);
        Ok(Some(Self(
            content.parse_terminated(Assignment::parse, Token![,])?,
        )))
    }

    pub(crate) fn resolve_schema<T: ToTokens>(
        input: ParseStream<'_>,
        support: &TokenStream,
        next: &str,
        parse: impl FnOnce(ParseStream<'_>) -> Result<T>,
    ) -> Result<TokenStream> {
        let terms = Punctuated::<Path, Token![+]>::parse_separated_nonempty(input)?;
        input.parse::<Token![,]>()?;
        let assignments = Self::parse_option(input)?;
        if assignments.is_some() {
            input.parse::<Token![,]>()?;
        }
        let payload = parse(input)?;
        schema::finish_input(input)?;
        Ok(assignments
            .unwrap_or_default()
            .resolve(support, next, &terms, quote!(#payload)))
    }

    pub(crate) fn resolve(
        &self,
        support: &TokenStream,
        next: &str,
        terms: &Punctuated<Path, Token![+]>,
        state: TokenStream,
    ) -> TokenStream {
        let keys: Vec<_> = self.0.iter().map(|entry| &entry.key).collect();
        let entries = self.0.iter().map(|entry| {
            let key = &entry.key;
            let assignment = entry.lifetime.as_ref().map(|lifetime| quote!(= #lifetime));
            quote!(#key #assignment)
        });
        schema::resolve(support, next, terms, &keys, quote!([#(#entries),*] #state))
    }
}

pub(crate) struct SignatureLifetimes {
    bindings: Vec<Option<NamedBorrow>>,
    introduced: Vec<Lifetime>,
}

struct NamedBorrow {
    path: Path,
    lifetime: Lifetime,
}

impl SignatureLifetimes {
    pub(crate) fn read(
        state: ParseStream<'_>,
        schemas: ParseStream<'_>,
        keys: &[Key],
    ) -> Result<Self> {
        let entries;
        bracketed!(entries in state);
        let entries = entries.parse_terminated(Assignment::parse, Token![,])?;
        let mut lifetimes = Self {
            bindings: (0..keys.len()).map(|_| None).collect(),
            introduced: Vec::new(),
        };
        for entry in entries {
            let [resolved] = &schema::keys(schemas)?[..] else {
                return Err(Error::new_spanned(
                    entry.key,
                    "expected a context key in lifetimes(...)",
                ));
            };
            let resolved = resolved.id.clone().with_path(&entry.key);
            let mut matching_index = None;
            for (index, key) in keys.iter().enumerate() {
                if key.id.clone().with_path(&key.path).matches(&resolved)? {
                    matching_index = Some(index);
                    break;
                }
            }
            let index = matching_index.ok_or_else(|| {
                Error::new_spanned(&entry.key, "lifetime key is not in this context schema")
            })?;
            if keys[index].layout != "shared" && keys[index].layout != "mutable" {
                return Err(Error::new_spanned(
                    entry.key,
                    "only shared and mutable context keys have a borrow lifetime",
                ));
            }
            if lifetimes.bindings[index].is_some() {
                return Err(Error::new_spanned(
                    entry.key,
                    "lifetime specified more than once for this context key",
                ));
            }
            let lifetime = if let Some(lifetime) = entry.lifetime {
                if lifetime.ident == "_" {
                    return Err(Error::new_spanned(lifetime, "expected a named lifetime"));
                }
                lifetime
            } else {
                let lifetime =
                    default_name(&entry.key.segments.last().expect("context key path").ident)?;
                if lifetimes
                    .introduced
                    .iter()
                    .any(|name| name.ident == lifetime.ident)
                {
                    return Err(Error::new_spanned(
                        &entry.key,
                        format!(
                            "default lifetime {lifetime} is used by another context key; specify a lifetime explicitly"
                        ),
                    ));
                }
                lifetimes.introduced.push(lifetime.clone());
                lifetime
            };
            lifetimes.bindings[index] = Some(NamedBorrow {
                path: entry.key,
                lifetime,
            });
        }
        Ok(lifetimes)
    }

    pub(crate) fn value_type(&self, index: usize, key: &Key, support: &TokenStream) -> Type {
        match &self.bindings[index] {
            Some(binding) => key.reference_type(support, &binding.path, Some(&binding.lifetime)),
            None => key.value_type(support),
        }
    }

    pub(crate) fn introduce(&self, params: &mut Punctuated<GenericParam, Token![,]>) -> Result<()> {
        for (index, lifetime) in self.introduced.iter().enumerate() {
            if params.iter().any(|param| matches!(param, GenericParam::Lifetime(param) if param.lifetime.ident == lifetime.ident)) {
                return Err(Error::new_spanned(lifetime, format!("lifetime {lifetime} is already declared; use an explicit lifetime assignment")));
            }
            params.insert(
                index,
                GenericParam::Lifetime(LifetimeParam::new(lifetime.clone())),
            );
        }
        Ok(())
    }

    pub(crate) fn introduce_bound(&self, bound: &mut Option<BoundLifetimes>) -> Result<()> {
        if !self.introduced.is_empty() {
            self.introduce(&mut bound.get_or_insert_with(BoundLifetimes::default).lifetimes)?;
        }
        Ok(())
    }
}

fn default_name(ident: &Ident) -> Result<Lifetime> {
    let mut name = String::new();
    let spelling = ident.unraw().to_string();
    let mut letters = spelling.chars().peekable();
    let mut previous: Option<char> = None;
    while let Some(letter) = letters.next() {
        if letter.is_uppercase()
            && previous.is_some_and(|prior| {
                prior.is_lowercase()
                    || prior.is_numeric()
                    || (prior.is_uppercase()
                        && letters.peek().is_some_and(|next| next.is_lowercase()))
            })
        {
            name.push('_');
        }
        name.extend(letter.to_lowercase());
        previous = Some(letter);
    }
    if name == "static" {
        return Err(Error::new_spanned(
            ident,
            "choose an explicit lifetime for this context key",
        ));
    }
    let mut lifetime: Lifetime = syn::parse_str(&format!("'{name}")).map_err(|_| {
        Error::new_spanned(ident, "choose an explicit lifetime for this context key")
    })?;
    lifetime.set_span(ident.span());
    Ok(lifetime)
}
