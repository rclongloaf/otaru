use otaru_example_macros::seconds_expr;

fn main() {
    let delay = seconds_expr! { seconds 2 + seconds 3 };
    assert_eq!(delay.as_secs(), 5);
    println!("{} s", delay.as_secs());
}
