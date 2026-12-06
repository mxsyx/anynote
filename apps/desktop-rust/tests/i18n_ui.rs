#![cfg(feature = "ui-tests")]
use anynote_core::{
    backend::{Command, Reply},
    i18n::Language,
    workspace::{WorkspaceCommand, WorkspaceReply},
};
use anynote_desktop::{backend_session::BackendSession, workspace::Workspace};
use gpui_kit::{
    AppContext, Bounds, TestAppContext, WindowBounds, WindowOptions, px, size,
    test::{TestQueryExt, TestWindowExt},
};
#[path = "support/media_ui.rs"]
mod support;
use support::{Backend, reply, spin};

#[gpui_kit::test]
fn language_switch_updates_open_views_and_persists_without_renaming_notes(cx: &mut TestAppContext) {
    cx.background_executor.allow_parking();
    let backend = Backend::new();
    let Reply::Workspace(WorkspaceReply::Book(book)) = reply(
        &backend.client,
        Command::Workspace(WorkspaceCommand::CreateBook {
            title: "我的笔记本".into(),
            icon: String::new(),
            color: String::new(),
        }),
    ) else {
        panic!()
    };
    let Reply::Workspace(WorkspaceReply::Node(note)) = reply(
        &backend.client,
        Command::Workspace(WorkspaceCommand::CreateNode {
            book: book.id,
            parent: None,
            title: "保留中文标题".into(),
            folder: false,
        }),
    ) else {
        panic!()
    };
    cx.update(|cx| {
        gpui_kit::init(cx);
        anynote_desktop::shell::install_actions(cx);
        BackendSession::install(backend.client.clone(), cx);
    });
    let (window, _) = cx.update(|cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Default::default(),
                    size(px(1200.), px(900.)),
                ))),
                ..Default::default()
            },
            cx,
            |w, cx| cx.new(|cx| Workspace::new(w, cx)),
        )
        .unwrap()
    });
    let open_note = format!("open-{}", note.id.note());
    spin(cx, window, |w, _| {
        w.try_find(open_note.clone()).is_some()
            && w.find("workspace-new-note").disabled() != Some(true)
    });
    cx.update_window(window, |_, w, cx| {
        w.click(open_note, cx);
    })
    .unwrap();
    spin(cx, window, |w, _| w.try_find_by_label("段落样式").is_some());
    cx.update_window(window, |_, w, cx| {
        w.click("workspace-settings", cx);
        w.click("settings-nav-general", cx);
        support::click_label(w, "English", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| {
        w.find("settings-nav-appearance").label() == Some("Appearance")
    });
    cx.update_window(window, |_, w, cx| {
        assert_eq!(w.find("settings-done").label(), Some("Done"));
        assert_eq!(w.find("settings-language-en").checked(), Some(true));
        assert_eq!(&*gpui_kit::component::locale(), "en");
        w.click("settings-nav-appearance", cx);
        assert!(w.try_find_by_label("Interface font").is_some());
        w.click("settings-nav-shortcuts", cx);
        assert!(
            w.find("settings-shortcut-note.new")
                .label()
                .unwrap()
                .starts_with("New note")
        );
        w.click("settings-done", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| {
        w.try_find_by_label("Paragraph style").is_some()
    });
    spin(
        cx,
        window,
        |_, _| matches!(reply(&backend.client, Command::Workspace(WorkspaceCommand::Preferences)), Reply::Workspace(WorkspaceReply::Preferences(p)) if p.language == Language::English),
    );
    let Reply::Workspace(WorkspaceReply::Nodes { entries: nodes, .. }) = reply(
        &backend.client,
        Command::Workspace(WorkspaceCommand::Nodes {
            book: book.id,
            trash: false,
            offset: 0,
        }),
    ) else {
        panic!()
    };
    assert_eq!(
        nodes.iter().find(|n| n.id == note.id).unwrap().title,
        "保留中文标题"
    );
    cx.simulate_window_resize(window, size(px(800.), px(560.)));
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        w.click("workspace-settings", cx);
        w.click("settings-nav-general", cx);
        for id in [
            "settings-language-en",
            "settings-language-zh",
            "settings-done",
        ] {
            let bounds = w.find(id).bounds();
            assert!(bounds.left() >= px(0.) && bounds.right() <= w.viewport_size().width);
            assert!(bounds.top() >= px(0.) && bounds.bottom() <= w.viewport_size().height);
        }
        w.click("settings-nav-appearance", cx);
        w.click("settings-zoom", cx);
        for _ in 0..5 {
            w.press("down", cx);
        }
        w.press("enter", cx);
    })
    .unwrap();
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        assert_eq!(w.rem_size(), px(32.));
        let dialog = w.find("app-settings").bounds();
        for id in ["settings-zoom", "settings-ui-font", "settings-body-font"] {
            let control = w.find(id).bounds();
            assert!(
                control.left() >= dialog.left() && control.right() <= dialog.right(),
                "{id}"
            );
        }
        w.click("settings-nav-general", cx);
        for id in ["settings-language-en", "settings-language-zh"] {
            let control = w.find(id).bounds();
            assert!(
                control.left() >= dialog.left() && control.right() <= dialog.right(),
                "{id}"
            );
        }
    })
    .unwrap();
    cx.simulate_window_resize(window, size(px(800.), px(900.)));
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        w.click("settings-language-zh", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| {
        w.find("settings-done").label() == Some("完成")
    });
    cx.update_window(window, |_, w, cx| {
        w.click("settings-done", cx);
        w.remove_window();
    })
    .unwrap();
}
