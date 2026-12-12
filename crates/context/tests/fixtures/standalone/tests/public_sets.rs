use otaru_context::{
    context,
    val,
};
use otaru_context_standalone::{
    scaling,
    spacing::Screen as Spacing,
};
use otaru_example_context_keys::{
    Offset,
    Scale,
};

use otaru_example_macros::{
    Offset,
    Scale,
};

#[context(scaling::Screen + Spacing)]
fn values() -> (u32, u32) {
    (val!(Scale), val!(Offset))
}

#[test]
fn imports_public_sets_from_their_declaring_modules() {
    assert_eq!(values(2, 7), (2, 7));
}
