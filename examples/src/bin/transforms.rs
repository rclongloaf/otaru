use otaru_example_macros::time_expr;

fn main() {
    let delay = time_expr! {
        if true { seconds 2 } else { seconds 1 }
    };
    assert_eq!(delay.as_secs(), 2);
    println!("{} s", delay.as_secs());
}
