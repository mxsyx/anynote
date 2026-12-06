use super::*;
use anynote_editor::{
    builtin::{BuiltinBlock, Presentation},
    model::BlockId,
};
use gpui_kit::component::FocusableExt;
use gpui_kit::component::{
    collapsible::Collapsible,
    form::{Field, Form},
    input::{Textarea, TextareaState},
};
use uuid::Uuid;

impl DocumentEditor {
    pub(super) fn run_builtin(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let kind = match name {
            "callout" => Some("core.callout"),
            "details" => Some("core.details"),
            _ => None,
        };
        if let Some(kind) = kind {
            let source =
                anynote_editor::builtin::insert(kind, &Uuid::new_v4().to_string()).unwrap();
            let result = if self.is_composing() {
                Err(anynote_core::tr!("document_editor.finish_the_current_input_first").into())
            } else {
                let range = if let Some(start) = self.slash_start.take() {
                    self.state.projection.source_at(start)
                        ..self.state.projection.source_at(self.state.head)
                } else {
                    let leaf =
                        &self.state.projection.leaves[self.state.projection.at(self.state.head).0];
                    let end = leaf
                        .id
                        .block
                        .and_then(|id| self.state.editor.document().block(id))
                        .map_or(leaf.span.end, |b| b.span().end);
                    end..end
                };
                self.slash = None;
                self.state.source_edit(range, &format!("\n\n{source}\n"))
            };
            self.changed(result, window, cx);
            return true;
        }
        false
    }
    pub(super) fn render_builtin(
        &mut self,
        leaf: usize,
        key: u64,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let id = self.state.projection.leaves[leaf].id.block?;
        let Some(block) = BuiltinBlock::read(self.state.editor.document(), id) else {
            let card = self.capture_cards.get(&id)?;
            return Some(
                div()
                    .border_1()
                    .border_color(cx.theme().border)
                    .p_3()
                    .child(render_capture(card))
                    .into_any_element(),
            );
        };
        if block.presentation() == Presentation::Callout
            && let Some(title) = block.fields().iter().find(|field| field.key() == "title")
            && let Some(body) = block.fields().iter().find(|field| field.key() == "body")
        {
            let (background, border, foreground) = theme::callout_colors(cx);
            return Some(
                div()
                    .flex()
                    .items_start()
                    .gap_3()
                    .p_3()
                    .rounded(cx.theme().radius_lg)
                    .border_1()
                    .border_color(border)
                    .bg(background)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .w_10()
                            .h_12()
                            .flex_shrink_0()
                            .rounded(cx.theme().radius)
                            .bg(border.opacity(0.35))
                            .text_color(foreground)
                            .child(Icon::new(IconName::Lightbulb)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(foreground)
                                    .child(title.value().to_owned()),
                            )
                            .child(div().line_height(rems(1.75)).child(body.value().to_owned())),
                    )
                    .child(
                        icon_button(
                            ("edit-fields", key),
                            IconName::SquarePen,
                            anynote_core::tr!("document_editor.edit_field"),
                        )
                        .on_click(
                            cx.listener(move |this, _, window, cx| {
                                this.edit_builtin(id, window, cx)
                            }),
                        ),
                    )
                    .into_any_element(),
            );
        }
        let mut fields = div().flex().flex_col().gap_2();
        for field in block.fields() {
            fields = fields.child(
                div()
                    .child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child(field.label()),
                    )
                    .child(div().child(field.value().to_owned())),
            );
        }
        let open = self.expanded_blocks.contains(&id);
        let content = if block.presentation() == Presentation::Details {
            Collapsible::new()
                .open(open)
                .child(
                    icon_button(
                        ("toggle-details", key),
                        if open {
                            IconName::ChevronUp
                        } else {
                            IconName::ChevronDown
                        },
                        if open {
                            anynote_core::tr!("document_editor.collapse_block")
                        } else {
                            anynote_core::tr!("document_editor.expand_block")
                        },
                    )
                    .selected(open)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.expanded_blocks.remove(&id) {
                            this.expanded_blocks.insert(id);
                        }
                        this.layout.reset(this.state.projection.rows.len());
                        cx.notify();
                    })),
                )
                .content(fields)
                .into_any_element()
        } else {
            fields.into_any_element()
        };
        Some(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .p_3()
                .border_1()
                .border_color(cx.theme().border)
                .child(block.title())
                .child(content)
                .child(
                    icon_button(
                        ("edit-fields", key),
                        IconName::SquarePen,
                        anynote_core::tr!("document_editor.edit_field"),
                    )
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.edit_builtin(id, window, cx)),
                    ),
                )
                .into_any_element(),
        )
    }
    fn edit_builtin(&mut self, id: BlockId, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_composing() {
            return;
        }
        let Some(block) = BuiltinBlock::read(self.state.editor.document(), id) else {
            return;
        };
        let generation = self.state.editor.document().generation();
        let fields: Vec<_> = block
            .fields()
            .iter()
            .map(|f| {
                let input = cx.new(|cx| {
                    let mut input = TextareaState::new(window, cx);
                    input.set_value(f.value(), window, cx);
                    input
                });
                (f.key(), f.label(), input)
            })
            .collect();
        let owner = cx.weak_entity();
        let feedback = Rc::new(RefCell::new(None::<String>));
        window.open_dialog(cx, move |dialog, _, _| {
            let fields = fields.clone();
            let owner = owner.clone();
            let feedback = feedback.clone();
            let mut form = Form::new().gap_3();
            for (_, label, input) in &fields {
                form = form.child(
                    Field::new()
                        .label(*label)
                        .child(Textarea::new(input).h(rems(5.)).aria_label(*label)),
                );
            }
            let mut dialog = dialog
                .title(anynote_core::tr!("document_editor.edit", block.title()))
                .child(form);
            if let Some(error) = feedback.borrow().clone() {
                dialog = dialog.child(div().child(error));
            }
            dialog
                .footer(
                    DialogFooter::new()
                        .child(DialogClose::new().trigger(|b| {
                            b.focus_ring(false).label(anynote_core::tr!("shell.cancel"))
                        }))
                        .child(
                            DialogAction::new().child(
                                Button::new("apply-fields")
                                    .focus_ring(false)
                                    .primary()
                                    .label(anynote_core::tr!("shell.apply")),
                            ),
                        ),
                )
                .on_ok(move |_, window, cx| {
                    let values: Vec<_> = fields
                        .iter()
                        .map(|(key, _, input)| (*key, input.read(cx).value().to_string()))
                        .collect();
                    owner
                        .update(cx, |this, cx| {
                            let result = anynote_editor::builtin::edit_fields(
                                this.state.editor.document(),
                                id,
                                generation,
                                &values,
                                this.state.millis(),
                            )
                            .map_err(state::error)
                            .and_then(|tx| this.state.apply(tx));
                            let ok = result.is_ok();
                            *feedback.borrow_mut() = result.as_ref().err().map(|_| {
                                anynote_core::tr!(
                                    "document_editor.field_not_applied_check_the_length_up_to_2"
                                )
                                .into()
                            });
                            cx.refresh_windows();
                            this.changed(result, window, cx);
                            ok
                        })
                        .unwrap_or(true)
                })
        });
    }
    pub(super) fn export_block(
        &mut self,
        id: BlockId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(block) = self.state.editor.document().block(id) else {
            return;
        };
        let bytes = self.source()[block.span()].as_bytes().to_vec();
        let prompt = cx.prompt_for_new_path(std::path::Path::new("."), Some("block.md"));
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(path))) = prompt.await {
                let result = cx
                    .background_spawn(async move { std::fs::write(path, bytes) })
                    .await;
                let _ = this.update_in(cx, |this, _, cx| {
                    this.error = Some(
                        if result.is_ok() {
                            anynote_core::tr!("document_editor.source_exported")
                        } else {
                            anynote_core::tr!("document_editor.could_not_export_source_try_again")
                        }
                        .into(),
                    );
                    cx.notify();
                });
            }
        })
        .detach();
    }
}

