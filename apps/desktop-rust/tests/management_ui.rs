#![cfg(feature = "ui-tests")]
use anynote_core::{backend::*, management::*};
use anynote_desktop::{backend_session::BackendSession, management::open_dialog};
use gpui_kit::{
    AppContext, Bounds, TestAppContext, WindowBounds, WindowOptions, px, size,
    test::{TestQueryExt, TestWindowExt},
};
#[allow(dead_code)]
#[path = "support/media_ui.rs"]
mod media_ui;
use media_ui::{Backend, reply};
struct Host;
impl gpui_kit::Render for Host {
    fn render(
        &mut self,
        _: &mut gpui_kit::Window,
        _: &mut gpui_kit::Context<Self>,
    ) -> impl gpui_kit::IntoElement {
        gpui_kit::div()
    }
}
#[track_caller]
fn spin(
    cx: &mut TestAppContext,
    window: gpui_kit::AnyWindowHandle,
    condition: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) -> bool,
) {
    for _ in 0..400 {
        cx.background_executor
            .advance_clock(std::time::Duration::from_millis(100));
        cx.run_until_parked();
        if cx
            .update_window(window, |_, w, cx| {
                w.render_frame(cx);
                condition(w, cx)
            })
            .unwrap()
        {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let state = cx
        .update_window(window, |_, w, _| {
            (
                w.try_find("management-status")
                    .and_then(|s| s.label().map(str::to_owned)),
                w.try_find("management-report-summary")
                    .and_then(|s| s.label().map(str::to_owned)),
            )
        })
        .unwrap();
    panic!("management UI did not settle: {state:?}");
}
#[gpui_kit::test]
fn management_controls_run_integrity_and_diagnostics_with_real_backend(cx: &mut TestAppContext) {
    cx.background_executor.allow_parking();
    let backend = Backend::new();
    let Reply::Document(d) = reply(&backend.client, Command::CreateDocument) else {
        panic!()
    };
    let notebook = d.id().notebook().to_string();
    cx.update(|cx| {
        gpui_kit::init(cx);
        BackendSession::install(backend.client.clone(), cx);
    });
    let (window, _) = cx.update(|cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Default::default(),
                    size(px(1100.), px(850.)),
                ))),
                ..Default::default()
            },
            cx,
            |_, cx| cx.new(|_| Host),
        )
        .unwrap()
    });
    cx.update_window(window, |_, w, cx| open_dialog(w, cx))
        .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("management-status")
            .and_then(|s| s.label().map(str::to_owned))
            .is_some_and(|s| s.contains("已完成"))
    });
    cx.update_window(window, |_, w, cx| {
        media_ui::click_label(w, "诊断", cx);
        w.click("management-integrity", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("management-form-submit").is_some()
    });
    cx.update_window(window, |_, w, cx| {
        w.click("management-form-submit", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.try_find("management-form-submit").is_some());
        w.click(format!("management-choice-{notebook}"), cx);
        w.click("management-form-submit", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("management-report-summary")
            .and_then(|s| s.label().map(str::to_owned))
            .as_deref()
            == Some("完整性检查通过")
    });
    let Reply::Management(ManagementReply::Jobs(jobs)) = reply(
        &backend.client,
        Command::Management(ManagementCommand::Jobs),
    ) else {
        panic!()
    };
    assert!(jobs.iter().any(
        |j| matches!(j.operation(),Some(Operation::Integrity{notebook:book})if book==&notebook)
            && j.task().status() == TaskStatus::Completed
    ));
    cx.update_window(window, |_, w, cx| w.click("diagnostics-full", cx))
        .unwrap();
    spin(
        cx,
        window,
        |_, _| matches!(reply(&backend.client,Command::GetDiagnostics),Reply::Diagnostics(d)if d.level()==DiagnosticLevel::Full),
    );
    cx.update_window(window, |_, w, cx| w.click("diagnostics-clear", cx))
        .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("diagnostics-clear-confirm").is_some()
    });
    cx.update_window(window, |_, w, cx| w.press("escape", cx))
        .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("diagnostics-clear-confirm").is_none()
    });
    cx.update_window(window, |_, w, cx| {
        assert_eq!(w.find("diagnostics-clear").focused(), Some(true));
        w.click("diagnostics-clear", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("diagnostics-clear-confirm").is_some()
    });
    cx.update_window(window, |_, w, cx| w.click("diagnostics-clear-confirm", cx))
        .unwrap();
    spin(
        cx,
        window,
        |_, _| matches!(reply(&backend.client,Command::GetDiagnostics),Reply::Diagnostics(d)if d.events().is_empty()),
    );
}
#[gpui_kit::test]
fn connection_form_validation_masking_and_cancel_preserve_focus(cx: &mut TestAppContext) {
    cx.background_executor.allow_parking();
    let backend = Backend::new();
    cx.update(|cx| {
        gpui_kit::init(cx);
        BackendSession::install(backend.client.clone(), cx);
    });
    let (window, _) = cx.update(|cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Default::default(),
                    size(px(900.), px(700.)),
                ))),
                ..Default::default()
            },
            cx,
            |_, cx| cx.new(|_| Host),
        )
        .unwrap()
    });
    cx.update_window(window, |_, w, cx| open_dialog(w, cx))
        .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("management-status")
            .and_then(|s| s.label().map(str::to_owned))
            .is_some_and(|s| s.contains("已完成"))
    });
    cx.update_window(window, |_, w, cx| {
        media_ui::click_label(w, "云端备份", cx);
        w.click("management-add-connection", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("management-field-2").is_some()
    });
    cx.update_window(window, |_, w, cx| {
        w.click("management-field-2", cx);
        w.input("secret-test-token", cx);
        assert_ne!(
            w.find("management-field-2").value(),
            Some("secret-test-token")
        );
        w.click("management-form-submit", cx);
        w.render_frame(cx);
        assert!(w.try_find("management-form-submit").is_some());
        w.press("escape", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("management-form-submit").is_none()
    });
    cx.update_window(window, |_, w, _| {
        assert_eq!(w.find("management-add-connection").focused(), Some(true))
    })
    .unwrap();
    let Reply::Management(ManagementReply::Jobs(jobs)) = reply(
        &backend.client,
        Command::Management(ManagementCommand::Jobs),
    ) else {
        panic!()
    };
    assert!(!jobs.iter().any(|j| j.title() == "保存云连接"));
}

fn run(backend: &Backend, operation: Operation) -> JobDetails {
    let Reply::Management(ManagementReply::Started(task)) = reply(
        &backend.client,
        Command::Management(ManagementCommand::Start {
            operation,
            confirmed: false,
        }),
    ) else {
        panic!("start task")
    };
    let Reply::Task(done) = reply(&backend.client, Command::WaitTask { task_id: task.id() }) else {
        panic!("wait task")
    };
    assert_eq!(done.status(), TaskStatus::Completed);
    let Reply::Management(ManagementReply::Jobs(jobs)) = reply(
        &backend.client,
        Command::Management(ManagementCommand::Jobs),
    ) else {
        panic!("jobs")
    };
    jobs.into_iter()
        .find(|job| job.task().id() == task.id())
        .unwrap()
}

#[gpui_kit::test]
fn local_restore_stays_in_one_dialog_and_finishes_after_closing(cx: &mut TestAppContext) {
    cx.background_executor.allow_parking();
    let backend = Backend::new();
    let Reply::Document(document) = reply(&backend.client, Command::CreateDocument) else {
        panic!()
    };
    let book = document.id().notebook().to_string();
    let disk = backend.root.join("disk");
    let destination = backend.root.join("restored");
    std::fs::create_dir(&disk).unwrap();
    std::fs::create_dir(&destination).unwrap();
    run(
        &backend,
        Operation::AddLocal {
            directory: disk,
            name: "工作备份 SSD".into(),
            notebooks: vec![book.clone()],
            interval_minutes: 60,
        },
    );
    let overview = run(&backend, Operation::Overview);
    let target = overview
        .report()
        .choices()
        .iter()
        .find(|c| *c.kind() == ChoiceKind::LocalTarget)
        .unwrap()
        .id()
        .to_owned();
    run(&backend, Operation::LocalBackup { target });
    cx.update(|cx| {
        gpui_kit::init(cx);
        BackendSession::install(backend.client.clone(), cx);
    });
    let (window, _) = cx.update(|cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Default::default(),
                    size(px(1100.), px(850.)),
                ))),
                ..Default::default()
            },
            cx,
            |_, cx| cx.new(|_| Host),
        )
        .unwrap()
    });
    cx.update_window(window, |_, w, cx| open_dialog(w, cx))
        .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("management-restore-version-0").is_some()
    });
    cx.update_window(window, |_, w, cx| {
        assert_eq!(cx.windows().len(), 1);
        w.click("management-restore-version-0", cx);
    })
    .unwrap();
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|options| {
        assert!(options.directories && !options.files);
        Some(vec![destination.clone()])
    });
    spin(cx, window, |w, _| {
        w.try_find("management-confirm-submit").is_some()
    });
    cx.update_window(window, |_, w, cx| {
        assert!(w.find_all_by_label("本地备份").is_empty());
        assert_eq!(cx.windows().len(), 1);
        w.press("escape", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| {
        !w.find_all_by_label("本地备份").is_empty()
    });
    cx.update_window(window, |_, w, _| {
        assert_eq!(w.find("management-restore-version-0").focused(), Some(true))
    })
    .unwrap();
    assert_eq!(std::fs::read_dir(&destination).unwrap().count(), 0);
    cx.update_window(window, |_, w, cx| {
        w.click("management-restore-version-0", cx)
    })
    .unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![destination.clone()]));
    spin(cx, window, |w, _| {
        w.try_find("management-confirm-submit").is_some()
    });
    cx.update_window(window, |_, w, cx| {
        w.click("management-confirm-submit", cx);
        w.click("management-close", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| w.try_find("management-close").is_none());
    spin(
        cx,
        window,
        |_, _| matches!(reply(&backend.client, Command::Management(ManagementCommand::Jobs)), Reply::Management(ManagementReply::Jobs(jobs)) if jobs.iter().any(|job| matches!(job.operation(), Some(Operation::LocalRestore { .. })) && job.task().status() == TaskStatus::Completed)),
    );
    let entries: Vec<_> = std::fs::read_dir(&destination)
        .unwrap()
        .map(|entry| entry.unwrap())
        .collect();
    assert_eq!(entries.len(), 1);
    assert_ne!(entries[0].file_name().to_string_lossy(), book);
    assert!(backend.root.join("workspace").join(&book).exists());
    cx.update_window(window, |_, w, cx| open_dialog(w, cx))
        .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("management-restore-version-0").is_some()
    });
    cx.update_window(window, |_, w, cx| media_ui::click_label(w, "任务", cx))
        .unwrap();
    spin(cx, window, |w, _| {
        !w.find_all_by_label("从本地备份恢复 · 已完成").is_empty()
    });
}

