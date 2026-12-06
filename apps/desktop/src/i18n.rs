use anynote_core::i18n::{self, Language};
use gpui_kit::{App, Global};

pub(crate) struct Locale(Language);
impl Global for Locale {}

pub(crate) fn apply(language: Language, cx: &mut App) {
    if cx
        .try_global::<Locale>()
        .is_some_and(|locale| locale.0 == language)
    {
        return;
    }
    i18n::set_language(language);
    gpui_kit::component::set_locale(language.code());
    cx.set_global(Locale(language));
    cx.refresh_windows();
}