fn render_capture(node: &anynote_editor::capture_card::CardNode) -> AnyElement {
    render_capture_at(node, 16.)
}
fn render_capture_at(
    node: &anynote_editor::capture_card::CardNode,
    inherited_font: f32,
) -> AnyElement {
    use anynote_editor::capture_card::{CardLength as L, CardStyle as S};
    let absolute = |v: L, font: f32| match v {
        L::Pixels(n) => n,
        L::Rem(n) => n * 16.,
        L::Em(n) => n * font,
        L::Fraction(n) => n * font,
        L::Auto => 0.,
    };
    let font = node
        .styles()
        .iter()
        .rev()
        .find_map(|s| match s {
            S::Lengths("font-size", v) => Some(absolute(v[0], inherited_font)),
            _ => None,
        })
        .unwrap_or(inherited_font);
    let length = |v: L| -> Length {
        match v {
            L::Auto => Length::Auto,
            L::Fraction(n) => relative(n).into(),
            _ => px(absolute(v, font)).into(),
        }
    };
    let definite = |v: L| -> DefiniteLength {
        match v {
            L::Fraction(n) => relative(n),
            _ => px(absolute(v, font)).into(),
        }
    };
    let mut content = div()
        .flex()
        .min_w_0()
        .gap_1()
        .when(!node.is_row(), |d| d.flex_col())
        .when(node.is_row(), |d| d.flex_wrap())
        .when(node.is_centered(), |d| d.items_center().text_center())
        .when(
            matches!(
                node.tag(),
                "strong" | "b" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6"
            ),
            |d| d.font_weight(FontWeight::BOLD),
        )
        .when(matches!(node.tag(), "em" | "i"), |d| d.italic())
        .when(node.tag() == "li", |d| d.pl_3())
        .when(node.tag() == "br", |d| d.h_2());
    for style in node.styles() {
        content = match style {
            S::Color("color", c) => content.text_color(rgba(*c)),
            S::Color("background", c) => content.bg(rgba(*c)),
            S::Color("border-color", c) => content.border_color(rgba(*c)),
            S::Border(n, c) => content.border(px(*n)).border_color(rgba(*c)),
            S::Weight(n) => content.font_weight(FontWeight(*n)),
            S::LineHeight(n) => content.line_height(relative(*n)),
            S::Lengths(property, v) => {
                let edges = [
                    v[0],
                    *v.get(1).unwrap_or(&v[0]),
                    *v.get(2).unwrap_or(&v[0]),
                    *v.get(3).or(v.get(1)).unwrap_or(&v[0]),
                ];
                match *property {
                    "font-size" => content.text_size(px(font)),
                    "width" => content.w(length(v[0])),
                    "min-width" => content.min_w(length(v[0])),
                    "max-width" => content.max_w(length(v[0])),
                    "padding" => content
                        .pt(definite(edges[0]))
                        .pr(definite(edges[1]))
                        .pb(definite(edges[2]))
                        .pl(definite(edges[3])),
                    "margin" => content
                        .mt(length(edges[0]))
                        .mr(length(edges[1]))
                        .mb(length(edges[2]))
                        .ml(length(edges[3])),
                    "gap" => content
                        .gap_y(definite(v[0]))
                        .gap_x(definite(*v.get(1).unwrap_or(&v[0]))),
                    "border-radius" => content
                        .rounded_tl(px(absolute(edges[0], font)))
                        .rounded_tr(px(absolute(edges[1], font)))
                        .rounded_br(px(absolute(edges[2], font)))
                        .rounded_bl(px(absolute(edges[3], font))),
                    _ => content,
                }
            }
            S::Keyword(key, value) => match (*key, value.as_str()) {
                ("flex-wrap", "wrap") => content.flex_wrap(),
                ("flex-wrap", "nowrap") => content.flex_nowrap(),
                ("align-items", "center") => content.items_center(),
                ("align-items", "flex-start") => content.items_start(),
                ("align-items", "flex-end") => content.items_end(),
                ("align-items", "stretch") => content.items_stretch(),
                ("justify-content", "center") => content.justify_center(),
                ("justify-content", "flex-start") => content.justify_start(),
                ("justify-content", "flex-end") => content.justify_end(),
                ("justify-content", "space-between") => content.justify_between(),
                ("text-align", "left") => content.text_left(),
                ("text-align", "center") => content.text_center(),
                ("text-align", "right") => content.text_right(),
                _ => content,
            },
            _ => content,
        };
    }
    if !node.text().is_empty() {
        content = content.child(node.text().to_owned());
    }
    for child in node.children() {
        content = content.child(render_capture_at(child, font));
    }
    content.into_any_element()
}

