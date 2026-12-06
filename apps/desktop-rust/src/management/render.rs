use super::forms::FormKind;
use super::*;
use gpui_kit::{
    InteractiveElement, Render, SharedString, StatefulInteractiveElement, TestSupportExt,
    component::{
        ActiveTheme, Disableable, Selectable, button::ButtonVariants, scroll::ScrollableElement,
    },
    div,
};
impl ManagementView {
    pub(super) fn action_button(
        &mut self,
        id: impl Into<gpui_kit::ElementId>,
        label: impl Into<SharedString>,
        operation: Operation,
        cx: &mut Context<Self>,
    ) -> Button {
        let id = id.into();
        let focus = self.trigger(&format!("{id:?}"), cx);
        Button::new(id)
            .track_focus(&focus)
            .label(label)
            .disabled(self.submitting)
            .on_click(cx.listener(move |this, _, window, cx| {
                focus.focus(window, cx);
                this.activate(operation.clone(), window, cx)
            }))
    }
    fn tasks_view(&self, cx: &mut Context<Self>) -> gpui_kit::Div {
        let tasks: Vec<_> = self
            .tasks
            .iter()
            .filter(|task| {
                !self.jobs.iter().any(|job| {
                    job.task().id() == task.id()
                        && matches!(job.operation(), Some(Operation::Overview))
                })
            })
            .collect();
        let mut view = div().flex().flex_col().gap_3().child("任务历史");
        if tasks.is_empty() {
            view = view.child("还没有任务。添加备份目标，或运行完整性检查。");
        }
        for task in tasks.iter().rev().skip(self.task_page * 10).take(10) {
            let id = task.id();
            let job = self.jobs.iter().find(|j| j.task().id() == id);
            let title = job.map(|j| j.title()).unwrap_or("后台任务");
            let mut row = div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .p_3()
                .border_1()
                .border_color(cx.theme().border)
                .rounded_md()
                .child(
                    Button::new(SharedString::from(format!("management-task-{id}")))
                        .ghost()
                        .label(format!("{} · {}", title, status_name(task.status())))
                        .selected(self.selected == Some(id))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.selected = Some(id);
                            this.report_page = 0;
                            this.action_page = 0;
                            cx.notify();
                        })),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(format!("更新于{}", relative_time(task.updated_at_ms()))),
                );
            if task.status().is_active() {
                row = row.child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(
                            job.map(|j| j.report().summary().to_owned())
                                .unwrap_or_else(|| "正在执行…".into()),
                        ),
                );
            }
            if task.status() == TaskStatus::Running {
                row = row.child(
                    Button::new(SharedString::from(format!("management-cancel-{id}")))
                        .label(if job.is_some_and(JobDetails::cancel_requested) {
                            "正在取消…"
                        } else {
                            "取消"
                        })
                        .disabled(self.submitting || job.is_some_and(JobDetails::cancel_requested))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.send(Command::CancelTask { task_id: id }, window, cx)
                        })),
                );
            }
            if job.is_some_and(JobDetails::can_retry) {
                row = row.child(
                    Button::new(SharedString::from(format!("management-retry-{id}")))
                        .label("重试")
                        .disabled(self.submitting)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.send(
                                Command::Management(ManagementCommand::Retry { task: id }),
                                window,
                                cx,
                            )
                        })),
                );
            }
            view = view.child(row);
        }
        view.child(self.pagination(tasks.len(), 10, cx)).child(
            div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("关闭弹窗后，任务仍会在后台继续。"),
        )
    }
    fn pagination(&self, count: usize, size: usize, cx: &mut Context<Self>) -> gpui_kit::Div {
        if count <= size {
            return div();
        }
        div()
            .flex()
            .gap_2()
            .child(
                Button::new("management-list-prev")
                    .label("上一页")
                    .disabled(self.task_page == 0)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.task_page = this.task_page.saturating_sub(1);
                        cx.notify();
                    })),
            )
            .child(format!(
                "{} / {}",
                self.task_page + 1,
                count.div_ceil(size).max(1)
            ))
            .child(
                Button::new("management-list-next")
                    .label("下一页")
                    .disabled((self.task_page + 1) * size >= count)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.task_page += 1;
                        cx.notify();
                    })),
            )
    }
    fn diagnostics_view(&mut self, cx: &mut Context<Self>) -> gpui_kit::Div {
        let integrity = div()
            .flex_1()
            .min_w(gpui_kit::rems(15.))
            .p_4()
            .rounded_md()
            .border_1()
            .border_color(cx.theme().border)
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .child("完整性检查"),
            )
            .child(
                Button::new("management-integrity")
                    .track_focus(&self.trigger("management-integrity", cx))
                    .label("选择笔记本并检查…")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.form(FormKind::Integrity, window, cx)
                    })),
            );
        let cleanup = div()
            .flex_1()
            .min_w(gpui_kit::rems(15.))
            .p_4()
            .rounded_md()
            .border_1()
            .border_color(cx.theme().border)
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .child("本地快照清理"),
            )
            .child(
                Button::new("management-cleanup")
                    .track_focus(&self.trigger("management-cleanup", cx))
                    .label("预览清理…")
                    .on_click(
                        cx.listener(|this, _, window, cx| this.form(FormKind::Cleanup, window, cx)),
                    ),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child("先预览旧快照，再隔离；永久删除需另行确认。"),
            );
        let mut view = div().flex().flex_col().gap_4().child(
            div()
                .flex()
                .flex_wrap()
                .gap_3()
                .child(integrity)
                .child(cleanup),
        );
        if self
            .jobs
            .iter()
            .find(|job| Some(job.task().id()) == self.selected)
            .is_some_and(|job| {
                matches!(
                    job.operation(),
                    Some(
                        Operation::Integrity { .. }
                            | Operation::CleanupPreview { .. }
                            | Operation::CleanupApply { .. }
                            | Operation::CleanupRecover { .. }
                            | Operation::CleanupPurge { .. }
                    )
                )
            })
        {
            view = view.child(self.report_view(cx));
        }
        let level = self.diagnostics.as_ref().map(DiagnosticSnapshot::level);
        let mut levels = div().flex().flex_wrap().items_center().gap_2().child(
            div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("记录级别"),
        );
        for (id, label, level_value) in [
            ("off", "关闭", DiagnosticLevel::Off),
            ("minimal", "最小", DiagnosticLevel::Minimal),
            ("full", "详细", DiagnosticLevel::Full),
        ] {
            levels = levels.child(
                Button::new(SharedString::from(format!("diagnostics-{id}")))
                    .label(label)
                    .selected(level == Some(level_value))
                    .disabled(self.submitting)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.send(
                            Command::SetDiagnosticLevel { level: level_value },
                            window,
                            cx,
                        )
                    })),
            );
        }
        view = view
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .pt_3()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .child(
                        div()
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .child("运行记录"),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(Button::new("diagnostics-export").label("导出…").on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.export_diagnostics(window, cx)
                                }),
                            ))
                            .child(
                                Button::new("diagnostics-clear")
                                    .track_focus(&self.trigger("diagnostics-clear", cx))
                                    .label("清空…")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.focus_trigger("diagnostics-clear", window, cx);
                                        this.return_focus = window.focused(cx);
                                        this.confirmation =
                                            Some(confirmation::Confirmation::clear_diagnostics());
                                        this.focus.focus(window, cx);
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .child(levels);
        if let Some(diagnostics) = &self.diagnostics {
            for event in diagnostics
                .events()
                .iter()
                .rev()
                .skip(self.task_page * 15)
                .take(15)
            {
                let kind = match event.kind() {
                    DiagnosticKind::BackendStarted => "后端已启动",
                    DiagnosticKind::RequestCompleted => "请求完成",
                    DiagnosticKind::RequestRejected => "请求未完成",
                    DiagnosticKind::TaskChanged => "任务状态变化",
                    DiagnosticKind::ConfigRecovered => "配置已恢复",
                };
                view = view.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_3()
                        .py_2()
                        .border_b_1()
                        .border_color(cx.theme().border)
                        .child(
                            div()
                                .text_sm()
                                .text_color(cx.theme().muted_foreground)
                                .child(relative_time(event.timestamp_ms())),
                        )
                        .child(div().flex_1().child(kind))
                        .child(div().text_sm().child(format!(
                            "{} · {} ms · {} 字节",
                            diagnostic_code(event.code()),
                            event.elapsed_ms(),
                            event.bytes()
                        ))),
                );
            }
            if diagnostics.events().is_empty() {
                view = view.child("暂无诊断记录");
            }
            view = view.child(self.pagination(diagnostics.events().len(), 15, cx));
        } else {
            view = view.child("正在读取诊断记录…");
        }
        view.child(
            div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("诊断仅含运行事件与计数，不含笔记内容或访问令牌。"),
        )
    }
    pub(super) fn report_view(&mut self, cx: &mut Context<Self>) -> gpui_kit::Div {
        let mut view = div()
            .flex()
            .flex_col()
            .gap_2()
            .border_t_1()
            .border_color(cx.theme().border)
            .pt_4();
        let Some(job) = self
            .jobs
            .iter()
            .find(|j| Some(j.task().id()) == self.selected)
            .cloned()
        else {
            return view.child("选择任务后可查看结果、重试或继续恢复操作。");
        };
        if matches!(job.operation(), Some(Operation::Overview)) {
            return div();
        }
        view = view
            .child(format!(
                "{} · {}",
                job.title(),
                status_name(job.task().status())
            ))
            .child(
                div()
                    .id("management-report-summary")
                    .test_support()
                    .role(gpui_kit::Role::Status)
                    .aria_label(job.report().summary().to_owned())
                    .child(job.report().summary().to_owned()),
            );
        for (label, value) in job
            .report()
            .lines()
            .iter()
            .skip(self.report_page * 15)
            .take(15)
        {
            view = view.child(div().text_sm().child(format!("{label}：{value}")));
        }
        if job.report().lines().len() > 15 {
            view = view.child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new("management-report-prev")
                            .label("上一页详情")
                            .disabled(self.report_page == 0)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.report_page = this.report_page.saturating_sub(1);
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("management-report-next")
                            .label("下一页详情")
                            .disabled((self.report_page + 1) * 15 >= job.report().lines().len())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.report_page += 1;
                                cx.notify();
                            })),
                    ),
            );
        }
        let mut actions = div().flex().flex_wrap().gap_2();
        for action in job
            .report()
            .actions()
            .iter()
            .skip(self.action_page * 8)
            .take(8)
        {
            let identity = serde_json::to_string(action.operation()).unwrap_or_default();
            actions = actions.child(self.action_button(
                SharedString::from(format!("management-result-{identity}")),
                action.label().to_owned(),
                action.operation().clone(),
                cx,
            ));
        }
        view = view.child(actions);
        if job.report().actions().len() > 8 {
            view = view.child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new("management-actions-prev")
                            .label("上一页操作")
                            .disabled(self.action_page == 0)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.action_page = this.action_page.saturating_sub(1);
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("management-actions-next")
                            .label("下一页操作")
                            .disabled((self.action_page + 1) * 8 >= job.report().actions().len())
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
                            .tooltip(if compact { "返回" } else { "关闭" })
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
        if self.form.is_some() {
            return self.form_view(window, cx);
        }
        if self.confirmation.is_some() {
            return self.confirmation_view(window, cx);
        }
        let tabs = [
            ("local", "本地备份", Page::Local),
            ("cloud", "云端备份", Page::Cloud),
            ("restore", "恢复", Page::Restore),
            ("tasks", "任务", Page::Tasks),
            ("diagnostics", "诊断", Page::Diagnostics),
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
                this.task_page = 0;
                this.selected_target = None;
                this.refresh(window, cx);
                cx.notify();
            }));
        let page = match self.page {
            Page::Local => self.targets_view(false, window, cx).into_any_element(),
            Page::Cloud => self.targets_view(true, window, cx).into_any_element(),
            _ => {
                let content = match self.page {
                    Page::Tasks => self.tasks_view(cx).child(self.report_view(cx)),
                    Page::Diagnostics => self.diagnostics_view(cx),
                    _ => self.restore_view(cx),
                };
                div()
                    .id("management-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(div().p_6().child(content))
                    .into_any_element()
            }
        };
        self.surface("备份与恢复", false, window, cx)
            .child(navigation)
            .child(page)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .px_6()
                    .py_2()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .child(
                        div()
                            .id("management-status")
                            .role(gpui_kit::Role::Status)
                            .test_support()
                            .aria_label(self.status.clone())
                            .flex_1()
                            .min_w_0()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child(self.status.clone()),
                    )
                    .child(
                        Button::new("management-refresh")
                            .ghost()
                            .label("刷新")
                            .disabled(self.submitting)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.reconnect(window, cx)),
                            ),
                    ),
            )
    }
}

fn relative_time(timestamp: u64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    let seconds = now.saturating_sub(timestamp) / 1000;
    match seconds {
        0..60 => "刚刚".into(),
        60..3600 => format!("{} 分钟前", seconds / 60),
        3600..86400 => format!("{} 小时前", seconds / 3600),
        _ => format!("{} 天前", seconds / 86400),
    }
}

fn diagnostic_code(code: Option<ErrorCode>) -> &'static str {
    match code {
        None => "正常",
        Some(ErrorCode::Busy) => "忙碌",
        Some(ErrorCode::Cancelled) => "已取消",
        Some(ErrorCode::Timeout) => "超时",
        Some(ErrorCode::Disconnected | ErrorCode::StaleSession) => "连接中断",
        Some(ErrorCode::Storage) => "存储错误",
        Some(ErrorCode::Conflict) => "状态冲突",
        Some(ErrorCode::NotFound) => "内容不存在",
        Some(ErrorCode::ShuttingDown) => "正在关闭",
        Some(ErrorCode::FrameTooLarge) => "请求过大",
        Some(ErrorCode::InvalidRequest | ErrorCode::InvalidToken) => "请求无效",
    }
}
