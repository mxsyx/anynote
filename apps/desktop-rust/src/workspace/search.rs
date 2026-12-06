use super::*;
use gpui_kit::component::FocusableExt;
use gpui_kit::{
    assets::IconName,
    base::TestSupportExt as _,
    component::{
        Icon, IndexPath,
        list::{List, ListDelegate, ListItem, ListState},
    },
};

pub(super) struct SearchResults {
    owner: WeakEntity<Workspace>,
    selected: Option<IndexPath>,
}

impl SearchResults {
    pub(super) fn new(owner: WeakEntity<Workspace>) -> Self {
        Self {
            owner,
            selected: None,
        }
    }
}

impl ListDelegate for SearchResults {
    type Item = ListItem;

    fn items_count(&self, _: usize, cx: &App) -> usize {
        self.owner
            .upgrade()
            .map_or(0, |owner| owner.read(cx).hits.len())
    }

    fn render_item(
        &mut self,
        ix: IndexPath,
        _: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> Option<ListItem> {
        let owner = self.owner.upgrade()?;
        let owner = owner.read(cx);
        let hit = owner.hits.get(ix.row)?;
        let query = owner.query.read(cx).value();
        let recent = query.trim().is_empty();
        let selected = self.selected == Some(ix);
        Some(
            ListItem::new(SharedString::from(format!(
                "hit-{}-{}",
                hit.entry.id.notebook(),
                hit.entry.id.note()
            )))
            .accessibility_label(format!("{} / {}", hit.notebook, hit.entry.title))
            .aria_selected(selected)
            .disabled(owner.busy)
            .h(if recent { rems(3.) } else { rems(4.) })
            .px_3()
            .rounded(cx.theme().radius)
            .child(
                div()
                    .flex()
                    .items_center()
                    .w_full()
                    .gap_3()
                    .child(
                        div()
                            .size_8()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(cx.theme().radius)
                            .bg(cx.theme().muted)
                            .text_color(if selected {
                                cx.theme().accent_foreground
                            } else {
                                cx.theme().muted_foreground
                            })
                            .child(
                                Icon::new(match hit.entry.kind.as_str() {
                                    "pdf" => IconName::FileType,
                                    "image" => IconName::Image,
                                    _ => IconName::FileText,
                                })
                                .size_5(),
                            ),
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
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(highlight(&hit.entry.title, &query, cx)),
                                    )
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .max_w_32()
                                            .truncate()
                                            .text_xs()
                                            .text_color(cx.theme().muted_foreground)
                                            .child(hit.notebook.clone()),
                                    ),
                            )
                            .when(!hit.snippet.is_empty(), |view| {
                                view.child(
                                    div()
                                        .text_sm()
                                        .text_color(cx.theme().muted_foreground)
                                        .truncate()
                                        .child(highlight(
                                            &hit.snippet.replace('\n', " "),
                                            &query,
                                            cx,
                                        )),
                                )
                            }),
                    )
                    .when(!recent, |view| {
                        view.child(
                            div()
                                .flex_shrink_0()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(super::render::age(hit.entry.updated)),
                        )
                    })
                    .child(
                        div()
                            .w_4()
                            .flex_shrink_0()
                            .text_color(cx.theme().accent_foreground)
                            .when(selected, |view| view.child("↵")),
                    ),
            ),
        )
    }

    fn set_selected_index(
        &mut self,
        ix: Option<IndexPath>,
        _: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) {
        self.selected = ix;
        cx.notify();
    }

    fn confirm(&mut self, _: bool, window: &mut Window, cx: &mut Context<ListState<Self>>) {
        let Some(ix) = self.selected else { return };
        let owner = self.owner.clone();
        window.defer(cx, move |window, cx| {
            let _ = owner.update(cx, |owner, cx| owner.open_search_result(ix.row, window, cx));
        });
    }

    fn cancel(&mut self, window: &mut Window, cx: &mut Context<ListState<Self>>) {
        let owner = self.owner.clone();
        window.defer(cx, move |window, cx| {
            let _ = owner.update(cx, |owner, cx| owner.dismiss_search(window, cx));
        });
    }

    fn render_empty(
        &mut self,
        _: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> impl IntoElement {
        let message = self
            .owner
            .upgrade()
            .map(|owner| {
                let owner = owner.read(cx);
                if owner.search_token.is_some() {
                    "正在搜索…"
                } else if !owner.search_message.is_empty() {
                    ""
                } else if owner.query.read(cx).value().trim().is_empty() {
                    "暂无最近阅读"
                } else {
                    "没有找到匹配的笔记"
                }
            })
            .unwrap_or_default();
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child(message)
    }
}

