use std::collections::BTreeMap;

use otaru_engine::{
    CompileContext,
    ExprTransformPlugin,
    Plan,
    Predicate,
    Shadowing,
    TransformContext,
    binding_name,
    configuration_attributes,
};
use quote::quote;
use syn::{
    Error,
    Expr,
    Ident,
    Result,
    parse_quote,
};

#[derive(Clone)]
pub(crate) struct CallbackKey {
    pub fingerprint: u128,
    pub declaration: String,
    pub description: String,
    pub name: Ident,
}

#[derive(Clone)]
pub(crate) struct Callback {
    pub arity: usize,
    pub schema: Vec<CallbackKey>,
}

#[derive(Default)]
pub(crate) struct Callbacks(pub BTreeMap<String, Callback>);

pub(super) fn unshadowed(when: Predicate, shadowing: Shadowing) -> Predicate {
    match shadowing {
        Shadowing::None => when,
        Shadowing::Always => Predicate::known(false),
        Shadowing::Conditional(alternatives) => Predicate::configured(
            alternatives
                .into_iter()
                .map(|attrs| (quote!(#( #[#attrs] )*), Predicate::known(false)))
                .collect(),
            when,
        ),
    }
}

pub(super) fn callback_for<'a>(
    cx: &'a CompileContext<'_>,
    name: &Ident,
) -> Option<(&'a Callback, Predicate)> {
    let callback = cx.state::<Callbacks>()?.0.get(&binding_name(name))?;
    let enabled = unshadowed(Predicate::known(true), cx.input_shadowing(name));
    (enabled.known_value() != Some(false)).then_some((callback, enabled))
}

pub(super) struct LocalCallbacks;

impl ExprTransformPlugin for LocalCallbacks {
    fn name(&self) -> &'static str {
        "context callback calls"
    }

    fn accepts(&self, expr: &Expr, cx: &CompileContext<'_>) -> bool {
        let Expr::Call(call) = expr else { return false };
        let Expr::Path(path) = call.func.as_ref() else {
            return false;
        };
        path.path
            .get_ident()
            .is_some_and(|name| callback_for(cx, name).is_some())
    }

    fn transform(&self, expr: &mut Expr, transform: &mut TransformContext<'_, '_>) -> Result<()> {
        let Expr::Call(call) = expr else {
            return Ok(());
        };
        let Expr::Path(path) = call.func.as_ref() else {
            return Ok(());
        };
        let Some(name) = path.path.get_ident() else {
            return Ok(());
        };
        let Some((target, enabled)) = callback_for(transform.analysis(), name) else {
            return Ok(());
        };

        let arity = (call.args.len() != target.arity).then(|| {
            Error::new_spanned(
                &*call,
                format!("{name} expects {} ordinary argument(s)", target.arity),
            )
        });
        if enabled.known_value() == Some(true)
            && configuration_attributes(&call.attrs).is_empty()
            && let Some(error) = arity
        {
            return Err(error);
        }

        let name = name.clone();
        let target = target.clone();
        transform.after_children(move |expr, cx| {
            let Expr::Call(mut call) = expr else {
                return Err(Error::new_spanned(
                    expr,
                    "expected a callback call before injecting context",
                ));
            };
            let attrs = std::mem::take(&mut call.attrs);
            let plan = if let Some(error) = arity {
                Plan::raw(error.into_compile_error())
            } else {
                let args = call
                    .args
                    .iter()
                    .map(|arg| cx.lowered_expression(arg))
                    .collect::<Vec<_>>();
                let keys = target.schema.iter().map(|key| {
                    let fingerprint = key.fingerprint;
                    let declaration = &key.declaration;
                    let description = &key.description;
                    let name = &key.name;
                    quote!(((#fingerprint #declaration #description) [#name]))
                });
                let facade = super::support_path(cx.engine())?;
                Plan::emit(
                    parse_quote!(#facade::__otaru_local_call),
                    quote!(target [#name] args [#(#args)*] keys [#(#keys)*]),
                )
            };
            let plan = cx.choice_plan(enabled, plan, cx.lowered_expression(&Expr::Call(call)));
            let emitted = cx.embed(plan)?;
            if attrs.is_empty() {
                Ok(emitted)
            } else {
                Ok(parse_quote!(#(#attrs)* { #emitted }))
            }
        });
        Ok(())
    }
}
