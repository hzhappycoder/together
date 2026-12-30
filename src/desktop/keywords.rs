//! Infer avatar roles from original agent names. Leave user input untranslated.
use serde::Deserialize;
use std::sync::LazyLock;
use together::tr;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Keywords {
    role_suffixes: Vec<String>,
}

static WORDS: LazyLock<Keywords> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../lang/keywords.json")).expect("lang/keywords.json")
});

pub(super) fn glyph(name: &str) -> char {
    WORDS
        .role_suffixes
        .iter()
        .find(|role| name.ends_with(role.as_str()))
        .map_or(name, |role| role.trim_start())
        .chars()
        .next()
        .or_else(|| tr!("New").chars().next())
        .unwrap_or_default()
}

#[test]
fn role_glyphs_work_in_either_language() {
    use together::i18n::Language;
    for (language, blank) in [(Language::Zh, '新'), (Language::En, 'N')] {
        language.activate();
        assert_eq!(glyph(""), blank);
        assert_eq!(glyph("前端开发"), '开');
        assert_eq!(glyph("Product Reviewer"), 'R');
        assert_eq!(glyph("AReviewer"), 'A');
    }
}
