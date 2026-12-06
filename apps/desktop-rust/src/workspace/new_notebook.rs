use super::*;
use gpui_kit::{
    assets::IconName,
    component::{Colorize, FocusableExt, Icon},
};

// These are notebook metadata values, not application theme colors.
const COLORS: [(&str, &str); 8] = [
    ("默认", ""),
    ("靛蓝", "#4f46e5"),
    ("天蓝", "#0284c7"),
    ("翠绿", "#059669"),
    ("琥珀", "#d97706"),
    ("玫瑰", "#e11d48"),
    ("紫罗兰", "#7c3aed"),
    ("青灰", "#475569"),
];
const SYMBOLS: [&str; 12] = ["", "✦", "★", "☀", "☾", "♡", "❀", "✎", "♫", "⚑", "☕", "✈"];

pub(super) fn notebook_icon(symbol: &str, color: &str, cx: &App) -> AnyElement {
    let color = Hsla::parse_hex(color).unwrap_or(cx.theme().muted_foreground);
    div()
        .size_5()
        .flex()
        .items_center()
        .justify_center()
        .text_color(color)
        .when(symbol.is_empty(), |view| {
            view.child(Icon::new(IconName::BookOpen).small())
        })
        .when(!symbol.is_empty(), |view| {
            view.font_family(super::theme::symbol_font())
                .child(symbol.to_owned())
        })
        .into_any_element()
}

impl Workspace {
    pub(super) fn create_book(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || window.has_active_dialog(cx) {
            return;
        }
        let owner = cx.weak_entity();
        let view = cx.new(|cx| NewNotebook::new(owner, window, cx));
        let content = view.clone();
        let initial_focus = std::cell::Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if initial_focus.replace(false) {
                content.read(cx).name.focus_handle(cx).focus(window, cx);
            }
            let submit = content.clone();
            let cancel = content.clone();
            let busy = content.read(cx).busy;
            dialog
                .title("新建笔记本")
                .centered()
                .w(window.rem_size() * 27.5)
                .overlay_closable(false)
                .close_button(!busy)
                .child(content.clone())
                .footer(content.update(cx, |view, cx| view.footer(cx)))
                .on_ok(move |_, window, cx| {
                    submit.update(cx, |view, cx| view.submit(window, cx));
                    false
                })
                .on_cancel(move |_, _, cx| !cancel.read(cx).busy)
        });
    }
}

struct NewNotebook {
    owner: WeakEntity<Workspace>,
    name: Entity<InputState>,
    symbol: Entity<InputState>,
    color_ix: usize,
    color_focus: Vec<FocusHandle>,
    symbol_focus: Vec<FocusHandle>,
    busy: bool,
    error: String,
    _subscriptions: Vec<Subscription>,
}

