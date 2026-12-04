use super::*;
use gpui_kit::assets::IconName;
use gpui_kit::component::FocusableExt;

impl Workspace {
    pub(super) fn document_inspector(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(snapshot) = &self.snapshot else {
            return div().into_any_element();
        };
        let editor = self.editor.as_ref().map(|editor| editor.read(cx));
        let active_heading = editor.and_then(|editor| {
            (!self.reading && self.revision.is_none())
                .then(|| editor.active_heading())
                .flatten()
        });
        let mut outline = div().flex().flex_col().gap_1();
        if self.revision.is_some() {
            outline = outline.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("返回当前版本后可查看大纲"),
            );
        } else {
            outline =
                outline.child(
                    Button::new("workspace-outline-title")
                        .focus_ring(false)
                        .small()
                        .ghost()
                        .w_full()
                        .justify_start()
                        .selected(active_heading.is_none())
                        .accessibility_label("定位文档开头")
                        .disabled(editor.is_some_and(|editor| {
                            editor.is_composing() || editor.has_source_editor()
                        }))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_left()
                                .text_xs()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(snapshot.content().title().to_owned()),
                        )
                        .when(active_heading.is_none(), |button| {
                            button.child(div().size_1p5().rounded_full().bg(cx.theme().primary))
                        })
                        .on_click(cx.listener(|this, _, window, cx| {
                            if this.reading {
                                this.reader.read(cx).list_state().scroll_to(ListOffset {
                                    item_ix: 0,
                                    offset_in_item: Pixels::ZERO,
                                });
                                cx.notify();
                            } else if let Some(editor) = &this.editor {
                                editor.update(cx, |editor, cx| editor.focus_start(window, cx));
                            }
                        })),
                );
            if let Some(editor) = editor {
                let base_level = editor
                    .headings()
                    .map(|(_, level, _)| level)
                    .min()
                    .unwrap_or(1);
                for (key, level, title) in editor.headings() {
                    let target = title.to_owned();
                    let active = active_heading == Some(key);
                    outline = outline.child(
                        Button::new(("outline-heading", key))
                            .focus_ring(false)
                            .small()
                            .ghost()
                            .w_full()
                            .justify_start()
                            .selected(active)
                            .disabled(editor.is_composing() || editor.has_source_editor())
                            .accessibility_label(format!("定位标题：{title}"))
                            .tooltip(title.to_owned())
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_left()
                                    .text_xs()
                                    .truncate()
                                    .font_weight(if active {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .text_color(if active {
                                        cx.theme().primary
                                    } else {
                                        cx.theme().muted_foreground
                                    })
                                    .pl(rems(
                                        0.75 + f32::from(level.saturating_sub(base_level)) * 0.75,
                                    ))
                                    .child(title.to_owned()),
                            )
                            .when(active, |button| {
                                button.child(div().size_1p5().rounded_full().bg(cx.theme().primary))
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if this.reading {
                                    this.follow_link(&format!("#{target}"), window, cx);
                                } else if let Some(editor) = &this.editor {
                                    editor.update(cx, |editor, cx| {
                                        editor.focus_heading(key, window, cx)
                                    });
                                }
                            })),
                    );
                }
            }
        }
        div()
            .id("workspace-inspector")
            .test_support()
            .flex()
            .flex_col()
            .w_full()
            .max_h_full()
            .border_1()
            .border_color(cx.theme().border)
            .rounded(cx.theme().radius_lg)
            .bg(cx.theme().background)
            .shadow_sm()
            .child(
                div()
                    .id("workspace-outline-header")
                    .test_support()
                    .flex()
                    .items_center()
                    .flex_shrink_0()
                    .px_3()
                    .py_2()
                    .gap_2()
                    .child(
                        gpui_kit::component::Icon::new(IconName::ListTree)
                            .small()
                            .text_color(cx.theme().primary),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("大纲目录与上下文"),
                    )
                    .child(
                        Button::new("workspace-document-properties")
                            .focus_ring(false)
                            .xsmall()
                            .ghost()
                            .icon(IconName::Settings2)
                            .accessibility_label("文档属性与统计…")
                            .tooltip("文档属性与统计…")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.document_properties(window, cx)
                            })),
                    ),
            )
            .child(
                div()
                    .id("workspace-outline")
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(div().px_3().pb_3().child(outline)),
            )
            .into_any_element()
    }

    fn document_properties(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(snapshot) = &self.snapshot else {
            return;
        };
        let body = self
            .editor
            .as_ref()
            .map_or(snapshot.content().body(), |editor| editor.read(cx).text());
        let characters = body.chars().filter(|c| !c.is_whitespace()).count();
        let tags = if snapshot.content().tags().is_empty() {
            "未添加".to_owned()
        } else {
            snapshot.content().tags().join(" · ")
        };
        window.open_dialog(cx, move |dialog, _, cx| {
            let mut properties = div().flex().flex_col().gap_3();
            for (label, value) in [
                ("字数统计", characters.to_string()),
                (
                    "预计阅读",
                    format!("{} 分钟", characters.div_ceil(400).max(1)),
                ),
                ("标签", tags.clone()),
            ] {
                properties = properties.child(
                    div()
                        .flex()
                        .gap_4()
                        .text_sm()
                        .child(
                            div()
                                .flex_1()
                                .text_color(cx.theme().muted_foreground)
                                .child(label),
                        )
                        .child(value),
                );
            }
            dialog.title("文档属性与统计").child(properties).footer(
                DialogFooter::new()
                    .child(DialogClose::new().trigger(|b| b.focus_ring(false).label("关闭"))),
            )
        });
    }
}