#[cfg(all(test, feature = "ui-tests"))]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    use gpui_kit::test::{TestEventExt, TestQueryExt, TestWindowExt};
    fn open(cx: &mut TestAppContext, source: String) -> (AnyWindowHandle, Entity<DocumentEditor>) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            install_actions(cx);
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                        Default::default(),
                        size(px(1000.), px(900.)),
                    ))),
                    ..Default::default()
                },
                cx,
                |window, cx| cx.new(|cx| DocumentEditor::new(source, window, cx)),
            )
            .unwrap()
        })
    }
    #[gpui_kit::test]
    fn builtin_fields_use_native_dialog_and_shared_undo(cx: &mut TestAppContext) {
        let original = anynote_editor::builtin::insert("core.callout", "test-card").unwrap();
        let (window, editor) = open(cx, original.clone());
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let view = editor.read(cx);
            let ix = view
                .state
                .projection
                .leaves
                .iter()
                .position(|l| l.kind == NodeKind::Atom)
                .unwrap();
            let key = view.keys[ix];
            window.click(("edit-fields", key), cx);
            let point = window
                .find_by_label(anynote_core::tr!("document_editor.title"))
                .bounds()
                .center();
            window.pointer_down(point, MouseButton::Left, cx);
            window.pointer_up(point, MouseButton::Left, cx);
            window.press(
                if cfg!(target_os = "macos") {
                    "cmd-a"
                } else {
                    "ctrl-a"
                },
                cx,
            );
            window.input("Native 📚 field", cx);
            window.click("apply-fields", cx);
            assert!(editor.read(cx).source().contains("Native 📚 field"));
            assert_eq!(editor.read(cx).undo_steps(), 1);
            editor.update(cx, |this, cx| {
                this.run(&RunCommand::new("undo"), window, cx)
            });
            assert_eq!(editor.read(cx).source(), original);
        })
        .unwrap();
    }
    #[gpui_kit::test]
    fn details_toggle_and_unknown_copy_do_not_mutate_source(cx: &mut TestAppContext) {
        let original = anynote_editor::builtin::insert("core.details", "test-details").unwrap();
        let (window, editor) = open(cx, original.clone());
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let view = editor.read(cx);
            let ix = view
                .state
                .projection
                .leaves
                .iter()
                .position(|l| l.kind == NodeKind::Atom)
                .unwrap();
            let key = view.keys[ix];
            window.click(("toggle-details", key), cx);
            assert_eq!(editor.read(cx).expanded_blocks.len(), 1);
            window.click(("copy-source-block", key), cx);
            assert_eq!(cx.read_from_clipboard().unwrap().text().unwrap(), original);
            assert_eq!(editor.read(cx).source(), original);
            assert_eq!(editor.read(cx).undo_steps(), 0);
            window.click(("toggle-details", key), cx);
            assert!(editor.read(cx).expanded_blocks.is_empty());
        })
        .unwrap();
    }
}
