use super::*;
use gpui_kit::{TestAppContext, WindowOptions, test::TestWindowExt};

fn cloud_view(window: &mut Window, cx: &mut Context<ManagementView>) -> ManagementView {
    let mut view = ManagementView::new(window, cx);
    view.page = Page::Cloud;
    view.error.clear();
    view.overview = Report::default().choice(
        Choice::new(Uuid::new_v4().to_string(), "Cloud", ChoiceKind::Connection)
            .with_target(TargetDetails::new("https://example.test", "")),
    );
    view.cloud_form.sync(&view.overview, &[], window, cx);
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
            notebook: Uuid::new_v4().to_string(),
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
fn capture_entry_selection_pairing_copy_and_return(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (window, view) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
            cx.new(|cx| cloud_view(window, cx))
        })
        .unwrap()
    });
    let notebook = Uuid::new_v4();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert_ne!(
            window.find("management-capture-devices").disabled(),
            Some(true)
        );
        window.click("management-capture-devices", cx);
        window.render_frame(cx);
        assert_eq!(window.find("management-pair-device").disabled(), Some(true));
        view.update(cx, |view, cx| {
            view.devices
                .as_ref()
                .unwrap()
                .notebooks
                .update(cx, |state, cx| {
                    state.set_items(
                        vec![Notebook(Book::new(notebook, "Research".into()))],
                        window,
                        cx,
                    );
                });
            cx.notify();
        });
        window.render_frame(cx);
        window.click("management-capture-notebook", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("management-capture-notebook").expanded(),
            Some(true)
        );
        window.press("down", cx);
        window.render_frame(cx);
        window.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            view.read(cx)
                .devices
                .as_ref()
                .unwrap()
                .notebooks
                .read(cx)
                .selected_value(),
            Some(&notebook)
        );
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
        window.click("management-capture-notebook", cx);
        window.press("down", cx);
        window.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("management-copy-pairing").is_none());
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
        window.click("management-devices-back", cx);
        window.render_frame(cx);
        assert!(view.read(cx).page == Page::Cloud);
        assert!(view.read(cx).devices.is_none());
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("management-capture-devices").focused(),
            Some(true)
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn capture_controls_guard_busy_state_and_revoke_requires_confirmation(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (window, view) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
            cx.new(|cx| cloud_view(window, cx))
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
        assert_eq!(
            window.find("management-capture-devices").disabled(),
            Some(true)
        );
        view.update(cx, |view, cx| {
            view.submitting = false;
            cx.notify();
        });
        window.render_frame(cx);
        window.click("management-capture-devices", cx);
        let revoke = Operation::RevokeDevice {
            connection: view.read(cx).devices.as_ref().unwrap().connection.clone(),
            device: Uuid::new_v4().to_string(),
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
            job.progress(Report::new("1 台采集设备").action("撤销", revoke));
            view.jobs = vec![job];
            view.error.clear();
            cx.notify();
        });
        window.render_frame(cx);
        window.click(SharedString::from(button.clone()), cx);
        window.render_frame(cx);
        assert!(view.read(cx).confirmation.is_some());
        assert_eq!(
            window.find("management-confirm-submit").disabled(),
            Some(true)
        );
        window.click("management-confirm-cancel", cx);
        window.render_frame(cx);
        assert!(view.read(cx).page == Page::Devices);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find(SharedString::from(revoke_button)).focused(),
            Some(true)
        );
    })
    .unwrap();
}