#[gpui_kit::test]
fn cleanup_requires_review_and_keeps_cancel_inside_main_dialog(cx: &mut TestAppContext) {
    cx.background_executor.allow_parking();
    let backend = Backend::new();
    let Reply::Document(document) = reply(&backend.client, Command::CreateDocument) else {
        panic!()
    };
    let book = document.id().notebook().to_string();
    let snapshots = backend.root.join("workspace").join(&book).join("snapshots");
    std::fs::create_dir(&snapshots).unwrap();
    for number in 1..=3 {
        std::fs::write(
            snapshots.join(format!("{number}.anynote")),
            format!("snapshot{number}"),
        )
        .unwrap();
    }
    cx.update(|cx| {
        gpui_kit::init(cx);
        BackendSession::install(backend.client.clone(), cx);
    });
    let (window, _) = cx.update(|cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Default::default(),
                    size(px(1100.), px(850.)),
                ))),
                ..Default::default()
            },
            cx,
            |_, cx| cx.new(|_| Host),
        )
        .unwrap()
    });
    cx.update_window(window, |_, w, cx| open_dialog(w, cx))
        .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("management-status")
            .and_then(|s| s.label().map(str::to_owned))
            .is_some_and(|s| s.contains("已完成"))
    });
    cx.update_window(window, |_, w, cx| {
        media_ui::click_label(w, "诊断", cx);
        w.click("management-cleanup", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("management-form-submit").is_some()
    });
    cx.update_window(window, |_, w, cx| {
        w.click("management-field-0", cx);
        w.press("ctrl-a", cx);
        w.input("1", cx);
        w.click("management-field-1", cx);
        w.press("ctrl-a", cx);
        w.input("0", cx);
        w.click(format!("management-choice-{book}"), cx);
        w.click("management-form-submit", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| {
        !w.find_all_by_label("隔离这些快照…").is_empty()
    });
    cx.update_window(window, |_, w, cx| {
        media_ui::click_label(w, "隔离这些快照…", cx)
    })
    .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("management-confirm-check").is_some()
    });
    cx.update_window(window, |_, w, cx| {
        w.press("enter", cx);
        w.render_frame(cx);
        assert!(w.try_find("management-confirm-submit").is_some());
        w.press("escape", cx);
    })
    .unwrap();
    assert!(snapshots.join("1.anynote").exists());
    spin(cx, window, |w, _| !w.find_all_by_label("诊断").is_empty());
    cx.update_window(window, |_, w, cx| {
        media_ui::click_label(w, "隔离这些快照…", cx)
    })
    .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("management-confirm-check").is_some()
    });
    cx.update_window(window, |_, w, cx| {
        w.click("management-confirm-check", cx);
        w.click("management-confirm-submit", cx);
    })
    .unwrap();
    spin(cx, window, |_, _| !snapshots.join("1.anynote").exists());
    assert!(snapshots.join("3.anynote").exists());
}

