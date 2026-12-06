use super::*;

impl DocumentEditor {
    pub(super) fn toggle_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.show_search {
            self.show_search = false;
            self.focus.focus(window, cx);
            cx.notify();
        } else {
            self.open_find_replace(window, cx);
        }
    }

    pub(crate) fn open_find_replace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.board.is_some() {
            return;
        }
        if !self.show_search {
            self.show_search = true;
            let range = self.state.range();
            if !range.is_empty() && !self.state.projection.text[range.clone()].contains('\n') {
                let query = self.state.projection.text[range].to_owned();
                self.search
                    .update(cx, |state, cx| state.set_value(query, window, cx));
            }
        }
        self.search.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    fn replace_found(&mut self, all: bool, window: &mut Window, cx: &mut Context<Self>) {
        let query = self.search.read(cx).value().to_string();
        let replacement = self.replacement.read(cx).value().to_string();
        if query.is_empty() || self.is_composing() {
            return;
        }
        if !all
            && self.state.projection.text[self.state.range()] != query
            && !self.find_text(&query, window, cx)
        {
            return;
        }
        let result = self.state.replace_matches(&query, &replacement, all);
        let success = result.is_ok();
        self.changed(result.map(|_| ()), window, cx);
        self.selection_from_search = success;
        if success && !all && self.state.projection.text.contains(&query) {
            self.find_text(&query, window, cx);
        }
    }

    pub(super) fn find_match(
        &mut self,
        previous: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_composing() {
            return;
        }
        if self.search.read(cx).value().is_empty() {
            if !self.show_search {
                self.toggle_search(window, cx);
            } else {
                self.search.update(cx, |input, cx| input.focus(window, cx));
            }
        } else if previous {
            self.find_previous(window, cx);
        } else {
            let query = self.search.read(cx).value().to_string();
            self.find_text(&query, window, cx);
        }
    }

    fn find_previous(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = self.search.read(cx).value().to_string();
        if query.is_empty() || self.is_composing() {
            return;
        }
        let text = &self.state.projection.text;
        let at = text[..self.state.range().start]
            .rfind(&query)
            .or_else(|| text.rfind(&query));
        if let Some(at) = at {
            let result = self.state.select(at, at + query.len());
            self.changed(result, window, cx);
            self.slash = None;
            self.selection_from_search = true;
        } else {
            self.error = Some(anynote_core::tr!("document_editor.no_matches_found").into());
            cx.notify();
        }
    }

    pub(crate) fn is_search_visible(&self) -> bool {
        self.show_search
    }

    pub(crate) fn render_find_replace(&self, cx: &mut Context<Self>) -> AnyElement {
        let query = self.search.read(cx).value();
        let matches = if query.is_empty() {
            0
        } else {
            self.state.projection.text.matches(query.as_str()).count()
        };
        let disabled = self.is_composing() || matches == 0;
        div()
            .id("find-replace")
            .key_context("AnyNoteDocument")
            .on_action(cx.listener(Self::run))
            .test_support()
            .flex()
            .flex_col()
            .w_full()
            .flex_shrink_0()
            .gap_2()
            .p_3()
            .border_1()
            .border_color(cx.theme().border)
            .rounded(cx.theme().radius_lg)
            .bg(cx.theme().background)
            .shadow_sm()
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    this.toggle_search(window, cx);
                    cx.stop_propagation();
                } else if event.keystroke.key == "enter" {
                    if this
                        .replacement
                        .read(cx)
                        .focus_handle(cx)
                        .is_focused(window)
                    {
                        this.replace_found(false, window, cx);
                    } else if event.keystroke.modifiers.shift {
                        this.find_previous(window, cx);
                    } else {
                        let query = this.search.read(cx).value().to_string();
                        this.find_text(&query, window, cx);
                    }
                    cx.stop_propagation();
                }
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&self.search)
                                .id("find-query")
                                .small()
                                .aria_label(anynote_core::tr!("document_editor.find_in_note")),
                        ),
                    )
                    .child(
                        icon_button(
                            "find-previous",
                            IconName::ChevronUp,
                            anynote_core::tr!("document_editor.previous_match"),
                        )
                        .tooltip_with_action(
                            anynote_core::tr!("document_editor.previous_match"),
                            &RunCommand::new("findPrevious"),
                            Some("AnyNoteDocument"),
                        )
                        .disabled(disabled)
                        .on_click(
                            cx.listener(|this, _, window, cx| this.find_previous(window, cx)),
                        ),
                    )
                    .child(
                        icon_button(
                            "find-next",
                            IconName::ChevronDown,
                            anynote_core::tr!("document_editor.next_match"),
                        )
                        .tooltip_with_action(
                            anynote_core::tr!("document_editor.next_match"),
                            &RunCommand::new("findNext"),
                            Some("AnyNoteDocument"),
                        )
                        .disabled(disabled)
                        .on_click(cx.listener(|this, _, window, cx| {
                            let query = this.search.read(cx).value().to_string();
                            this.find_text(&query, window, cx);
                        })),
                    )
                    .child(
                        icon_button(
                            "close-find",
                            IconName::Close,
                            anynote_core::tr!("document_editor.close_find_and_replace"),
                        )
                        .on_click(
                            cx.listener(|this, _, window, cx| this.toggle_search(window, cx)),
                        ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&self.replacement)
                                .id("replace-value")
                                .small()
                                .aria_label(anynote_core::tr!("document_editor.replace_with")),
                        ),
                    )
                    .child(
                        icon_button(
                            "replace-next",
                            IconName::Replace,
                            anynote_core::tr!("document_editor.replace"),
                        )
                        .disabled(disabled)
                        .on_click(
                            cx.listener(|this, _, window, cx| {
                                this.replace_found(false, window, cx)
                            }),
                        ),
                    )
                    .child(
                        icon_button(
                            "replace-all",
                            IconName::ReplaceAll,
                            anynote_core::tr!("document_editor.replace_all"),
                        )
                        .disabled(disabled)
                        .on_click(
                            cx.listener(|this, _, window, cx| this.replace_found(true, window, cx)),
                        ),
                    ),
            )
            .when(!query.is_empty(), |card| {
                card.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(anynote_core::tr!(
                            "document_editor.matches",
                            matches = matches
                        )),
                )
            })
            .into_any_element()
    }
}
