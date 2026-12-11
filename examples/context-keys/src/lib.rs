#![forbid(unsafe_code)]

use otaru_context::{
    Owned,
    Shared,
    context_key,
};

#[context_key(Owned<u32>)]
pub enum Scale {}

#[context_key(Shared<str>)]
pub enum Locale {}

#[context_key(Owned<u32>)]
pub enum Offset {}