#[gpui_kit::test]
fn workspace_and_settings_open_management_in_the_current_window(cx: &mut TestAppContext) {
    cx.background_executor.allow_parking();
    let backend = Backend::new();
    reply(&backend.client, Command::CreateDocument);
    cx.update(|cx| {
        gpui_kit::init(cx);
        BackendSession::install(backend.client.clone(), cx);
    });
    let (window, _) = cx.update(|cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Default::default(),
                    size(px(1100.), px(850.)),
                ))),
                ..Default::default()
            },
            cx,
            |w, cx| cx.new(|cx| anynote_desktop::workspace::Workspace::new(w, cx)),
        )
        .unwrap()
    });
    spin(cx, window, |w, _| w.try_find("workspace-backup").is_some());
    cx.update_window(window, |_, w, cx| w.click("workspace-backup", cx))
        .unwrap();
    spin(cx, window, |w, _| w.try_find("management-close").is_some());
    cx.update_window(window, |_, w, cx| {
        assert_eq!(cx.windows().len(), 1);
        w.press("escape", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| w.try_find("management-close").is_none());
    cx.update_window(window, |_, w, cx| {
        assert_eq!(w.find("workspace-backup").focused(), Some(true));
        w.click("workspace-settings", cx);
    })
    .unwrap();
    spin(cx, window, |w, cx| {
        if w.try_find("settings-nav-backup").is_some() {
            return true;
        }
        w.click("workspace-settings", cx);
        false
    });
    cx.update_window(window, |_, w, cx| {
        w.click("settings-nav-backup", cx);
        w.click("settings-open-cloud", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("management-add-connection").is_some() && w.try_find("settings-close").is_none()
    });
    cx.update_window(window, |_, _, cx| assert_eq!(cx.windows().len(), 1))
        .unwrap();
}
