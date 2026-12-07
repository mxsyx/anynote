#![cfg(feature = "ui-tests")]
use anynote_core::{backend::*, workspace::*};
use anynote_desktop::{backend_session::BackendSession, workspace::Workspace};
use gpui_kit::{
    AppContext, Bounds, TestAppContext, WindowBounds, WindowOptions, px, size,
    test::{TestEventExt, TestQueryExt, TestWindowExt},
};
#[path = "support/media_ui.rs"]
mod support;
use support::{Backend, click_label, reply};
fn workspace_reply(backend: &Backend, command: WorkspaceCommand) -> WorkspaceReply {
    let Reply::Workspace(reply) = reply(&backend.client, Command::Workspace(command)) else {
        panic!()
    };
    reply
}

#[gpui_kit::test]
fn trash_permanent_delete_cancel_confirm_and_empty(cx: &mut TestAppContext) {
    cx.background_executor.allow_parking();
    let backend = Backend::new();
    let WorkspaceReply::Book(book) = workspace_reply(
        &backend,
        WorkspaceCommand::CreateBook {
            title: "Trash test".into(),
            icon: String::new(),
            color: String::new(),
        },
    ) else {
        panic!()
    };
    let mut notes = Vec::new();
    for title in ["Delete one", "Delete all", "Keep"] {
        let WorkspaceReply::Node(note) = workspace_reply(
            &backend,
            WorkspaceCommand::CreateNode {
                book: book.id,
                parent: None,
                title: title.into(),
                folder: false,
            },
        ) else {
            panic!()
        };
        notes.push(note);
    }
    for note in &notes[..2] {
        workspace_reply(
            &backend,
            WorkspaceCommand::Trash {
                id: note.id.clone(),
                restore: false,
            },
        );
    }
    let mut prefs = Preferences::default();
    prefs.active_book = Some(book.id);
    workspace_reply(&backend, WorkspaceCommand::SetPreferences(prefs));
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
                    size(px(720.), px(560.)),
                ))),
                ..Default::default()
            },
            cx,
            |w, cx| cx.new(|cx| Workspace::new(w, cx)),
        )
        .unwrap()
    });
    spin(cx, window, |w, _| {
        w.try_find(format!("open-{}", notes[2].id.note())).is_some()
    });
    cx.update_window(window, |_, w, cx| {
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-alt-t"
            } else {
                "ctrl-alt-t"
            },
            cx,
        );
    })
    .unwrap();
    let selected = format!("trash-{}", notes[0].id.note());
    let delete = format!("trash-delete-{}", notes[0].id.note());
    let restore = format!("trash-restore-{}", notes[0].id.note());
    spin(cx, window, |w, _| w.try_find(selected.clone()).is_some());
    cx.update_window(window, |_, w, cx| {
        let panel = w.find("workspace-trash-panel").bounds();
        for id in ["trash-empty".to_owned(), delete.clone(), restore.clone()] {
            let button = w.find(id).bounds();
            assert!(button.left() >= panel.left() && button.right() <= panel.right());
            assert!(button.bottom() <= panel.bottom());
        }
        let row = w.find(selected.clone()).bounds();
        let delete_bounds = w.find(delete.clone()).bounds();
        let restore_bounds = w.find(restore.clone()).bounds();
        assert!(delete_bounds.left() > row.center().x);
        assert!(delete_bounds.top() >= row.top() && delete_bounds.bottom() <= row.bottom());
        assert!(restore_bounds.left() >= delete_bounds.right());
        assert!(restore_bounds.right() <= row.right());
        let empty = w.find("trash-empty").bounds();
        assert_eq!(empty.right(), panel.right());
        assert_eq!(empty.bottom(), panel.bottom());
        w.click(format!("trash-{}", notes[1].id.note()), cx);
        w.click(delete.clone(), cx);
        assert!(w.try_find("trash-purge-submit").is_some());
        w.press("escape", cx);
        assert!(w.try_find("trash-purge-submit").is_none());
        assert!(w.try_find(selected.clone()).is_some());
        w.click(delete.clone(), cx);
        w.click("trash-purge-submit", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| {
        w.try_find(selected.clone()).is_none() && w.find("trash-empty").disabled() != Some(true)
    });
    cx.update_window(window, |_, w, cx| {
        w.click("trash-empty", cx);
        w.click("trash-purge-submit", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| {
        w.find("trash-empty").disabled() == Some(true) && w.try_find(restore.clone()).is_none()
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
    assert!(entries.is_empty());
    cx.update_window(window, |_, w, cx| w.press("escape", cx))
        .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("workspace-trash-panel").is_none()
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
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].id, notes[2].id);
}

#[gpui_kit::test]
fn notebook_toolbar_recent_search_and_trash_restore(cx: &mut TestAppContext) {
    cx.background_executor.allow_parking();
    let backend = Backend::new();
    let WorkspaceReply::Book(book) = workspace_reply(
        &backend,
        WorkspaceCommand::CreateBook {
            icon: String::new(),
            color: String::new(),
            title: "MyBook".into(),
        },
    ) else {
        panic!()
    };
    let mut notes = Vec::new();
    for title in ["较早笔记", "普通笔记", "另一篇笔记"] {
        let WorkspaceReply::Node(note) = workspace_reply(
            &backend,
            WorkspaceCommand::CreateNode {
                book: book.id,
                parent: None,
                title: title.into(),
                folder: false,
            },
        ) else {
            panic!()
        };
        notes.push(note);
    }
    let mut prefs = Preferences::default();
    prefs.active_book = Some(book.id);
    prefs.recent.push(notes[1].id.clone());
    prefs.recent.push(notes[2].id.clone());
    workspace_reply(&backend, WorkspaceCommand::SetPreferences(prefs));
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
                    size(px(1000.), px(650.)),
                ))),
                ..Default::default()
            },
            cx,
            |w, cx| cx.new(|cx| Workspace::new(w, cx)),
        )
        .unwrap()
    });
    let older = format!("open-{}", notes[0].id.note());
    let ordinary = format!("open-{}", notes[1].id.note());
    spin(cx, window, |w, _| {
        w.try_find(ordinary.clone()).is_some()
            && w.find("workspace-new-note").disabled() != Some(true)
    });
    cx.update_window(window, |_, w, cx| {
        let notebook = w.find("workspace-notebooks").bounds();
        let search = w.find("workspace-search").bounds();
        let toggle = w.find("workspace-sidebar").bounds();
        assert_eq!(notebook.center().y, search.center().y);
        assert_eq!(toggle.center().y, search.center().y);
        assert!(toggle.right() <= search.left());
        assert!(w.find("workspace-note-tree").bounds().top() >= notebook.bottom());
        w.click("workspace-notebooks", cx);
        w.press("escape", cx);
        assert_eq!(w.find("workspace-notebooks").focused(), Some(true));
        w.click("workspace-sidebar", cx);
        assert!(w.try_find("workspace-note-tree").is_none());
        assert_eq!(w.find("workspace-sidebar").label(), Some("显示侧栏"));
        w.press("enter", cx);
        assert!(w.try_find("workspace-note-tree").is_some());
        w.click("workspace-search", cx);
    })
    .unwrap();
    let recent = format!("hit-{}-{}", book.id, notes[1].id.note());
    spin(cx, window, |w, _| w.try_find(recent.clone()).is_some());
    cx.update_window(window, |_, w, cx| {
        assert_eq!(w.find("search-result-count").label(), Some("最近阅读"));
        assert!(
            w.try_find(format!("hit-{}-{}", book.id, notes[0].id.note()))
                .is_none()
        );
        let second = format!("hit-{}-{}", book.id, notes[2].id.note());
        assert!(w.find(recent.clone()).bounds().top() < w.find(second).bounds().top());
        w.input("较早", cx);
    })
    .unwrap();
    let searched = format!("hit-{}-{}", book.id, notes[0].id.note());
    spin(cx, window, |w, _| w.try_find(searched.clone()).is_some());
    cx.update_window(window, |_, w, cx| {
        assert!(w.try_find(recent.clone()).is_none());
        w.click("workspace-query", cx);
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-a"
            } else {
                "ctrl-a"
            },
            cx,
        );
        w.press("backspace", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| w.try_find(recent.clone()).is_some());
    cx.update_window(window, |_, w, cx| {
        w.press("escape", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| w.try_find("workspace-query").is_none());
    workspace_reply(
        &backend,
        WorkspaceCommand::Trash {
            id: notes[0].id.clone(),
            restore: false,
        },
    );
    cx.update_window(window, |_, w, cx| {
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-alt-t"
            } else {
                "ctrl-alt-t"
            },
            cx,
        );
    })
    .unwrap();
    let trash = format!("trash-{}", notes[0].id.note());
    let restore = format!("trash-restore-{}", notes[0].id.note());
    spin(cx, window, |w, _| w.try_find(trash.clone()).is_some());
    cx.update_window(window, |_, w, cx| {
        let panel = w.find("workspace-trash-panel").bounds();
        assert!(panel.top() > px(0.));
        assert!(panel.bottom() < w.viewport_size().height);
        w.click(restore.clone(), cx);
    })
    .unwrap();
    spin(cx, window, |w, _| {
        w.try_find(trash.clone()).is_none() && w.try_find(restore.clone()).is_none()
    });
    cx.update_window(window, |_, w, cx| {
        w.press("escape", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| {
        w.try_find(older.clone()).is_some() && w.try_find("workspace-trash-panel").is_none()
    });
    cx.update_window(window, |_, w, _| {
        assert!(w.try_find(ordinary.clone()).is_some());
        assert!(w.try_find("workspace-trash-panel").is_none());
    })
    .unwrap();
    cx.simulate_window_resize(window, size(px(720.), px(560.)));
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        let notebook = w.find("workspace-notebooks").bounds();
        let search = w.find("workspace-search").bounds();
        assert_eq!(notebook.center().y, search.center().y);
        assert!(w.find("workspace-sidebar").bounds().right() <= search.left());
        w.click("workspace-search", cx);
        let panel = w.find("surface").bounds();
        assert!(panel.left() >= px(0.) && panel.right() <= w.viewport_size().width);
        assert!(panel.bottom() <= w.viewport_size().height);
        w.press("enter", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| w.try_find("document-content").is_some());
}

#[gpui_kit::test]
fn notebook_delete_confirmation_switches_books_and_clears_last_book(cx: &mut TestAppContext) {
    cx.background_executor.allow_parking();
    let backend = Backend::new();
    let WorkspaceReply::Book(deleted) = workspace_reply(
        &backend,
        WorkspaceCommand::CreateBook {
            icon: String::new(),
            color: String::new(),
            title: "待删除".into(),
        },
    ) else {
        panic!()
    };
    let WorkspaceReply::Book(retained) = workspace_reply(
        &backend,
        WorkspaceCommand::CreateBook {
            icon: String::new(),
            color: String::new(),
            title: "保留".into(),
        },
    ) else {
        panic!()
    };
    let WorkspaceReply::Node(note) = workspace_reply(
        &backend,
        WorkspaceCommand::CreateNode {
            book: deleted.id,
            parent: None,
            title: "删除前保存".into(),
            folder: false,
        },
    ) else {
        panic!()
    };
    let mut preferences = Preferences::default();
    preferences.active_book = Some(deleted.id);
    preferences.recent.push(note.id.clone());
    let mut position = ReadingPosition::default();
    position.id = Some(note.id.clone());
    preferences.positions.push(position);
    workspace_reply(&backend, WorkspaceCommand::SetPreferences(preferences));
    cx.update(|cx| {
        gpui_kit::init(cx);
        anynote_desktop::shell::install_actions(cx);
        BackendSession::install(backend.client.clone(), cx);
    });
    let (window, _) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |w, cx| {
            cx.new(|cx| Workspace::new(w, cx))
        })
        .unwrap()
    });
    support::spin(cx, window, |w, _| {
        w.try_find("workspace-notebooks").is_some_and(|button| {
            button.disabled() != Some(true) && button.label() == Some("切换笔记本：待删除")
        })
    });
    cx.update_window(window, |_, w, cx| {
        w.click(format!("open-{}", note.id.note()), cx);
    })
    .unwrap();
    support::spin(cx, window, |w, _| {
        w.try_find("document-content").is_some()
            && w.find("workspace-notebooks").disabled() != Some(true)
    });
    cx.update_window(window, |_, w, cx| {
        w.click("document-content", cx);
        w.input("草稿", cx);
        w.click("workspace-notebooks", cx);
        w.render_frame(cx);
        click_label(w, "删除笔记本", cx);
        w.render_frame(cx);
        assert!(w.try_find("workspace-delete-book-submit").is_some());
        w.press("escape", cx);
        w.render_frame(cx);
        assert!(w.try_find("workspace-delete-book-submit").is_none());
        assert_eq!(w.find("workspace-notebooks").focused(), Some(true));
    })
    .unwrap();
    assert!(
        backend
            .root
            .join("workspace")
            .join(deleted.id.to_string())
            .exists()
    );
    for (book, next_label) in [
        (deleted.id, "切换笔记本：保留"),
        (retained.id, "切换笔记本：笔记本"),
    ] {
        cx.update_window(window, |_, w, cx| {
            w.click("workspace-notebooks", cx);
            w.render_frame(cx);
            click_label(w, "删除笔记本", cx);
            w.render_frame(cx);
            w.click("workspace-delete-book-submit", cx);
        })
        .unwrap();
        spin(cx, window, |w, _| {
            if let Some(status) = w
                .try_find("workspace-status")
                .and_then(|status| status.label().map(str::to_owned))
            {
                assert!(
                    !status.contains("未完成") && !status.contains("尚未保存"),
                    "{status}"
                );
            }
            w.try_find("workspace-notebooks").is_some_and(|button| {
                button.disabled() != Some(true) && button.label() == Some(next_label)
            })
        });
        assert!(
            !backend
                .root
                .join("workspace")
                .join(book.to_string())
                .exists()
        );
        cx.update_window(window, |_, w, _| {
            assert!(w.try_find("document-content").is_none());
        })
        .unwrap();
    }
    support::spin(cx, window, |_, _| {
        matches!(workspace_reply(&backend, WorkspaceCommand::Preferences), WorkspaceReply::Preferences(p)
            if p.active_book.is_none() && p.recent.is_empty() && p.positions.is_empty())
    });
    cx.update_window(window, |_, w, _| {
        assert!(w.try_find("workspace-create-book").is_some());
        w.remove_window();
    })
    .unwrap();
}

