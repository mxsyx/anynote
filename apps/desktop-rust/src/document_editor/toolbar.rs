use super::*;
use anynote_editor::inline::Mark;
use gpui_kit::component::FocusableExt;

pub(super) const COMMANDS: &[(&str, &str, IconName)] = &[
    ("callout", "提示块", IconName::MessageSquare),
    ("details", "折叠块", IconName::PanelTopOpen),
    ("paragraph", "正文", IconName::Pilcrow),
    ("h1", "一级标题", IconName::Heading1),
    ("h2", "二级标题", IconName::Heading2),
    ("h3", "三级标题", IconName::Heading3),
    ("h4", "四级标题", IconName::Heading4),
    ("h5", "五级标题", IconName::Heading5),
    ("h6", "六级标题", IconName::Heading6),
    ("bullet", "无序列表", IconName::List),
    ("ordered", "有序列表", IconName::ListOrdered),
    ("task", "任务列表", IconName::ListTodo),
    ("quote", "引用", IconName::Quote),
    ("code", "代码块", IconName::SquareCode),
    ("table", "表格", IconName::Table),
    ("rule", "分隔线", IconName::Minus),
    ("break", "换行", IconName::TextWrap),
    ("image", "图片", IconName::Image),
    ("board", "白板", IconName::Presentation),
    ("video", "视频", IconName::Video),
];

pub(super) const FORMATTING: &[(&str, &str, IconName)] = &[
    ("bold", "加粗", IconName::Bold),
    ("italic", "斜体", IconName::Italic),
    ("underline", "下划线", IconName::Underline),
    ("strike", "删除线", IconName::Strikethrough),
    ("inlineCode", "行内代码", IconName::Code),
    ("link", "链接", IconName::Link),
];

pub(super) fn icon_button(
    id: impl Into<ElementId>,
    icon: IconName,
    label: impl Into<SharedString>,
) -> Button {
    action_button(id, crate::assets::toolbar_icon(icon), label)
}

fn action_button(id: impl Into<ElementId>, icon: Icon, label: impl Into<SharedString>) -> Button {
    let label = label.into();
    Button::new(id)
        .focus_ring(false)
        .small()
        .size_7()
        .p_0()
        .ghost()
        .child(icon)
        .accessibility_label(label.clone())
        .tooltip(label)
}

impl DocumentEditor {
    pub(super) fn format_button(
        &self,
        id: impl Into<ElementId>,
        command: &str,
        label: &str,
        icon: IconName,
        icon_size: Rems,
    ) -> Button {
        let mark = match command {
            "bold" => Some(Mark::Strong),
            "italic" => Some(Mark::Emphasis),
            "strike" => Some(Mark::Strike),
            "inlineCode" => Some(Mark::Code),
            _ => None,
        };
        let selected = mark.is_some_and(|mark| self.state.marks.has(mark))
            || (command == "underline"
                && self.state.marks.style().get("text-decoration").is_some());
        action_button(id, Icon::new(icon).size(icon_size), label.to_owned())
            .tooltip_with_action(
                label.to_owned(),
                &RunCommand::new(command),
                Some("AnyNoteDocument"),
            )
            .selected(selected)
            .when(mark.is_some() || command == "underline", |button| {
                button.toggled(selected)
            })
            .disabled(self.is_composing() || (command == "link" && self.state.range().is_empty()))
    }

