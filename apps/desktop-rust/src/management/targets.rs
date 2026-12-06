use super::{forms::FormKind, *};
use gpui_kit::{
    InteractiveElement, SharedString,
    component::{
        ActiveTheme, Disableable, Selectable,
        menu::{DropdownMenu, PopupMenuItem},
        scroll::ScrollableElement,
        switch::Switch,
    },
    div,
    prelude::FluentBuilder,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum RestoreSource {
    Local,
    Cloud,
    Archive,
}
impl ManagementView {
    fn target_choices(&self) -> Vec<Choice> {
        let cloud = self.page == Page::Cloud
            || (self.page == Page::Restore && self.restore_source == RestoreSource::Cloud);
        self.overview
            .choices()
            .iter()
            .filter(|choice| {
                if cloud {
                    matches!(
                        choice.kind(),
                        ChoiceKind::CloudTarget | ChoiceKind::Connection
                    )
                } else {
                    *choice.kind() == ChoiceKind::LocalTarget
                }
            })
            .cloned()
            .collect()
    }
    pub(super) fn current_target(&self) -> Option<&Choice> {
        let cloud = self.page == Page::Cloud
            || (self.page == Page::Restore && self.restore_source == RestoreSource::Cloud);
        let matches = |choice: &&Choice| {
            if cloud {
                matches!(
                    choice.kind(),
                    ChoiceKind::CloudTarget | ChoiceKind::Connection
                )
            } else {
                *choice.kind() == ChoiceKind::LocalTarget
            }
        };
        self.overview
            .choices()
            .iter()
            .filter(matches)
            .find(|choice| Some(choice.id()) == self.selected_target.as_deref())
            .or_else(|| self.overview.choices().iter().find(matches))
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
            ChoiceKind::CloudTarget => {
                choice
                    .target()?
                    .connection()
                    .map(|connection| Operation::Discover {
                        connection: connection.into(),
                        cursor: None,
                    })
            }
            _ => None,
        }
    }
    pub(super) fn browse(&mut self, choice: Choice, window: &mut Window, cx: &mut Context<Self>) {
        self.selected_target = Some(choice.id().into());
        if let Some(operation) = Self::browse_operation(&choice) {
            self.start(operation, false, window, cx);
        }
        cx.notify();
    }
    fn form_button(
        &mut self,
        kind: FormKind,
        label: &'static str,
        cx: &mut Context<Self>,
    ) -> Button {
        Button::new(kind.trigger())
            .track_focus(&self.trigger(kind.trigger(), cx))
            .label(label)
            .disabled(self.submitting)
            .on_click(cx.listener(move |this, _, window, cx| this.form(kind, window, cx)))
    }
    pub(super) fn targets_view(
        &mut self,
        cloud: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        let narrow = window.viewport_size().width < window.rem_size() * 48.;
        let choice = self.current_target().cloned();
        let mut targets = div().flex().flex_col().gap_2().p_4().child(
            div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(if cloud {
                    "连接与目标"
                } else {
                    "备份目标"
                }),
        );
        for target in self.target_choices() {
            let selected = choice.as_ref().is_some_and(|c| c.id() == target.id());
            let label = target.name().to_owned();
            targets = targets.child(
                Button::new(SharedString::from(format!(
                    "management-target-{}",
                    target.id()
                )))
                .w_full()
                .label(label)
                .selected(selected)
                .disabled(self.submitting)
                .on_click(
                    cx.listener(move |this, _, window, cx| this.browse(target.clone(), window, cx)),
                ),
            );
        }
        let mut add = div()
            .p_4()
            .flex()
            .flex_col()
            .gap_2()
            .border_t_1()
            .border_color(cx.theme().border);
        if cloud {
            add = add
                .child(self.form_button(FormKind::Connection, "添加云连接…", cx))
                .child(self.form_button(FormKind::Cloud, "添加备份目标…", cx));
        } else {
            add = add
                .child(self.form_button(FormKind::Local, "添加目标…", cx))
                .child(self.form_button(FormKind::ConnectLocal, "连接已有磁盘…", cx));
        }
        if narrow {
            add = add.flex_row();
        }
        let sidebar = div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .bg(cx.theme().muted)
            .when(!narrow, |d| d.w(gpui_kit::rems(16.)).border_r_1())
            .when(narrow, |d| {
                d.w_full().max_h(gpui_kit::rems(14.)).border_b_1()
            })
            .border_color(cx.theme().border)
            .child(
                div()
                    .id("management-target-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(targets),
            )
            .child(add);
        let details = if let Some(choice) = choice {
            self.target_detail(choice, cx)
        } else {
            div()
                .p_6()
                .flex()
                .flex_col()
                .gap_3()
                .child(div().text_lg().child(if cloud {
                    "尚未配置云备份"
                } else {
                    "尚未添加备份目标"
                }))
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(if cloud {
                            "添加云连接后，可以浏览已有备份或配置自动备份。"
                        } else {
                            "选择备份目录和笔记本，创建第一个备份目标。"
                        }),
                )
        };
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .when(narrow, |d| d.flex_col())
            .child(sidebar)
            .child(
                div()
                    .id("management-target-detail")
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(details),
            )
    }
    fn target_detail(&mut self, choice: Choice, cx: &mut Context<Self>) -> gpui_kit::Div {
        let target = choice.id().to_owned();
        let mut body = div().p_6().flex().flex_col().gap_4().child(
            div()
                .text_xl()
                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                .child(choice.name().to_owned()),
        );
        if let Some(details) = choice.target() {
            body = body
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(details.status().to_owned()),
                )
                .child(detail("目标位置", details.location().to_owned(), cx))
                .child(detail(
                    "备份范围",
                    details
                        .notebooks()
                        .iter()
                        .map(|(_, name)| name.as_str())
                        .collect::<Vec<_>>()
                        .join("、"),
                    cx,
                ))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_3()
                        .child(
                            Switch::new("management-auto-backup")
                                .label("自动备份")
                                .checked(!details.is_paused())
                                .disabled(self.submitting)
                                .on_change(cx.listener({
                                    let target = target.clone();
                                    move |this, checked, window, cx| {
                                        this.start(
                                            Operation::SetPaused {
                                                target: target.clone(),
                                                paused: !checked,
                                            },
                                            false,
                                            window,
                                            cx,
                                        )
                                    }
                                })),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(cx.theme().muted_foreground)
                                .child(format!("每 {} 分钟", details.interval_minutes())),
                        ),
                );
        }
        let mut actions = div().flex().flex_wrap().gap_2();
        let operations = match choice.kind() {
            ChoiceKind::LocalTarget => {
                actions = actions
                    .child(self.action_button(
                        "management-backup-now",
                        "立即备份",
                        Operation::LocalBackup {
                            target: target.clone(),
                        },
                        cx,
                    ))
                    .child(self.form_button(FormKind::EditLocal, "修改范围…", cx));
                vec![]
            }
            ChoiceKind::CloudTarget => {
                actions = actions
                    .child(self.action_button(
                        "management-backup-now",
                        "立即备份",
                        Operation::CloudBackup {
                            target: target.clone(),
                        },
                        cx,
                    ))
                    .child(self.form_button(FormKind::Retention, "保留策略…", cx));
                vec![
                    Operation::CloudStatus {
                        target: target.clone(),
                    },
                    Operation::WriterPreview {
                        target: target.clone(),
                    },
                    Operation::RetentionPreview {
                        target: target.clone(),
                    },
                    Operation::Maintenance {
                        target: target.clone(),
                    },
                    Operation::PairDevice {
                        target: target.clone(),
                    },
                    Operation::ConsumeCaptures {
                        target: target.clone(),
                    },
                ]
            }
            ChoiceKind::Connection => {
                actions = actions.child(self.action_button(
                    "management-test-connection",
                    "测试连接",
                    Operation::TestConnection {
                        connection: target.clone(),
                    },
                    cx,
                ));
                vec![Operation::Devices {
                    connection: target.clone(),
                }]
            }
            _ => vec![],
        };
        if !operations.is_empty() {
            let owner = cx.weak_entity();
            actions = actions.child(
                Button::new("management-target-more")
                    .label("更多")
                    .disabled(self.submitting)
                    .dropdown_menu(move |mut menu, _, _| {
                        for operation in &operations {
                            let operation = operation.clone();
                            let owner = owner.clone();
                            menu = menu.item(PopupMenuItem::new(operation.title()).on_click(
                                move |_, window, cx| {
                                    let _ = owner.update(cx, |this, cx| {
                                        this.activate(operation.clone(), window, cx)
                                    });
                                },
                            ));
                        }
                        menu
                    }),
            );
        }
        body = body.child(actions).child(self.versions_view(&choice, cx));
        if self.selected_job_is_action() {
            body = body.child(self.report_view(cx));
        }
        body
    }
    fn selected_job_is_action(&self) -> bool {
        self.jobs
            .iter()
            .find(|j| Some(j.task().id()) == self.selected)
            .is_some_and(|j| {
                !matches!(
                    j.operation(),
                    Some(
                        Operation::Overview
                            | Operation::LocalContents { .. }
                            | Operation::Discover { .. }
                    )
                )
            })
    }
    fn versions_view(&mut self, choice: &Choice, cx: &mut Context<Self>) -> gpui_kit::Div {
        let browse = Self::browse_operation(choice);
        let job = self
            .jobs
            .iter()
            .rev()
            .find(|job| match (job.operation(), browse.as_ref()) {
                (
                    Some(Operation::LocalContents { target, .. }),
                    Some(Operation::LocalContents {
                        target: expected, ..
                    }),
                ) => target == expected,
                (
                    Some(Operation::Discover { connection, .. }),
                    Some(Operation::Discover {
                        connection: expected,
                        ..
                    }),
                ) => connection == expected,
                _ => false,
            })
            .cloned();
        let mut header = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_2()
            .child(div().font_weight(gpui_kit::FontWeight::SEMIBOLD).child(
                if *choice.kind() == ChoiceKind::LocalTarget {
                    "已备份笔记本"
                } else {
                    "备份版本"
                },
            ));
        let selected = choice.clone();
        header = header.child(
            Button::new("management-browse-versions")
                .label("刷新列表")
                .disabled(self.submitting)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.browse(selected.clone(), window, cx)
                })),
        );
        let mut view = div()
            .flex()
            .flex_col()
            .gap_3()
            .pt_4()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(header);
        if let Some(job) = job {
            if job.task().status().is_active() {
                return view.child("正在读取备份…");
            }
            if job.task().status() != TaskStatus::Completed {
                return view.child(job.report().summary().to_owned());
            }
            let backups: Vec<_> = job
                .report()
                .backups()
                .iter()
                .filter(|backup| {
                    if *choice.kind() != ChoiceKind::CloudTarget {
                        return true;
                    }
                    match backup.restore() {
                        Operation::CloudRestore { notebook, .. } => choice
                            .target()
                            .is_some_and(|t| t.notebooks().iter().any(|(id, _)| id == notebook)),
                        _ => false,
                    }
                })
                .cloned()
                .collect();
            if backups.is_empty() {
                view = view.child("没有可恢复的备份");
            }
            for (index, backup) in backups.into_iter().enumerate() {
                let operation = backup.restore().clone();
                let mut row = div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .p_3()
                    .rounded_md()
                    .border_1()
                    .border_color(cx.theme().border);
                row = row.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(backup.name().to_owned())
                        .child(
                            div()
                                .text_sm()
                                .text_color(cx.theme().muted_foreground)
                                .child(backup_date(backup.created_at())),
                        ),
                );
                if let Some(bytes) = backup.bytes() {
                    row = row.child(
                        div()
                            .text_sm()
                            .child(format!("数据库 {}", backup_size(bytes))),
                    );
                }
                let restore_focus =
                    self.trigger(&format!("management-restore-version-{index}"), cx);
                view = view.child(
                    row.child(
                        Button::new(SharedString::from(format!(
                            "management-restore-version-{index}"
                        )))
                        .track_focus(&restore_focus)
                        .label("恢复…")
                        .disabled(self.submitting)
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                restore_focus.focus(window, cx);
                                this.activate(operation.clone(), window, cx);
                            },
                        )),
                    ),
                );
            }
            let mut actions = div().flex().flex_wrap().gap_2();
            for (index, action) in job
                .report()
                .actions()
                .iter()
                .filter(|action| {
                    matches!(
                        action.operation(),
                        Operation::LocalVerify { .. }
                            | Operation::LocalContents { .. }
                            | Operation::Discover { .. }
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
        } else {
            view = view.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child("点击刷新列表读取此目标中的备份。"),
            );
        }
        if *choice.kind() == ChoiceKind::LocalTarget {
            view = view.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child("每个磁盘目标仅保留当前完整副本。"),
            );
        }
        view
    }
    pub(super) fn restore_view(&mut self, cx: &mut Context<Self>) -> gpui_kit::Div {
        let mut sources = div().flex().gap_2();
        for (id, label, source) in [
            ("local", "本地磁盘", RestoreSource::Local),
            ("cloud", "云端备份", RestoreSource::Cloud),
            ("archive", "归档文件", RestoreSource::Archive),
        ] {
            sources = sources.child(
                Button::new(SharedString::from(format!("management-source-{id}")))
                    .label(label)
                    .selected(self.restore_source == source)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.restore_source = source;
                        this.selected_target = None;
                        cx.notify();
                    })),
            );
        }
        let mut body = div().flex().flex_col().gap_4().child(sources);
        if self.restore_source == RestoreSource::Archive {
            return body
                .child(
                    Button::new("management-restore-archive")
                        .label("选择归档文件…")
                        .on_click(
                            cx.listener(|this, _, window, cx| this.restore_archive(window, cx)),
                        ),
                )
                .child("校验备份后创建新笔记本，保留源文件。");
        }
        let selected = self.current_target().cloned();
        let mut choices = div().flex().flex_wrap().gap_2();
        for choice in self.target_choices() {
            choices = choices.child(
                Button::new(SharedString::from(format!(
                    "management-restore-target-{}",
                    choice.id()
                )))
                .label(choice.name().to_owned())
                .selected(selected.as_ref().is_some_and(|c| c.id() == choice.id()))
                .disabled(self.submitting)
                .on_click(
                    cx.listener(move |this, _, window, cx| this.browse(choice.clone(), window, cx)),
                ),
            );
        }
        body = body.child(choices);
        if let Some(choice) = selected {
            body = body.child(self.versions_view(&choice, cx));
        } else {
            body = body.child(if self.restore_source == RestoreSource::Cloud {
                self.form_button(FormKind::Connection, "添加云连接…", cx)
            } else {
                self.form_button(FormKind::ConnectLocal, "连接已有磁盘…", cx)
            });
        }
        body.child(
            div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("恢复将创建新笔记本，原笔记本和备份保持不变。"),
        )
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

fn backup_date(value: &str) -> String {
    if let Some(value) = value.strip_suffix('Z') {
        return format!(
            "{} UTC",
            value.split('.').next().unwrap_or(value).replace('T', " ")
        );
    }
    value.to_owned()
}

fn backup_size(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..1_048_576 => format!("{:.1} KB", bytes as f64 / 1024.),
        1_048_576..1_073_741_824 => format!("{:.1} MB", bytes as f64 / 1_048_576.),
        _ => format!("{:.1} GB", bytes as f64 / 1_073_741_824.),
    }
}