#[gpui_kit::test]
fn notebook_create_read_search_theme_and_dialog_focus(cx: &mut TestAppContext) {
    cx.background_executor.allow_parking();
    let backend = Backend::new();
    cx.update(|cx| {
        gpui_kit::init(cx);
        anynote_desktop::shell::install_actions(cx);
        BackendSession::install(backend.client.clone(), cx);
    });
    let (window, _view) = cx.update(|cx| {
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
    support::spin(cx, window, |w, _| {
        w.try_find("workspace-create-book")
            .is_some_and(|b| b.disabled() != Some(true))
    });
    cx.update_window(window, |_, w, cx| {
        w.click("workspace-create-book", cx);
        w.render_frame(cx);
        assert_eq!(w.find("notebook-submit").disabled(), Some(true));
        w.click("notebook-name", cx);
        w.input("未命名笔记", cx);
        w.press("enter", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("notebook-form").is_none()
            && w.try_find("workspace-new-note")
                .is_some_and(|b| b.disabled() != Some(true))
    });
    let WorkspaceReply::Books(books) = workspace_reply(&backend, WorkspaceCommand::Books) else {
        panic!()
    };
    assert_eq!(books.len(), 1);
    assert_eq!(books[0].title, "未命名笔记");
    cx.update_window(window, |_, w, cx| {
        w.click("workspace-notebooks", cx);
        click_label(w, "笔记本设置", cx);
        w.render_frame(cx);
        assert_eq!(w.find("notebook-name").value(), Some("未命名笔记"));
        assert_eq!(w.find("notebook-submit").label(), Some("保存"));
        let name = w.find("notebook-name").bounds();
        let color = w.find("notebook-color").bounds();
        assert_eq!(name.left(), color.left());
        assert_eq!(name.right(), color.right());
        assert!(color.top() > name.bottom());
        click_label(w, "笔记本名称", cx);
        w.press("secondary-a", cx);
        w.input("研究笔记", cx);
        w.click("notebook-submit", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("notebook-form").is_none()
            && w.try_find("workspace-notebooks").is_some_and(|button| {
                button.disabled() != Some(true) && button.label() == Some("切换笔记本：研究笔记")
            })
    });
    assert!(matches!(
        workspace_reply(&backend, WorkspaceCommand::Books),
        WorkspaceReply::Books(books) if books[0].title == "研究笔记"
    ));
    cx.update_window(window, |_, w, cx| {
        w.click("workspace-new-note", cx);
        w.render_frame(cx);
        assert!(w.try_find("workspace-name").is_none());
    })
    .unwrap();
    submit_new_node(cx, window, "第一篇笔记");
    spin(cx, window, |w, _| {
        w.try_find("document-content").is_some()
            && w.find("workspace-notebooks").disabled() != Some(true)
    });
    let WorkspaceReply::Nodes { entries, .. } = workspace_reply(
        &backend,
        WorkspaceCommand::Nodes {
            book: books[0].id,
            trash: false,
            offset: 0,
        },
    ) else {
        panic!()
    };
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].title, "第一篇笔记");
    let sidebar_width = cx
        .update_window(window, |_, w, _| {
            w.find(format!("open-{}", entries[0].id.note()))
                .bounds()
                .size
                .width
        })
        .unwrap();
    cx.simulate_window_resize(window, size(px(1600.), px(900.)));
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        let width = w
            .find(format!("open-{}", entries[0].id.note()))
            .bounds()
            .size
            .width;
        assert!((f32::from(width) - f32::from(sidebar_width)).abs() < 1.);
    })
    .unwrap();
    cx.simulate_window_resize(window, size(px(1200.), px(800.)));
    let row = format!("open-{}", entries[0].id.note());
    let (original_width, original_rem) = cx
        .update_window(window, |_, w, cx| {
            w.render_frame(cx);
            let before_drag = w.find(row.clone()).bounds().size.width;
            let handle = w.find(("resizable-handle", 0usize)).bounds().center();
            w.drag(handle, gpui_kit::point(handle.x + px(48.), handle.y), cx);
            w.render_frame(cx);
            assert!(w.find(row.clone()).bounds().size.width > before_drag + px(32.));
            w.click("document-content", cx);
            (w.find(row.clone()).bounds().size.width, w.rem_size())
        })
        .unwrap();
    for _ in 0..2 {
        cx.update_window(window, |_, w, cx| {
            w.dispatch_action(Box::new(anynote_desktop::shell::ZoomIn), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, cx| w.render_frame(cx))
            .unwrap();
    }
    cx.update_window(window, |_, w, cx| {
        let enlarged = w.find(row.clone()).bounds().size.width;
        assert!(w.rem_size() > original_rem);
        assert!(
            (enlarged / w.rem_size() - original_width / original_rem).abs() < 0.1,
            "sidebar must scale with its contents: {original_width:?} -> {enlarged:?}"
        );
        w.click("workspace-sidebar", cx);
        w.render_frame(cx);
        w.dispatch_action(Box::new(anynote_desktop::shell::ResetZoom), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        w.click("workspace-sidebar", cx);
        w.render_frame(cx);
        let restored = w.find(row).bounds().size.width;
        assert!(
            (f32::from(restored) - f32::from(original_width)).abs() < 1.,
            "sidebar must restore its width after zooming while hidden"
        );
    })
    .unwrap();
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        assert_eq!(cx.windows().len(), 1);
        let content = w.find("document-content").bounds();
        assert!(
            content.left()
                >= w.find(format!("open-{}", entries[0].id.note()))
                    .bounds()
                    .right()
        );
        assert!(content.size.height > px(300.));
        let inspector = w.find("workspace-inspector").bounds();
        let toolbar = w.find("document-toolbar").bounds();
        assert!(inspector.top() >= toolbar.bottom());
        assert!(inspector.bottom() < w.viewport_size().height - px(100.));
        let outline_header = w.find("workspace-outline-header").bounds();
        assert!((f32::from(outline_header.top()) - f32::from(inspector.top())).abs() <= 1.);
        assert!(outline_header.bottom() <= w.find("workspace-outline-title").bounds().top());
        let workspace_toolbar = w.find("workspace-toolbar").bounds();
        assert!(toolbar.top() >= workspace_toolbar.bottom());
        let search = w.find("workspace-search").bounds();
        assert!((search.center().x - w.viewport_size().width / 2.).abs() < px(1.));
        assert!(content.right() <= inspector.left());
        assert!(inspector.size.width >= px(240.));
        w.click("workspace-inspector-toggle", cx);
        w.render_frame(cx);
        assert!(w.try_find("workspace-inspector").is_none());
        assert!(w.find("document-content").bounds().size.width > content.size.width);
        w.click("workspace-inspector-toggle", cx);
        w.render_frame(cx);
        assert!(w.try_find("workspace-inspector").is_some());

        w.click("document-content", cx);
        w.input("A", cx);
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-z"
            } else {
                "ctrl-z"
            },
            cx,
        );
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-shift-z"
            } else {
                "ctrl-shift-z"
            },
            cx,
        );
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-s"
            } else {
                "ctrl-s"
            },
            cx,
        );
    })
    .unwrap();
    let id = entries[0].id.clone();
    spin(cx, window, |_, _| {
        matches!(reply(&backend.client, Command::OpenDocument { id: id.clone() }), Reply::Document(saved)
            if markdown::to_html(saved.content().body()) == "<p>A</p>")
    });
    cx.update_window(window, |_, w, cx| {
        w.click("workspace-search", cx);
        w.render_frame(cx);
        w.input(&entries[0].title, cx);
    })
    .unwrap();
    let hit = format!("hit-{}-{}", id.notebook(), id.note());
    spin(cx, window, |w, _| w.try_find(hit.clone()).is_some());
    cx.update_window(window, |_, w, cx| {
        w.click(hit.clone(), cx);
    })
    .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("document-content").is_some()
            && w.find("workspace-notebooks").disabled() != Some(true)
    });
    cx.update_window(window, |_, w, cx| {
        w.click("workspace-theme", cx);
        w.render_frame(cx);
        assert_eq!(w.find("workspace-theme").label(), Some("切换浅色模式"));
        w.click("workspace-theme", cx);
        assert_eq!(w.find("workspace-theme").label(), Some("切换深色模式"));
        w.click("workspace-theme", cx);
        w.click("workspace-settings", cx);
        w.render_frame(cx);
        w.press("escape", cx);
        w.render_frame(cx);
        assert!(w.try_find("workspace-zoom").is_none());
    })
    .unwrap();
    spin(
        cx,
        window,
        |_, _| matches!(workspace_reply(&backend,WorkspaceCommand::Preferences),WorkspaceReply::Preferences(prefs) if prefs.theme=="dark"),
    );
    cx.update_window(window, |_, w, cx| {
        w.click("document-content", cx);
        w.press("end", cx);
        w.input("Z", cx);
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-w"
            } else {
                "ctrl-w"
            },
            cx,
        );
    })
    .unwrap();
    for _ in 0..400 {
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(50));
        cx.run_until_parked();
        if cx.update(|cx| cx.windows().is_empty()) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    cx.update(|cx| assert!(cx.windows().is_empty()));
    let Reply::Document(saved) = reply(&backend.client, Command::OpenDocument { id }) else {
        panic!()
    };
    assert_eq!(markdown::to_html(saved.content().body()), "<p>AZ</p>");
}
#[gpui_kit::test]
fn switching_notebook_saves_draft_and_restores_selection(cx: &mut TestAppContext) {
    cx.background_executor.allow_parking();
    let backend = Backend::new();
    let WorkspaceReply::Book(book) = workspace_reply(
        &backend,
        WorkspaceCommand::CreateBook {
            icon: String::new(),
            color: String::new(),
            title: "保存测试".into(),
        },
    ) else {
        panic!()
    };
    let WorkspaceReply::Node(node) = workspace_reply(
        &backend,
        WorkspaceCommand::CreateNode {
            book: book.id,
            parent: None,
            title: "原文".into(),
            folder: false,
        },
    ) else {
        panic!()
    };
    let WorkspaceReply::Book(target) = workspace_reply(
        &backend,
        WorkspaceCommand::CreateBook {
            icon: String::new(),
            color: String::new(),
            title: "另一个笔记本".into(),
        },
    ) else {
        panic!()
    };
    let mut preferences = Preferences::default();
    preferences.active_book = Some(book.id);
    workspace_reply(&backend, WorkspaceCommand::SetPreferences(preferences));
    cx.update(|cx| {
        gpui_kit::init(cx);
        anynote_desktop::shell::install_actions(cx);
        BackendSession::install(backend.client.clone(), cx);
    });
    let (window, _) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |w, cx| {
            cx.new(|cx| Workspace::new(w, cx))
        })
        .unwrap()
    });
    spin(cx, window, |w, _| {
        w.try_find("workspace-notebooks").is_some_and(|b| {
            b.disabled() != Some(true) && b.label() == Some("切换笔记本：保存测试")
        })
    });
    cx.update_window(window, |_, w, cx| {
        w.click(format!("open-{}", node.id.note()), cx)
    })
    .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("document-content").is_some()
            && w.find("workspace-notebooks").disabled() != Some(true)
    });
    let expected = "切库前保存的草稿";
    cx.update_window(window, |_, w, cx| {
        assert_eq!(cx.windows().len(), 1);
        assert!(
            w.find("document-content").bounds().size.height > px(100.),
            "{:?}",
            w.find("document-content")
        );
        w.click("document-content", cx);
        assert_eq!(w.find("document-content").focused(), Some(true));
        w.input(expected, cx);
    })
    .unwrap();
    cx.update_window(window, |_, w, cx| {
        w.click("workspace-notebooks", cx);
        w.render_frame(cx);
        click_label(w, "另一个笔记本", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("workspace-notebooks").is_some_and(|b| {
            b.disabled() != Some(true) && b.label() == Some("切换笔记本：另一个笔记本")
        })
    });
    let Reply::Document(saved) = reply(&backend.client, Command::OpenDocument { id: node.id })
    else {
        panic!()
    };
    assert_eq!(
        markdown::to_html(saved.content().body()),
        format!("<p>{expected}</p>")
    );
    cx.update_window(window, |_, w, _| w.remove_window())
        .unwrap();
    let WorkspaceReply::Preferences(preferences) =
        workspace_reply(&backend, WorkspaceCommand::Preferences)
    else {
        panic!()
    };
    assert_eq!(preferences.active_book, Some(target.id));
    let (reopened, _) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |w, cx| {
            cx.new(|cx| Workspace::new(w, cx))
        })
        .unwrap()
    });
    spin(cx, reopened, |w, _| {
        w.try_find("workspace-notebooks").is_some_and(|b| {
            b.disabled() != Some(true) && b.label() == Some("切换笔记本：另一个笔记本")
        })
    });
    let WorkspaceReply::Books(books) = workspace_reply(&backend, WorkspaceCommand::Books) else {
        panic!()
    };
    let expected_book = &books[0];
    cx.update_window(reopened, |_, w, cx| {
        w.click("workspace-notebooks", cx);
        w.press("escape", cx);
        assert_eq!(w.find("workspace-notebooks").focused(), Some(true));
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(reopened, |_, w, cx| w.press("space", cx))
        .unwrap();
    spin(cx, reopened, |w, _| {
        w.try_find_by_label(&expected_book.title).is_some()
    });
    cx.update_window(reopened, |_, w, cx| {
        w.press("down", cx);
        w.press("enter", cx);
    })
    .unwrap();
    spin(cx, reopened, |w, _| {
        let button = w.find("workspace-notebooks");
        button.disabled() != Some(true)
            && button.label() == Some(format!("切换笔记本：{}", expected_book.title).as_str())
    });
    cx.update_window(reopened, |_, w, _| w.remove_window())
        .unwrap();
}

#[gpui_kit::test]
fn inline_navigation_saves_notes_and_keeps_conflicted_draft_open(cx: &mut TestAppContext) {
    cx.background_executor.allow_parking();
    let backend = Backend::new();
    let WorkspaceReply::Book(book) = workspace_reply(
        &backend,
        WorkspaceCommand::CreateBook {
            icon: String::new(),
            color: String::new(),
            title: "内嵌编辑".into(),
        },
    ) else {
        panic!()
    };
    let notes = ["第一篇", "第二篇"].map(|title| {
        let WorkspaceReply::Node(node) = workspace_reply(
            &backend,
            WorkspaceCommand::CreateNode {
                book: book.id,
                parent: None,
                title: title.into(),
                folder: false,
            },
        ) else {
            panic!()
        };
        node
    });
    cx.update(|cx| {
        gpui_kit::init(cx);
        anynote_desktop::shell::install_actions(cx);
        BackendSession::install(backend.client.clone(), cx);
    });
    let (window, _) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |w, cx| {
            cx.new(|cx| Workspace::new(w, cx))
        })
        .unwrap()
    });
    let first = format!("open-{}", notes[0].id.note());
    let second = format!("open-{}", notes[1].id.note());
    spin(cx, window, |w, _| {
        w.try_find(first.clone()).is_some()
            && w.find("workspace-notebooks").disabled() != Some(true)
    });
    cx.update_window(window, |_, w, cx| w.click(first.clone(), cx))
        .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("document-title-input")
            .is_some_and(|title| title.value() == Some(notes[0].title.as_str()))
            && w.try_find("document-content").is_some()
    });
    cx.update_window(window, |_, w, cx| {
        w.click("document-content", cx);
        w.input("A", cx);
        w.click(second.clone(), cx);
    })
    .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("document-title-input")
            .is_some_and(|title| title.value() == Some(notes[1].title.as_str()))
            && w.try_find("document-content").is_some()
    });
    let Reply::Document(saved) = reply(
        &backend.client,
        Command::OpenDocument {
            id: notes[0].id.clone(),
        },
    ) else {
        panic!()
    };
    assert_eq!(markdown::to_html(saved.content().body()), "<p>A</p>");
    cx.update_window(window, |_, w, cx| {
        assert_eq!(cx.windows().len(), 1);
        w.click("document-content", cx);
        w.input("B", cx);
        w.dispatch_action(Box::new(anynote_desktop::workspace::CloseNote), cx);
    })
    .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("document-content").is_none()
            && w.find("workspace-notebooks").disabled() != Some(true)
    });
    let Reply::Document(saved_second) = reply(
        &backend.client,
        Command::OpenDocument {
            id: notes[1].id.clone(),
        },
    ) else {
        panic!()
    };
    assert_eq!(markdown::to_html(saved_second.content().body()), "<p>B</p>");
    cx.update_window(window, |_, w, cx| w.click(first.clone(), cx))
        .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("document-title-input")
            .is_some_and(|title| title.value() == Some(notes[0].title.as_str()))
            && w.try_find("document-content").is_some()
    });
    cx.update_window(window, |_, w, cx| {
        assert_eq!(w.find_all("document-content").len(), 1);
        w.click("document-content", cx);
        w.press("end", cx);
        w.input(" draft", cx);
    })
    .unwrap();
    workspace_reply(
        &backend,
        WorkspaceCommand::Patch {
            id: notes[0].id.clone(),
            expected: saved.revision(),
            title: Some("远端修改".into()),
        },
    );
    cx.update_window(window, |_, w, cx| {
        w.dispatch_action(Box::new(anynote_desktop::shell::CloseWindow), cx);
    })
    .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("save-conflict-copy").is_some()
            && w.find("workspace-notebooks").disabled() != Some(true)
    });
    cx.update_window(window, |_, w, cx| {
        assert_eq!(cx.windows().len(), 1);
        w.click("copy-draft", cx);
        let draft = cx.read_from_clipboard().unwrap().text().unwrap();
        assert_eq!(markdown::to_html(&draft), "<p>A draft</p>");
        w.remove_window();
    })
    .unwrap();
}