impl Workspace {
    pub(super) fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.show_search {
            self.query.update(cx, |query, cx| query.focus(window, cx));
            return;
        }
        self.show_search = true;
        let owner = cx.weak_entity();
        let closed = owner.clone();
        window.open_dialog(cx, move |dialog, window, cx| {
            let owner = owner.clone();
            let closed = closed.clone();
            dialog
                .centered()
                .w((window.rem_size() * 58.)
                    .min(window.viewport_size().width - window.rem_size() * 4.))
                .p_0()
                .close_button(false)
                .rounded(cx.theme().radius_lg * 2.)
                .on_close(move |_, window, cx| {
                    let _ = closed.update(cx, |this, cx| {
                        this.show_search = false;
                        this.cancel_search(window, cx);
                        cx.notify();
                    });
                })
                .content(move |content, window, cx| {
                    let panel = owner
                        .update(cx, |this, cx| this.search_panel(window, cx))
                        .ok();
                    content.p_0().min_h_0().children(panel)
                })
        });
        self.query.update(cx, |query, cx| query.focus(window, cx));
        self.search(window, cx);
    }

    fn dismiss_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_search = false;
        self.cancel_search(window, cx);
        window.close_dialog(cx);
        cx.notify();
    }

    fn select_search_result(
        &mut self,
        position: isize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.hits.is_empty() {
            return;
        }
        let row = position.rem_euclid(self.hits.len() as isize) as usize;
        self.search_results.update(cx, |list, cx| {
            list.set_selected_index(Some(IndexPath::new(row)), window, cx);
            list.scroll_to_selected_item(window, cx);
            cx.notify();
        });
    }

    fn step_search_result(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        let row = self
            .search_results
            .read(cx)
            .selected_index()
            .map_or(0, |ix| ix.row);
        self.select_search_result(row as isize + step, window, cx);
    }

    fn open_search_result(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || !self.show_search {
            return;
        }
        let Some(hit) = self.hits.get(row) else {
            return;
        };
        let id = hit.entry.id.clone();
        let anchor = hit.anchor.clone();
        self.cancel_search(window, cx);
        self.show_search = false;
        window.close_dialog(cx);
        self.open_note(id, anchor, window, cx);
    }

    fn search_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let recent = self.query.read(cx).value().trim().is_empty();
        let count = if recent {
            "最近阅读".to_owned()
        } else if self.search_token.is_some() {
            "正在搜索…".to_owned()
        } else {
            format!("{} 个结果", self.hits.len())
        };
        let height =
            (window.rem_size() * 40.).min(window.viewport_size().height - window.rem_size() * 4.);
        div()
            .id("workspace-search-panel")
            .key_context("NoteSearch")
            .flex()
            .flex_col()
            .w_full()
            .h(height)
            .min_h_0()
            .on_action(cx.listener(|this, _: &SearchPrevious, window, cx| {
                this.step_search_result(-1, window, cx)
            }))
            .on_action(cx.listener(|this, _: &SearchNext, window, cx| {
                this.step_search_result(1, window, cx)
            }))
            .on_action(cx.listener(|this, _: &SearchFirst, window, cx| {
                this.select_search_result(0, window, cx)
            }))
            .on_action(cx.listener(|this, _: &SearchLast, window, cx| {
                this.select_search_result(-1, window, cx)
            }))
            .on_action(cx.listener(|this, _: &OpenSearchResult, window, cx| {
                if let Some(ix) = this.search_results.read(cx).selected_index() {
                    this.open_search_result(ix.row, window, cx);
                }
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .h_16()
                    .flex_shrink_0()
                    .px_5()
                    .gap_3()
                    .child(
                        Icon::new(IconName::Search)
                            .size_5()
                            .text_color(cx.theme().muted_foreground),
                    )
                    .child(
                        Input::new(&self.query)
                            .focus_ring(false)
                            .id("workspace-query")
                            .aria_label("搜索笔记")
                            .appearance(false)
                            .large()
                            .flex_1()
                            .min_w_0(),
                    )
                    .child(
                        Button::new("search-clear")
                            .focus_ring(false)
                            .ghost()
                            .small()
                            .icon(IconName::X)
                            .accessibility_label("清除搜索")
                            .disabled(self.query.read(cx).value().is_empty())
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.query.update(cx, |input, cx| {
                                    input.set_value("", window, cx);
                                    input.focus(window, cx);
                                });
                                this.search(window, cx);
                            })),
                    )
                    .child(
                        Button::new("search-close")
                            .focus_ring(false)
                            .ghost()
                            .small()
                            .label("esc")
                            .accessibility_label("关闭搜索")
                            .on_click(
                                cx.listener(|this, _, window, cx| this.dismiss_search(window, cx)),
                            ),
                    ),
            )
            .when(!recent, |view| {
                view.child(
                    div()
                        .flex()
                        .gap_1()
                        .px_5()
                        .py_2()
                        .flex_shrink_0()
                        .bg(cx.theme().muted)
                        .border_y_1()
                        .border_color(cx.theme().border)
                        .children(
                            [
                                ("all", "全部", None, None),
                                ("markdown", "笔记", Some("markdown"), None),
                                ("pdf", "PDF", Some("pdf"), None),
                                (
                                    "board",
                                    "白板",
                                    Some("board"),
                                    Some("白板保存在笔记内，暂不支持单独筛选"),
                                ),
                                ("web", "网页", Some("web"), Some("暂不支持网页类型筛选")),
                            ]
                            .into_iter()
                            .map(|(id, label, kind, unavailable)| {
                                Button::new(SharedString::from(format!("search-filter-{id}")))
                                    .focus_ring(false)
                                    .ghost()
                                    .small()
                                    .flex_1()
                                    .label(label)
                                    .disabled(unavailable.is_some())
                                    .selected(self.search_kind.as_deref() == kind)
                                    .when_some(unavailable, |button, reason| button.tooltip(reason))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.search_kind = kind.map(str::to_owned);
                                        this.query.update(cx, |input, cx| input.focus(window, cx));
                                        this.search(window, cx);
                                    }))
                            }),
                        ),
                )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_5()
                    .py_2()
                    .flex_shrink_0()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(
                        div()
                            .id("search-result-count")
                            .test_support()
                            .role(Role::Status)
                            .aria_label(count.clone())
                            .child(count),
                    )
                    .when(self.search_cursor.is_some(), |view| {
                        view.child(
                            Button::new("search-next")
                                .focus_ring(false)
                                .ghost()
                                .xsmall()
                                .label("下一页")
                                .disabled(self.search_token.is_some())
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.search_page(window, cx)),
                                ),
                        )
                    }),
            )
            .when(!self.search_message.is_empty(), |view| {
                view.child(
                    div()
                        .px_5()
                        .pb_2()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(self.search_message.clone())
                        .child(
                            Button::new("search-retry")
                                .focus_ring(false)
                                .ghost()
                                .small()
                                .label("重新搜索")
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.search(window, cx)),
                                ),
                        ),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .child(List::new(&self.search_results).p_2()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .px_5()
                    .py_2()
                    .flex_shrink_0()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .bg(cx.theme().muted)
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("↑ ↓  选择")
                    .child("↵  打开")
                    .child(div().flex_1())
                    .child("esc 关闭"),
            )
            .into_any_element()
    }
}

