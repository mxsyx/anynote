use super::*;
use gpui_kit::component::highlighter::Language;

const LANGUAGES: &[(&str, &str)] = &[
    ("rust", "Rust"),
    ("python", "Python"),
    ("javascript", "JavaScript"),
    ("typescript", "TypeScript"),
    ("tsx", "TSX"),
    ("go", "Go"),
    ("java", "Java"),
    ("c", "C"),
    ("cpp", "C++"),
    ("csharp", "C#"),
    ("bash", "Bash"),
    ("html", "HTML"),
    ("css", "CSS"),
    ("json", "JSON"),
    ("yaml", "YAML"),
    ("toml", "TOML"),
    ("sql", "SQL"),
    ("markdown", "Markdown"),
];

#[derive(Clone, PartialEq, serde::Deserialize, Action)]
#[action(no_json)]
pub(super) struct SetCodeLanguage {
    key: u64,
    language: Option<String>,
}

impl DocumentEditor {
    pub(super) fn code_language_menu(&self, key: u64, language: Option<&str>) -> AnyElement {
        let canonical = language.map(|name| Language::from_str(&name.to_ascii_lowercase()).name());
        let plain = language.is_none_or(|name| {
            matches!(
                name.to_ascii_lowercase().as_str(),
                "" | "text" | "plain" | "plaintext"
            )
        });
        let label = if plain {
            anynote_core::tr!("document_editor.plain_text").to_owned()
        } else {
            LANGUAGES
                .iter()
                .find(|(name, _)| Some(*name) == canonical)
                .map_or_else(
                    || language.unwrap_or_default().to_owned(),
                    |(_, label)| (*label).to_owned(),
                )
        };
        let focus = self.focus.clone();
        Button::new(("code-language", key))
            .small()
            .ghost()
            .label(label)
            .accessibility_label(anynote_core::tr!("document_editor.code_language"))
            .dropdown_caret(true)
            .disabled(self.is_composing())
            .dropdown_menu(move |menu, _, _| {
                let menu = menu.action_context(focus.clone()).menu_with_check(
                    anynote_core::tr!("document_editor.plain_text"),
                    plain,
                    Box::new(SetCodeLanguage {
                        key,
                        language: None,
                    }),
                );
                LANGUAGES.iter().fold(menu, |menu, (name, label)| {
                    menu.menu_with_check(
                        *label,
                        canonical == Some(*name),
                        Box::new(SetCodeLanguage {
                            key,
                            language: Some((*name).to_owned()),
                        }),
                    )
                })
            })
            .into_any_element()
    }

    pub(super) fn set_code_language(
        &mut self,
        action: &SetCodeLanguage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(ix) = self.keys.iter().position(|key| *key == action.key) {
            let result = self.state.set_code_language(ix, action.language.clone());
            self.changed(result, window, cx);
            self.focus.focus(window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::component::{
        Rope,
        highlighter::{HighlightTheme, SyntaxHighlighter},
    };

    #[core::prelude::v1::test]
    fn selectable_languages_have_parsers_and_rust_highlights_in_both_themes() {
        for (name, _) in LANGUAGES {
            assert_eq!(SyntaxHighlighter::new(name).language().as_ref(), *name);
        }
        let source = "fn main() { let message = \"hello\"; }";
        let mut highlighter = SyntaxHighlighter::new("rust");
        highlighter.update(None, &Rope::from(source), None);
        for theme in [
            HighlightTheme::default_light(),
            HighlightTheme::default_dark(),
        ] {
            let styles = highlighter.styles(&(0..source.len()), theme.as_ref());
            assert!(
                styles
                    .iter()
                    .any(|(range, style)| range.contains(&0) && style.color.is_some())
            );
            let string = source.find("hello").unwrap();
            assert!(
                styles
                    .iter()
                    .any(|(range, style)| range.contains(&string) && style.color.is_some())
            );
        }
        let mut plain = SyntaxHighlighter::new("text");
        plain.update(None, &Rope::from(source), None);
        let styles = plain.styles(&(0..source.len()), HighlightTheme::default_light().as_ref());
        assert!(
            styles
                .iter()
                .all(|(_, style)| style.color == styles[0].1.color)
        );
    }
}