#[track_caller]
fn spin(
    cx: &mut TestAppContext,
    window: gpui_kit::AnyWindowHandle,
    condition: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) -> bool,
) {
    let mut status = None;
    for _ in 0..400 {
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(50));
        cx.run_until_parked();
        if cx
            .update_window(window, |_, w, cx| {
                w.render_frame(cx);
                status = w
                    .try_find("workspace-status")
                    .and_then(|v| v.label().map(str::to_owned));
                condition(w, cx)
            })
            .unwrap()
        {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("workspace did not settle: {status:?}");
}

#[gpui_kit::test]
fn note_switch_keeps_document_surface_until_replacement(cx: &mut TestAppContext) {
    use std::{cell::Cell, rc::Rc};

    cx.background_executor.allow_parking();
    let backend = Backend::new();
    let WorkspaceReply::Book(book) = workspace_reply(
        &backend,
        WorkspaceCommand::CreateBook {
            title: "连续切换".into(),
            icon: String::new(),
            color: String::new(),
        },
    ) else {
        panic!()
    };
    let all_notes = (0..43)
        .map(|ix| {
            let title = match ix {
                12 => "First".to_owned(),
                13 => "Second".to_owned(),
                14 => "Third".to_owned(),
                _ => format!("Surrounding note {ix}"),
            };
            let WorkspaceReply::Node(note) = workspace_reply(
                &backend,
                WorkspaceCommand::CreateNode {
                    book: book.id,
                    parent: None,
                    title,
                    folder: false,
                },
            ) else {
                panic!()
            };
            note
        })
        .collect::<Vec<_>>();
    let notes = &all_notes[12..15];
    cx.update(|cx| {
        gpui_kit::init(cx);
        anynote_desktop::shell::install_actions(cx);
        BackendSession::install(backend.client.clone(), cx);
    });
    let (window, workspace) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |w, cx| {
            cx.new(|cx| Workspace::new(w, cx))
        })
        .unwrap()
    });
    let open = |ix: usize| format!("open-{}", notes[ix].id.note());
    spin(cx, window, |w, _| {
        w.try_find(open(0)).is_some() && w.find("workspace-new-note").disabled() != Some(true)
    });
    cx.update_window(window, |_, w, cx| w.click(open(0), cx))
        .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("document-content").is_some()
            && w.find("workspace-new-note").disabled() != Some(true)
    });

    for (width, target) in [(1200., 1), (720., 0)] {
        cx.simulate_window_resize(window, size(px(width), px(800.)));
        let target_row = open(target);
        let (content, toolbar, row) = cx
            .update_window(window, |_, w, cx| {
                w.render_frame(cx);
                (
                    w.find("document-content").bounds(),
                    w.find("workspace-document-toolbar").bounds(),
                    w.find(target_row.clone()).bounds(),
                )
            })
            .unwrap();
        let pending_frames = Rc::new(Cell::new(0));
        let observed_frames = pending_frames.clone();
        let previous_title = notes[1 - target].title.clone();
        let observation = cx.update(|cx| {
            cx.observe(&workspace, move |_, cx| {
                window
                    .update(cx, |_, w, cx| {
                        w.render_frame(cx);
                        assert_eq!(w.find("document-content").bounds(), content);
                        assert_eq!(w.find("workspace-document-toolbar").bounds(), toolbar);
                        assert_eq!(w.find(target_row.clone()).bounds(), row);
                        assert!(w.try_find("document-title-input").is_some());
                        for id in [
                            "workspace-notebooks",
                            "workspace-new-note",
                            "workspace-new-folder",
                        ] {
                            assert_ne!(
                                w.find(id).disabled(),
                                Some(true),
                                "{id} flashed disabled while opening a note"
                            );
                        }
                        if w.find("document-title-input").value() == Some(previous_title.as_str()) {
                            observed_frames.set(observed_frames.get() + 1);
                        }
                    })
                    .unwrap();
            })
        });
        cx.update_window(window, |_, w, cx| w.click(open(target), cx))
            .unwrap();
        spin(cx, window, |w, _| {
            w.find("document-title-input").value() == Some(notes[target].title.as_str())
        });
        assert!(pending_frames.get() > 0);
        drop(observation);
        assert!(matches!(
            workspace_reply(&backend, WorkspaceCommand::Preferences),
            WorkspaceReply::Preferences(prefs) if prefs.recent.first() == Some(&notes[target].id)
        ));
    }

    let observation = cx.update(|cx| {
        cx.observe(&workspace, move |_, cx| {
            window
                .update(cx, |_, w, cx| {
                    w.render_frame(cx);
                    assert_ne!(w.find("document-title-input").value(), Some("Second"));
                })
                .unwrap();
        })
    });
    cx.update_window(window, |_, w, cx| {
        w.click("document-content", cx);
        w.input("Saved before latest selection", cx);
        w.click(open(1), cx);
        w.click(open(2), cx);
    })
    .unwrap();
    spin(cx, window, |w, _| {
        w.find("document-title-input").value() == Some("Third")
    });
    drop(observation);
    let Reply::Document(saved) = reply(
        &backend.client,
        Command::OpenDocument {
            id: notes[0].id.clone(),
        },
    ) else {
        panic!()
    };
    assert_eq!(
        markdown::to_html(saved.content().body()),
        "<p>Saved before latest selection</p>"
    );

    cx.update_window(window, |_, w, cx| {
        w.click("document-content", cx);
        w.input("Conflicted draft", cx);
    })
    .unwrap();
    workspace_reply(
        &backend,
        WorkspaceCommand::Patch {
            id: notes[2].id.clone(),
            expected: notes[2].revision,
            title: Some("Remote title".into()),
        },
    );
    cx.update_window(window, |_, w, cx| w.click(open(0), cx))
        .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("workspace-status").is_some_and(|status| {
            status
                .label()
                .is_some_and(|label| label.starts_with("草稿尚未保存"))
        })
    });
    cx.update_window(window, |_, w, _| {
        assert_eq!(w.find("document-title-input").value(), Some("Third"));
        assert!(w.try_find("save-conflict-copy").is_some());
    })
    .unwrap();

    backend.client.terminate();
    cx.update_window(window, |_, w, cx| w.click(open(1), cx))
        .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("workspace-status").is_some_and(|status| {
            status
                .label()
                .is_some_and(|label| label.starts_with("无法打开笔记"))
        })
    });
    cx.update_window(window, |_, w, cx| {
        assert!(w.try_find("document-content").is_some());
        assert!(w.try_find("document-title-input").is_some());
        w.click("document-content", cx);
        w.input("Still editable", cx);
        w.remove_window();
    })
    .unwrap();
}

