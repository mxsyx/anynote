use super::*;
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    IndexPath,
    list::{List, ListDelegate, ListItem, ListState},
    tooltip::Tooltip,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum OutlineTarget {
    Start,
    Heading(u64),
}

#[derive(PartialEq, Eq)]
struct OutlineEntry {
    target: OutlineTarget,
    depth: u8,
    title: String,
}

pub(super) struct Outline {
    owner: WeakEntity<Workspace>,
    document: Option<DocumentId>,
    editor: Option<EntityId>,
    entries: Vec<OutlineEntry>,
    active: OutlineTarget,
    selected: Option<OutlineTarget>,
    composing: bool,
}

impl Outline {
    pub(super) fn new(owner: WeakEntity<Workspace>) -> Self {
        Self {
            owner,
            document: None,
            editor: None,
            entries: Vec::new(),
            active: OutlineTarget::Start,
            selected: None,
            composing: false,
        }
    }
}

impl ListDelegate for Outline {
    type Item = ListItem;

    fn items_count(&self, _: usize, _: &App) -> usize {
        self.entries.len()
    }

    fn render_item(
        &mut self,
        ix: IndexPath,
        _: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> Option<ListItem> {
        let entry = self.entries.get(ix.row)?;
        let active = entry.target == self.active;
        let title = entry.title.clone();
        let (id, label) = match entry.target {
            OutlineTarget::Start => (
                ElementId::from("workspace-outline-title"),
                anynote_core::tr!("workspace.go_to_document_start").to_owned(),
            ),
            OutlineTarget::Heading(key) => (
                ElementId::from(("outline-heading", key)),
                anynote_core::tr!("workspace.go_to_heading", title = entry.title),
            ),
        };
        Some(
            ListItem::new(id)
                .accessibility_label(label)
                .disabled(self.composing || self.editor.is_none())
                .h_7()
                .px_2()
                .rounded(cx.theme().radius)
                .tooltip(move |window, cx| Tooltip::new(title.clone()).build(window, cx))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .w_full()
                        .min_w_0()
                        .pl(rems(f32::from(entry.depth) * 0.75))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_xs()
                                .truncate()
                                .font_weight(if active || entry.target == OutlineTarget::Start {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(if active {
                                    cx.theme().primary
                                } else {
                                    cx.theme().muted_foreground
                                })
                                .child(entry.title.clone()),
                        )
                        .child(div().w_2().flex_shrink_0().when(active, |view| {
                            view.child(div().size_1p5().rounded_full().bg(cx.theme().primary))
                        })),
                ),
        )
    }

    fn set_selected_index(
        &mut self,
        ix: Option<IndexPath>,
        _: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) {
        self.selected = ix.and_then(|ix| self.entries.get(ix.row).map(|entry| entry.target));
        cx.notify();
    }

    fn confirm(&mut self, _: bool, window: &mut Window, cx: &mut Context<ListState<Self>>) {
        if self.composing {
            return;
        }
        let Some(target) = self.selected else { return };
        let owner = self.owner.clone();
        let editor_id = self.editor;
        window.defer(cx, move |window, cx| {
            let Some(owner) = owner.upgrade() else { return };
            let Some(editor) = owner.read(cx).editor.clone() else {
                return;
            };
            if Some(editor.entity_id()) != editor_id {
                return;
            }
            editor.update(cx, |editor, cx| match target {
                OutlineTarget::Start => editor.focus_start(window, cx),
                OutlineTarget::Heading(key) => editor.focus_heading(key, window, cx),
            });
        });
    }
}

impl Workspace {
    pub(super) fn sync_outline(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let document = self.snapshot.as_ref().map(|snapshot| snapshot.id().clone());
        let editor_id = self.editor.as_ref().map(Entity::entity_id);
        let editor = self.editor.as_ref().map(|editor| editor.read(cx));
        let active = editor
            .and_then(|editor| editor.active_heading())
            .map_or(OutlineTarget::Start, OutlineTarget::Heading);
        let composing = editor.is_some_and(|editor| editor.is_composing());
        let mut entries = Vec::new();
        if let Some(snapshot) = &self.snapshot {
            entries.push(OutlineEntry {
                target: OutlineTarget::Start,
                depth: 0,
                title: snapshot.content().title().to_owned(),
            });
            if let Some(editor) = editor {
                let base = editor
                    .headings()
                    .map(|(_, level, _)| level)
                    .min()
                    .unwrap_or(1);
                entries.extend(editor.headings().map(|(key, level, title)| OutlineEntry {
                    target: OutlineTarget::Heading(key),
                    depth: level.saturating_sub(base) + 1,
                    title: title.to_owned(),
                }));
            }
        }
        let focused = self.outline_focus.is_focused(window);
        self.outline.update(cx, |list, cx| {
            let outline = list.delegate_mut();
            let same_document = outline.document == document && outline.editor == editor_id;
            let selected = if same_document && focused {
                outline
                    .selected
                    .filter(|target| entries.iter().any(|entry| entry.target == *target))
            } else {
                None
            }
            .unwrap_or(active);
            let ix = entries
                .iter()
                .position(|entry| entry.target == selected)
                .map(IndexPath::new);
            if same_document
                && outline.entries == entries
                && outline.active == active
                && outline.composing == composing
                && outline.selected == ix.map(|_| selected)
            {
                return;
            }
            outline.document = document;
            outline.editor = editor_id;
            outline.entries = entries;
            outline.active = active;
            outline.composing = composing;
            list.set_selectable(!composing && editor_id.is_some(), cx);
            list.set_selected_index(ix, window, cx);
            if let Some(ix) = ix {
                list.scroll_to_item(ix, ScrollStrategy::Nearest, window, cx);
            }
            cx.notify();
        });
    }

    pub(super) fn document_inspector(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(snapshot) = &self.snapshot else {
            return div().into_any_element();
        };
        let editor = self.editor.as_ref().map(|editor| editor.read(cx));
        let body = editor.map_or(snapshot.content().body(), |editor| editor.text());
        let characters = body.chars().filter(|c| !c.is_whitespace()).count();
        let rows = self.outline.read(cx).delegate().entries.len();
        div()
            .id("workspace-inspector")
            .track_focus(&self.outline_region_focus)
            .test_support()
            .flex()
            .flex_col()
            .w_full()
            .min_h_0()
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
                            .size(rems(15. / 16.))
                            .text_color(cx.theme().primary),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(anynote_core::tr!("workspace.outline_and_context")),
                    ),
            )
            .child(
                div()
                    .id("workspace-outline")
                    .test_support()
                    .when(editor.is_some_and(|editor| editor.is_composing()), |view| {
                        view.capture_any_mouse_down(|_, window, _| window.prevent_default())
                    })
                    .h(rems(rows as f32 * 1.75 + 0.75))
                    .flex_shrink_1()
                    .min_h_0()
                    .child(List::new(&self.outline).small().px_3().pb_3()),
            )
            .child(
                div()
                    .id("workspace-document-statistics")
                    .test_support()
                    .flex()
                    .items_center()
                    .flex_shrink_0()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .text_xs()
                    .child(
                        div()
                            .flex_1()
                            .text_color(cx.theme().muted_foreground)
                            .child(anynote_core::tr!("workspace.word_count")),
                    )
                    .child(characters.to_string()),
            )
            .into_any_element()
    }
}
