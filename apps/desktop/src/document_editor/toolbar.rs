use super::*;
use anynote_editor::inline::Mark;
use gpui_kit::component::{FocusableExt, separator::Separator, toolbar::Toolbar};

pub(super) fn commands() -> [(&'static str, &'static str, IconName); 22] {
    [
        (
            "inlineMath",
            anynote_core::tr!("document_editor.math.inline"),
            IconName::Sigma,
        ),
        (
            "math",
            anynote_core::tr!("document_editor.math.block"),
            IconName::SquareSigma,
        ),
        (
            "callout",
            anynote_core::tr!("document_editor.callout"),
            IconName::MessageSquare,
        ),
        (
            "details",
            anynote_core::tr!("document_editor.collapsible_block"),
            IconName::PanelTopOpen,
        ),
        (
            "paragraph",
            anynote_core::tr!("document_editor.body"),
            IconName::Pilcrow,
        ),
        (
            "h1",
            anynote_core::tr!("document_editor.heading_1"),
            IconName::Heading1,
        ),
        (
            "h2",
            anynote_core::tr!("document_editor.heading_2"),
            IconName::Heading2,
        ),
        (
            "h3",
            anynote_core::tr!("document_editor.heading_3"),
            IconName::Heading3,
        ),
        (
            "h4",
            anynote_core::tr!("document_editor.heading_4"),
            IconName::Heading4,
        ),
        (
            "h5",
            anynote_core::tr!("document_editor.heading_5"),
            IconName::Heading5,
        ),
        (
            "h6",
            anynote_core::tr!("document_editor.heading_6"),
            IconName::Heading6,
        ),
        (
            "bullet",
            anynote_core::tr!("document_editor.bulleted_list"),
            IconName::List,
        ),
        (
            "ordered",
            anynote_core::tr!("document_editor.numbered_list"),
            IconName::ListOrdered,
        ),
        (
            "task",
            anynote_core::tr!("document_editor.task_list"),
            IconName::ListTodo,
        ),
        (
            "quote",
            anynote_core::tr!("document_editor.quote"),
            IconName::Quote,
        ),
        (
            "code",
            anynote_core::tr!("document_editor.code_block"),
            IconName::SquareCode,
        ),
        (
            "table",
            anynote_core::tr!("document_editor.table"),
            IconName::Table,
        ),
        (
            "rule",
            anynote_core::tr!("document_editor.divider"),
            IconName::Minus,
        ),
        (
            "break",
            anynote_core::tr!("document_editor.line_break"),
            IconName::TextWrap,
        ),
        (
            "image",
            anynote_core::tr!("document_editor.image"),
            IconName::Image,
        ),
        (
            "board",
            anynote_core::tr!("document_editor.whiteboard"),
            IconName::Presentation,
        ),
        (
            "video",
            anynote_core::tr!("document_editor.video"),
            IconName::Video,
        ),
    ]
}

