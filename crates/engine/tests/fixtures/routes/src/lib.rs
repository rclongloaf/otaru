#[cfg(test)]
mod tests {
    use route_handlers::{
        health as live,
        update,
    };
    use route_macros::routes;

    #[macro_export]
    macro_rules! is_get {
        (context $env:tt payload { target $target:tt } then $next:tt state $state:tt) => {
            ::otaru_protocol::query! {
                target $target topic http_method then [$crate::is_get]
                state { then $next state $state }
            }
        };
        (state { then [$($next:tt)+] state $state:tt } answer GET) => {
            $($next)+! { result yes state $state }
        };
        (state { then [$($next:tt)+] state $state:tt } answer POST) => {
            $($next)+! { result no state $state }
        };
    }

    #[test]
    fn runs_both_transforms_and_resolves_imported_metadata() {
        let mut events = Vec::new();
        let routes = routes! {
            let enabled = true;
            if enabled {
                (get_route [live], get_route [update])
            } else {
                (false, false)
            }
        };
        assert_eq!(routes, (true, false));
        assert_eq!(events, [2, 1]);
    }

    #[test]
    fn trailing_closures_work_in_a_standalone_dialect() {
        fn apply(input: u32, callback: impl FnOnce(u32) -> u32) -> u32 {
            callback(input)
        }

        let result = routes! { apply(21) with |n| { n * 2 } };
        assert_eq!(result, 42);
    }

    #[test]
    fn an_initializer_with_dsl_can_borrow_an_array_element() {
        let mut values = [String::from("a"), String::from("b")];
        routes! {
            let ref mut value = values[(!get_route [live]) as usize];
            value.push('!');
        }
        assert_eq!(values, ["a!", "b"]);
    }

    #[test]
    fn a_route_operation_can_be_the_left_operand_of_a_match_arm() {
        let value = routes! {
            match () { () => get_route [live] as u8 + 2 }
        };
        assert_eq!(value, 3);
    }

    #[test]
    fn a_plugin_can_own_raw_tokens_that_other_plugins_would_reject() {
        let raw = routes! { literal { get_route [@] } };
        assert_eq!(raw, "get_route [@]");
    }

    #[test]
    fn a_wide_expression_fits_the_default_recursion_limit() {
        macro_rules! flags {
            ($($route:ident),+ $(,)?) => {
                routes! { [$(get_route [$route]),+] }
            };
        }

        let values = flags!(
            live, update, live, update, live, update, live, update, live, update, live, update,
            live, update, live, update, live, update, live, update, live, update, live, update,
            live, update, live, update, live, update, live, update, live, update, live, update,
            live, update, live, update, live, update, live, update, live, update, live, update,
            live, update, live, update, live, update, live, update, live, update, live, update,
            live, update, live, update, live, update, live, update, live, update,
        );
        assert_eq!(values.len(), 70);
        assert!(
            values
                .iter()
                .enumerate()
                .all(|(index, flag)| *flag == (index % 2 == 0))
        );
    }
}