impl NewNotebook {
    fn new(owner: WeakEntity<Workspace>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("笔记本名称"));
        let symbol = cx.new(|cx| InputState::new(window, cx).placeholder("输入或粘贴一个符号"));
        let subscriptions = [&name, &symbol]
            .into_iter()
            .map(|input| cx.observe(input, |_, _, cx| cx.notify()))
            .collect();
        Self {
            owner,
            name,
            symbol,
            color_ix: 0,
            color_focus: (0..COLORS.len())
                .map(|_| cx.focus_handle().tab_stop(true))
                .collect(),
            symbol_focus: (0..SYMBOLS.len())
                .map(|_| cx.focus_handle().tab_stop(true))
                .collect(),
            busy: false,
            error: String::new(),
            _subscriptions: subscriptions,
        }
    }
    fn is_valid(&self, cx: &App) -> bool {
        let name = self.name.read(cx).value();
        (1..=240).contains(&name.trim().encode_utf16().count())
            && valid_notebook_symbol(&self.symbol.read(cx).value())
    }
    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || !self.is_valid(cx) {
            return;
        }
        let composing = [&self.name, &self.symbol].into_iter().any(|input| {
            input.update(cx, |input, cx| {
                input.marked_text_range(window, cx).is_some()
            })
        });
        if composing {
            return;
        }
        let owner = self.owner.clone();
        let client = owner
            .update(cx, |owner, cx| {
                if owner.busy {
                    return None;
                }
                let client = owner.client(cx)?;
                owner.busy = true;
                cx.notify();
                Some(client)
            })
            .ok()
            .flatten();
        let Some(client) = client else {
            self.error = "暂时无法创建，请稍后重试".into();
            cx.notify();
            return;
        };
        let command = WorkspaceCommand::CreateBook {
            title: self.name.read(cx).value().trim().to_owned(),
            icon: self.symbol.read(cx).value().to_string(),
            color: COLORS[self.color_ix].1.into(),
        };
        self.busy = true;
        self.error.clear();
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = if super::commands::flush_drafts(cx).await {
                call(&client, command)
                    .await
                    .map_err(|error| format!("无法创建：{}", error_text(&error)))
            } else {
                Err("草稿尚未保存，请先处理编辑器中的错误".into())
            };
            let _ = owner.update_in(cx, |owner, window, cx| {
                owner.busy = false;
                if let Ok(WorkspaceReply::Book(book)) = &result {
                    owner.activate_book(book.id, window, cx);
                    owner.refresh(window, cx);
                }
                cx.notify();
            });
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match result {
                    Ok(WorkspaceReply::Book(_)) => window.close_dialog(cx),
                    Ok(_) => this.error = "创建响应无效，请刷新笔记本列表后重试".into(),
                    Err(error) => this.error = error,
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn choose_symbol(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.symbol_focus[ix].focus(window, cx);
        self.symbol
            .update(cx, |input, cx| input.set_value(SYMBOLS[ix], window, cx));
        cx.notify();
    }
    fn navigate_choices(
        &mut self,
        event: &KeyDownEvent,
        colors: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        let handles = if colors {
            &self.color_focus
        } else {
            &self.symbol_focus
        };
        let Some(ix) = handles.iter().position(|focus| focus.is_focused(window)) else {
            return;
        };
        let step = if colors { 1 } else { 6 };
        let next = match event.keystroke.key.as_str() {
            "left" => (ix + handles.len() - 1) % handles.len(),
            "right" => (ix + 1) % handles.len(),
            "up" => (ix + handles.len() - step) % handles.len(),
            "down" => (ix + step) % handles.len(),
            "home" => 0,
            "end" => handles.len() - 1,
            _ => return,
        };
        handles[next].focus(window, cx);
        if colors {
            self.color_ix = next;
            cx.notify();
        } else {
            self.choose_symbol(next, window, cx);
        }
        cx.stop_propagation();
    }
    fn footer(&self, cx: &mut Context<Self>) -> DialogFooter {
        DialogFooter::new()
            .child(
                Button::new("notebook-create-cancel")
                    .label("取消")
                    .w_16()
                    .focus_ring(true)
                    .disabled(self.busy)
                    .on_click(|_, window, cx| window.close_dialog(cx)),
            )
            .child(
                Button::new("notebook-create-submit")
                    .primary()
                    .min_w_16()
                    .label("创建")
                    .focus_ring(true)
                    .loading(self.busy)
                    .disabled(self.busy || !self.is_valid(cx))
                    .on_click(cx.listener(|view, _, window, cx| view.submit(window, cx))),
            )
    }
    fn label(text: &'static str, optional: bool, cx: &App) -> AnyElement {
        div()
            .flex()
            .items_center()
            .justify_between()
            .text_sm()
            .child(text)
            .when(optional, |row| {
                row.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child("可选"),
                )
            })
            .into_any_element()
    }
}
impl Render for NewNotebook {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let symbol = self.symbol.read(cx).value();
        let name = self.name.read(cx).value();
        let symbol_valid = valid_notebook_symbol(&symbol);
        div()
            .id("notebook-create-form")
            .test_support()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(Self::label("笔记本名称", false, cx))
                    .child(
                        Input::new(&self.name)
                            .id("notebook-create-name")
                            .aria_label("笔记本名称")
                            .focus_ring(true)
                            .disabled(self.busy)
                            .when(!symbol.is_empty() && symbol_valid, |input| {
                                input.prefix(notebook_icon(&symbol, COLORS[self.color_ix].1, cx))
                            }),
                    )
                    .when(name.trim().encode_utf16().count() > 240, |view| {
                        view.child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().danger)
                                .child("名称最多 240 个字符"),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(Self::label("颜色", true, cx))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .justify_between()
                            .gap_2()
                            .on_key_down(cx.listener(|view, event, window, cx| {
                                view.navigate_choices(event, true, window, cx)
                            }))
                            .children(COLORS.iter().enumerate().map(|(ix, (label, color))| {
                                let selected = ix == self.color_ix;
                                Button::new(("notebook-color", ix))
                                    .track_focus(&self.color_focus[ix])
                                    .focus_ring(true)
                                    .small()
                                    .h_8()
                                    .min_w_8()
                                    .p_1()
                                    .toggled(selected)
                                    .selected(selected)
                                    .accessibility_label(format!("颜色：{label}"))
                                    .disabled(self.busy)
                                    .when(ix == 0, |button| button.label("默认"))
                                    .when(ix != 0, |button| {
                                        button.child(
                                            div()
                                                .size_5()
                                                .rounded_full()
                                                .bg(Hsla::parse_hex(color).unwrap())
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .when(selected, |swatch| {
                                                    swatch.child(
                                                        Icon::new(IconName::Check)
                                                            .xsmall()
                                                            .text_color(
                                                                if cx.theme().mode.is_dark() {
                                                                    cx.theme().foreground
                                                                } else {
                                                                    cx.theme().background
                                                                },
                                                            ),
                                                    )
                                                }),
                                        )
                                    })
                                    .on_click(cx.listener(move |view, _, window, cx| {
                                        view.color_focus[ix].focus(window, cx);
                                        view.color_ix = ix;
                                        cx.notify();
                                    }))
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(Self::label("符号", true, cx))
                    .child(
                        div()
                            .grid()
                            .grid_cols(6)
                            .gap_2()
                            .on_key_down(cx.listener(|view, event, window, cx| {
                                view.navigate_choices(event, false, window, cx)
                            }))
                            .children(SYMBOLS.iter().enumerate().map(|(ix, value)| {
                                Button::new(("notebook-symbol", ix))
                                    .track_focus(&self.symbol_focus[ix])
                                    .focus_ring(true)
                                    .h_8()
                                    .w_full()
                                    .min_w_0()
                                    .p_0()
                                    .text_base()
                                    .label(if value.is_empty() { "无" } else { *value })
                                    .when(!value.is_empty(), |button| {
                                        button.font_family(super::theme::symbol_font())
                                    })
                                    .accessibility_label(format!(
                                        "符号：{}",
                                        if value.is_empty() { "无" } else { *value }
                                    ))
                                    .toggled(symbol.as_ref() == *value)
                                    .selected(symbol.as_ref() == *value)
                                    .disabled(self.busy)
                                    .on_click(cx.listener(move |view, _, window, cx| {
                                        view.choose_symbol(ix, window, cx)
                                    }))
                            })),
                    )
                    .child(
                        div()
                            .mt_1()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("自定义符号"),
                    )
                    .child(
                        Input::new(&self.symbol)
                            .id("notebook-create-symbol")
                            .font_family(super::theme::symbol_font())
                            .aria_label("自定义符号")
                            .focus_ring(true)
                            .disabled(self.busy),
                    )
                    .when(!symbol_valid, |view| {
                        view.child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().danger)
                                .child("输入一个符号，或留空"),
                        )
                    }),
            )
            .when(!self.error.is_empty(), |view| {
                view.child(
                    div()
                        .id("notebook-create-error")
                        .test_support()
                        .role(Role::Alert)
                        .aria_label(self.error.clone())
                        .text_sm()
                        .text_color(cx.theme().danger)
                        .child(self.error.clone()),
                )
            })
    }
}
