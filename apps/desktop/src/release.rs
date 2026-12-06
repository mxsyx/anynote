//! Offline package health check. Never acquires the user's catalog or writes data.
use std::borrow::Cow;

pub(crate) const FONT: &[u8] = include_bytes!("../assets/fonts/NotoSans-Regular.ttf");

const DESIGN_FONTS: &[&[u8]] = &[
    include_bytes!("../assets/fonts/Inter-Bold.ttf"),
    include_bytes!("../assets/fonts/Inter-BoldItalic.ttf"),
    include_bytes!("../assets/fonts/Inter-Italic.ttf"),
    include_bytes!("../assets/fonts/Inter-Medium.ttf"),
    include_bytes!("../assets/fonts/Inter-MediumItalic.ttf"),
    include_bytes!("../assets/fonts/Inter-Regular.ttf"),
    include_bytes!("../assets/fonts/Inter-SemiBold.ttf"),
    include_bytes!("../assets/fonts/Inter-SemiBoldItalic.ttf"),
    include_bytes!("../assets/fonts/JetBrainsMono-Bold.ttf"),
    include_bytes!("../assets/fonts/JetBrainsMono-BoldItalic.ttf"),
    include_bytes!("../assets/fonts/JetBrainsMono-Italic.ttf"),
    include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf"),
];

pub fn register_fonts(cx: &mut gpui_kit::App) -> Result<(), Box<dyn std::error::Error>> {
    let fonts = std::iter::once(FONT)
        .chain(DESIGN_FONTS.iter().copied())
        .map(Cow::Borrowed)
        .collect();
    cx.text_system().add_fonts(fonts)?;
    gpui_kit::component::Theme::update(cx, |theme| {
        theme.font_family = "Inter".into();
        theme.mono_font_family = "JetBrains Mono".into();
    });
    Ok(())
}

pub fn check() -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    let mut fonts = resvg::usvg::fontdb::Database::new();
    for font in std::iter::once(FONT).chain(DESIGN_FONTS.iter().copied()) {
        let before = fonts.faces().count();
        fonts.load_font_data(font.to_vec());
        if fonts.faces().count() != before + 1 {
            return Err("bundled font is invalid".into());
        }
    }
    if fonts.faces().next().is_none() {
        return Err("bundled font is invalid".into());
    }
    if crate::board::bundled_asset("index.html").is_none_or(|b| b.is_empty())
        || crate::board::bundled_asset("THIRD_PARTY_NOTICES.txt").is_none_or(|b| b.is_empty())
    {
        return Err("bundled whiteboard assets are missing".into());
    }
    Ok(serde_json::json!({
        "format": "anynote.release-check.v1",
        "appId": "app.anynote.desktop",
        "version": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "notebookSchema": 5,
        "pdfViewer": "system-webview",
        "font": "passed",
        "whiteboard": "passed",
        "userData": "untouched"
    }))
}
