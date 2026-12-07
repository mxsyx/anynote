use anynote_desktop::{
    assets::AppAssets,
    document_editor::{self, DocumentEditor},
};
use gpui_kit::{
    component::{Theme, ThemeMode},
    test::TestWindowExt,
    *,
};
use std::sync::Arc;

fn main() {
    let source =
        std::fs::read_to_string(std::env::args().nth(1).expect("Markdown fixture path")).unwrap();
    let output = std::path::PathBuf::from(std::env::args().nth(2).expect("Output directory"));
    let select_all = std::env::args().nth(3).as_deref() == Some("--select-all");
    std::fs::create_dir_all(&output).unwrap();
    let mut cx = HeadlessAppContext::with_platform(
        gpui_kit::platform::current_platform(true).text_system(),
        Arc::new(AppAssets),
        gpui_kit::platform::current_headless_renderer,
    );
    cx.update(|cx| {
        gpui_kit::init(cx);
        document_editor::install_actions(cx);
    });
    let (handle, _) = cx
        .update(|cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                        Default::default(),
                        size(px(960.), px(760.)),
                    ))),
                    show: false,
                    ..Default::default()
                },
                cx,
                |window, cx| cx.new(|cx| DocumentEditor::new(source, window, cx)),
            )
        })
        .unwrap();
    cx.run_until_parked();
    for (name, mode) in [("light", ThemeMode::Light), ("dark", ThemeMode::Dark)] {
        cx.update_window(handle, |_, window, cx| {
            Theme::change(mode, Some(window), cx);
            window.render_frame(cx);
            if select_all {
                window.press(
                    if cfg!(target_os = "macos") {
                        "cmd-a"
                    } else {
                        "ctrl-a"
                    },
                    cx,
                );
            }
        })
        .unwrap();
        cx.run_until_parked();
        cx.capture_screenshot(handle)
            .unwrap()
            .save(output.join(format!("{name}.png")))
            .unwrap();
    }
}
