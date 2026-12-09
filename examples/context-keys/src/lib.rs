#![forbid(unsafe_code)]

use otaru_context::{
    ContextKey,
    Owned,
    Shared,
};

pub enum Scale {}

impl ContextKey for Scale {
    type Binding = Owned<u32>;
}

pub enum Locale {}

impl ContextKey for Locale {
    type Binding = Shared<str>;
}

pub enum Offset {}

impl ContextKey for Offset {
    type Binding = Owned<u32>;
}
