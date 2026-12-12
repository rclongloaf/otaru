use proc_macro2::TokenStream;
use quote::quote;
use syn::{
    Error,
    NamedArg,
    PathArguments,
    Result,
    ReturnType,
    Token,
    Type,
    TypeParamBound,
    parse_quote,
    punctuated::Punctuated,
};

use crate::schema::Key;

pub(super) struct CallbackSignature {
    pub receiver: TokenStream,
    pub inputs: Vec<Type>,
    pub output: ReturnType,
}

pub(super) fn callback_bounds(
    ty: &mut Type,
    generics: &mut syn::Generics,
    extra: &[Type],
) -> Result<CallbackSignature> {
    fn extend(
        bounds: &mut Punctuated<TypeParamBound, Token![+]>,
        extra: &[Type],
    ) -> Option<CallbackSignature> {
        for bound in bounds {
            let TypeParamBound::Trait(bound) = bound else {
                continue;
            };
            let Some(segment) = bound.path.segments.last_mut() else {
                continue;
            };
            let receiver = match segment.ident.to_string().as_str() {
                "Fn" => quote!(&self),
                "FnMut" => quote!(&mut self),
                "FnOnce" => quote!(self),
                _ => continue,
            };
            let PathArguments::Parenthesized(args) = &mut segment.arguments else {
                continue;
            };
            let signature = CallbackSignature {
                receiver,
                inputs: args.inputs.iter().map(|arg| arg.ty.clone()).collect(),
                output: args.output.clone(),
            };
            for context in extra {
                args.inputs.push(NamedArg {
                    attrs: Vec::new(),
                    name: None,
                    ty: context.clone(),
                });
            }
            return Some(signature);
        }
        None
    }

    match ty {
        Type::TraitObject(value) => {
            if let Some(signature) = extend(&mut value.bounds, extra) {
                return Ok(signature);
            }
        }
        Type::Reference(value) => return callback_bounds(&mut value.elem, generics, extra),
        Type::Paren(value) => return callback_bounds(&mut value.elem, generics, extra),
        Type::ImplTrait(value) => {
            if let Some(signature) = extend(&mut value.bounds, extra) {
                return Ok(signature);
            }
        }
        Type::FnPtr(value) => {
            let signature = CallbackSignature {
                receiver: quote!(&self),
                inputs: value.inputs.iter().map(|arg| arg.ty.clone()).collect(),
                output: value.output.clone(),
            };
            for ty in extra {
                value.inputs.push(parse_quote!(#ty));
            }
            return Ok(signature);
        }
        Type::Path(path) if let Some(name) = path.path.get_ident() => {
            if let Some(parameter) = generics
                .type_params_mut()
                .find(|param| &param.ident == name)
                && let Some(signature) = extend(&mut parameter.bounds, extra)
            {
                return Ok(signature);
            }
            if let Some(clause) = &mut generics.where_clause {
                for predicate in &mut clause.predicates {
                    if let syn::WherePredicate::Type(predicate) = predicate
                        && matches!(&predicate.bounded_ty, Type::Path(ty) if ty.path.is_ident(name))
                        && let Some(signature) = extend(&mut predicate.bounds, extra)
                    {
                        return Ok(signature);
                    }
                }
            }
        }
        Type::Path(path) => {
            let segment = path.path.segments.last_mut();
            if let Some(segment) = segment
                && matches!(segment.ident.to_string().as_str(), "Box" | "Rc" | "Arc")
                && let PathArguments::AngleBracketed(args) = &mut segment.arguments
                && let Some(syn::GenericArgument::Type(inner)) = args.args.first_mut()
            {
                return callback_bounds(inner, generics, extra);
            }
        }
        _ => {}
    }
    Err(Error::new_spanned(
        ty,
        "a callback with context needs a visible Fn, FnMut, FnOnce or fn signature",
    ))
}

pub(super) struct Callback {
    pub name: syn::Ident,
    pub keys: Vec<Key>,
}
