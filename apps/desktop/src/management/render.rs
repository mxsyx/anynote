use super::*;
use gpui_kit::{
    InteractiveElement, Render, SharedString, StatefulInteractiveElement, TestSupportExt,
    component::{
        ActiveTheme, Disableable, Sizable, button::ButtonVariants, progress::Progress, tag::Tag,
    },
    div,
};
impl ManagementView {
    pub(super) fn action_button(
        &mut self,
        id: impl Into<gpui_kit::ElementId>,
        operation: Operation,
        cx: &mut Context<Self>,
    ) -> Button {
        let id = id.into();
        let focus = self.trigger(&format!("{id:?}"), cx);
        Button::new(id)
            .track_focus(&focus)
            .disabled(self.busy())
            .on_click(cx.listener(move |this, _, window, cx| {
                focus.focus(window, cx);
                this.activate(operation.clone(), window, cx)
            }))
    }
    pub(super) fn report_view(&mut self, cx: &mut Context<Self>) -> gpui_kit::Div {
        let mut view = div()
            .flex()
            .flex_col()
            .gap_2()
            .border_t_1()
            .border_color(cx.theme().border)
            .pt_4();
        let Some(job) = self.current_job().cloned() else {
            return div();
        };
        let status = job.task().status();
        let cloud_sync = self.page == Page::Cloud
            && matches!(
                job.operation(),
                Some(Operation::SyncCloudAll { .. } | Operation::ResolveSync { .. })
            );
        if cloud_sync && job.report().actions().is_empty() {
            return div();
        }
        if job.is_connection_save() && status == TaskStatus::Completed {
            return div();
        }
        let pairing = self.page == Page::Devices
            && self
                .devices
                .as_ref()
                .is_some_and(|devices| devices.pairing_job == Some(job.task().id()))
            && status == TaskStatus::Completed;
        let backup = matches!(
            job.operation(),
            Some(
                Operation::LocalBackup { .. }
                    | Operation::SyncCloudAll { .. }
                    | Operation::ResolveSync { .. }
            )
        );
        let listing_devices = matches!(job.operation(), Some(Operation::Devices { .. }));
        if !listing_devices && !cloud_sync {
            view = view.child(
                div()
                    .id("management-report-status")
                    .test_support()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(job.title().to_owned())
                    .children((!status.is_active()).then(|| status_tag(status))),
            );
        }
        if !listing_devices && (status.is_active() || job.report().progress().is_some()) {
            let value = job.report().progress().map(|(done, total)| {
                if total == 0 {
                    0.
                } else {
                    done as f32 * 100. / total as f32
                }
            });
            view = view.child(
                Progress::new("management-backup-progress")
                    .accessibility_label(if self.page == Page::Cloud {
                        anynote_core::tr!("management.sync.progress")
                    } else {
                        anynote_core::tr!("management.backup_progress")
                    })
                    .value(value.unwrap_or(0.))
                    .loading(status.is_active() && value.is_none()),
            );
        }
        if !pairing
            && (!backup || status != TaskStatus::Completed)
            && !job.report().summary().is_empty()
        {
            view = view.child(
                div()
                    .id("management-report-summary")
                    .test_support()
                    .role(gpui_kit::Role::Status)
                    .aria_label(job.report().summary().to_owned())
                    .text_sm()
                    .child(job.report().summary().to_owned()),
            );
        }
        for (label, value) in job
            .report()
            .lines()
            .iter()
            .filter(|_| !backup || (!status.is_active() && status != TaskStatus::Completed))
            .skip(self.report_page * 15)
            .take(15)
        {
            if pairing {
                view = view.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_sm()
                                .truncate()
                                .child(format!("{label}：{value}")),
                        )
                        .child(
                            gpui_kit::component::clipboard::Clipboard::new(
                                "management-copy-pairing",
                            )
                            .value(value.clone())
                            .accessibility_label(anynote_core::tr!("management.capture.copy_code")),
                        ),
                );
            } else if listing_devices {
                let mut row = div()
                    .id(SharedString::from(format!("management-device-{label}")))
                    .test_support()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_sm()
                            .child(format!("{label}：{value}")),
                    );
                if let Some(action) = job.report().actions().iter().find(|action| {
                    matches!(action.operation(), Operation::RevokeDevice { device, .. } if device == label)
                }) {
                    let identity = serde_json::to_string(action.operation()).unwrap_or_default();
                    row = row.child(
                        self.action_button(
                            SharedString::from(format!("management-result-{identity}")),
                            action.operation().clone(),
                            cx,
                        )
                        .ghost()
                        .small()
                        .icon(gpui_kit::assets::IconName::Trash)
                        .accessibility_label(action.label().to_owned())
                        .tooltip(anynote_core::tr!("management.revoke_capture_device")),
                    );
                }
                view = view.child(row);
            } else {
                view = view.child(div().text_sm().child(format!("{label}：{value}")));
            }
        }
        if (!backup || (!status.is_active() && status != TaskStatus::Completed))
            && job.report().lines().len() > 15
        {
            view = view.child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new("management-report-prev")
                            .label(anynote_core::tr!("management.previous_details_page"))
                            .disabled(self.report_page == 0)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.report_page = this.report_page.saturating_sub(1);
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("management-report-next")
                            .label(anynote_core::tr!("management.next_details_page"))
                            .disabled((self.report_page + 1) * 15 >= job.report().lines().len())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.report_page += 1;
                                cx.notify();
                            })),
                    ),
            );
        }
        let mut actions = div().flex().flex_wrap().gap_2();
        if job.can_retry() {
            let id = job.task().id();
            actions = actions.child(
                Button::new("management-retry-backup")
                    .label(anynote_core::tr!("workspace.retry"))
                    .disabled(self.busy())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.send(
                            Command::Management(ManagementCommand::Retry { task: id }),
                            window,
                            cx,
                        )
                    })),
            );
        }
        let report_actions: Vec<_> = job
            .report()
            .actions()
            .iter()
            .filter(|action| {
                !listing_devices || !matches!(action.operation(), Operation::RevokeDevice { .. })
            })
            .collect();
        for action in report_actions.iter().skip(self.action_page * 8).take(8) {
            let identity = serde_json::to_string(action.operation()).unwrap_or_default();
            actions = actions.child(
                self.action_button(
                    SharedString::from(format!("management-result-{identity}")),
                    action.operation().clone(),
                    cx,
                )
                .label(action.label().to_owned()),
            );
        }
        if job.can_retry() || !report_actions.is_empty() {
            view = view.child(actions);
        }
        if report_actions.len() > 8 {
            view = view.child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new("management-actions-prev")
                            .label(anynote_core::tr!("management.previous_actions_page"))
                            .disabled(self.action_page == 0)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.action_page = this.action_page.saturating_sub(1);
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("management-actions-next")
                            .label(anynote_core::tr!("management.next_actions_page"))
                            .disabled((self.action_page + 1) * 8 >= report_actions.len())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.action_page += 1;
                                cx.notify();
                            })),
                    ),
            );
        }
        view
    }
}
impl ManagementView {
    pub(super) fn surface(
        &mut self,
        title: impl Into<SharedString>,
        compact: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let height = (window.rem_size() * if compact { 32.5 } else { 41.25 })
            .min(window.viewport_size().height - window.rem_size() * 3.);
        div()
            .id("management-root")
            .track_focus(&self.focus)
            .flex()
            .flex_col()
            .w_full()
            .h(height)
            .overflow_hidden()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .px_6()
                    .py_4()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        div()
                            .text_lg()
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .child(title.into()),
                    )
                    .child(
                        Button::new("management-close")
                            .ghost()
                            .icon(gpui_kit::component::IconName::Close)
                            .tooltip(if compact {
                                anynote_core::tr!("management.back")
                            } else {
                                anynote_core::tr!("management.close")
                            })
                            .on_click(cx.listener(|this, _, window, cx| {
                                if !this.back(window, cx) {
                                    window.close_dialog(cx);
                                }
                            })),
                    ),
            )
    }
}
impl Render for ManagementView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.page == Page::Devices {
            return if self.confirmation.is_some() {
                self.confirmation_view(window, cx)
                    .h_auto()
                    .into_any_element()
            } else {
                self.devices_view(cx).into_any_element()
            };
        }
        if self.confirmation.is_some() {
            return self.confirmation_view(window, cx).into_any_element();
        }
        let tabs = [
            (
                "cloud",
                anynote_core::tr!("management.cloud_backup"),
                Page::Cloud,
            ),
            (
                "local",
                anynote_core::tr!("management.local_backup"),
                Page::Local,
            ),
        ];
        let navigation = gpui_kit::component::tab::TabBar::new("management-tabs")
            .underline()
            .px_6()
            .selected_index(
                tabs.iter()
                    .position(|(_, _, page)| *page == self.page)
                    .unwrap_or(0),
            )
            .children(tabs.iter().map(|(id, label, _)| {
                let id = *id;
                gpui_kit::component::tab::Tab::new()
                    .label(*label)
                    .debug_selector(move || format!("management-page-{id}"))
            }))
            .on_click(cx.listener(move |this, index: &usize, window, cx| {
                this.page = tabs[*index].2;
                this.selected_target = None;
                this.selected = None;
                this.error.clear();
                this.refresh(window, cx);
                cx.notify();
            }));
        let page = match self.page {
            Page::Local => self.targets_view(false, window, cx).into_any_element(),
            Page::Cloud => self.targets_view(true, window, cx).into_any_element(),
            Page::Devices => self.devices_view(cx).into_any_element(),
        };
        self.surface(
            anynote_core::tr!("workspace.backup_and_restore"),
            false,
            window,
            cx,
        )
        .child(navigation)
        .child(page)
        .into_any_element()
    }
}

pub(super) fn status_tag(status: TaskStatus) -> Tag {
    let tag = match status {
        TaskStatus::Completed => Tag::success(),
        TaskStatus::Failed => Tag::danger(),
        TaskStatus::Interrupted => Tag::warning(),
        _ => Tag::secondary(),
    };
    tag.small().outline().child(status_name(status))
}