pub(super) fn formatting() -> [(&'static str, &'static str, IconName); 6] {
    [
        (
            "bold",
            anynote_core::tr!("document_editor.bold"),
            IconName::Bold,
        ),
        (
            "italic",
            anynote_core::tr!("document_editor.italic"),
            IconName::Italic,
        ),
        (
            "underline",
            anynote_core::tr!("document_editor.underline"),
            IconName::Underline,
        ),
        (
            "strike",
            anynote_core::tr!("document_editor.strikethrough"),
            IconName::Strikethrough,
        ),
        (
            "inlineCode",
            anynote_core::tr!("document_editor.inline_code"),
            IconName::Code,
        ),
        (
            "link",
            anynote_core::tr!("document_editor.link"),
            IconName::Link,
        ),
    ]
}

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
            NodeKind::Heading(1) => anynote_core::tr!("document_editor.heading_1"),
            NodeKind::Heading(2) => anynote_core::tr!("document_editor.heading_2"),
            NodeKind::Heading(3) => anynote_core::tr!("document_editor.heading_3"),
            NodeKind::Heading(4) => anynote_core::tr!("document_editor.heading_4"),
            NodeKind::Heading(5) => anynote_core::tr!("document_editor.heading_5"),
            NodeKind::Heading(6) => anynote_core::tr!("document_editor.heading_6"),
            NodeKind::Heading(_) => anynote_core::tr!("document_editor.title"),
            NodeKind::Code { .. } => anynote_core::tr!("document_editor.code_block"),
            _ => anynote_core::tr!("document_editor.body"),
        };
        let focus = self.focus.clone();
        Button::new(id)
            .focus_ring(false)
            .small()
            .ghost()
            .label(label)
            .dropdown_caret(true)
            .accessibility_label(anynote_core::tr!("document_editor.paragraph_style"))
            .disabled(self.is_composing())
            .dropdown_menu(move |menu, _, _| {
                commands()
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
        choices: &[(&'static str, &'static str)],
    ) -> AnyElement {
        let focus = self.focus.clone();
        let current = self.state.marks.style().get(property).cloned();
        let choices = choices.to_vec();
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
            "font-family" => anynote_core::tr!("document_editor.font"),
            "font-size" => anynote_core::tr!("document_editor.font_size"),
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
        let mut toolbar = Toolbar::new("document-toolbar")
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
                anynote_core::tr!("document_editor.undo"),
                IconName::Undo2,
                self.state.editor.undo_steps(),
            ),
            (
                "redo",
                anynote_core::tr!("document_editor.redo"),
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
                icon_button(
                    "clear-format",
                    IconName::Eraser,
                    anynote_core::tr!("document_editor.clear_formatting"),
                )
                .disabled(self.is_composing())
                .on_click(cx.listener(|this, _, window, cx| {
                    this.run(&RunCommand::new("clearFormat"), window, cx)
                })),
            )
            .content(separator());
        let font = match self.state.marks.style().get("font-family") {
            Some(StyleProperty::Font(font)) => font.as_str(),
            _ => anynote_core::tr!("document_editor.default"),
        };
        let size = match self.state.marks.style().get("font-size") {
            Some(StyleProperty::Size(size)) => size.to_string(),
            _ => format!("{:.0}", self.appearance.body_font_size * 0.75),
        };
        toolbar = toolbar
            .content(self.style_menu(
                "font-family",
                font,
                None,
                "font-family",
                &[
                    (anynote_core::tr!("document_editor.default"), "default"),
                    ("Inter", "Inter"),
                    ("JetBrains Mono", "JetBrains Mono"),
                    ("Noto Sans CJK SC", "Noto Sans CJK SC"),
                    ("Noto Serif CJK SC", "Noto Serif CJK SC"),
                ],
            ))
            .content(self.block_style("block-style"))
            .content(self.style_menu(
                "font-size",
                &size,
                None,
                "font-size",
                &[
                    (anynote_core::tr!("document_editor.default"), "default"),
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
            .content(separator());
        for &(id, label, icon) in formatting().iter().filter(|(id, _, _)| *id != "link") {
            toolbar = toolbar.child(
                self.format_button(id, id, label, icon, rems(17. / 16.))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.run(&RunCommand::new(id), window, cx)
                    })),
            );
        }
        toolbar = toolbar
            .content(self.style_menu(
                "text-color",
                anynote_core::tr!("document_editor.text_color"),
                Some(IconName::Baseline),
                "color",
                &[
                    (anynote_core::tr!("document_editor.default"), "default"),
                    (anynote_core::tr!("document_editor.red"), "#dc2626"),
                    (anynote_core::tr!("document_editor.orange"), "#ea580c"),
                    (anynote_core::tr!("document_editor.green"), "#16a34a"),
                    (anynote_core::tr!("document_editor.blue"), "#2563eb"),
                    (anynote_core::tr!("document_editor.purple"), "#9333ea"),
                    (anynote_core::tr!("document_editor.gray"), "#64748b"),
                ],
            ))
            .content(self.style_menu(
                "text-highlight",
                anynote_core::tr!("document_editor.highlight"),
                Some(IconName::Highlighter),
                "background-color",
                &[
                    (anynote_core::tr!("document_editor.none"), "default"),
                    (anynote_core::tr!("document_editor.yellow"), "#fef08a"),
                    (anynote_core::tr!("document_editor.green"), "#bbf7d0"),
                    (anynote_core::tr!("document_editor.blue"), "#bfdbfe"),
                    (anynote_core::tr!("document_editor.purple"), "#e9d5ff"),
                    (anynote_core::tr!("document_editor.pink"), "#fbcfe8"),
                ],
            ))
            .content(separator());
        let leaf = &self.state.projection.leaves[self.state.projection.at(self.state.head).0];
        let list_style = if leaf.task.is_some() || self.state.pending_task.is_some() {
            Some("task")
        } else {
            leaf.marker
                .as_deref()
                .map(|marker| if marker == "•" { "bullet" } else { "ordered" })
        };
        for &(id, label, icon) in commands()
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
            .content(self.link_popover("link", rems(17. / 16.), cx))
            .content(separator())
            .content(self.style_menu(
                "line-spacing",
                anynote_core::tr!("document_editor.line_spacing"),
                Some(IconName::ArrowDownUp),
                "line-height",
                &[
                    (anynote_core::tr!("document_editor.default"), "default"),
                    ("1.0", "1.0"),
                    ("1.25", "1.25"),
                    ("1.5", "1.5"),
                    ("1.75", "1.75"),
                    ("2.0", "2.0"),
                    ("2.5", "2.5"),
                    ("3.0", "3.0"),
                ],
            ))
            .content(self.style_menu(
                "text-align",
                anynote_core::tr!("document_editor.paragraph_alignment"),
                Some(match self.state.marks.style().get("text-align") {
                    Some(StyleProperty::Align(align)) if align == "center" => {
                        IconName::TextAlignCenter
                    }
                    Some(StyleProperty::Align(align)) if align == "right" => IconName::TextAlignEnd,
                    _ => IconName::TextAlignStart,
                }),
                "text-align",
                &[
                    (anynote_core::tr!("document_editor.align_left"), "left"),
                    (anynote_core::tr!("document_editor.align_center"), "center"),
                    (anynote_core::tr!("document_editor.align_right"), "right"),
                ],
            ));
        for (id, label, icon) in [
            (
                "outdent",
                anynote_core::tr!("document_editor.decrease_indent"),
                IconName::ListIndentDecrease,
            ),
            (
                "indent",
                anynote_core::tr!("document_editor.increase_indent"),
                IconName::ListIndentIncrease,
            ),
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
        toolbar = toolbar.content(separator()).child(
            icon_button(
                "find-text",
                IconName::Replace,
                anynote_core::tr!("document_editor.find_and_replace"),
            )
            .selected(self.show_search)
            .toggled(self.show_search)
            .on_click(cx.listener(|this, _, window, cx| this.toggle_search(window, cx))),
        );
        if leaf.kind == NodeKind::Cell {
            for (id, label, icon) in [
                (
                    "row",
                    anynote_core::tr!("document_editor.add_table_row"),
                    IconName::TableRowsSplit,
                ),
                (
                    "column",
                    anynote_core::tr!("document_editor.add_table_column"),
                    IconName::TableColumnsSplit,
                ),
                (
                    "deleteRow",
                    anynote_core::tr!("document_editor.delete_table_row"),
                    IconName::Rows2,
                ),
                (
                    "deleteColumn",
                    anynote_core::tr!("document_editor.delete_table_column"),
                    IconName::Columns2,
                ),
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
        div()
            .id("document-toolbar-scroll")
            .test_support()
            .flex()
            .min_w_0()
            .overflow_x_scroll()
            .child(
                toolbar.content(
                    icon_button(
                        "insert-content",
                        IconName::Plus,
                        anynote_core::tr!("document_editor.insert_content"),
                    )
                    .disabled(self.is_composing())
                    .dropdown_menu(move |menu, _, _| {
                        commands().iter().fold(
                            menu.action_context(focus.clone()),
                            |menu, (id, label, icon)| {
                                menu.menu_with_icon(*label, *icon, Box::new(RunCommand::new(*id)))
                            },
                        )
                    }),
                ),
            )
            .into_any_element()
    }
}

fn separator() -> impl IntoElement {
    Separator::vertical().h_4().mx_1()
}
