use otaru_example_macros::time_expr as custom_dsl;
use std::time::Duration;

fn adjust(delay: Duration, transform: impl FnOnce(Duration) -> Duration) -> Duration {
    transform(delay)
}

fn main() {
    let value = 8_i32;
    let clamp_operand = custom_dsl! { 7 + value clamp (0, 10) };
    let clamp_sum = custom_dsl! { (7 + value) clamp (0, 10) };
    assert_eq!((clamp_operand, clamp_sum), (15, 10));

    let adjusted = custom_dsl! {
        adjust(seconds 2) with |delay| { delay + seconds 1 }
    };
    assert_eq!(adjusted.as_secs(), 3);
}
