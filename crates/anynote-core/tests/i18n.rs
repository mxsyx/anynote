use anynote_core::{
    i18n::{Language, text_in},
    workspace::Preferences,
};
use std::collections::BTreeMap;

#[test]
fn only_chinese_and_english_are_serialized_and_default_is_chinese() {
    assert_eq!(Preferences::default().language, Language::Chinese);
    for (language, code) in [(Language::Chinese, "zh-CN"), (Language::English, "en")] {
        let mut preferences = Preferences::default();
        preferences.language = language;
        let value = serde_json::to_value(&preferences).unwrap();
        assert_eq!(value["language"], code);
        assert_eq!(
            serde_json::from_value::<Preferences>(value)
                .unwrap()
                .language,
            language
        );
        assert!(preferences.is_valid());
    }
    assert!(serde_json::from_str::<Language>("\"fr\"").is_err());
}

#[test]
fn catalogs_have_matching_keys_and_format_arguments() {
    let zh: BTreeMap<String, String> =
        serde_json::from_str(include_str!("../locales/zh-CN.json")).unwrap();
    let en: BTreeMap<String, String> =
        serde_json::from_str(include_str!("../locales/en.json")).unwrap();
    assert!(zh.keys().eq(en.keys()));
    let placeholders = regex::Regex::new(r"\{[^{}]*\}").unwrap();
    for (key, source) in &zh {
        let fields = |value: &str| {
            let mut fields = placeholders
                .find_iter(value)
                .map(|m| m.as_str().to_owned())
                .collect::<Vec<_>>();
            fields.sort();
            fields
        };
        assert_eq!(fields(source), fields(&en[key]), "{key}");
        assert!(
            !en[key]
                .chars()
                .any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)),
            "{key}"
        );
        if !source.contains('{') {
            assert_eq!(text_in(Language::Chinese, key), source);
            assert_eq!(text_in(Language::English, key), en[key]);
        }
    }
    assert_eq!(text_in(Language::English, "workspace.settings"), "Settings");
    assert_eq!(text_in(Language::Chinese, "workspace.settings"), "设置");
}
