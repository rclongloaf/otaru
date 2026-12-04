use otaru_example_macros::time_expr;

fn main() {
    let (from_outer, from_literal) = time_expr! {
        let delay = seconds 2;
        (twice { delay + seconds 1 }, twice { seconds 2 })
    };
    assert_eq!((from_outer.as_secs(), from_literal.as_secs()), (6, 4));
    println!("{} s, {} s", from_outer.as_secs(), from_literal.as_secs());
}
