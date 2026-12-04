#[macro_export]
macro_rules! health {
    (@dsl_metadata v1 http_method then [$($resume:tt)+] state $state:tt) => {
        $($resume)+! { state $state answer GET }
    };
}

#[macro_export]
macro_rules! update {
    (@dsl_metadata v1 http_method then [$($resume:tt)+] state $state:tt) => {
        $($resume)+! { state $state answer POST }
    };
}
