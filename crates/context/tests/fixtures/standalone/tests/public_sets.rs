use otaru_context::{
    context,
    context_attr,
};
use otaru_context_standalone::{
    scaling,
    spacing::Screen as Spacing,
};
use otaru_context_standalone_macros::{
    Offset,
    Scale,
};
use otaru_example_context_keys::{
    Offset,
    Scale,
};

#[context_attr(scaling::Screen + Spacing)]
fn values() -> (u32, u32) {
    (context!(Scale), context!(Offset))
}

#[test]
fn imports_public_sets_from_their_declaring_modules() {
    assert_eq!(values(2, 7), (2, 7));
}
