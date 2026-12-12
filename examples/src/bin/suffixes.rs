use otaru_example_macros::time_expr as custom_dsl;
use std::time::Duration;

fn total_delay(initial: Duration, retry: Duration, cleanup: Duration) -> Duration {
    initial + retry + cleanup
}

fn main() {
    let value = 8_i32;
    let clamp_operand = custom_dsl! { 7 + value clamp (0, 10) };
    let clamp_sum = custom_dsl! { (7 + value) clamp (0, 10) };
    assert_eq!((clamp_operand, clamp_sum), (15, 10));

    let delay = custom_dsl! {
        total_delay(seconds 2) with (seconds 1 + seconds 1) with {
            let grace_period = seconds 1;
            grace_period * 2
        }
    };
    assert_eq!(delay.as_secs(), 6);
}
