#[macro_export]
macro_rules! assert_fixture_snapshot {
    ($fixture:expr, $value:expr $(,)?) => {
        $crate::insta::with_settings!({ description => $fixture, omit_expression => true }, {
            $crate::insta::assert_snapshot!($value);
        })
    };
}