#[gpui_kit::test]
fn directory_drag_updates_real_parent_and_keyboard_remains_operable(cx: &mut TestAppContext) {
    cx.background_executor.allow_parking();
    let backend = Backend::new();
    let WorkspaceReply::Book(book) = workspace_reply(
        &backend,
        WorkspaceCommand::CreateBook {
            icon: String::new(),
            color: String::new(),
            title: "目录".into(),
        },
    ) else {
        panic!()
    };
    let WorkspaceReply::Node(folder) = workspace_reply(
        &backend,
        WorkspaceCommand::CreateNode {
            book: book.id,
            parent: None,
            title: "文件夹".into(),
            folder: true,
        },
    ) else {
        panic!()
    };
    let WorkspaceReply::Node(note) = workspace_reply(
        &backend,
        WorkspaceCommand::CreateNode {
            book: book.id,
            parent: None,
            title: "拖动笔记".into(),
            folder: false,
        },
    ) else {
        panic!()
    };
    cx.update(|cx| {
        gpui_kit::init(cx);
        anynote_desktop::shell::install_actions(cx);
        BackendSession::install(backend.client.clone(), cx);
    });
    let (window, _) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |w, cx| {
            cx.new(|cx| Workspace::new(w, cx))
        })
        .unwrap()
    });
    let note_id = format!("node-{}", note.id.note());
    let folder_id = format!("node-{}", folder.id.note());
    spin(cx, window, |w, _| w.try_find(note_id.clone()).is_some());
    cx.update_window(window, |_, w, cx| {
        w.drag_to(note_id.clone(), folder_id.clone(), cx)
    })
    .unwrap();
    spin(
        cx,
        window,
        |_, _| matches!(workspace_reply(&backend,WorkspaceCommand::Nodes{book:book.id,trash:false,offset:0}),WorkspaceReply::Nodes{entries,..} if entries.iter().any(|n|n.id==note.id&&n.parent==Some(folder.id.note()))),
    );
    spin(cx, window, |w, _| {
        w.find("workspace-notebooks").disabled() != Some(true)
    });
    cx.update_window(window, |_, w, cx| {
        let point = w.find(folder_id.clone()).bounds().center();
        w.pointer_move(point, None, cx);
        w.pointer_down(point, gpui_kit::MouseButton::Right, cx);
        w.pointer_up(point, gpui_kit::MouseButton::Right, cx);
    })
    .unwrap();
    spin(cx, window, |w, _| !w.find_all_by_label("重命名").is_empty());
    cx.update_window(window, |_, w, cx| {
        click_label(w, "重命名", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| w.try_find("workspace-rename").is_some());
    cx.update_window(window, |_, w, cx| {
        assert!(w.try_find("dialog").is_none());
        assert_eq!(w.find("workspace-rename").focused(), Some(true));
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-a"
            } else {
                "ctrl-a"
            },
            cx,
        );
        w.input("目录已重命名", cx);
        w.press("enter", cx);
    })
    .unwrap();
    spin(
        cx,
        window,
        |_, _| matches!(workspace_reply(&backend, WorkspaceCommand::Nodes { book: book.id, trash: false, offset: 0 }), WorkspaceReply::Nodes { entries, .. } if entries.iter().any(|node| node.id == folder.id && node.title == "目录已重命名")),
    );
    spin(cx, window, |w, _| {
        w.find("workspace-new-note").disabled() != Some(true)
    });
    cx.update_window(window, |_, w, cx| {
        w.click(folder_id.clone(), cx);
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-n"
            } else {
                "ctrl-n"
            },
            cx,
        );
        assert!(w.try_find("workspace-name").is_none());
    })
    .unwrap();
    submit_new_node(cx, window, "目录内笔记");
    spin(cx, window, |w, _| {
        w.try_find("document-content").is_some()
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
    assert_eq!(entries.len(), 3);
    let created = entries
        .iter()
        .find(|entry| entry.title == "目录内笔记")
        .unwrap();
    assert_eq!(created.parent, Some(folder.id.note()));
    cx.update_window(window, |_, w, cx| {
        w.click("document-content", cx);
        w.input("草稿", cx);
        w.click("workspace-new-note", cx);
        assert!(w.try_find("workspace-name").is_none());
    })
    .unwrap();
    submit_new_node(cx, window, "第二篇笔记");
    spin(cx, window, |w, _| {
        w.try_find("document-content").is_some()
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
    assert_eq!(entries.len(), 4);
    let second = entries
        .iter()
        .find(|entry| entry.title == "第二篇笔记" && entry.id != created.id)
        .unwrap();
    assert_eq!(second.parent, Some(folder.id.note()));
    let Reply::Document(saved) = reply(
        &backend.client,
        Command::OpenDocument {
            id: created.id.clone(),
        },
    ) else {
        panic!()
    };
    assert_eq!(markdown::to_html(saved.content().body()), "<p>草稿</p>");
    cx.update_window(window, |_, w, cx| {
        w.click("document-content", cx);
        w.input("第二篇", cx);
        w.dispatch_action(Box::new(anynote_desktop::workspace::CloseNote), cx);
    })
    .unwrap();
    spin(cx, window, |w, _| w.try_find("document-content").is_none());
    let Reply::Document(saved) = reply(
        &backend.client,
        Command::OpenDocument {
            id: second.id.clone(),
        },
    ) else {
        panic!()
    };
    assert_eq!(markdown::to_html(saved.content().body()), "<p>第二篇</p>");
    cx.update_window(window, |_, w, _| w.remove_window())
        .unwrap();
}

#[gpui_kit::test]
fn search_modal_keyboard_close_and_focus(cx: &mut TestAppContext) {
    cx.background_executor.allow_parking();
    let backend = Backend::new();
    let Reply::Workspace(WorkspaceReply::Book(book)) = reply(
        &backend.client,
        Command::Workspace(WorkspaceCommand::CreateBook {
            icon: String::new(),
            color: String::new(),
            title: "旅行资料".into(),
        }),
    ) else {
        panic!()
    };
    let mut entries = Vec::new();
    for title in ["春日旅行计划", "周末旅行清单"] {
        let Reply::Workspace(WorkspaceReply::Node(entry)) = reply(
            &backend.client,
            Command::Workspace(WorkspaceCommand::CreateNode {
                book: book.id,
                parent: None,
                title: title.into(),
                folder: false,
            }),
        ) else {
            panic!()
        };
        entries.push(entry);
    }
    let Reply::Workspace(WorkspaceReply::Search { hits, .. }) = reply(
        &backend.client,
        Command::Workspace(WorkspaceCommand::Search(Search::new("旅行".into()))),
    ) else {
        panic!()
    };
    assert_eq!(hits.len(), 2);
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
                    size(px(900.), px(640.)),
                ))),
                ..Default::default()
            },
            cx,
            |w, cx| cx.new(|cx| Workspace::new(w, cx)),
        )
        .unwrap()
    });
    spin(cx, window, |w, _| w.try_find("workspace-search").is_some());
    let hit_ids: Vec<_> = entries
        .iter()
        .map(|entry| format!("hit-{}-{}", entry.id.notebook(), entry.id.note()))
        .collect();
    let previous_focus = cx.update_window(window, |_, w, cx| w.focused(cx)).unwrap();
    cx.update_window(window, |_, w, cx| {
        w.click("workspace-search", cx);
        w.render_frame(cx);
        let panel = w.find("surface").bounds();
        assert!(panel.origin.x > px(0.));
        assert!(panel.origin.y > px(0.));
        assert!(panel.bottom() < px(640.));
        assert!(panel.right() < px(900.));
        assert_eq!(w.find("workspace-query").focused(), Some(true));
        w.input("旅行", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| {
        hit_ids.iter().all(|id| w.try_find(id.clone()).is_some())
    });
    cx.update_window(window, |_, w, cx| {
        let selected = hit_ids
            .iter()
            .find(|id| w.find((*id).clone()).selected() == Some(true))
            .unwrap();
        let first = selected.clone();
        w.press("down", cx);
        w.render_frame(cx);
        assert_eq!(w.find(first.clone()).selected(), Some(false));
        w.press("up", cx);
        w.render_frame(cx);
        assert_eq!(w.find(first).selected(), Some(true));
        w.click("workspace-query", cx);
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-a"
            } else {
                "ctrl-a"
            },
            cx,
        );
        w.press("backspace", cx);
        w.render_frame(cx);
        assert_eq!(
            w.within("workspace-query").find("input-state").value(),
            Some("")
        );
        assert_eq!(w.find("workspace-query").focused(), Some(true));
        w.input("不存在的笔记", cx);
        w.press("escape", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| w.try_find("workspace-query").is_none());
    cx.update_window(window, |_, w, cx| {
        assert_eq!(w.focused(cx), previous_focus);
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-k"
            } else {
                "ctrl-k"
            },
            cx,
        );
        w.render_frame(cx);
        w.click("search-close", cx);
        w.render_frame(cx);
        assert!(w.try_find("workspace-query").is_none());
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-k"
            } else {
                "ctrl-k"
            },
            cx,
        );
        w.render_frame(cx);
        w.click("workspace-query", cx);
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-a"
            } else {
                "ctrl-a"
            },
            cx,
        );
        w.press("backspace", cx);
        w.input("春日旅行", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| w.try_find(hit_ids[0].clone()).is_some());
    cx.update_window(window, |_, w, cx| {
        w.press("enter", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("workspace-query").is_none() && w.try_find("document-content").is_some()
    });
}

