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
                w.try_find("management-backup-progress")
                    .and_then(|s| s.label().map(str::to_owned)),
                w.try_find("management-report-summary")
                    .and_then(|s| s.label().map(str::to_owned)),
            )
        })
        .unwrap();
    panic!("management UI did not settle: {state:?}");
}
#[gpui_kit::test]
fn inline_connection_form_masks_token_and_preserves_draft_across_tabs(cx: &mut TestAppContext) {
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
    spin(cx, window, |w, cx| {
        if w.try_find("management-field-0").is_none() {
            return false;
        }
        w.click("management-field-0", cx);
        w.find("management-field-0").focused() == Some(true)
    });
    cx.update_window(window, |_, w, cx| {
        assert_eq!(w.find("management-field-0").focused(), Some(true));
        w.input("http://draft.example", cx);
        assert_eq!(
            w.find("management-field-0").value(),
            Some("http://draft.example")
        );
        w.click("management-field-1", cx);
        w.input("secret-test-token", cx);
        assert_ne!(
            w.find("management-field-1").value(),
            Some("secret-test-token")
        );
        w.render_frame(cx);
        w.click("management-form-submit", cx);
        w.render_frame(cx);
        assert!(w.try_find("management-form-submit").is_some());
        assert!(w.try_find("management-backup-now").is_none());
        assert_eq!(w.find("management-sync-now").disabled(), Some(true));
        assert!(w.try_find("management-capture-devices").is_none());
        assert!(
            w.find_all_by_label(anynote_core::tr!("management.capture_devices"))
                .is_empty()
        );
        assert!(w.try_find("management-pair-device").is_none());
        media_ui::click_label(w, "本地备份", cx);
        w.render_frame(cx);
        media_ui::click_label(w, anynote_core::tr!("management.cloud_backup"), cx);
        w.render_frame(cx);
        assert_eq!(
            w.find("management-field-0").value(),
            Some("http://draft.example")
        );
        assert!(w.find("management-field-1").visible());
        assert_eq!(cx.windows().len(), 1);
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
    run(&backend, Operation::ConfigureLocal { directory: disk });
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
        !w.find_all_by_label(anynote_core::tr!("management.local_backup"))
            .is_empty()
    });
    cx.update_window(window, |_, w, cx| {
        media_ui::click_label(w, anynote_core::tr!("management.local_backup"), cx);
    })
    .unwrap();
    spin(cx, window, |w, _| !w.find_all_by_label("恢复").is_empty());
    cx.update_window(window, |_, w, cx| {
        assert_eq!(cx.windows().len(), 1);
        media_ui::click_label(w, "恢复", cx);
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
        assert_eq!(w.find_by_label("恢复").focused(), Some(true))
    })
    .unwrap();
    assert_eq!(std::fs::read_dir(&destination).unwrap().count(), 0);
    cx.update_window(window, |_, w, cx| media_ui::click_label(w, "恢复", cx))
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
        |_, _| matches!(reply(&backend.client, Command::Management(ManagementCommand::Jobs)), Reply::Management(ManagementReply::Jobs(jobs)) if jobs.iter().any(|job| matches!(job.operation(), Some(Operation::LocalRestoreBatch { .. })) && job.task().status() == TaskStatus::Completed)),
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
        !w.find_all_by_label(anynote_core::tr!("management.local_backup"))
            .is_empty()
    });
    cx.update_window(window, |_, w, cx| {
        media_ui::click_label(w, anynote_core::tr!("management.local_backup"), cx);
    })
    .unwrap();
    spin(cx, window, |w, _| !w.find_all_by_label("恢复").is_empty());
}

#[gpui_kit::test]
fn workspace_opens_management_in_the_current_window(cx: &mut TestAppContext) {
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
    spin(cx, window, |w, _| {
        w.try_find("management-field-1").is_some()
    });
    cx.update_window(window, |_, w, cx| {
        assert_eq!(cx.windows().len(), 1);
        assert!(w.try_find("management-configure-local").is_none());
        w.press("escape", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| w.try_find("management-close").is_none());
    cx.update_window(window, |_, w, _| {
        assert_eq!(w.find("workspace-backup").focused(), Some(true));
    })
    .unwrap();
}

#[gpui_kit::test]
fn choose_directory_and_run_manual_backup_in_place(cx: &mut TestAppContext) {
    cx.background_executor.allow_parking();
    let backend = Backend::new();
    reply(&backend.client, Command::CreateDocument);
    let directory = backend.root.join("backup");
    std::fs::create_dir(&directory).unwrap();
    cx.update(|cx| {
        gpui_kit::init(cx);
        BackendSession::install(backend.client.clone(), cx);
    });
    for (width, dark) in [(1100., false), (680., true)] {
        cx.update(|cx| {
            gpui_kit::component::Theme::change(
                if dark {
                    gpui_kit::component::ThemeMode::Dark
                } else {
                    gpui_kit::component::ThemeMode::Light
                },
                None,
                cx,
            );
        });
        let (window, _) = cx.update(|cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                        Default::default(),
                        size(px(width), px(750.)),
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
            !w.find_all_by_label(anynote_core::tr!("management.local_backup"))
                .is_empty()
        });
        cx.update_window(window, |_, w, cx| {
            media_ui::click_label(w, anynote_core::tr!("management.local_backup"), cx);
        })
        .unwrap();
        spin(cx, window, |w, _| {
            w.try_find("management-configure-local")
                .is_some_and(|b| b.disabled() != Some(true))
        });
        cx.update_window(window, |_, w, cx| w.click("management-configure-local", cx))
            .unwrap();
        assert!(cx.did_prompt_for_paths());
        cx.simulate_path_prompt_response(|options| {
            assert!(options.directories && !options.files);
            Some(vec![directory.clone()])
        });
        spin(cx, window, |w, _| {
            w.try_find("management-backup-now")
                .is_some_and(|b| b.disabled() != Some(true))
        });
        cx.update_window(window, |_, w, cx| {
            let configure = w.find("management-configure-local").bounds();
            let backup = w.find("management-backup-now").bounds();
            assert!(backup.origin.y > configure.bottom() + px(250.));
            assert!(backup.right() > px(width * 0.75));
            assert!(backup.right() < px(width));
            w.click("management-backup-now", cx);
        })
        .unwrap();
        spin(cx, window, |w, _| {
            w.try_find("management-report-status").is_none()
                && w.try_find("management-backup-progress").is_none()
                && w.try_find("management-backup-now")
                    .is_some_and(|b| b.disabled() != Some(true))
        });
        spin(cx, window, |w, _| !w.find_all_by_label("恢复").is_empty());
        cx.update_window(window, |_, w, cx| {
            assert!(w.find("management-backup-now").visible());
            assert!(w.try_find("management-report-status").is_none());
            assert!(w.try_find("management-backup-progress").is_none());
            assert!(w.find_all_by_label("恢复").iter().any(|row| row.visible()));
            w.click("management-close", cx);
        })
        .unwrap();
    }
}
