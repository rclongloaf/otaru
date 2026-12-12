use crate::{
    Engine,
    captures,
};
use quote::quote;
use syn::parse_quote;

#[test]
fn bare_engine_compiles_rust_without_a_context_frontend() {
    let engine = Engine::new(parse_quote!(::custom_protocol));
    let block = engine
        .parse_block(quote! { let scope = 4; scope + 3 })
        .unwrap();
    let plan = engine.plan_block(block, Vec::new()).unwrap();
    assert!(quote!(#plan).to_string().contains("scope + 3"));
    let call: proc_macro2::TokenStream = "call render()".parse().unwrap();
    assert!(engine.parse_block(call).is_err());
    let rust: proc_macro2::TokenStream = "match input { item @ Some(_) => item, _ => None }"
        .parse()
        .unwrap();
    assert!(engine.parse_block(rust).is_ok());
}

#[test]
fn ordinary_binding_analysis_is_independent_of_the_dialect() {
    let block = parse_quote!({
        let closure = |offset| offset + scale;
        closure(value)
    });
    let visible = ["offset", "scale", "value"]
        .into_iter()
        .map(str::to_owned)
        .collect();
    let names = captures(&block, visible)
        .require_complete()
        .unwrap()
        .bindings;
    assert_eq!(
        names.iter().map(ToString::to_string).collect::<Vec<_>>(),
        ["scale", "value"]
    );
}

#[test]
fn match_guards_capture_outer_names_without_leaking_local_bindings() {
    let block = parse_quote!({
        match input {
            Some(item)
                if {
                    let fallback = item;
                    fallback > limit
                } =>
            {
                item + fallback
            }
            _ => item,
        }
    });
    let visible = ["input", "item", "fallback", "limit"]
        .into_iter()
        .map(str::to_owned)
        .collect();
    let captures = captures(&block, visible).require_complete().unwrap();
    assert_eq!(
        captures
            .bindings
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        ["input", "limit", "fallback", "item"]
    );
}

struct NumberParser(Option<u8>);

impl crate::PrefixPlugin for NumberParser {
    type Parsed = u8;
    fn keyword(&self) -> &'static str {
        "number"
    }

    fn parse(
        &self,
        input: syn::parse::ParseStream<'_>,
        _parser: &crate::ParseContext<'_>,
    ) -> syn::Result<Option<crate::Operation<u8>>> {
        let Some(value) = self.0 else { return Ok(None) };
        let _: syn::Token![!] = input.parse()?;
        Ok(Some(crate::Operation::new(value)))
    }

    fn lower(&self, value: u8, _: &mut crate::CompileContext<'_>) -> syn::Result<syn::Expr> {
        Ok(parse_quote!(#value))
    }
}

#[test]
fn the_graph_orders_competing_parsers_and_rejects_cycles() {
    let mut engine = Engine::new(parse_quote!(::custom_protocol));
    let first = engine.register_prefix(NumberParser(Some(1))).unwrap();
    let second = engine.register_prefix(NumberParser(None)).unwrap();
    let third = engine.register_prefix(NumberParser(Some(3))).unwrap();
    let Err(error) = engine.parse_block(quote!(number!)) else {
        panic!("expected ordering error");
    };
    assert!(error.to_string().contains("set the order"));
    engine.before(second, third).unwrap();
    engine.before(third, first).unwrap();
    assert!(
        engine
            .before(first, second)
            .unwrap_err()
            .to_string()
            .contains("cycle")
    );
    let block = engine.parse_block(quote!(number!)).unwrap();
    let plan = engine.plan_block(block, Vec::new()).unwrap();
    assert!(quote!(#plan).to_string().contains("3u8"));
    assert!(engine.parse_block(quote!(number)).is_err());
}

#[test]
fn parsed_operations_belong_to_their_engine() {
    let mut first = Engine::new(parse_quote!(::custom_protocol));
    let first_prefix = first.register_prefix(NumberParser(Some(1))).unwrap();
    let mut second = Engine::new(parse_quote!(::custom_protocol));
    second.register_prefix(NumberParser(Some(2))).unwrap();

    let block = first.parse_block(quote!(number!)).unwrap();
    let Err(error) = second.plan_block(block.clone(), Vec::new()) else {
        panic!("a different engine accepted a parsed operation");
    };
    assert!(error.to_string().contains("active DSL prefix"));

    first
        .replace_prefix(first_prefix, NumberParser(Some(3)))
        .unwrap();
    let Err(error) = first.plan_block(block, Vec::new()) else {
        panic!("a replacement prefix accepted another plugin's operation");
    };
    assert!(error.to_string().contains("active DSL prefix"));
}

struct UnwrapParens;

impl crate::ExprTransformPlugin for UnwrapParens {
    fn name(&self) -> &'static str {
        "unwrap_parens"
    }

    fn accepts(&self, expr: &syn::Expr, _: &crate::CompileContext<'_>) -> bool {
        matches!(expr, syn::Expr::Paren(_))
    }

    fn transform(
        &self,
        expr: &mut syn::Expr,
        _: &mut crate::TransformContext<'_, '_>,
    ) -> syn::Result<()> {
        while let syn::Expr::Paren(paren) = expr {
            *expr = *std::mem::replace(&mut paren.expr, Box::new(parse_quote!(())));
        }
        Ok(())
    }
}

struct TraceBranches;

impl crate::ExprTransformPlugin for TraceBranches {
    fn name(&self) -> &'static str {
        "trace_branches"
    }

    fn accepts(&self, expr: &syn::Expr, _: &crate::CompileContext<'_>) -> bool {
        matches!(expr, syn::Expr::If(_))
    }

    fn transform(
        &self,
        expr: &mut syn::Expr,
        _: &mut crate::TransformContext<'_, '_>,
    ) -> syn::Result<()> {
        let syn::Expr::If(branch) = expr else {
            unreachable!();
        };
        branch.then_branch.stmts.insert(0, parse_quote!(trace();));
        Ok(())
    }
}

#[test]
fn transforms_match_the_expression_produced_by_earlier_plugins() {
    let mut engine = Engine::new(parse_quote!(::custom_protocol));
    let trace = engine.register_transform(TraceBranches);
    let unwrap = engine.register_transform(UnwrapParens);
    engine.before(unwrap, trace).unwrap();
    let block = engine
        .parse_block(quote!((if flag { 1 } else { 0 })))
        .unwrap();
    let plan = engine.plan_block(block, Vec::new()).unwrap();
    assert!(
        quote!(#plan)
            .to_string()
            .contains("if flag { trace () ; 1 }")
    );
}

#[test]
fn a_child_plan_cannot_consume_an_error_from_a_sibling() {
    struct Fails;
    impl crate::PrefixPlugin for Fails {
        type Parsed = ();
        fn keyword(&self) -> &'static str {
            "invalid"
        }
        fn parse(
            &self,
            _: syn::parse::ParseStream<'_>,
            _: &crate::ParseContext<'_>,
        ) -> syn::Result<Option<crate::Operation<()>>> {
            Ok(Some(crate::Operation::new(())))
        }
        fn lower(&self, (): (), _: &mut crate::CompileContext<'_>) -> syn::Result<syn::Expr> {
            Err(syn::Error::new(
                proc_macro2::Span::call_site(),
                "invalid sibling",
            ))
        }
    }

    struct Child;
    impl crate::PrefixPlugin for Child {
        type Parsed = syn::Block;
        fn keyword(&self) -> &'static str {
            "child"
        }
        fn parse(
            &self,
            input: syn::parse::ParseStream<'_>,
            cx: &crate::ParseContext<'_>,
        ) -> syn::Result<Option<crate::Operation<Self::Parsed>>> {
            Ok(Some(crate::Operation::new(cx.block(input)?)))
        }
        fn lower(
            &self,
            block: syn::Block,
            cx: &mut crate::CompileContext<'_>,
        ) -> syn::Result<syn::Expr> {
            match cx.block_plan(block) {
                Ok(plan) => cx.embed(plan),
                Err(_) => Ok(parse_quote!(0)),
            }
        }
    }

    let mut engine = Engine::new(parse_quote!(::custom_protocol));
    engine.register_prefix(Fails).unwrap();
    engine.register_prefix(Child).unwrap();
    let parsed = engine.parse_block(quote!(invalid; child { 1 })).unwrap();
    let Err(error) = engine.plan_block(parsed, Vec::new()) else {
        panic!("lowering lost a diagnostic");
    };
    assert_eq!(error.to_string(), "invalid sibling");
}

struct Keyword(&'static str);

impl crate::PrefixPlugin for Keyword {
    type Parsed = ();

    fn keyword(&self) -> &'static str {
        self.0
    }

    fn parse(
        &self,
        _: syn::parse::ParseStream<'_>,
        _: &crate::ParseContext<'_>,
    ) -> syn::Result<Option<crate::Operation<()>>> {
        Ok(None)
    }

    fn lower(&self, (): (), _: &mut crate::CompileContext<'_>) -> syn::Result<syn::Expr> {
        unreachable!()
    }
}

impl crate::SuffixPlugin for Keyword {
    type Parsed = ();

    fn keyword(&self) -> &'static str {
        self.0
    }

    fn parse(
        &self,
        _: syn::parse::ParseStream<'_>,
        _: &crate::ParseContext<'_>,
    ) -> syn::Result<Option<()>> {
        Ok(None)
    }

    fn lower(&self, _: syn::Expr, (): (), _: &crate::ParseContext<'_>) -> syn::Result<syn::Expr> {
        unreachable!()
    }
}

#[test]
fn grammar_tokens_cannot_be_registered_as_dsl_keywords() {
    let mut engine = Engine::new(parse_quote!(::custom_protocol));
    let prefix = engine.register_prefix(NumberParser(Some(1))).unwrap();
    for keyword in [
        "@",
        "?",
        "if",
        "gen",
        "union",
        "macro_rules",
        "r#match",
        "two words",
    ] {
        assert!(
            engine.register_prefix(Keyword(keyword)).is_err(),
            "{keyword}"
        );
        assert!(
            engine.replace_prefix(prefix, Keyword(keyword)).is_err(),
            "{keyword}"
        );
        assert!(
            engine.register_suffix(Keyword(keyword)).is_err(),
            "{keyword}"
        );
    }
    engine.register_prefix(Keyword("#")).unwrap();
    assert!(engine.register_suffix(Keyword("#")).is_err());
    engine.register_suffix(Keyword("with")).unwrap();

    let block = engine
        .parse_block(quote!(match input {
            item @ Some(_) => (item, number!),
            _ => (None, 0),
        }))
        .unwrap();
    let plan = engine.plan_block(block, Vec::new()).unwrap();
    assert!(quote!(#plan).to_string().contains("item @ Some (_)"));
    assert!(quote!(#plan).to_string().contains("1u8"));
}

#[test]
fn control_head_conflicts_follow_active_keyword_registrations() {
    let assert_reserved = |engine: &Engine, tokens, keyword| {
        let Err(error) = engine.parse_block(tokens) else {
            panic!("expected a reserved name diagnostic for `{keyword}`");
        };
        assert_eq!(
            error.to_string(),
            format!("the name `{keyword}` is reserved by this DSL here")
        );
    };
    let mut engine = Engine::new(parse_quote!(::custom_protocol));
    let prefix_usage = quote!(if prefix_word { 1 } else { 0 });
    let suffix_usage = quote!(while suffix_word {});
    let replacement_usage = quote!(match replacement {
        _ => (),
    });
    engine.parse_block(prefix_usage.clone()).unwrap();

    let prefix = engine.register_prefix(Keyword("prefix_word")).unwrap();
    assert_reserved(&engine, prefix_usage.clone(), "prefix_word");

    let suffix = engine.register_suffix(Keyword("suffix_word")).unwrap();
    assert_reserved(&engine, suffix_usage.clone(), "suffix_word");
    let shared = engine.register_suffix(Keyword("prefix_word")).unwrap();
    engine
        .replace_prefix(prefix, Keyword("replacement"))
        .unwrap();
    assert_reserved(&engine, replacement_usage.clone(), "replacement");
    assert_reserved(&engine, prefix_usage.clone(), "prefix_word");

    assert!(engine.remove(shared));
    engine.parse_block(prefix_usage).unwrap();
    assert!(engine.remove(prefix));
    engine.parse_block(replacement_usage).unwrap();
    assert!(engine.remove(suffix));
    engine.parse_block(suffix_usage).unwrap();
}

#[test]
fn callback_boundary_checks_suffix_arguments_in_their_rust_scope() {
    struct Argument;
    impl crate::SuffixPlugin for Argument {
        type Parsed = syn::Expr;

        fn keyword(&self) -> &'static str {
            "argument"
        }

        fn parse(
            &self,
            input: syn::parse::ParseStream<'_>,
            cx: &crate::ParseContext<'_>,
        ) -> syn::Result<Option<syn::Expr>> {
            let tokens = cx.normalize_parenthesized(input)?;
            cx.rewrite_expression(syn::parse2(tokens)?).map(Some)
        }

        fn lower(
            &self,
            left: syn::Expr,
            right: syn::Expr,
            cx: &crate::ParseContext<'_>,
        ) -> syn::Result<syn::Expr> {
            cx.append_call_argument(left, right)
        }
    }

    let mut engine = Engine::new(parse_quote!(::custom_protocol));
    engine.register_suffix(Argument).unwrap();
    for (tokens, crosses) in [
        (quote!(f(return 1)), true),
        (quote!(f() argument(return 1)), true),
        (quote!(value.f() argument(result?)), true),
        (quote!(f() argument(|| { return 1 })), false),
        (
            quote!('local: loop { f() argument(break 'local 1); }),
            false,
        ),
    ] {
        let block = engine.parse_block(tokens).unwrap();
        let result = crate::bindings::check_boundary_in(&block.block, &block.arena);
        assert_eq!(result.is_err(), crosses);
        if let Err(error) = result {
            assert!(error.to_string().contains("generated callback boundary"));
        }
    }
}

#[test]
fn suffixes_rewrite_operands_at_postfix_precedence() {
    struct Rewrite(&'static str);

    impl crate::SuffixPlugin for Rewrite {
        type Parsed = syn::LitInt;

        fn keyword(&self) -> &'static str {
            self.0
        }

        fn parse(
            &self,
            input: syn::parse::ParseStream<'_>,
            _: &crate::ParseContext<'_>,
        ) -> syn::Result<Option<Self::Parsed>> {
            input.parse().map(Some)
        }

        fn lower(
            &self,
            left: syn::Expr,
            right: Self::Parsed,
            _: &crate::ParseContext<'_>,
        ) -> syn::Result<syn::Expr> {
            if self.0 == "plus" {
                Ok(parse_quote!(#left + #right))
            } else {
                Ok(parse_quote!(wrapper(#left, #right)))
            }
        }
    }

    let mut engine = Engine::new(parse_quote!(::custom_protocol));
    engine.register_suffix(Rewrite("wrap")).unwrap();
    engine.register_suffix(Rewrite("plus")).unwrap();
    let ordinary: proc_macro2::TokenStream = "fn wrap() {} wrap()".parse().unwrap();
    for (input, expected) in [
        (quote!(a + b wrap 1), quote!(a + wrapper(b, 1))),
        (quote!((a + b) wrap 1), quote!(wrapper((a + b), 1))),
        (quote!(a wrap 1 wrap 2), quote!(wrapper(wrapper(a, 1), 2))),
        (quote!(f(x).field wrap 1), quote!(wrapper(f(x).field, 1))),
        (quote!(call!() wrap 1), quote!(wrapper(call!(), 1))),
        (quote!([x][0] wrap 1), quote!(wrapper([x][0], 1))),
        (quote!(value.wrap(1) + wrap), quote!(value.wrap(1) + wrap)),
        (quote!(({ a }) wrap 1), quote!(wrapper(({ a }), 1))),
        (quote!(a * b plus 1), quote!(a * (b + 1))),
        (ordinary.clone(), ordinary),
    ] {
        let block = engine
            .parse_block(input.clone())
            .unwrap_or_else(|error| panic!("{input}: {error}"))
            .block;
        let expected = quote!({ #expected });
        assert_eq!(quote!(#block).to_string(), expected.to_string(), "{input}");
    }
}

#[test]
fn assignment_and_capture_use_the_same_rust_bindings() {
    let block = parse_quote!({
        (r#a, b) = (b, a);
    });
    let names = ["a".to_owned(), "b".to_owned()].into_iter().collect();
    let analysis = captures(&block, names);
    assert_eq!(analysis.bindings.len(), 2);
    assert_eq!(analysis.writes.len(), 2);
    assert!(
        crate::check_boundary(&parse_quote!({
            fn nested() {
                return;
            }
            nested();
        }))
        .is_ok()
    );
}
