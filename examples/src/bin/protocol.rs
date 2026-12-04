use otaru_example_macros::{
    via_facade,
    via_wrapper,
};

mod dialect {
    pub use otaru_protocol as __protocol;
}

#[macro_export]
macro_rules! traced_render {
    (context $env:tt plan $plan:tt) => {{
        eprintln!("wrapper rendered a block");
        ::otaru_protocol::render! { context $env plan $plan }
    }};
}

mod traced_protocol {
    pub use crate::traced_render as render;
}

fn main() {
    let direct = ::otaru_protocol::render! { context [] plan [raw { 2 + 3 }] };
    let facade = via_facade! { 2 + 3 };
    let wrapped = via_wrapper! { 2 + 3 };

    assert_eq!((direct, facade, wrapped), (5, 5, 5));
    println!("direct: {direct}, facade: {facade}, wrapper: {wrapped}");
}
