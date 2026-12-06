use std::{collections::BTreeMap, env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=locales");
    let read = |locale| -> BTreeMap<String, String> {
        serde_json::from_str(&fs::read_to_string(format!("locales/{locale}.json")).unwrap())
            .expect("valid translation catalog")
    };
    let chinese = read("zh-CN");
    let english = read("en");
    assert!(chinese.keys().eq(english.keys()), "locale keys must match");
    let mut source = String::from(
        "pub fn text_in(language: Language, key: &str) -> &'static str { match key {\n",
    );
    let mut macros = String::from("#[macro_export]\nmacro_rules! tr {\n");
    for (key, zh) in &chinese {
        let en = &english[key];
        assert!(
            !en.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)),
            "Chinese in English catalog: {key}"
        );
        if zh.contains('{') || en.contains('{') {
            macros.push_str(&format!(
                "({key:?}, $($args:tt)*) => {{ match $crate::i18n::language() {{ $crate::i18n::Language::Chinese => format!({zh:?}, $($args)*), $crate::i18n::Language::English => format!({en:?}, $($args)*) }} }};\n"
            ));
        } else {
            source.push_str(&format!("{key:?} => match language {{ Language::Chinese => {zh:?}, Language::English => {en:?} }},\n"));
            macros.push_str(&format!(
                "({key:?}) => {{ $crate::i18n::text({key:?}) }};\n"
            ));
        }
    }
    source.push_str("_ => panic!(\"unknown translation key: {key}\"), } }\n");
    macros.push_str("}\n");
    source.push_str(&macros);
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("translations.rs"),
        source,
    )
    .unwrap();
}
