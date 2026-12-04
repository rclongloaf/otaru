use std::time::Duration;

use otaru_example_macros::time_expr;

fn multiply(delay: Duration, factor: u32) -> Duration {
    delay * factor
}

fn adjust(delay: Duration, transform: impl FnOnce(Duration) -> Duration) -> Duration {
    transform(delay)
}

fn main() {
    let scaled = time_expr! { multiply(seconds 2) by 3 };
    let adjusted = time_expr! { adjust(seconds 2) with |delay| { delay + seconds 1 } };
    assert_eq!((scaled.as_secs(), adjusted.as_secs()), (6, 3));
    println!("{} s, {} s", scaled.as_secs(), adjusted.as_secs());
}