#[gpui_kit::test]
fn new_notebook_dialog_selection_validation_cancel_and_create(cx: &mut TestAppContext) {
    cx.background_executor.allow_parking();
    let backend = Backend::new();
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
                    size(px(1200.), px(800.)),
                ))),
                ..Default::default()
            },
            cx,
            |w, cx| cx.new(|cx| Workspace::new(w, cx)),
        )
        .unwrap()
    });
    spin(cx, window, |w, _| {
        w.try_find("workspace-create-book")
            .is_some_and(|b| b.disabled() != Some(true))
    });
    cx.update_window(window, |_, w, cx| {
        w.click("workspace-create-book", cx);
        w.render_frame(cx);
        assert_eq!(w.find("notebook-name").focused(), Some(true));
        assert_eq!(w.find("notebook-submit").disabled(), Some(true));
        w.input("  ", cx);
        w.click("notebook-submit", cx);
        w.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(
        matches!(workspace_reply(&backend, WorkspaceCommand::Books), WorkspaceReply::Books(books) if books.is_empty())
    );
    cx.update_window(window, |_, w, cx| {
        w.press("escape", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| w.try_find("notebook-form").is_none());
    cx.update_window(window, |_, w, cx| {
        w.click("workspace-create-book", cx);
        w.render_frame(cx);
        assert_eq!(w.find("notebook-name").value(), Some(""));
        w.input("旅行手记", cx);
        click_label(w, "笔记本颜色", cx);
        w.click(("featured-color", 4usize), cx);
        w.click("notebook-color-reset", cx);
        assert_eq!(w.find("notebook-color-reset").disabled(), Some(true));
        click_label(w, "笔记本颜色", cx);
        w.hover(("featured-color", 4usize), cx);
        w.within("notebook-color").click("input-state", cx);
        w.press("secondary-a", cx);
        w.input("#33669980", cx);
        w.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    for (width, height, dark) in [(720., 560., false), (480., 520., true)] {
        cx.simulate_window_resize(window, size(px(width), px(height)));
        cx.update_window(window, |_, w, cx| {
            gpui_kit::component::Theme::change(
                if dark {
                    gpui_kit::component::ThemeMode::Dark
                } else {
                    gpui_kit::component::ThemeMode::Light
                },
                Some(w),
                cx,
            );
            w.render_frame(cx);
            let panel = w.find("surface").bounds();
            let name = w.find("notebook-name").bounds();
            let color = w.find("notebook-color").bounds();
            let submit = w.find("notebook-submit").bounds();
            assert!(panel.left() >= px(0.) && panel.right() <= w.viewport_size().width);
            assert!(panel.top() >= px(0.) && panel.bottom() <= w.viewport_size().height);
            assert_eq!(name.left(), color.left());
            assert_eq!(name.right(), color.right());
            assert!(submit.bottom() <= panel.bottom());
            assert!(w.try_find("notebook-form").is_some());
        })
        .unwrap();
    }
    cx.update_window(window, |_, w, cx| {
        w.click("notebook-submit", cx);
        w.click("notebook-submit", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("notebook-form").is_none()
            && w.find("workspace-notebooks").label() == Some("切换笔记本：旅行手记")
    });
    let WorkspaceReply::Books(books) = workspace_reply(&backend, WorkspaceCommand::Books) else {
        panic!()
    };
    assert_eq!(books.len(), 1);
    assert!(books[0].icon.is_empty());
    assert_eq!(books[0].color.to_lowercase(), "#33669980");
    cx.update_window(window, |_, w, cx| {
        w.click("workspace-notebooks", cx);
        click_label(w, "新建笔记本", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| w.try_find("notebook-name").is_some());
    cx.update_window(window, |_, w, cx| {
        w.click("notebook-name", cx);
        w.input("默认笔记本", cx);

        w.click("notebook-name", cx);
        w.press("enter", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("notebook-form").is_none()
            && w.find("workspace-notebooks").label() == Some("切换笔记本：默认笔记本")
    });
    let WorkspaceReply::Books(books) = workspace_reply(&backend, WorkspaceCommand::Books) else {
        panic!()
    };
    assert_eq!(books.len(), 2);
    let plain = books
        .iter()
        .find(|book| book.title == "默认笔记本")
        .unwrap();
    assert!(plain.icon.is_empty() && plain.color.is_empty());
}

#[gpui_kit::test]
fn new_notebook_ime_and_failed_create_preserve_draft_for_retry(cx: &mut TestAppContext) {
    use gpui_kit::{ElementInputHandler, component::WindowExt, test::TestInput};
    cx.background_executor.allow_parking();
    let backend = Backend::new();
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
                    size(px(1000.), px(700.)),
                ))),
                ..Default::default()
            },
            cx,
            |w, cx| cx.new(|cx| Workspace::new(w, cx)),
        )
        .unwrap()
    });
    spin(cx, window, |w, _| {
        w.try_find("workspace-create-book")
            .is_some_and(|b| b.disabled() != Some(true))
    });
    let input = cx
        .update_window(window, |_, w, cx| {
            w.click("workspace-create-book", cx);
            w.render_frame(cx);
            let input = w.focused_input(cx).unwrap().as_input().unwrap().clone();
            let handler = ElementInputHandler::new(w.find("notebook-name").bounds(), input.clone());
            TestInput::new(handler, w).compose_text(None, "旅行手记", Some(4..4), cx);
            w.press("enter", cx);
            input
        })
        .unwrap();
    cx.run_until_parked();
    assert!(
        matches!(workspace_reply(&backend, WorkspaceCommand::Books), WorkspaceReply::Books(books) if books.is_empty())
    );
    cx.update_window(window, |_, w, cx| {
        assert!(w.try_find("notebook-form").is_some());
        let handler = ElementInputHandler::new(w.find("notebook-name").bounds(), input.clone());
        TestInput::new(handler, w).commit_text("旅行手记", cx);
        click_label(w, "笔记本颜色", cx);
        w.click(("featured-color", 0usize), cx);
    })
    .unwrap();
    let workspace = backend.root.join("workspace");
    let unavailable = backend.root.join("workspace-unavailable");
    std::fs::rename(&workspace, &unavailable).unwrap();
    cx.update_window(window, |_, w, cx| w.click("notebook-submit", cx))
        .unwrap();
    spin(cx, window, |w, _| w.try_find("notebook-error").is_some());
    cx.update_window(window, |_, w, _| {
        assert_eq!(w.find("notebook-name").value(), Some("旅行手记"));
        assert_ne!(w.find("notebook-color-reset").disabled(), Some(true));
        assert_ne!(w.find("notebook-submit").disabled(), Some(true));
    })
    .unwrap();
    std::fs::rename(&unavailable, &workspace).unwrap();
    cx.update_window(window, |_, w, cx| w.click("notebook-submit", cx))
        .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("notebook-form").is_none()
            && w.find("workspace-notebooks").label() == Some("切换笔记本：旅行手记")
    });
    let WorkspaceReply::Books(books) = workspace_reply(&backend, WorkspaceCommand::Books) else {
        panic!()
    };
    assert_eq!(books.len(), 1);
    assert_eq!(books[0].title, "旅行手记");
    assert!(books[0].icon.is_empty());
    let expected = cx.update(|cx| {
        use gpui_kit::component::ActiveTheme;
        serde_json::to_value(cx.theme().red.to_rgb())
            .unwrap()
            .as_str()
            .unwrap()[..7]
            .to_uppercase()
    });
    assert_eq!(books[0].color, expected);
}

