use super::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::{
    SharedString,
    component::{ActiveTheme, Disableable, IconName, list::List},
    div,
};
impl ManagementView {
    pub(super) fn busy(&self) -> bool {
        self.submitting
            || self.cloud_form.saving()
            || self.jobs.iter().any(|j| j.task().status().is_active())
    }
    pub(super) fn current_target(&self) -> Option<&Choice> {
        let kind = if self.page != Page::Local {
            ChoiceKind::Connection
        } else {
            ChoiceKind::LocalTarget
        };
        self.overview
            .choices()
            .iter()
            .find(|choice| *choice.kind() == kind)
    }
    pub(super) fn current_job(&self) -> Option<&JobDetails> {
        if self.page == Page::Devices {
            return self.jobs.iter().find(|job| {
                Some(job.task().id()) == self.selected
                    && self.devices.as_ref().is_some_and(|devices| {
                        devices.pairing_job == Some(job.task().id())
                            || matches!(job.operation(),
                                Some(Operation::Devices { connection } | Operation::RevokeDevice { connection, .. })
                                    if connection == &devices.connection)
                    })
            });
        }
        if self.page == Page::Cloud
            && let Some(job) = self
                .jobs
                .iter()
                .find(|j| Some(j.task().id()) == self.selected)
            && matches!(
                job.operation(),
                Some(Operation::SyncCloudAll { .. } | Operation::ResolveSync { .. })
            )
        {
            return Some(job);
        }
        self.jobs.iter().rev().find(|job| match job.operation() {
            Some(
                Operation::ConfigureLocal { .. }
                | Operation::LocalBackup { .. }
                | Operation::LocalRestoreBatch { .. }
                | Operation::LocalRestore { .. }
                | Operation::ArchiveRestore { .. }
                | Operation::LocalVerify { .. },
            ) => self.page == Page::Local,
            Some(Operation::SyncCloudAll { .. } | Operation::ResolveSync { .. }) => {
                self.page == Page::Cloud
            }
            None => self.page == Page::Cloud && job.is_connection_save(),
            Some(Operation::AttachRestored { .. }) => self.selected == Some(job.task().id()),
            _ => false,
        })
    }
    fn browse_operation(choice: &Choice) -> Option<Operation> {
        match choice.kind() {
            ChoiceKind::LocalTarget => Some(Operation::LocalContents {
                target: choice.id().into(),
                offset: 0,
            }),
            ChoiceKind::Connection => None,
        }
    }
    pub(super) fn browse(&mut self, choice: Choice, window: &mut Window, cx: &mut Context<Self>) {
        self.selected_target = Some(choice.id().into());
        if let Some(operation) = Self::browse_operation(&choice) {
            self.start(operation, false, window, cx);
        }
        cx.notify();
    }
    fn pick_backup_directory(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(anynote_core::tr!("management.choose_backup_directory").into()),
        });
        self.submitting = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let selected = prompt.await;
            let _ =
                this.update_in(cx, |this, window, cx| {
                    this.submitting = false;
                    match selected {
                        Ok(Ok(Some(paths))) if !paths.is_empty() => this.start(
                            Operation::ConfigureLocal {
                                directory: paths[0].clone(),
                            },
                            false,
                            window,
                            cx,
                        ),
                        Ok(Ok(None)) => (),
                        _ => this.error = anynote_core::tr!(
                            "management.could_not_select_backup_directory_check_permissions_and_try"
                        )
                        .into(),
                    }
                    cx.notify();
                });
        })
        .detach();
    }
    pub(super) fn targets_view(
        &mut self,
        cloud: bool,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        let choice = self.current_target().cloned();
        let mut body = div().p_6().flex().flex_1().min_h_0().flex_col().gap_4();
        if cloud {
            body = body.child(self.cloud_form.view(self.busy(), cx)).child(
                div().flex().justify_end().child(
                    Button::new("management-form-submit")
                        .label(anynote_core::tr!("document_editor.save"))
                        .disabled(self.busy() || !self.cloud_form.dirty(cx))
                        .on_click(cx.listener(|this, _, window, cx| this.submit_form(window, cx))),
                ),
            );
        } else {
            let location = choice
                .as_ref()
                .and_then(|choice| choice.target())
                .map(|target| target.location())
                .unwrap_or(anynote_core::tr!("management.no_directory_selected"))
                .to_owned();
            let label = if choice.is_some() {
                anynote_core::tr!("management.change_directory")
            } else {
                anynote_core::tr!("management.choose_directory")
            };
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child(anynote_core::tr!("management.backup_directory")),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .min_w_0()
                            .gap_2()
                            .child(div().min_w_0().text_sm().child(location))
                            .child(
                                Button::new("management-configure-local")
                                    .ghost()
                                    .icon(IconName::FolderOpen)
                                    .accessibility_label(label)
                                    .tooltip(label)
                                    .disabled(self.busy())
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.pick_backup_directory(window, cx)
                                    })),
                            ),
                    ),
            );
        }
        if !self.error.is_empty() {
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .text_sm()
                            .text_color(cx.theme().danger)
                            .child(self.error.clone()),
                    )
                    .child(
                        Button::new("management-reconnect")
                            .ghost()
                            .icon(IconName::RefreshCw)
                            .accessibility_label(anynote_core::tr!("management.retry_connection"))
                            .on_click(
                                cx.listener(|this, _, window, cx| this.reconnect(window, cx)),
                            ),
                    ),
            );
        }
        body = body.child(self.report_view(cx));
        if cloud {
            body = body.child(self.sync_records_view(cx));
        } else if let Some(choice) = choice {
            body = body.child(self.versions_view(&choice, cx));
        }
        body.child(
            div()
                .flex()
                .flex_shrink_0()
                .mt_auto()
                .justify_end()
                .gap_2()
                .when(cloud, |row| {
                    let focus = self.trigger("management-capture-devices", cx);
                    row.child(
                        Button::new("management-capture-devices")
                            .track_focus(&focus)
                            .label(anynote_core::tr!("management.capture.open"))
                            .disabled(
                                self.busy()
                                    || self.current_target().is_none()
                                    || self.cloud_form.dirty(cx),
                            )
                            .on_click(
                                cx.listener(|this, _, window, cx| this.open_devices(window, cx)),
                            ),
                    )
                    .child(
                        Button::new("management-sync-now")
                            .label(anynote_core::tr!("management.sync_now"))
                            .disabled(
                                self.busy()
                                    || self.current_target().is_none()
                                    || self.cloud_form.dirty(cx),
                            )
                            .on_click(cx.listener(|this, _, window, cx| {
                                if this.busy() || this.cloud_form.dirty(cx) {
                                    return;
                                }
                                if let Some(choice) = this.current_target() {
                                    this.start(
                                        Operation::SyncCloudAll {
                                            connection: choice.id().into(),
                                        },
                                        false,
                                        window,
                                        cx,
                                    );
                                }
                            })),
                    )
                })
                .when(!cloud, |row| {
                    row.child(
                        Button::new("management-backup-now")
                            .primary()
                            .label(anynote_core::tr!("management.back_up_now"))
                            .disabled(
                                self.busy()
                                    || self.current_target().is_none()
                                    || (cloud && self.cloud_form.dirty(cx)),
                            )
                            .on_click(
                                cx.listener(|this, _, window, cx| this.backup_now(window, cx)),
                            ),
                    )
                }),
        )
    }
    fn backup_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() || (self.page == Page::Cloud && self.cloud_form.dirty(cx)) {
            return;
        }
        let Some(choice) = self.current_target() else {
            return;
        };
        let operation = if self.page == Page::Cloud {
            Operation::SyncCloudAll {
                connection: choice.id().into(),
            }
        } else {
            Operation::LocalBackup {
                target: choice.id().into(),
            }
        };
        self.start(operation, false, window, cx);
    }
    pub(super) fn history_job(&self) -> Option<&JobDetails> {
        let choice = self.current_target()?;
        let browse = Self::browse_operation(choice)?;
        self.jobs
            .iter()
            .rev()
            .find(|job| match (job.operation(), &browse) {
                (
                    Some(Operation::LocalContents { target, .. }),
                    Operation::LocalContents {
                        target: expected, ..
                    },
                ) => target == expected,
                _ => false,
            })
    }
    fn versions_view(&mut self, choice: &Choice, cx: &mut Context<Self>) -> gpui_kit::Div {
        let job = self.history_job().cloned();
        let mut header = div().flex().items_center().justify_between().gap_2().child(
            div()
                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                .child(anynote_core::tr!("management.backup_history")),
        );
        let selected = choice.clone();
        header = header.child(
            Button::new("management-browse-versions")
                .ghost()
                .icon(IconName::RefreshCw)
                .accessibility_label(anynote_core::tr!("management.refresh_list"))
                .disabled(self.busy())
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.browse(selected.clone(), window, cx)
                })),
        );
        let mut view = div()
            .flex()
            .flex_1()
            .min_h_0()
            .flex_col()
            .gap_3()
            .pt_4()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(header);
        if let Some(job) = job {
            if job.task().status().is_active() {
                return view.child(anynote_core::tr!("management.loading_backups"));
            }
            if job.task().status() != TaskStatus::Completed {
                return view.child(job.report().summary().to_owned());
            }
            view = view.child(div().flex_1().min_h_0().child(List::new(&self.history)));
            let mut actions = div().flex().flex_wrap().gap_2();
            for (index, action) in job
                .report()
                .actions()
                .iter()
                .filter(|action| matches!(action.operation(), Operation::LocalContents { .. }))
                .enumerate()
            {
                actions = actions.child(self.action_button(
                    SharedString::from(format!("management-version-action-{index}")),
                    action.label().to_owned(),
                    action.operation().clone(),
                    cx,
                ));
            }
            view = view.child(actions);
        }
        view
    }
}
pub(super) fn backup_date(value: &str) -> String {
    if let Some(value) = value.strip_suffix('Z') {
        return format!(
            "{} UTC",
            value.split('.').next().unwrap_or(value).replace('T', " ")
        );
    }
    value.to_owned()
}

pub(super) fn backup_size(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..1_048_576 => format!("{:.1} KB", bytes as f64 / 1024.),
        1_048_576..1_073_741_824 => format!("{:.1} MB", bytes as f64 / 1_048_576.),
        _ => format!("{:.1} GB", bytes as f64 / 1_073_741_824.),
    }
}
