#![cfg(feature = "ui-tests")]

use anynote_core::{backend::*, workspace::*};
use anynote_desktop::{backend_session::BackendSession, workspace::Workspace};
use gpui_kit::{
    App, AppContext, Bounds, TestAppContext, Window, WindowBounds, WindowOptions,
    component::ActiveTheme, px, size, test::TestWindowExt,
};

#[path = "support/media_ui.rs"]
mod support;
use support::{Backend, click_label, reply, spin};

fn workspace_reply(backend: &Backend, command: WorkspaceCommand) -> WorkspaceReply {
    let Reply::Workspace(reply) = reply(&backend.client, Command::Workspace(command)) else {
        panic!("expected workspace reply")
    };
    reply
}

fn has_focus_border(window: &Window, id: &'static str, cx: &App) -> bool {
    let bounds = window.find(id).bounds().scale(window.scale_factor());
    window.painted_quads().iter().any(|quad| {
        quad.border_color == cx.theme().ring
            && bounds.contains(&quad.bounds.center())
            && (quad.border_widths.top > gpui_kit::ScaledPixels::default()
                || quad.border_widths.left > gpui_kit::ScaledPixels::default())
    })
}

#[gpui_kit::test]
fn workspace_pointer_focus_has_no_border_but_keyboard_focus_does(cx: &mut TestAppContext) {
    check_workspace_focus(cx, "light", 1000.);
}

#[gpui_kit::test]
fn narrow_dark_workspace_preserves_keyboard_focus_without_pointer_border(cx: &mut TestAppContext) {
    check_workspace_focus(cx, "dark", 760.);
}

fn check_workspace_focus(cx: &mut TestAppContext, theme: &str, width: f32) {
    cx.background_executor.allow_parking();
    let backend = Backend::new();
    let mut books = Vec::new();
    for title in ["Focus first", "Focus second"] {
        let WorkspaceReply::Book(book) = workspace_reply(
            &backend,
            WorkspaceCommand::CreateBook {
                icon: String::new(),
                color: String::new(),
                title: title.into(),
            },
        ) else {
            panic!("expected notebook")
        };
        books.push(book);
    }
    let mut preferences = Preferences::default();
    preferences.active_book = Some(books[0].id);
    preferences.theme = theme.into();
    workspace_reply(&backend, WorkspaceCommand::SetPreferences(preferences));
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
                    size(px(width), px(650.)),
                ))),
                ..Default::default()
            },
            cx,
            |window, cx| cx.new(|cx| Workspace::new(window, cx)),
        )
        .unwrap()
    });
    spin(cx, window, |window, _| {
        window.find("workspace-notebooks").label() == Some("切换笔记本：Focus first")
            && window.find("workspace-notebooks").disabled() != Some(true)
    });
    cx.update_window(window, |_, window, cx| {
        window.click("workspace-sidebar", cx);
        assert!(window.try_find("workspace-note-tree").is_none());
        assert_eq!(window.find("workspace-sidebar").focused(), Some(true));
        assert!(!has_focus_border(window, "workspace-sidebar", cx));

        window.press("enter", cx);
        assert!(window.try_find("workspace-note-tree").is_some());
        assert!(has_focus_border(window, "workspace-sidebar", cx));
        window.click("workspace-sidebar", cx);
        assert!(!has_focus_border(window, "workspace-sidebar", cx));

        window.click("workspace-notebooks", cx);
        click_label(window, "Focus second", cx);
    })
    .unwrap();
    spin(cx, window, |window, _| {
        window.find("workspace-notebooks").label() == Some("切换笔记本：Focus second")
            && window.find("workspace-notebooks").disabled() != Some(true)
    });
    cx.update_window(window, |_, window, cx| {
        assert!(!has_focus_border(window, "workspace-notebooks", cx));
        window.click("workspace-notebooks", cx);
        window.press("escape", cx);
        assert_eq!(window.find("workspace-notebooks").focused(), Some(true));
        assert!(has_focus_border(window, "workspace-notebooks", cx));
        window.press("tab", cx);
        assert_eq!(window.find("workspace-sidebar").focused(), Some(true));
        assert!(has_focus_border(window, "workspace-sidebar", cx));
        window.click("workspace-sidebar", cx);
        assert!(!has_focus_border(window, "workspace-sidebar", cx));
    })
    .unwrap();
}
