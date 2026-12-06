#![cfg(feature = "ui-tests")]
use anynote_core::{backend::*, workspace::*};
use anynote_desktop::{backend_session::BackendSession, workspace::Workspace};
use gpui_kit::{
    AppContext, Bounds, TestAppContext, WindowBounds, WindowOptions, px, size, test::TestWindowExt,
};
#[allow(dead_code)]
#[path = "support/media_ui.rs"]
mod support;
use support::{Backend, reply, spin};

fn workspace_reply(backend: &Backend, command: WorkspaceCommand) -> WorkspaceReply {
    let Reply::Workspace(reply) = reply(&backend.client, Command::Workspace(command)) else {
        panic!("expected workspace reply")
    };
    reply
}

#[gpui_kit::test]
fn directory_shortcuts_rename_trash_and_create_folder(cx: &mut TestAppContext) {
    cx.background_executor.allow_parking();
    let backend = Backend::new();
    let WorkspaceReply::Book(book) = workspace_reply(
        &backend,
        WorkspaceCommand::CreateBook {
            title: "Shortcut test".into(),
            icon: String::new(),
            color: String::new(),
        },
    ) else {
        panic!()
    };
    let WorkspaceReply::Node(note) = workspace_reply(
        &backend,
        WorkspaceCommand::CreateNode {
            book: book.id,
            parent: None,
            title: "Original".into(),
            folder: false,
        },
    ) else {
        panic!()
    };
    let mut preferences = Preferences::default();
    preferences.active_book = Some(book.id);
    workspace_reply(&backend, WorkspaceCommand::SetPreferences(preferences));
    let (window, _) = cx.update(|cx| {
        gpui_kit::init(cx);
        anynote_desktop::shell::install_actions(cx);
        BackendSession::install(backend.client.clone(), cx);
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Default::default(),
                    size(px(1200.), px(800.)),
                ))),
                ..Default::default()
            },
            cx,
            |w, cx| cx.new(|cx| Workspace::new(w, cx)),
        )
        .unwrap()
    });
    let row = format!("open-{}", note.id.note());
    spin(cx, window, |w, _| {
        w.try_find(row.clone()).is_some() && w.find("workspace-new-note").disabled() != Some(true)
    });
    cx.update_window(window, |_, w, cx| {
        w.press("f6", cx);
        w.press("home", cx);
        w.press("f2", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| w.try_find("workspace-rename").is_some());
    cx.update_window(window, |_, w, cx| {
        w.input("Renamed", cx);
        w.press("enter", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("workspace-rename").is_none()
            && w.find("workspace-new-note").disabled() != Some(true)
    });
    let WorkspaceReply::Nodes { entries, .. } = workspace_reply(
        &backend,
        WorkspaceCommand::Nodes {
            book: book.id,
            trash: false,
            offset: 0,
        },
    ) else {
        panic!()
    };
    assert_eq!(entries[0].title, "Renamed");
    cx.update_window(window, |_, w, cx| {
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-backspace"
            } else {
                "delete"
            },
            cx,
        );
    })
    .unwrap();
    spin(cx, window, |w, _| {
        w.try_find(row.clone()).is_none() && w.find("workspace-new-note").disabled() != Some(true)
    });
    let WorkspaceReply::Nodes { entries, .. } = workspace_reply(
        &backend,
        WorkspaceCommand::Nodes {
            book: book.id,
            trash: true,
            offset: 0,
        },
    ) else {
        panic!()
    };
    assert!(
        entries
            .iter()
            .any(|entry| entry.id == note.id && entry.deleted)
    );
    cx.update_window(window, |_, w, cx| {
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-shift-n"
            } else {
                "ctrl-shift-n"
            },
            cx,
        );
    })
    .unwrap();
    spin(cx, window, |w, _| w.try_find("workspace-rename").is_some());
    cx.update_window(window, |_, w, cx| {
        w.input("Folder", cx);
        w.press("enter", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("workspace-rename").is_none()
            && w.find("workspace-new-note").disabled() != Some(true)
    });
    let WorkspaceReply::Nodes { entries, .. } = workspace_reply(
        &backend,
        WorkspaceCommand::Nodes {
            book: book.id,
            trash: false,
            offset: 0,
        },
    ) else {
        panic!()
    };
    assert!(
        entries
            .iter()
            .any(|entry| entry.title == "Folder" && entry.folder)
    );
    cx.update_window(window, |_, w, cx| {
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-alt-n"
            } else {
                "ctrl-alt-n"
            },
            cx,
        );
    })
    .unwrap();
    spin(cx, window, |w, _| w.try_find("notebook-form").is_some());
    cx.update_window(window, |_, w, cx| {
        w.click("notebook-name", cx);
        w.input("Created by shortcut", cx);
        w.press("enter", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("notebook-form").is_none()
            && w.find("workspace-notebooks").label() == Some("切换笔记本：Created by shortcut")
    });
    assert!(
        matches!(workspace_reply(&backend, WorkspaceCommand::Books), WorkspaceReply::Books(books) if books.iter().any(|book| book.title == "Created by shortcut"))
    );
    cx.update_window(window, |_, w, cx| {
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-alt-o"
            } else {
                "ctrl-alt-o"
            },
            cx,
        );
    })
    .unwrap();
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|options| {
        assert!(options.directories);
        assert!(!options.files);
        None
    });
    cx.run_until_parked();
    cx.update_window(window, |_, w, _| w.remove_window())
        .unwrap();
}