#[gpui_kit::test]
fn notebook_settings_reuses_dialog_and_preserves_open_note(cx: &mut TestAppContext) {
    cx.background_executor.allow_parking();
    let backend = Backend::new();
    let WorkspaceReply::Book(book) = workspace_reply(
        &backend,
        WorkspaceCommand::CreateBook {
            title: "旅行手记".into(),
            icon: String::new(),
            color: "#33669980".into(),
        },
    ) else {
        panic!()
    };
    let WorkspaceReply::Node(note) = workspace_reply(
        &backend,
        WorkspaceCommand::CreateNode {
            book: book.id,
            parent: None,
            title: "行程".into(),
            folder: false,
        },
    ) else {
        panic!()
    };
    cx.update(|cx| {
        gpui_kit::init(cx);
        anynote_desktop::shell::install_actions(cx);
        BackendSession::install(backend.client.clone(), cx);
    });
    let (window, _) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |w, cx| {
            cx.new(|cx| Workspace::new(w, cx))
        })
        .unwrap()
    });
    let row = format!("open-{}", note.id.note());
    spin(cx, window, |w, _| w.try_find(row.clone()).is_some());
    cx.update_window(window, |_, w, cx| w.click(row.clone(), cx))
        .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("document-title-input")
            .is_some_and(|title| title.value() == Some(note.title.as_str()))
    });
    cx.update_window(window, |_, w, cx| {
        w.click("document-content", cx);
        w.input("行程草稿", cx);
        w.click("workspace-notebooks", cx);
        assert!(w.find_by_label("笔记本设置").visible());
        click_label(w, "笔记本设置", cx);
        w.render_frame(cx);
        assert_eq!(w.find("notebook-name").value(), Some("旅行手记"));
        assert_eq!(w.find("notebook-name").focused(), Some(true));
        assert_eq!(w.find("notebook-submit").label(), Some("保存"));
        assert!(w.find_by_label("笔记本颜色").visible());
        click_label(w, "笔记本颜色", cx);
        assert_eq!(
            w.within("notebook-color").find("input-state").value(),
            Some("#33669980")
        );
        w.press("escape", cx);
        w.click("notebook-name", cx);
        w.press("secondary-a", cx);
        w.input("放弃的修改", cx);
        w.click("notebook-color-reset", cx);
        w.click("notebook-cancel", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| w.try_find("notebook-form").is_none());
    let WorkspaceReply::Books(books) = workspace_reply(&backend, WorkspaceCommand::Books) else {
        panic!()
    };
    assert_eq!(books[0].title, "旅行手记");
    assert_eq!(books[0].color, "#33669980");
    cx.update_window(window, |_, w, cx| {
        w.click("workspace-notebooks", cx);
        assert!(w.find_by_label("笔记本设置").visible());
        click_label(w, "笔记本设置", cx);
        w.render_frame(cx);
        assert_eq!(w.find("notebook-name").value(), Some("旅行手记"));
        w.click("notebook-name", cx);
        w.press("secondary-a", cx);
        w.input("  ", cx);
        assert_eq!(w.find("notebook-submit").disabled(), Some(true));
        w.press("secondary-a", cx);
        w.input("  旅行计划  ", cx);
        assert!(w.find_by_label("笔记本颜色").visible());
        click_label(w, "笔记本颜色", cx);
        w.within("notebook-color").click("input-state", cx);
        w.press("secondary-a", cx);
        w.input("#AABBCC80", cx);
        w.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, w, cx| w.click("notebook-submit", cx))
        .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("notebook-form").is_none()
            && w.find("workspace-notebooks").label() == Some("切换笔记本：旅行计划")
    });
    cx.update_window(window, |_, w, _| {
        assert!(w.find("document-content").visible());
        assert!(w.find(row.clone()).visible());
    })
    .unwrap();
    let WorkspaceReply::Books(books) = workspace_reply(&backend, WorkspaceCommand::Books) else {
        panic!()
    };
    assert_eq!(books.len(), 1);
    assert_eq!(books[0].id, book.id);
    assert_eq!(books[0].title, "旅行计划");
    assert_eq!(books[0].color, "#AABBCC80");
    let Reply::Document(saved) = reply(
        &backend.client,
        Command::OpenDocument {
            id: note.id.clone(),
        },
    ) else {
        panic!()
    };
    assert_eq!(markdown::to_html(saved.content().body()), "<p>行程草稿</p>");
}

fn note_tree_fixture(
    cx: &mut TestAppContext,
    items: &[(&str, bool)],
) -> (Backend, Book, Vec<Entry>, gpui_kit::AnyWindowHandle) {
    cx.background_executor.allow_parking();
    let backend = Backend::new();
    let WorkspaceReply::Book(book) = workspace_reply(
        &backend,
        WorkspaceCommand::CreateBook {
            title: "条目交互".into(),
            icon: String::new(),
            color: String::new(),
        },
    ) else {
        panic!()
    };
    let notes = items
        .iter()
        .map(|(title, folder)| {
            let WorkspaceReply::Node(node) = workspace_reply(
                &backend,
                WorkspaceCommand::CreateNode {
                    book: book.id,
                    parent: None,
                    title: (*title).into(),
                    folder: *folder,
                },
            ) else {
                panic!()
            };
            node
        })
        .collect::<Vec<_>>();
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
                    size(px(720.), px(600.)),
                ))),
                ..Default::default()
            },
            cx,
            |w, cx| cx.new(|cx| Workspace::new(w, cx)),
        )
        .unwrap()
    });
    cx.update_window(window, |_, w, _| w.activate_window())
        .unwrap();
    cx.run_until_parked();
    spin(cx, window, |w, _| {
        w.try_find(format!("open-{}", notes[0].id.note())).is_some()
            && w.find("workspace-new-note").disabled() != Some(true)
    });
    (backend, book, notes, window)
}

