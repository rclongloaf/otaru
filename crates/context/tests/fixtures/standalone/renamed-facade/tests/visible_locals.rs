use renamed_otaru::prelude::context::{
    context,
    with_context,
};

mod facade {
    pub use dialect::lexical as custom_dsl;
    pub use renamed_otaru::prelude::context::with_visible_locals as query;
}

macro_rules! answer {
    (@otaru_visible_locals v1 locals [$($name:ident)*] input {$value:expr}) => {
        (&[$(stringify!($name),)*] as &[&str], $value)
    };
}

#[test]
fn selects_the_nearest_provider_across_a_renamed_dependency() {
    {
        macro_rules! __otaru_visible_locals {
            (v1 then [$($next:tt)+] tail $tail:tt) => {
                $($next)+! { @otaru_visible_locals v1 locals [outer] input $tail }
            };
        }
        assert_eq!(
            facade::query! { then [answer] tail { 3 } },
            (&["outer"][..], 3)
        );
        {
            macro_rules! __otaru_visible_locals {
                (v1 then [$($next:tt)+] tail $tail:tt) => {
                    $($next)+! { @otaru_visible_locals v1 locals [inner] input $tail }
                };
            }
            assert_eq!(
                facade::query! { then [answer] tail { 4 } },
                (&["inner"][..], 4)
            );
        }
        assert_eq!(
            facade::query! { then [answer] tail { 5 } },
            (&["outer"][..], 5)
        );
    }
}

macro_rules! names {
    () => {
        facade::query! { then [answer] tail { () } }.0
    };
}

#[context(support = ::renamed_otaru::prelude::context)]
fn captures_from_rust((title, _): (&str, ())) {
    let label = title.to_uppercase();
    assert_eq!(
        facade::custom_dsl! { captures { label.clone(); title } },
        &["label", "title"]
    );
    assert_eq!(
        facade::custom_dsl! { locals [label], { captures { label.clone(); title } } },
        &["label"]
    );
    assert_eq!(
        facade::query! { then [answer] tail { 1 } },
        (&["title", "label"][..], 1)
    );
    {
        let title = title.len();
        let _ = title;
        let inside = label.len();
        let _ = inside;
        assert_eq!(
            facade::query! { then [answer] tail { 2 } },
            (&["label", "title", "inside"][..], 2)
        );
    }
    assert_eq!(
        facade::query! { then [answer] tail { 3 } },
        (&["title", "label"][..], 3)
    );
}

#[test]
fn custom_dialect_resolves_captures_through_its_reexport() {
    captures_from_rust(("Hello", ()));
    let specified = "standalone";
    let _ = specified;
    assert_eq!(
        facade::custom_dsl! { context {}, [specified], { captures { specified } } },
        &["specified"]
    );
    assert!(facade::custom_dsl! { context {}, { captures { specified } } }.is_empty());
}

#[test]
fn nested_dialects_expand_independently_and_inherit_rust_names() {
    use dialect::lexical;

    let outer = 1;
    let _ = outer;
    let result = lexical!(context {}, [outer], {
        let label = 2;
        let _ = label;
        #[cfg(all())]
        let enabled = 3;
        let _ = enabled;
        #[cfg(any())]
        let disabled = 4;
        (
            lexical! { captures { label; outer; enabled; disabled } },
            facade::custom_dsl! { captures { enabled; label } },
            captures { outer; label; enabled; disabled },
        )
    });
    assert_eq!(
        result,
        (
            &["label", "outer", "enabled"][..],
            &["enabled", "label"][..],
            &["outer", "label", "enabled"][..],
        )
    );
}

