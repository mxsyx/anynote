use super::*;
use gpui_kit::{
    SharedString,
    component::{ActiveTheme, Disableable, IconName, list::List},
    div,
};
impl ManagementView {
    pub(super) fn busy(&self) -> bool {
        self.submitting || self.jobs.iter().any(|j| j.task().status().is_active())
    }
    pub(super) fn current_target(&self) -> Option<&Choice> {
        let kind = if self.page == Page::Cloud {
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
        self.jobs.iter().rev().find(|job| match job.operation() {
            Some(
                Operation::ConfigureLocal { .. }
                | Operation::LocalBackup { .. }
                | Operation::LocalRestoreBatch { .. }
                | Operation::LocalRestore { .. }
                | Operation::ArchiveRestore { .. }
                | Operation::LocalVerify { .. },
            ) => self.page == Page::Local,
            Some(
                Operation::BackupCloudAll { .. }
                | Operation::CloudBackup { .. }
                | Operation::CloudRestoreBatch { .. }
                | Operation::CloudRestore { .. }
                | Operation::WriterPreview { .. }
                | Operation::WriterTakeover { .. }
                | Operation::WriterResume { .. },
            ) => self.page == Page::Cloud,
            None => self.page == Page::Cloud && job.title() == "保存云连接",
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
            ChoiceKind::Connection => Some(Operation::Discover {
                connection: choice.id().into(),
                cursor: None,
            }),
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
            prompt: Some("选择备份目录".into()),
        });
        self.submitting = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let selected = prompt.await;
            let _ = this.update_in(cx, |this, window, cx| {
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
                    _ => this.error = "无法选择备份目录，请检查权限后重试。".into(),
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
        let mut actions = div().flex().flex_wrap().gap_2();
        if cloud {
            actions = actions.child(
                Button::new("management-configure-cloud")
                    .track_focus(&self.trigger("management-configure-cloud", cx))
                    .label(if choice.is_some() {
                        "修改连接"
                    } else {
                        "填写云端地址"
                    })
                    .disabled(self.busy())
                    .on_click(cx.listener(|this, _, window, cx| this.form(window, cx))),
            );
        } else {
            actions = actions.child(
                Button::new("management-configure-local")
                    .label(if choice.is_some() {
                        "更改目录"
                    } else {
                        "选择目录"
                    })
                    .disabled(self.busy())
                    .on_click(
                        cx.listener(|this, _, window, cx| this.pick_backup_directory(window, cx)),
                    ),
            );
        }
        if let Some(choice) = &choice {
            let operation = if cloud {
                Operation::BackupCloudAll {
                    connection: choice.id().into(),
                }
            } else {
                Operation::LocalBackup {
                    target: choice.id().into(),
                }
            };
            actions = actions.child(self.action_button(
                "management-backup-now",
                "立即备份",
                operation,
                cx,
            ));
        }
        let mut body = div().p_6().flex().flex_1().min_h_0().flex_col().gap_4();
        if let Some(details) = choice.as_ref().and_then(|c| c.target()) {
            body = body.child(detail(
                if cloud {
                    "服务地址"
                } else {
                    "备份目录"
                },
                details.location().to_owned(),
                cx,
            ));
        }
        body = body.child(actions);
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
                            .accessibility_label("重试连接")
                            .on_click(
                                cx.listener(|this, _, window, cx| this.reconnect(window, cx)),
                            ),
                    ),
            );
        }
        body = body.child(self.report_view(cx));
        if let Some(choice) = choice {
            body = body.child(self.versions_view(&choice, cx));
        }
        if !cloud {
            body = body.child(
                div().flex().child(
                    Button::new("management-restore-archive")
                        .label("从归档文件恢复")
                        .disabled(self.busy())
                        .on_click(
                            cx.listener(|this, _, window, cx| this.restore_archive(window, cx)),
                        ),
                ),
            );
        }
        body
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
                (
                    Some(Operation::Discover { connection, .. }),
                    Operation::Discover {
                        connection: expected,
                        ..
                    },
                ) => connection == expected,
                _ => false,
            })
    }
    fn versions_view(&mut self, choice: &Choice, cx: &mut Context<Self>) -> gpui_kit::Div {
        let job = self.history_job().cloned();
        let mut header = div().flex().items_center().justify_between().gap_2().child(
            div()
                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                .child("备份历史"),
        );
        let selected = choice.clone();
        header = header.child(
            Button::new("management-browse-versions")
                .ghost()
                .icon(IconName::RefreshCw)
                .accessibility_label("刷新列表")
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
                return view.child("正在读取备份");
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
                .filter(|action| {
                    matches!(
                        action.operation(),
                        Operation::LocalContents { .. } | Operation::Discover { .. }
                    )
                })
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
fn detail(label: &'static str, value: String, cx: &App) -> gpui_kit::Div {
    div()
        .flex()
        .flex_wrap()
        .gap_3()
        .child(
            div()
                .w(gpui_kit::rems(5.))
                .flex_shrink_0()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(label),
        )
        .child(div().flex_1().min_w_0().text_sm().child(value))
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
