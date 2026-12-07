use super::*;
use gpui_kit::{Focusable, SharedString, TestAppContext, WindowOptions, test::TestWindowExt};

fn capture_view(window: &mut Window, cx: &mut Context<ManagementView>) -> ManagementView {
    let mut view = ManagementView::capture_devices(window, cx);
    view.error.clear();
    view.overview = Report::default().choice(
        Choice::new(Uuid::new_v4().to_string(), "Cloud", ChoiceKind::Connection)
            .with_target(TargetDetails::new("https://example.test", "")),
    );
    view.cloud_form.sync(&view.overview, &[], window, cx);
    view.refresh_devices(window, cx);
    view
}

fn pairing_result(view: &mut ManagementView, status: TaskStatus) {
    let id = Uuid::new_v4();
    let mut task = TaskRecord::new(id, RecoveryPolicy::ReadOnly);
    task.transition(status).unwrap();
    let devices = view.devices.as_mut().unwrap();
    let mut job = JobDetails::new(
        task,
        &Operation::PairDevice {
            connection: devices.connection.clone(),
        },
    );
    assert!(job.operation().is_none());
    job.progress(if status == TaskStatus::Completed {
        Report::new("配对采集设备").line("配对码", "a".repeat(64))
    } else {
        Report::new("配对失败，请重试")
    });
    devices.pairing_job = Some(id);
    view.selected = Some(id);
    view.jobs = vec![job];
    view.error.clear();
}