fn highlight(text: &str, query: &str, cx: &App) -> StyledText {
    let ranges = match_ranges(text, query.trim());
    StyledText::new(text.to_owned()).with_highlights(ranges.into_iter().map(|range| {
        (
            range,
            HighlightStyle {
                background_color: Some(cx.theme().accent),
                color: Some(cx.theme().accent_foreground),
                ..Default::default()
            },
        )
    }))
}

fn match_ranges(text: &str, query: &str) -> Vec<std::ops::Range<usize>> {
    if query.is_empty() {
        return Vec::new();
    }
    // ASCII folding preserves UTF-8 offsets used by the text renderer.
    text.to_ascii_lowercase()
        .match_indices(&query.to_ascii_lowercase())
        .map(|(start, matched)| start..start + matched.len())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::match_ranges;

    #[test]
    fn highlights_keep_utf8_offsets_for_repeated_and_ascii_matches() {
        let text = "春日旅行 / TRIP / 旅行";
        let ranges = match_ranges(text, "旅行");
        assert_eq!(ranges.len(), 2);
        assert!(ranges.iter().all(|range| &text[range.clone()] == "旅行"));
        let range = match_ranges(text, "trip").pop().unwrap();
        assert_eq!(&text[range], "TRIP");
        assert!(match_ranges(text, "").is_empty());
    }
}