#[gpui_kit::test]
fn context_menus_import_into_folder_and_export_note(cx: &mut TestAppContext) {
    let (backend, book, notes, window) =
        note_tree_fixture(cx, &[("导入目标", true), ("其他笔记", false)]);
    let folder_row = format!("open-{}", notes[0].id.note());
    let other_row = format!("open-{}", notes[1].id.note());
    let source = backend.root.join("导入测试.md");
    std::fs::write(&source, "# 导入内容\n\n保留正文").unwrap();
    cx.update_window(window, |_, w, cx| {
        let folder = w.find("workspace-new-folder").bounds();
        let note = w.find("workspace-new-note").bounds();
        assert!(folder.right() <= note.left());
        assert_eq!(folder.center().y, note.center().y);
        assert!(w.try_find("workspace-import").is_none());
        w.dispatch_action(Box::new(anynote_desktop::workspace::ImportFiles), cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|_| None);
    cx.run_until_parked();
    let open_import = |cx: &mut TestAppContext| {
        cx.update_window(window, |_, w, cx| {
            w.right_click(folder_row.clone(), cx);
        })
        .unwrap();
        spin(cx, window, |w, _| {
            w.within("popup-menu")
                .try_find_by_label("导入笔记…")
                .is_some()
        });
        cx.update_window(window, |_, w, cx| {
            assert!(w.try_find_by_label("导出").is_none());
            let point = w
                .within("popup-menu")
                .find_by_label("导入笔记…")
                .bounds()
                .center();
            w.pointer_move(point, None, cx);
            w.pointer_down(point, gpui_kit::MouseButton::Left, cx);
            w.pointer_up(point, gpui_kit::MouseButton::Left, cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert!(cx.did_prompt_for_paths());
    };
    open_import(cx);
    cx.simulate_path_prompt_response(|_| None);
    cx.run_until_parked();
    open_import(cx);
    cx.simulate_path_prompt_response(|options| {
        assert!(options.files && !options.directories && !options.multiple);
        Some(vec![source.clone()])
    });
    spin(cx, window, |w, _| {
        w.find("workspace-new-note").disabled() != Some(true)
            && matches!(workspace_reply(&backend, WorkspaceCommand::Nodes {
                book: book.id, trash: false, offset: 0,
            }), WorkspaceReply::Nodes { entries, .. } if entries.len() == 3)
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
    assert_eq!(entries.len(), 3);
    let imported = entries
        .iter()
        .find(|node| node.title == "导入测试.md")
        .unwrap();
    assert_eq!(imported.parent, Some(notes[0].id.note()));
    cx.update_window(window, |_, w, cx| w.click(other_row.clone(), cx))
        .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("document-title-input")
            .is_some_and(|title| title.value() == Some("其他笔记"))
    });
    cx.update_window(window, |_, w, cx| {
        w.click("document-title-input", cx);
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-a"
            } else {
                "ctrl-a"
            },
            cx,
        );
        w.input("未保存的新标题", cx);
        w.right_click(other_row.clone(), cx);
    })
    .unwrap();
    spin(cx, window, |w, _| w.try_find_by_label("导出").is_some());
    cx.update_window(window, |_, w, cx| {
        assert!(
            w.within("popup-menu")
                .try_find_by_label("导入笔记…")
                .is_none()
        );
        click_label(w, "导出", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(cx.did_prompt_for_new_path());
    cx.simulate_new_path_selection(|_| None);
    cx.run_until_parked();
    cx.update_window(window, |_, w, cx| w.right_click(other_row.clone(), cx))
        .unwrap();
    spin(cx, window, |w, _| w.try_find_by_label("导出").is_some());
    cx.update_window(window, |_, w, cx| click_label(w, "导出", cx))
        .unwrap();
    cx.run_until_parked();
    let output = backend.root.join("note.zip");
    cx.simulate_new_path_selection(|_| Some(output.clone()));
    spin(cx, window, |w, _| {
        output.exists() && w.try_find_by_label("笔记已导出").is_some()
    });
    assert!(std::fs::read(&output).unwrap().starts_with(b"PK"));
    let Reply::Document(saved) = reply(
        &backend.client,
        Command::OpenDocument {
            id: notes[1].id.clone(),
        },
    ) else {
        panic!()
    };
    assert_eq!(saved.content().title(), "未保存的新标题");
    cx.update_window(window, |_, w, _| w.remove_window())
        .unwrap();
}

#[gpui_kit::test]
fn system_capture_open_waits_for_notebook_and_imports_after_startup(cx: &mut TestAppContext) {
    cx.background_executor.allow_parking();
    let backend = Backend::new();
    let capture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/rust-migration/corpus/capture.anyclip")
        .canonicalize()
        .unwrap();
    let window = cx.update(|cx| {
        gpui_kit::init(cx);
        anynote_desktop::shell::install_actions(cx);
        BackendSession::install(backend.client.clone(), cx);
        anynote_desktop::file_open::open(vec![backend.root.join("missing.anyclip"), capture], cx)
            .unwrap();
        cx.windows()[0]
    });
    spin(cx, window, |w, _| {
        w.try_find_by_label("请先新建或打开笔记本，随后将继续导入。")
            .is_some()
    });
    let WorkspaceReply::Book(book) = workspace_reply(
        &backend,
        WorkspaceCommand::CreateBook {
            title: "系统导入".into(),
            icon: String::new(),
            color: String::new(),
        },
    ) else {
        panic!()
    };
    cx.update_window(window, |_, w, cx| {
        w.dispatch_action(Box::new(anynote_desktop::workspace::Refresh), cx);
    })
    .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("workspace-new-note")
            .is_some_and(|button| button.disabled() != Some(true))
            && matches!(workspace_reply(&backend, WorkspaceCommand::Nodes {
                book: book.id, trash: false, offset: 0,
            }), WorkspaceReply::Nodes { entries, .. } if entries.len() == 1)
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
    let Reply::Document(note) = reply(
        &backend.client,
        Command::OpenDocument {
            id: entries[0].id.clone(),
        },
    ) else {
        panic!()
    };
    assert!(!note.content().body().is_empty());
    cx.update_window(window, |_, w, _| w.remove_window())
        .unwrap();
}

#[gpui_kit::test]
fn note_inline_rename_commits_cancels_and_keeps_row_geometry(cx: &mut TestAppContext) {
    let (backend, book, notes, window) =
        note_tree_fixture(cx, &[("测试笔记", false), ("另一篇", false)]);
    let row = format!("open-{}", notes[0].id.note());
    let original = cx
        .update_window(window, |_, w, _| w.find(row.clone()).bounds())
        .unwrap();
    let start_rename = |cx: &mut TestAppContext| {
        cx.update_window(window, |_, w, cx| w.right_click(row.clone(), cx))
            .unwrap();
        spin(cx, window, |w, _| !w.find_all_by_label("重命名").is_empty());
        cx.update_window(window, |_, w, cx| click_label(w, "重命名", cx))
            .unwrap();
        spin(cx, window, |w, _| {
            w.try_find("workspace-rename")
                .is_some_and(|input| input.focused() == Some(true))
        });
    };
    let title = || {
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
        entries
            .into_iter()
            .find(|node| node.id == notes[0].id)
            .unwrap()
            .title
    };
    start_rename(cx);
    cx.update_window(window, |_, w, cx| {
        assert!(w.try_find("dialog").is_none());
        assert_eq!(w.find(row.clone()).bounds(), original);
        let input = w.find("workspace-rename").bounds();
        assert!(input.left() >= original.left() && input.right() <= original.right());
        assert!(input.top() >= original.top() && input.bottom() <= original.bottom());
        assert_eq!(w.find("workspace-rename").value(), Some("测试笔记"));
        w.input("取消的名称", cx);
        w.press("escape", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| w.try_find("workspace-rename").is_none());
    assert_eq!(title(), "测试笔记");

    start_rename(cx);
    cx.update_window(window, |_, w, cx| {
        w.input("   ", cx);
        w.press("enter", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| w.try_find("workspace-rename").is_none());
    assert_eq!(title(), "测试笔记");

    start_rename(cx);
    cx.update_window(window, |_, w, cx| {
        w.input("  中文重命名  ", cx);
        w.press("enter", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| {
        title() == "中文重命名" && w.find("workspace-new-note").disabled() != Some(true)
    });

    start_rename(cx);
    cx.update_window(window, |_, w, cx| {
        w.input("失焦保存", cx);
        w.click("workspace-search", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| {
        title() == "失焦保存" && w.try_find("workspace-rename").is_none()
    });
    cx.update_window(window, |_, w, cx| w.press("escape", cx))
        .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("dialog").is_none() && w.find("workspace-new-note").disabled() != Some(true)
    });
    start_rename(cx);
    cx.update_window(window, |_, w, cx| {
        w.input("切换前保存", cx);
        w.click(format!("open-{}", notes[1].id.note()), cx);
    })
    .unwrap();
    spin(cx, window, |w, _| {
        title() == "切换前保存"
            && w.try_find("workspace-rename").is_none()
            && w.try_find("document-title").is_some()
            && matches!(workspace_reply(&backend, WorkspaceCommand::Preferences), WorkspaceReply::Preferences(prefs) if prefs.recent.first() == Some(&notes[1].id))
    });
    cx.update_window(window, |_, w, _| w.remove_window())
        .unwrap();
}

#[gpui_kit::test]
fn note_tree_drag_reorders_both_directions_and_moves_out_of_folder(cx: &mut TestAppContext) {
    let (backend, book, notes, window) = note_tree_fixture(
        cx,
        &[
            ("第一篇", false),
            ("第二篇", false),
            ("第三篇", false),
            ("目录", true),
        ],
    );
    let entries = || {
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
        entries
    };
    let drag = |cx: &mut TestAppContext, source: usize, target: usize, fraction: f32| {
        cx.update_window(window, |_, w, cx| {
            let from = w
                .find(format!("open-{}", notes[source].id.note()))
                .bounds()
                .center();
            let target = w.find(format!("open-{}", notes[target].id.note())).bounds();
            let to = gpui_kit::point(
                target.center().x,
                target.top() + target.size.height * fraction,
            );
            w.drag(from, to, cx);
        })
        .unwrap();
    };
    let wait_order = |cx: &mut TestAppContext, order: &[usize]| {
        spin(cx, window, |w, _| {
            let actual = entries()
                .into_iter()
                .filter(|node| node.parent.is_none())
                .map(|node| node.id)
                .collect::<Vec<_>>();
            actual
                == order
                    .iter()
                    .map(|ix| notes[*ix].id.clone())
                    .collect::<Vec<_>>()
                && w.find("workspace-new-note").disabled() != Some(true)
        });
        cx.update_window(window, |_, w, _| {
            for pair in order.windows(2) {
                assert!(
                    w.find(format!("open-{}", notes[pair[0]].id.note()))
                        .bounds()
                        .top()
                        < w.find(format!("open-{}", notes[pair[1]].id.note()))
                            .bounds()
                            .top()
                );
            }
        })
        .unwrap();
    };
    drag(cx, 0, 2, 0.9);
    wait_order(cx, &[1, 2, 0, 3]);
    drag(cx, 0, 1, 0.1);
    wait_order(cx, &[0, 1, 2, 3]);
    drag(cx, 0, 3, 0.5);
    spin(cx, window, |w, _| {
        entries()
            .iter()
            .any(|node| node.id == notes[0].id && node.parent == Some(notes[3].id.note()))
            && w.find("workspace-new-note").disabled() != Some(true)
    });
    // A folder cannot be moved underneath its own child.
    drag(cx, 3, 0, 0.9);
    cx.run_until_parked();
    assert!(
        entries()
            .iter()
            .any(|node| node.id == notes[3].id && node.parent.is_none())
    );
    drag(cx, 0, 3, 0.9);
    wait_order(cx, &[1, 2, 3, 0]);
    // Self drops leave the persisted order intact.
    drag(cx, 0, 0, 0.1);
    wait_order(cx, &[1, 2, 3, 0]);
    cx.update_window(window, |_, w, _| w.remove_window())
        .unwrap();
}

#[gpui_kit::test]
fn note_runtime_undo_redo_survives_switch_and_close(cx: &mut TestAppContext) {
    cx.background_executor.allow_parking();
    let backend = Backend::new();
    let WorkspaceReply::Book(book) = workspace_reply(
        &backend,
        WorkspaceCommand::CreateBook {
            title: "Runtime".into(),
            icon: String::new(),
            color: String::new(),
        },
    ) else {
        panic!()
    };
    let mut notes = Vec::new();
    for title in ["First", "Second"] {
        let WorkspaceReply::Node(note) = workspace_reply(
            &backend,
            WorkspaceCommand::CreateNode {
                book: book.id,
                parent: None,
                title: title.into(),
                folder: false,
            },
        ) else {
            panic!()
        };
        notes.push(note);
    }
    let mut prefs = Preferences::default();
    prefs.active_book = Some(book.id);
    workspace_reply(&backend, WorkspaceCommand::SetPreferences(prefs));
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
                    size(px(1200.), px(800.)),
                ))),
                ..Default::default()
            },
            cx,
            |w, cx| cx.new(|cx| Workspace::new(w, cx)),
        )
        .unwrap()
    });
    let open = |cx: &mut TestAppContext, ix: usize| {
        let id = notes[ix].id.clone();
        let button = format!("open-{}", id.note());
        spin(cx, window, |w, _| {
            w.try_find(button.clone()).is_some()
                && w.find("workspace-new-note").disabled() != Some(true)
        });
        cx.update_window(window, |_, w, cx| w.click(button.clone(), cx))
            .unwrap();
        spin(cx, window, |w, _| {
            w.try_find("document-content").is_some()
                && w.find("workspace-new-note").disabled() != Some(true)
                && matches!(
                    workspace_reply(&backend, WorkspaceCommand::Preferences),
                    WorkspaceReply::Preferences(prefs) if prefs.recent.first() == Some(&id)
                )
        });
    };
    let saved = |cx: &mut TestAppContext, ix: usize, html: &str| {
        spin(cx, window, |_, _| {
            matches!(reply(&backend.client, Command::OpenDocument {
            id: notes[ix].id.clone(),
        }), Reply::Document(snapshot) if markdown::to_html(snapshot.content().body()) == html)
        });
    };
    open(cx, 0);
    cx.update_window(window, |_, w, cx| {
        w.click("document-content", cx);
        w.input("First edit", cx);
    })
    .unwrap();
    open(cx, 1);
    saved(cx, 0, "<p>First edit</p>");
    cx.update_window(window, |_, w, cx| {
        w.click("document-content", cx);
        w.input("Second edit", cx);
    })
    .unwrap();
    open(cx, 0);
    saved(cx, 1, "<p>Second edit</p>");
    cx.update_window(window, |_, w, cx| {
        w.click("document-content", cx);
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-z"
            } else {
                "ctrl-z"
            },
            cx,
        );
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-s"
            } else {
                "ctrl-s"
            },
            cx,
        );
    })
    .unwrap();
    saved(cx, 0, "");
    cx.update_window(window, |_, w, cx| {
        w.dispatch_action(Box::new(anynote_desktop::workspace::CloseNote), cx);
    })
    .unwrap();
    spin(cx, window, |w, _| w.try_find("document-content").is_none());
    open(cx, 0);
    cx.update_window(window, |_, w, cx| {
        w.click("document-content", cx);
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-shift-z"
            } else {
                "ctrl-shift-z"
            },
            cx,
        );
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-s"
            } else {
                "ctrl-s"
            },
            cx,
        );
    })
    .unwrap();
    saved(cx, 0, "<p>First edit</p>");
    saved(cx, 1, "<p>Second edit</p>");
    cx.update_window(window, |_, w, _| w.remove_window())
        .unwrap();
}

fn submit_new_node(cx: &mut TestAppContext, window: gpui_kit::AnyWindowHandle, title: &str) {
    spin(cx, window, |w, _| {
        w.try_find("workspace-rename")
            .is_some_and(|input| input.focused() == Some(true))
    });
    cx.update_window(window, |_, w, cx| {
        assert_eq!(w.find("workspace-rename").value(), Some(""));
        w.input(title, cx);
        w.press("enter", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("workspace-rename").is_none()
            && w.find("workspace-new-note").disabled() != Some(true)
    });
}

#[gpui_kit::test]
fn new_nodes_wait_for_names_and_cancel_without_writes(cx: &mut TestAppContext) {
    let (backend, book, _, window) = note_tree_fixture(cx, &[("已有笔记", false)]);
    let entries = || {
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
        entries
    };
    for button in ["workspace-new-note", "workspace-new-folder"] {
        for dismissal in ["enter", "escape", "blur"] {
            cx.update_window(window, |_, w, cx| w.click(button, cx))
                .unwrap();
            spin(cx, window, |w, _| {
                w.try_find("workspace-rename")
                    .is_some_and(|input| input.focused() == Some(true))
            });
            assert_eq!(entries().len(), 1);
            cx.update_window(window, |_, w, cx| {
                assert!(w.try_find("dialog").is_none());
                assert_eq!(w.find("workspace-rename").value(), Some(""));
                w.input(
                    if dismissal == "escape" {
                        "不保存"
                    } else {
                        "   "
                    },
                    cx,
                );
                if dismissal == "blur" {
                    w.click("workspace-search", cx);
                } else {
                    w.press(dismissal, cx);
                }
            })
            .unwrap();
            spin(cx, window, |w, _| w.try_find("workspace-rename").is_none());
            assert_eq!(entries().len(), 1);
            if dismissal == "blur" {
                cx.update_window(window, |_, w, cx| w.press("escape", cx))
                    .unwrap();
                spin(cx, window, |w, _| w.try_find("workspace-query").is_none());
            }
        }
    }
    cx.update_window(window, |_, w, cx| w.click("workspace-new-folder", cx))
        .unwrap();
    submit_new_node(cx, window, "  新目录  ");
    let folder = entries()
        .into_iter()
        .find(|node| node.title == "新目录")
        .unwrap();
    assert!(folder.folder && folder.parent.is_none());
    cx.update_window(window, |_, w, cx| {
        w.right_click(format!("open-{}", folder.id.note()), cx);
    })
    .unwrap();
    spin(cx, window, |w, _| {
        !w.find_all_by_label("新建笔记").is_empty()
    });
    cx.update_window(window, |_, w, cx| {
        let menu = w.within("popup-menu");
        let point = menu.find_by_label("新建笔记").bounds().center();
        w.pointer_move(point, None, cx);
        w.pointer_down(point, gpui_kit::MouseButton::Left, cx);
        w.pointer_up(point, gpui_kit::MouseButton::Left, cx);
    })
    .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("workspace-rename")
            .is_some_and(|input| input.focused() == Some(true))
    });
    assert_eq!(entries().len(), 2);
    cx.update_window(window, |_, w, cx| {
        let field = w.find("workspace-rename");
        assert_eq!(field.value(), Some(""));
        let parent = w.find(format!("open-{}", folder.id.note())).bounds();
        assert!(field.bounds().top() >= parent.bottom());
        w.input("  目录里的笔记  ", cx);
    })
    .unwrap();
    assert_eq!(entries().len(), 2);
    cx.update_window(window, |_, w, cx| w.click("workspace-search", cx))
        .unwrap();
    spin(cx, window, |w, _| {
        entries().len() == 3
            && w.try_find("workspace-rename").is_none()
            && w.find("workspace-new-note").disabled() != Some(true)
    });
    let note = entries()
        .into_iter()
        .find(|node| node.title == "目录里的笔记")
        .unwrap();
    assert!(!note.folder);
    assert_eq!(note.parent, Some(folder.id.note()));
}