#[test]
fn explicit_locals_inherit_an_open_context() {
    use otaru_example_context_keys::Scale;
    use otaru_example_macros::Scale;

    with_context! { new { Scale: 2 } {
        let label = String::from("Title");
        let _ = &label;
        let inherited = facade::custom_dsl! { locals [label,], { (captures { label }, #Scale) } };
        assert_eq!(inherited, (&["label"][..], 2));
        let overridden = with_context! { merge { Scale: 3 } {
            facade::custom_dsl! { locals [label], { (label.clone(), #Scale) } }
        }};
        assert_eq!(overridden, (String::from("Title"), 3));
        let empty = facade::custom_dsl! { locals [], { (captures { label }, #Scale) } };
        assert_eq!(empty, (&[][..], 2));
    }}
}

#[test]
fn contextual_closure_adds_its_parameters_to_inherited_locals() {
    use otaru_example_context_keys::Scale;
    use otaru_example_macros::Scale;

    let outer = 1;
    let _ = outer;
    let captured = facade::custom_dsl!(context { Scale: 2 }, [outer], {
        let callback = ctx(Scale) |value: u32| {
            let local = value + #Scale;
            let _ = local;
            captures { outer; value; local }
        };
        call(Scale) callback(3)
    });
    assert_eq!(captured, &["outer", "value", "local"]);
}

#[test]
fn deferred_writes_only_check_visible_bindings() {
    let value = 2;
    let _ = value;
    let captured = facade::custom_dsl!(context {}, [value], {
        captures {
            hidden = 3;
            let mut value = value;
            value += 1;
        }
    });
    assert_eq!(captured, &["value"]);
}

#[context(support = ::renamed_otaru::prelude::context)]
fn scopes_and_configuration(outer: u32) {
    #[cfg(any())]
    let disabled = ();
    #[cfg_attr(all(), cfg(any()))]
    let outer = "disabled shadow";
    assert_eq!(names!(), &["outer"]);
    assert_eq!(outer, 1);
    #[cfg(all())]
    let enabled = 2;
    #[cfg_attr(all(), cfg(all()))]
    let outer = outer + enabled;
    assert_eq!(names!(), &["enabled", "outer"]);
    assert_eq!(outer, 3);

    let expected = ["enabled", "outer"];
    let Some(value) = ({
        assert_eq!(names!(), &["enabled", "outer", "expected"]);
        Some(outer)
    }) else {
        assert_eq!(names!(), &["enabled", "outer", "expected"]);
        return;
    };
    assert_eq!(names!(), &["enabled", "outer", "expected", "value"]);
    assert_eq!(value, 3);
    assert_eq!(expected[0], "enabled");

    let closure = |(item,): (u32,)| (names!(), item);
    assert_eq!(
        closure((1,)).0,
        &["enabled", "outer", "expected", "value", "item"]
    );
    for (index, element) in [(0, 3)] {
        assert!(names!().ends_with(&["index", "element"]));
        assert_eq!(element - index, value);
    }
    if let Some(first) = Some(outer)
        && names!().ends_with(&["first"])
        && let Some(second) = Some(first + 1)
        && names!().ends_with(&["first", "second"])
    {
        assert!(names!().ends_with(&["first", "second"]));
        assert_eq!(second, 4);
    } else {
        assert!(names!().ends_with(&["closure"]));
        panic!("expected both conditions to match");
    }
    let mut next = Some(outer);
    while let Some(current) = next.take()
        && names!().ends_with(&["current"])
    {
        assert!(names!().ends_with(&["current"]));
        assert_eq!(current, outer);
    }
    let matched = match next.or(Some(outer)) {
        Some(bound) if names!().ends_with(&["bound"]) => (names!(), bound),
        _ => unreachable!(),
    };
    assert!(matched.0.ends_with(&["bound"]));
    assert_eq!(matched.1, outer);
    match Some(outer) {
        Some(bound)
            if names!().ends_with(&["bound"])
                && let Some(guarded) = Some(bound + 1)
                && names!().ends_with(&["bound", "guarded"]) =>
        {
            assert!(names!().ends_with(&["bound", "guarded"]));
            assert_eq!(guarded, 4);
        }
        _ => unreachable!(),
    }

    fn borrowed<'a>(value: &'a String, _: &[&str]) -> Option<&'a str> {
        Some(value.as_str())
    }
    if let Some(first) = Some(outer)
        && let Some(borrowed) = borrowed(&first.to_string(), names!())
    {
        assert_eq!(borrowed, "3");
    }

    fn nested((nested_arg,): (u32,)) -> &'static [&'static str] {
        let _ = nested_arg;
        names!()
    }
    #[context(support = ::renamed_otaru::prelude::context)]
    fn nested_contextual(argument: u32) -> &'static [&'static str] {
        let local = argument + 1;
        let _ = local;
        names!()
    }
    struct Item;
    impl Item {
        fn method(&self, method_arg: u32) -> &'static [&'static str] {
            let _ = method_arg;
            names!()
        }
    }
    assert_eq!(nested((outer,)), &["nested_arg"]);
    assert_eq!(nested_contextual(outer), &["argument", "local"]);
    assert_eq!(Item.method(outer), &["self", "method_arg"]);
    assert!(names!().ends_with(&["next", "matched"]));
}

#[test]
fn follows_rust_binding_scopes_and_configuration() {
    scopes_and_configuration(1);
}

mod runtime {
    pub use renamed_otaru::prelude::context::{
        __otaru_resolve_schemas,
        __otaru_resume_context,
        with_context,
    };
}

#[test]
fn profiles_the_function_without_a_dialect_host() {
    use std::cell::Cell;

    thread_local! {
        static DEPTH: Cell<u32> = const { Cell::new(0) };
    }

    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            DEPTH.set(DEPTH.get() - 1);
        }
    }
    fn profile(name: &str) -> Guard {
        assert!(name.ends_with("::profiled"));
        DEPTH.set(DEPTH.get() + 1);
        Guard
    }

    #[context(support = crate::runtime, profile = profile)]
    fn profiled(value: u32) -> u32 {
        assert_eq!(DEPTH.get(), 1);
        assert_eq!(names!(), &["value"]);
        value + 1
    }

    assert_eq!(profiled(7), 8);
    assert_eq!(DEPTH.get(), 0);
}
