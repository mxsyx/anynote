use super::*;
use gpui_kit::{
    InteractiveElement, Render, SharedString,
    component::{
        ActiveTheme, Disableable,
        input::{Input, InputState},
        scroll::ScrollableElement,
    },
    div,
};
pub(super) struct Form {
    fields: Vec<(&'static str, Entity<InputState>)>,
    error: String,
}
impl ManagementView {
    pub(super) fn form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_trigger("management-configure-cloud", window, cx);
        let endpoint = self
            .current_target()
            .and_then(|c| c.target())
            .map(|t| t.location())
            .unwrap_or("")
            .to_owned();
        let form = cx.new(|cx| Form {
            fields: [("服务地址（HTTPS）", endpoint), ("访问令牌", String::new())]
                .into_iter()
                .enumerate()
                .map(|(ix, (label, value))| {
                    (
                        label,
                        cx.new(|cx| {
                            let mut input = InputState::new(window, cx);
                            input.set_value(value, window, cx);
                            if ix == 1 {
                                input.set_masked(true, window, cx);
                            }
                            input
                        }),
                    )
                })
                .collect(),
            error: String::new(),
        });
        self.return_focus = window.focused(cx);
        self.form = Some(form);
        self.focus.focus(window, cx);
        cx.notify();
    }
    pub(super) fn submit_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.form.clone() else {
            return;
        };
        if self.busy() {
            return;
        }
        let result = form.update(cx, |form, cx| {
            let result = form.operation(cx);
            if let Err(error) = &result {
                form.error = error.clone();
                cx.notify();
            }
            result
        });
        if let Ok(operation) = result {
            self.back(window, cx);
            self.start(operation, false, window, cx);
        }
    }
    pub(super) fn form_view(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let form = self.form.clone().expect("active form");
        let title = "云端备份设置";
        let label = "保存";
        self.surface(title, true, window, cx)
            .child(
                div()
                    .id("management-form-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(div().p_6().child(form.clone())),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .px_6()
                    .py_3()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .child(
                        Button::new("management-form-cancel")
                            .label("取消")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.back(window, cx);
                            })),
                    )
                    .child(
                        Button::new("management-form-submit")
                            .primary()
                            .label(label)
                            .disabled(self.busy())
                            .on_click(
                                cx.listener(|this, _, window, cx| this.submit_form(window, cx)),
                            ),
                    ),
            )
    }
    pub(super) fn restore_archive(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择 Anynote 归档".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let selected = prompt.await;
            let _ = this.update_in(cx, |this, window, cx| {
                match selected {
                    Ok(Ok(Some(paths))) if !paths.is_empty() => this.pick_restore(
                        Operation::ArchiveRestore {
                            archive: paths[0].clone(),
                            destination: Default::default(),
                        },
                        window,
                        cx,
                    ),
                    Ok(Ok(None)) => (),
                    _ => this.error = "无法读取归档位置，请检查权限。".into(),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
impl Form {
    fn operation(&self, cx: &App) -> Result<Operation, String> {
        let endpoint = self.fields[0].1.read(cx).value().trim().to_owned();
        let token = self.fields[1].1.read(cx).value().trim().to_owned();
        if !endpoint.starts_with("https://") || token.is_empty() {
            return Err("请填写 HTTPS 服务地址和访问令牌".into());
        }
        Ok(Operation::SaveConnection {
            name: "云端备份".into(),
            endpoint,
            token,
        })
    }
}
impl Render for Form {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut view = div().flex().flex_col().gap_3();
        for (ix, (label, state)) in self.fields.iter().enumerate() {
            view = view.child(
                div().flex().flex_col().gap_1().child(*label).child(
                    Input::new(state)
                        .id(SharedString::from(format!("management-field-{ix}")))
                        .aria_label(*label),
                ),
            );
        }
        if !self.error.is_empty() {
            view = view.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(self.error.clone()),
            );
        }
        view
    }
}