    pub(super) fn block_style(&self, id: &'static str) -> AnyElement {
        let kind = &self.state.projection.leaves[self.state.projection.at(self.state.head).0].kind;
        let label = match kind {
            NodeKind::Heading(1) => "一级标题",
            NodeKind::Heading(2) => "二级标题",
            NodeKind::Heading(3) => "三级标题",
            NodeKind::Heading(4) => "四级标题",
            NodeKind::Heading(5) => "五级标题",
            NodeKind::Heading(6) => "六级标题",
            NodeKind::Heading(_) => "标题",
            NodeKind::Code { .. } => "代码块",
            _ => "正文",
        };
        let focus = self.focus.clone();
        Button::new(id)
            .focus_ring(false)
            .small()
            .ghost()
            .label(label)
            .dropdown_caret(true)
            .accessibility_label("段落样式")
            .disabled(self.is_composing())
            .dropdown_menu(move |menu, _, _| {
                COMMANDS
                    .iter()
                    .filter(|(id, _, _)| {
                        matches!(*id, "paragraph" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6")
                    })
                    .fold(
                        menu.action_context(focus.clone()),
                        |menu, (id, label, icon)| {
                            menu.menu_with_icon(*label, *icon, Box::new(RunCommand::new(*id)))
                        },
                    )
            })
            .into_any_element()
    }

    fn style_menu(
        &self,
        id: &'static str,
        label: &str,
        icon: Option<IconName>,
        property: &'static str,
        choices: &'static [(&'static str, &'static str)],
    ) -> AnyElement {
        let focus = self.focus.clone();
        let current = self.state.marks.style().get(property).cloned();
        let editable = matches!(
            self.state.projection.leaves[self.state.projection.at(self.state.head).0].kind,
            NodeKind::Paragraph | NodeKind::Heading(_) | NodeKind::Cell
        );
        let button = if let Some(icon) = icon {
            icon_button(id, icon, label.to_owned())
                .w_9()
                .dropdown_caret(true)
        } else {
            Button::new(id)
                .focus_ring(false)
                .small()
                .ghost()
                .label(label.to_owned())
                .dropdown_caret(true)
        };
        let accessible = match property {
            "font-family" => "字体",
            "font-size" => "字号",
            _ => label,
        };
        button
            .accessibility_label(accessible.to_owned())
            .tooltip(accessible.to_owned())
            .disabled(self.is_composing() || !editable)
            .dropdown_menu(move |menu, _, _| {
                choices.iter().fold(
                    menu.action_context(focus.clone()),
                    |menu, (label, value)| {
                        let value_property =
                            anynote_core::protocol::text_style::StyleProperty::parse(
                                property, value,
                            );
                        menu.menu_with_check(
                            *label,
                            current == value_property,
                            Box::new(RunCommand::new(format!("style:{property}:{value}"))),
                        )
                    },
                )
            })
            .into_any_element()
    }

    pub(crate) fn render_toolbar(&self, cx: &mut Context<Self>) -> AnyElement {
        use anynote_core::protocol::text_style::StyleProperty;
        let focus = self.focus.clone();
        let mut toolbar = div()
            .id("document-toolbar")
            .test_support()
            .flex()
            .overflow_x_scroll()
            .min_w_0()
            .items_center()
            .gap_0()
            .px_2()
            .h_10()
            .py_1()
            .when(!self.embedded, |view| {
                view.border_b_1().border_color(cx.theme().border)
            });
        for (id, label, icon, steps) in [
            (
                "undo",
                "撤销",
                IconName::Undo2,
                self.state.editor.undo_steps(),
            ),
            (
                "redo",
                "重做",
                IconName::Redo2,
                self.state.editor.redo_steps(),
            ),
        ] {
            toolbar = toolbar.child(
                icon_button(id, icon, label)
                    .tooltip_with_action(label, &RunCommand::new(id), Some("AnyNoteDocument"))
                    .disabled(
                        self.is_composing() || (steps == 0 && self.state.pending_task.is_none()),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.run(&RunCommand::new(id), window, cx)
                    })),
            );
        }
        toolbar = toolbar
            .child(
                icon_button("clear-format", IconName::Eraser, "清除格式")
                    .disabled(self.is_composing())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.run(&RunCommand::new("clearFormat"), window, cx)
                    })),
            )
            .child(separator(cx));
        let font = match self.state.marks.style().get("font-family") {
            Some(StyleProperty::Font(font)) => match font.as_str() {
                "JetBrains Mono" => "等宽",
                "Noto Sans CJK SC" => "黑体",
                "Noto Serif CJK SC" => "宋体",
                _ => "Inter",
            },
            _ => "默认",
        };
        let size = match self.state.marks.style().get("font-size") {
            Some(StyleProperty::Size(size)) => size.to_string(),
            _ => format!("{:.0}", self.appearance.body_font_size * 0.75),
        };
        toolbar = toolbar
            .child(self.style_menu(
                "font-family",
                font,
                None,
                "font-family",
                &[
                    ("默认", "default"),
                    ("Inter", "Inter"),
                    ("等宽 · JetBrains Mono", "JetBrains Mono"),
                    ("黑体", "Noto Sans CJK SC"),
                    ("宋体", "Noto Serif CJK SC"),
                ],
            ))
            .child(self.block_style("block-style"))
            .child(self.style_menu(
                "font-size",
                &size,
                None,
                "font-size",
                &[
                    ("默认", "default"),
                    ("8", "8pt"),
                    ("10", "10pt"),
                    ("12", "12pt"),
                    ("14", "14pt"),
                    ("16", "16pt"),
                    ("18", "18pt"),
                    ("24", "24pt"),
                    ("32", "32pt"),
                    ("48", "48pt"),
                    ("72", "72pt"),
                ],
            ))
            .child(separator(cx));
        for &(id, label, icon) in FORMATTING.iter().filter(|(id, _, _)| *id != "link") {
            toolbar = toolbar.child(
                self.format_button(id, id, label, icon, rems(17. / 16.))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.run(&RunCommand::new(id), window, cx)
                    })),
            );
        }
        toolbar = toolbar
            .child(self.style_menu(
                "text-color",
                "文字颜色",
                Some(IconName::Baseline),
                "color",
                &[
                    ("默认", "default"),
                    ("红色", "#dc2626"),
                    ("橙色", "#ea580c"),
                    ("绿色", "#16a34a"),
                    ("蓝色", "#2563eb"),
                    ("紫色", "#9333ea"),
                    ("灰色", "#64748b"),
                ],
            ))
            .child(self.style_menu(
                "text-highlight",
                "文字高亮",
                Some(IconName::Highlighter),
                "background-color",
                &[
                    ("无", "default"),
                    ("黄色", "#fef08a"),
                    ("绿色", "#bbf7d0"),
                    ("蓝色", "#bfdbfe"),
                    ("紫色", "#e9d5ff"),
                    ("粉色", "#fbcfe8"),
                ],
            ))
            .child(separator(cx));
        let leaf = &self.state.projection.leaves[self.state.projection.at(self.state.head).0];
        let list_style = if leaf.task.is_some() || self.state.pending_task.is_some() {
            Some("task")
        } else {
            leaf.marker
                .as_deref()
                .map(|marker| if marker == "•" { "bullet" } else { "ordered" })
        };
        for &(id, label, icon) in COMMANDS
            .iter()
            .filter(|(id, _, _)| matches!(*id, "bullet" | "ordered" | "task"))
        {
            toolbar = toolbar.child(
                icon_button(id, icon, label)
                    .selected(list_style == Some(id))
                    .disabled(self.is_composing())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.run(&RunCommand::new(id), window, cx)
                    })),
            );
        }
        toolbar = toolbar
            .child(
                self.format_button("link", "link", "链接", IconName::Link, rems(17. / 16.))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.run(&RunCommand::new("link"), window, cx)
                    })),
            )
            .child(separator(cx))
            .child(self.style_menu(
                "line-spacing",
                "行距",
                Some(IconName::ArrowDownUp),
                "line-height",
                &[
                    ("默认", "default"),
                    ("1.0", "1.0"),
                    ("1.25", "1.25"),
                    ("1.5", "1.5"),
                    ("1.75", "1.75"),
                    ("2.0", "2.0"),
                    ("2.5", "2.5"),
                    ("3.0", "3.0"),
                ],
            ))
            .child(self.style_menu(
                "text-align",
                "段落对齐",
                Some(match self.state.marks.style().get("text-align") {
                    Some(StyleProperty::Align(align)) if align == "center" => {
                        IconName::TextAlignCenter
                    }
                    Some(StyleProperty::Align(align)) if align == "right" => IconName::TextAlignEnd,
                    _ => IconName::TextAlignStart,
                }),
                "text-align",
                &[
                    ("左对齐", "left"),
                    ("居中对齐", "center"),
                    ("右对齐", "right"),
                ],
            ));
        for (id, label, icon) in [
            ("outdent", "减少缩进", IconName::ListIndentDecrease),
            ("indent", "增加缩进", IconName::ListIndentIncrease),
        ] {
            let first_item = leaf.marker.is_some() && leaf.id.path.iter().rev().nth(1) == Some(&0);
            toolbar = toolbar.child(
                icon_button(id, icon, label)
                    .disabled(self.is_composing() || (id == "indent" && first_item))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.run(&RunCommand::new(id), window, cx)
                    })),
            );
        }
        toolbar = toolbar.child(separator(cx)).child(
            icon_button("find-text", IconName::Replace, "查找替换")
                .selected(self.show_search)
                .toggled(self.show_search)
                .on_click(cx.listener(|this, _, window, cx| this.toggle_search(window, cx))),
        );
        if leaf.kind == NodeKind::Cell {
            for (id, label, icon) in [
                ("row", "增加表格行", IconName::TableRowsSplit),
                ("column", "增加表格列", IconName::TableColumnsSplit),
                ("deleteRow", "删除表格行", IconName::Rows2),
                ("deleteColumn", "删除表格列", IconName::Columns2),
            ] {
                toolbar = toolbar.child(
                    icon_button(id, icon, label)
                        .disabled(self.is_composing())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.run(&RunCommand::new(id), window, cx)
                        })),
                );
            }
        }
        toolbar
            .child(
                icon_button("insert-content", IconName::Plus, "插入内容")
                    .disabled(self.is_composing())
                    .dropdown_menu(move |menu, _, _| {
                        COMMANDS.iter().fold(
                            menu.action_context(focus.clone()),
                            |menu, (id, label, icon)| {
                                menu.menu_with_icon(*label, *icon, Box::new(RunCommand::new(*id)))
                            },
                        )
                    }),
            )
            .into_any_element()
    }
}

fn separator(cx: &App) -> impl IntoElement {
    div()
        .h_4()
        .mx_1()
        .border_l_1()
        .border_color(cx.theme().border)
}
