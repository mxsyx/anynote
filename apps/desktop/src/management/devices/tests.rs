use super::*;
use gpui_kit::{
    SharedString, TestAppContext, WindowOptions,
    test::{TestEventExt, TestQueryExt, TestWindowExt},
};

fn click_tab(window: &mut Window, label: &str, cx: &mut gpui_kit::App) {
    let point = window.find_all_by_label(label)[0].bounds().center();
    window.pointer_down(point, gpui_kit::MouseButton::Left, cx);
    window.pointer_up(point, gpui_kit::MouseButton::Left, cx);
}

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
fn capture_tab_pairs_without_notebook_and_copies_code(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (window, view) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
            cx.new(|cx| cloud_view(window, cx))
        })
        .unwrap()
    });
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("management-capture-devices").is_none());
        click_tab(window, anynote_core::tr!("management.capture_devices"), cx);
        window.render_frame(cx);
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
        click_tab(window, anynote_core::tr!("management.local_backup"), cx);
        window.render_frame(cx);
        assert!(view.read(cx).page == Page::Local);
        click_tab(window, anynote_core::tr!("management.capture_devices"), cx);
        window.render_frame(cx);
        assert!(view.read(cx).page == Page::Devices);
        assert!(window.try_find("management-copy-pairing").is_none());
        view.update(cx, |view, cx| {
            assert!(
                !view.back(window, cx),
                "Escape should close the dialog from a tab"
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
        click_tab(window, anynote_core::tr!("management.capture_devices"), cx);
        window.render_frame(cx);
        assert_eq!(window.find("management-pair-device").disabled(), Some(true));
        assert_eq!(
            window.find("management-refresh-devices").disabled(),
            Some(true)
        );
        view.update(cx, |view, cx| {
            view.submitting = false;
            cx.notify();
        });
        window.render_frame(cx);
        window.click("management-refresh-devices", cx);
        let device = Uuid::new_v4().to_string();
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
                Report::new("1 台采集设备")
                    .line(&device, "到期 2000000000000")
                    .action("撤销", revoke),
            );
            view.jobs = vec![job];
            view.error.clear();
            cx.notify();
        });
        window.render_frame(cx);
        assert!(window.try_find("management-report-status").is_none());
        assert_eq!(
            window.find("management-report-summary").label(),
            Some("1 台采集设备")
        );
        let row = window
            .find(SharedString::from(format!("management-device-{device}")))
            .bounds();
        let button_bounds = window.find(SharedString::from(button.clone())).bounds();
        assert_eq!(button_bounds.center().y, row.center().y);
        assert_eq!(button_bounds.right(), row.right());
        assert!(button_bounds.size.width <= button_bounds.size.height);
        assert_eq!(
            window.find(SharedString::from(button.clone())).label(),
            Some("撤销")
        );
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
