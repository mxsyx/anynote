#![cfg(feature = "ui-tests")]
use anynote_core::{backend::*, management::*, workspace::*};
use anynote_desktop::{backend_session::BackendSession, workspace::Workspace};
use gpui_kit::{AppContext, TestAppContext, WindowOptions, test::TestWindowExt};

#[allow(dead_code)]
#[path = "support/media_ui.rs"]
mod support;
use support::{Backend, reply, spin};

fn workspace(backend: &Backend, command: WorkspaceCommand) -> WorkspaceReply {
    let Reply::Workspace(result) = reply(&backend.client, Command::Workspace(command)) else {
        panic!("workspace reply")
    };
    result
}

fn finish_sync(backend: &Backend) {
    // A failed multi-notebook sync may already have applied changes to another notebook.
    // Tests create that committed state locally and exercise the real terminal-event path.
    let Reply::Management(ManagementReply::Started(task)) = reply(
        &backend.client,
        Command::Management(ManagementCommand::Start {
            operation: Operation::SyncCloudAll {
                connection: "missing-test-connection".into(),
            },
            confirmed: false,
        }),
    ) else {
        panic!("sync task")
    };
    let Reply::Task(task) = reply(&backend.client, Command::WaitTask { task_id: task.id() }) else {
        panic!("terminal task")
    };
    assert_eq!(task.status(), TaskStatus::Failed);
}

#[gpui_kit::test]
fn sync_completion_refreshes_sidebar_without_management_dialog(cx: &mut TestAppContext) {
    cx.background_executor.allow_parking();
    let backend = Backend::new();
    let WorkspaceReply::Book(book) = workspace(
        &backend,
        WorkspaceCommand::CreateBook {
            title: "WebGL".into(),
            icon: String::new(),
            color: String::new(),
        },
    ) else {
        panic!("book")
    };
    let mut preferences = Preferences::default();
    preferences.active_book = Some(book.id);
    workspace(&backend, WorkspaceCommand::SetPreferences(preferences));
    cx.update(|cx| {
        gpui_kit::init(cx);
        anynote_desktop::shell::install_actions(cx);
        BackendSession::install(backend.client.clone(), cx);
    });
    let (window, _) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
            cx.new(|cx| Workspace::new(window, cx))
        })
        .unwrap()
    });
    spin(cx, window, |w, _| {
        w.try_find("workspace-notebooks").is_some_and(|button| {
            button.disabled() != Some(true)
                && button.label()
                    == Some(
                        anynote_core::tr!("workspace.switch_notebook_298", title = "WebGL")
                            .as_str(),
                    )
        })
    });
    let WorkspaceReply::Node(note) = workspace(
        &backend,
        WorkspaceCommand::CreateNode {
            book: book.id,
            parent: None,
            title: "向量相乘几何含义".into(),
            folder: false,
        },
    ) else {
        panic!("note")
    };
    let row = format!("open-{}", note.id.note());
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.try_find(row.clone()).is_none());
    })
    .unwrap();

    finish_sync(&backend);
    spin(cx, window, |w, _| w.try_find(row.clone()).is_some());
    cx.update_window(window, |_, w, cx| {
        w.click(row.clone(), cx);
    })
    .unwrap();
    spin(cx, window, |w, _| w.try_find("document-content").is_some());

    cx.update_window(window, |_, w, cx| {
        w.click(row.clone(), cx);
        w.press("f2", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| w.try_find("workspace-rename").is_some());
    let WorkspaceReply::Node(added) = workspace(
        &backend,
        WorkspaceCommand::CreateNode {
            book: book.id,
            parent: None,
            title: "同步期间新增".into(),
            folder: false,
        },
    ) else {
        panic!("note")
    };
    let added_row = format!("open-{}", added.id.note());
    finish_sync(&backend);
    cx.run_until_parked();
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.try_find("workspace-rename").is_some());
        assert!(w.try_find(added_row.clone()).is_none());
        w.press("escape", cx);
    })
    .unwrap();
    cx.background_executor
        .advance_clock(std::time::Duration::from_millis(100));
    spin(cx, window, |w, _| w.try_find(added_row.clone()).is_some());
    cx.update_window(window, |_, w, _| {
        assert!(w.try_find(row.clone()).is_some());
        assert!(w.try_find("document-content").is_some());
    })
    .unwrap();
}
