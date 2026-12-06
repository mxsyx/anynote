//! Shared interface language for the desktop and its backend process.
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    #[default]
    #[serde(rename = "zh-CN")]
    Chinese,
    #[serde(rename = "en")]
    English,
}

impl Language {
    pub const fn code(self) -> &'static str {
        match self {
            Self::Chinese => "zh-CN",
            Self::English => "en",
        }
    }

    pub const fn native_name(self) -> &'static str {
        match self {
            Self::Chinese => "简体中文",
            Self::English => "English",
        }
    }
}

static LANGUAGE: AtomicU8 = AtomicU8::new(0);

pub fn language() -> Language {
    match LANGUAGE.load(Ordering::Relaxed) {
        1 => Language::English,
        _ => Language::Chinese,
    }
}

pub fn set_language(language: Language) {
    LANGUAGE.store(u8::from(language == Language::English), Ordering::Relaxed);
}

pub fn text(key: &str) -> &'static str {
    text_in(language(), key)
}

include!(concat!(env!("OUT_DIR"), "/translations.rs"));
