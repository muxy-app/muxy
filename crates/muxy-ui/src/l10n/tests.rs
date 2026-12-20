use super::{plural, translate};

#[test]
fn english_formats_arguments_once_and_preserves_unformatted_text() {
    let name = "守 %lld%%";
    assert_eq!(
        tr!("%@ · %lld%% · %lld", name, -3, u64::MAX).as_str(),
        format!("{name} · -3% · {}", u64::MAX)
    );
    assert_eq!(tr!("100%%").as_str(), "100%");
    for text in ["date +%s", "50%", "%lld%%", "%% %@"] {
        assert_eq!(translate(text).as_str(), text);
    }
}

#[test]
fn english_uses_the_magnitude_of_the_count_for_plurals() {
    let items = |count| plural(count, "%lld item", "%lld items");
    assert_eq!(items(-1).as_str(), "-1 item");
    assert_eq!(items(0).as_str(), "0 items");
    assert_eq!(items(1).as_str(), "1 item");
    assert_eq!(items(2).as_str(), "2 items");
}