#[gpui_kit::test]
fn new_node_composition_failure_retry_and_narrow_focus(cx: &mut TestAppContext) {
    use gpui_kit::{ElementInputHandler, component::WindowExt, test::TestInput};
    let (backend, book, _, window) = note_tree_fixture(cx, &[("已有笔记", false)]);
    cx.simulate_window_resize(window, size(px(520.), px(480.)));
    cx.update_window(window, |_, w, cx| w.click("workspace-new-note", cx))
        .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("workspace-rename")
            .is_some_and(|input| input.focused() == Some(true))
    });
    let input = cx
        .update_window(window, |_, w, cx| {
            let field = w.find("workspace-rename");
            let tree = w.find("workspace-note-tree").bounds();
            assert!(field.bounds().left() >= tree.left());
            assert!(field.bounds().right() <= tree.right());
            let input = w.focused_input(cx).unwrap().as_input().unwrap().clone();
            let handler = ElementInputHandler::new(field.bounds(), input.clone());
            TestInput::new(handler, w).compose_text(None, "中文名称", Some(4..4), cx);
            w.press("enter", cx);
            input
        })
        .unwrap();
    cx.run_until_parked();
    let entries = || {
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
        entries
    };
    assert_eq!(entries().len(), 1);
    let long_title = "长".repeat(241);
    cx.update_window(window, |_, w, cx| {
        assert!(w.try_find("workspace-rename").is_some());
        let handler = ElementInputHandler::new(w.find("workspace-rename").bounds(), input.clone());
        TestInput::new(handler, w).commit_text(&long_title, cx);
        w.press("enter", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("workspace-status").is_some_and(|status| {
            status
                .label()
                .is_some_and(|label| label.starts_with("新建未完成"))
        }) && w.find("workspace-rename").focused() == Some(true)
    });
    assert_eq!(entries().len(), 1);
    cx.update_window(window, |_, w, cx| {
        assert_eq!(
            w.find("workspace-rename").value(),
            Some(long_title.as_str())
        );
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-a"
            } else {
                "ctrl-a"
            },
            cx,
        );
        w.input("中文笔记", cx);
        w.press("enter", cx);
        w.press("enter", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("workspace-rename").is_none()
            && w.find("workspace-new-note").disabled() != Some(true)
    });
    let nodes = entries();
    assert_eq!(nodes.len(), 2);
    assert!(
        nodes
            .iter()
            .any(|node| node.title == "中文笔记" && !node.folder)
    );
}

#[gpui_kit::test]
fn document_title_edits_save_and_follow_body_scroll(cx: &mut TestAppContext) {
    let (backend, book, notes, window) =
        note_tree_fixture(cx, &[("原名称", false), ("另一篇", false)]);
    let id = notes[0].id.clone();
    let open = format!("open-{}", id.note());
    let saved = || {
        let Reply::Document(snapshot) =
            reply(&backend.client, Command::OpenDocument { id: id.clone() })
        else {
            panic!()
        };
        snapshot
    };
    cx.update_window(window, |_, w, cx| w.click(open.clone(), cx))
        .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("document-title-input").is_some()
    });
    for width in [1440., 720.] {
        cx.simulate_window_resize(window, size(px(width), px(700.)));
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            let title = w.find("document-title-input").bounds();
            let content = w.find("document-content").bounds();
            assert!(title.left() > content.left() && title.right() < content.right());
            assert!(title.top() >= content.top() && title.bottom() < content.bottom());
        })
        .unwrap();
    }
    cx.update_window(window, |_, w, cx| {
        w.click("document-title-input", cx);
        w.press("secondary-a", cx);
        w.input("中文笔记标题", cx);
        assert_eq!(w.find("document-title-input").value(), Some("中文笔记标题"));
    })
    .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(700));
    spin(cx, window, |_, _| {
        saved().content().title() == "中文笔记标题"
    });
    assert_eq!(saved().content().body(), "");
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
    assert_eq!(
        entries.iter().find(|entry| entry.id == id).unwrap().title,
        "中文笔记标题"
    );
    cx.update_window(window, |_, w, cx| {
        assert_eq!(w.find("document-title-input").value(), Some("中文笔记标题"));
        w.press("secondary-a", cx);
        w.press("secondary-c", cx);
        assert_eq!(
            cx.read_from_clipboard().and_then(|item| item.text()),
            Some("中文笔记标题".into())
        );
        w.press("end", cx);
        w.input("X", cx);
        w.press("secondary-z", cx);
        assert_eq!(w.find("document-title-input").value(), Some("中文笔记标题"));
        w.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, w, cx| {
        assert_ne!(w.find("document-title-input").focused(), Some(true));
        w.input("正文内容", cx);
        w.press("secondary-s", cx);
    })
    .unwrap();
    spin(cx, window, |_, _| {
        markdown::to_html(saved().content().body()).contains("正文内容")
    });
    assert_eq!(saved().content().title(), "中文笔记标题");
    cx.update_window(window, |_, w, cx| {
        w.click("document-title-input", cx);
        w.press("secondary-a", cx);
        w.press("backspace", cx);
        w.press("enter", cx);
    })
    .unwrap();
    spin(cx, window, |_, _| saved().content().title() == "无标题");
    cx.update_window(window, |_, w, cx| {
        assert_eq!(w.find("document-title-input").value(), Some(""));
        w.input(&"\n\n正文段落".repeat(40), cx);
        w.scroll(
            "document-content",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(-900.))),
            cx,
        );
        assert!(
            w.try_find("document-title-input")
                .is_none_or(|title| !title.visible())
        );
        w.press("secondary-home", cx);
    })
    .unwrap();
    cx.update_window(window, |_, w, cx| {
        w.click(format!("open-{}", notes[1].id.note()), cx);
    })
    .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("document-title-input")
            .is_some_and(|title| title.value() == Some("另一篇"))
            && w.find("workspace-new-note").disabled() != Some(true)
    });
    cx.update_window(window, |_, w, cx| w.click(open.clone(), cx))
        .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("document-title-input")
            .is_some_and(|title| title.value() == Some("无标题"))
    });
    assert!(markdown::to_html(saved().content().body()).contains("正文内容"));
    cx.update_window(window, |_, w, _| w.remove_window())
        .unwrap();
}

fn capture_import_opens_result(cx: &mut TestAppContext, drop_target: Option<&'static str>) {
    use gpui_kit::{ExternalPaths, FileDropEvent, PlatformInput};
    let (backend, book, notes, window) =
        note_tree_fixture(cx, &[("收集目录", true), ("当前笔记", false)]);
    let source = std::env::var_os("ANYNOTE_TEST_CAPTURE")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../tests/fixtures/rust-migration/corpus/capture.anyclip")
        });
    cx.update_window(window, |_, w, cx| {
        w.click(format!("open-{}", notes[1].id.note()), cx);
    })
    .unwrap();
    spin(cx, window, |w, _| w.try_find("document-content").is_some());
    let import = |cx: &mut TestAppContext| {
        cx.update_window(window, |_, w, cx| {
            if let Some(target) = drop_target {
                let position = w.find(target).bounds().center();
                w.dispatch_event(
                    PlatformInput::FileDrop(FileDropEvent::Entered {
                        position,
                        paths: ExternalPaths(vec![source.clone()].into()),
                    }),
                    cx,
                );
                w.render_frame(cx);
                w.dispatch_event(
                    PlatformInput::FileDrop(FileDropEvent::Submit { position }),
                    cx,
                );
            } else {
                w.click(format!("open-{}", notes[0].id.note()), cx);
                w.render_frame(cx);
                w.dispatch_action(Box::new(anynote_desktop::workspace::ImportFiles), cx);
            }
        })
        .unwrap();
        if drop_target.is_none() {
            cx.run_until_parked();
            assert!(cx.did_prompt_for_paths());
            cx.simulate_path_prompt_response(|_| Some(vec![source.clone()]));
        }
    };
    import(cx);
    spin(cx, window, |_, _| {
        matches!(workspace_reply(&backend, WorkspaceCommand::Nodes {
            book: book.id, trash: false, offset: 0,
        }), WorkspaceReply::Nodes { entries, .. } if entries.len() == 3)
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
    let imported = entries
        .iter()
        .find(|entry| !notes.iter().any(|n| n.id == entry.id))
        .unwrap();
    assert_eq!(
        imported.parent,
        if drop_target.is_some() {
            None
        } else {
            Some(notes[0].id.note())
        }
    );
    for repeat in [false, true] {
        if repeat {
            cx.update_window(window, |_, w, cx| {
                w.click(format!("open-{}", notes[1].id.note()), cx);
            })
            .unwrap();
            spin(cx, window, |w, _| {
                w.find("document-title-input").value() == Some("当前笔记")
            });
            import(cx);
        }
        spin(cx, window, |w, _| {
            w.try_find("document-title-input")
                .is_some_and(|e| e.value() == Some(imported.title.as_str()))
                && w.try_find(format!("open-{}", imported.id.note())).is_some()
                && w.find("workspace-new-note").disabled() != Some(true)
        });
    }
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
    assert_eq!(
        entries.len(),
        3,
        "a repeated capture opens the existing note"
    );
    cx.update_window(window, |_, w, _| w.remove_window())
        .unwrap();
}

#[gpui_kit::test]
fn capture_picker_reveals_and_opens_imported_note(cx: &mut TestAppContext) {
    capture_import_opens_result(cx, None);
}

#[gpui_kit::test]
fn capture_drop_on_editor_imports_note_instead_of_image(cx: &mut TestAppContext) {
    capture_import_opens_result(cx, Some("document-content"));
}

#[gpui_kit::test]
fn capture_drop_on_sidebar_reveals_and_opens_note(cx: &mut TestAppContext) {
    capture_import_opens_result(cx, Some("workspace-note-tree"));
}
