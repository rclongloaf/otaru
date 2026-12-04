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

fn main() {
    let methods = routes! { (get_route [live], get_route [update]) };
    assert_eq!(methods, (true, false));
    println!("{methods:?}");
}