#[gpui_kit::test]
fn capture_page_pairs_without_notebook_and_copies_code(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (window, view) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
            cx.new(|cx| capture_view(window, cx))
        })
        .unwrap()
    });
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("management-capture-devices").is_none());
        assert!(view.read(cx).page == Page::Devices);
        assert!(window.try_find("management-capture-notebook").is_none());
        assert!(window.try_find("management-devices-back").is_none());
        assert_ne!(window.find("management-pair-device").disabled(), Some(true));
        window.click("management-pair-device", cx);
        assert!(!view.read(cx).error.is_empty());
        view.update(cx, |view, cx| {
            pairing_result(view, TaskStatus::Completed);
            cx.notify();
        });
        window.render_frame(cx);
        window.click("management-copy-pairing", cx);
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().unwrap(),
            "a".repeat(64)
        );
        view.update(cx, |view, cx| {
            pairing_result(view, TaskStatus::Failed);
            cx.notify();
        });
        window.render_frame(cx);
        assert!(window.try_find("management-copy-pairing").is_none());
        assert!(
            window
                .find("management-report-summary")
                .label()
                .unwrap()
                .contains("配对失败")
        );
        assert!(window.try_find("management-refresh-devices").is_none());
        window.render_frame(cx);
        assert!(view.read(cx).page == Page::Devices);
        assert!(window.try_find("management-copy-pairing").is_none());
        view.update(cx, |view, cx| {
            assert!(
                !view.back(window, cx),
                "Escape should close settings when no confirmation is open"
            );
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn capture_controls_guard_busy_state_and_revoke_requires_confirmation(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (window, view) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
            cx.new(|cx| capture_view(window, cx))
        })
        .unwrap()
    });
    let mut revoke_button = String::new();
    cx.update_window(window, |_, window, cx| {
        view.update(cx, |view, cx| {
            view.submitting = true;
            cx.notify();
        });
        window.render_frame(cx);
        assert_eq!(window.find("management-pair-device").disabled(), Some(true));
        assert!(window.try_find("management-refresh-devices").is_none());
        view.update(cx, |view, cx| {
            view.submitting = false;
            cx.notify();
        });
        window.render_frame(cx);
        assert!(window.try_find("management-refresh-devices").is_none());
        let device = Uuid::new_v4().to_string();
        let remaining = Uuid::new_v4().to_string();
        let revoke = Operation::RevokeDevice {
            connection: view.read(cx).devices.as_ref().unwrap().connection.clone(),
            device: device.clone(),
        };
        let button = format!(
            "management-result-{}",
            serde_json::to_string(&revoke).unwrap()
        );
        revoke_button = button.clone();
        view.update(cx, |view, cx| {
            let mut task = TaskRecord::new(Uuid::new_v4(), RecoveryPolicy::ReadOnly);
            task.transition(TaskStatus::Completed).unwrap();
            view.selected = Some(task.id());
            let mut job = JobDetails::new(
                task,
                &Operation::Devices {
                    connection: view.devices.as_ref().unwrap().connection.clone(),
                },
            );
            job.progress(
                Report::new("2 台采集设备")
                    .line(&device, "到期 2000000000000")
                    .line(&remaining, "到期 2000000000000")
                    .action("撤销", revoke.clone()),
            );
            view.jobs = vec![job];
            view.error.clear();
            cx.notify();
        });
        window.render_frame(cx);
        assert!(window.try_find("management-report-status").is_none());
        assert_eq!(
            window.find("management-report-summary").label(),
            Some("2 台采集设备")
        );
        let row = window
            .find(SharedString::from(format!("management-device-{device}")))
            .bounds();
        let button_bounds = window.find(SharedString::from(button.clone())).bounds();
        assert_eq!(button_bounds.center().y, row.center().y);
        assert!(button_bounds.right() < row.right());
        assert!(button_bounds.right() > row.center().x);
        assert!(button_bounds.size.width <= button_bounds.size.height);
        assert_eq!(
            window.find(SharedString::from(button.clone())).label(),
            Some("撤销")
        );
        window.click(SharedString::from(button.clone()), cx);
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
        assert!(view.read(cx).confirmation.is_none());
        assert!(window.try_find("management-confirm-check").is_none());
        assert!(window.try_find("management-pair-device").is_some());
        assert_ne!(
            window.find("management-revoke-submit").disabled(),
            Some(true)
        );
        window.click("management-revoke-cancel", cx);
        window.render_frame(cx);
        assert!(view.read(cx).page == Page::Devices);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            view.read(cx)
                .devices
                .as_ref()
                .unwrap()
                .list
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
        );
        window.click(SharedString::from(revoke_button.clone()), cx);
        window.press("escape", cx);
        assert!(!window.has_active_dialog(cx));
        window.click(SharedString::from(revoke_button), cx);
        window.click("management-revoke-submit", cx);
        assert!(!window.has_active_dialog(cx));
        assert!(
            !view.read(cx).error.is_empty(),
            "confirmation submits to the backend"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn revoked_device_result_shows_remaining_devices_without_task_status(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (window, view) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
            cx.new(|cx| capture_view(window, cx))
        })
        .unwrap()
    });
    cx.update_window(window, |_, window, cx| {
        let removed = Uuid::new_v4().to_string();
        let remaining = Uuid::new_v4().to_string();
        view.update(cx, |view, cx| {
            let connection = view.devices.as_ref().unwrap().connection.clone();
            let mut task = TaskRecord::new(Uuid::new_v4(), RecoveryPolicy::ReadOnly);
            task.transition(TaskStatus::Completed).unwrap();
            view.selected = Some(task.id());
            let mut job = JobDetails::new(
                task,
                &Operation::RevokeDevice {
                    connection: connection.clone(),
                    device: removed.clone(),
                },
            );
            job.progress(
                Report::new("1 台采集设备")
                    .line(&remaining, "到期 2033-05-18 11:33:20 UTC+8")
                    .action(
                        "撤销",
                        Operation::RevokeDevice {
                            connection,
                            device: remaining.clone(),
                        },
                    ),
            );
            view.jobs = vec![job];
            view.error.clear();
            cx.notify();
        });
        window.render_frame(cx);
        assert!(window.try_find("management-report-status").is_none());
        assert!(window.try_find("management-backup-progress").is_none());
        assert!(
            window
                .try_find(SharedString::from(format!("management-device-{removed}")))
                .is_none()
        );
        assert!(
            window
                .find(SharedString::from(format!("management-device-{remaining}")))
                .visible()
        );
        assert_eq!(
            window.find("management-report-summary").label(),
            Some("1 台采集设备")
        );
        view.update(cx, |view, cx| {
            view.jobs[0].progress(Report::new("0 台采集设备"));
            cx.notify();
        });
        window.render_frame(cx);
        assert_eq!(
            window.find("management-report-summary").label(),
            Some("0 台采集设备")
        );
        assert!(window.try_find("management-report-status").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn device_list_scrolls_past_the_old_page_limit(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (window, view) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
            cx.new(|cx| capture_view(window, cx))
        })
        .unwrap()
    });
    cx.update_window(window, |_, window, cx| {
        view.update(cx, |view, cx| {
            let mut task = TaskRecord::new(Uuid::new_v4(), RecoveryPolicy::ReadOnly);
            task.transition(TaskStatus::Completed).unwrap();
            view.selected = Some(task.id());
            let mut job = JobDetails::new(
                task,
                &Operation::Devices {
                    connection: view.devices.as_ref().unwrap().connection.clone(),
                },
            );
            let mut report = Report::new("20 台采集设备");
            for ix in 0..20 {
                report = report.line(format!("device-{ix}"), "到期 2033-05-18 11:33:20 UTC+8");
            }
            job.progress(report);
            view.jobs = vec![job];
            view.error.clear();
            cx.notify();
        });
        window.render_frame(cx);
        assert!(window.try_find("management-report-next").is_none());
        window.click("management-device-device-0", cx);
        for _ in 0..19 {
            window.press("down", cx);
        }
        assert!(window.find("management-device-device-19").visible());
        assert_eq!(
            view.read(cx)
                .devices
                .as_ref()
                .unwrap()
                .list
                .read(cx)
                .delegate()
                .selected
                .as_deref(),
            Some("device-19")
        );
    })
    .unwrap();
}
