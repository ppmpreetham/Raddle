use raddle_model::{StartParameter, load};
use raddle_testing::{assert_fixture_snapshot, indoc, unpack};

#[test]
fn attribute_precedence_is_set_once() {
    let fixture = indoc! {r#"
        --- settings.toml
        --- build.toml
        plugins = ["jvm-ecosystem"]
        [attributes-schema]
        precedence = ["flavor", "org.gradle.usage"]
    "#};
    let dir = unpack(fixture).expect("fixture unpacks");
    let error = load(dir.path(), StartParameter::default())
        .map(|_| ())
        .expect_err("precedence is rejected");
    assert_fixture_snapshot!(fixture, format!("error: {error}"));
}
