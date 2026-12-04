//! Continuous and source editing share one document session, history and save
//! controller; projection and native input never own a second body.
use gpui_kit::component::FocusableExt;
mod accessibility;
mod boards;
mod builtin;
mod element;
mod images;
mod input;
mod outline;
mod projection;
mod saving;
mod session;
mod state;
mod toolbar;
mod videos;
pub use saving::{FlushState, flush_all, flush_for_navigation, open_document};
#[cfg(all(test, feature = "ui-tests"))]
mod lifecycle_tests;
pub(crate) use saving::{cancel_quit, has_notebook_window};
mod source_mode;
#[cfg(test)]
mod tests;
mod theme;
pub(crate) use theme::canvas as canvas_color;

use anynote_editor::structure::NodeKind;
use gpui_kit::{
    assets::IconName,
    base::text::editor_host::{
        BlockNode, CodeBlock, FlowPosition, InlineNode, LinkMark, Paragraph, TextMark,
    },
    component::{
        ActiveTheme, Disableable, Icon, Selectable, Sizable, WindowExt,
        button::{Button, ButtonVariants},
        checkbox::Checkbox,
        dialog::{DialogAction, DialogClose, DialogFooter},
        input::{
            self as kit_input, Editor as SourceEditor, EditorState, Input, InputEditsEvent,
            InputState,
        },
        menu::{AppMenuBar, DropdownMenu, PopupMenu},
    },
    prelude::FluentBuilder,
    *,
};
use projection::LeafId;
use state::{DocumentSession, Result};
use std::{cell::RefCell, collections::HashMap, rc::Rc};
use toolbar::{COMMANDS, FORMATTING, icon_button};

#[derive(Clone, PartialEq, serde::Deserialize, Action)]
#[action(no_json)]
pub struct RunCommand {
    name: String,
}
impl RunCommand {
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into() }
    }
}

pub fn insert_menu() -> Menu {
    Menu::new("插入").items(
        COMMANDS
            .iter()
            .copied()
            .chain(FORMATTING.iter().copied())
            .map(|(id, label, _)| MenuItem::action(label, RunCommand::new(id))),
    )
}

pub fn install_actions(cx: &mut App) {
    crate::board::install_actions(cx);
    for (mac, other, command) in [
        ("cmd-s", "ctrl-s", "save"),
        ("cmd-b", "ctrl-b", "bold"),
        ("cmd-i", "ctrl-i", "italic"),
        ("cmd-z", "ctrl-z", "undo"),
        ("cmd-shift-z", "ctrl-shift-z", "redo"),
    ] {
        cx.bind_keys([KeyBinding::new(
            if cfg!(target_os = "macos") {
                mac
            } else {
                other
            },
            RunCommand::new(command),
            Some("AnyNoteDocument"),
        )]);
    }
}

/// Continuous and source views share one document, history and save controller.
pub struct DocumentEditor {
    embedded: bool,
    appearance: anynote_core::workspace::Preferences,
    word_count: usize,
    state: DocumentSession,
    focus: FocusHandle,
    layout: ListState,
    table_scroll: HashMap<(anynote_editor::model::BlockId, Vec<usize>), ScrollHandle>,
    code_scroll: HashMap<u64, ScrollHandle>,
    reveal_selection: bool,
    geometry: Rc<RefCell<element::GeometryFrame>>,
    accessible_positions: Rc<RefCell<accessibility::TextMap>>,
    keys: Vec<u64>,
    identities: HashMap<LeafId, u64>,
    next_key: u64,
    view_revision: u64,
    projected_generation: u64,
    composition_rows: Option<std::ops::Range<usize>>,
    last_rem: Pixels,
    last_scale: f32,
    overlay_anchor: Point<Pixels>,
    dragging_selection: bool,
    drag_position: Option<Point<Pixels>>,
    slash: Option<Entity<PopupMenu>>,
    slash_first: Option<String>,
    slash_start: Option<usize>,
    source: Option<Entity<EditorState>>,
    source_subscription: Option<Subscription>,
    search: Entity<InputState>,
    menu: Option<Entity<AppMenuBar>>,
    show_search: bool,
    error: Option<String>,
    save_task: Option<Task<()>>,
    debounce_task: Option<Task<()>>,
    saving: bool,
    flush_requested: bool,
    closing: bool,
    switching: Option<anynote_core::document_session::DocumentSnapshot>,
    lifecycle: Vec<Subscription>,
    source_blur: Option<Subscription>,
    rich_scroll: Option<(ListOffset, u64)>,
    source_scroll: Option<(Point<Pixels>, u64)>,
    images: images::Images,
    pdf: Option<Entity<crate::pdf::PdfView>>,
    board: Option<Entity<crate::board::BoardSession>>,
    videos: videos::Videos,
    board_pending: Option<anynote_editor::model::BlockId>,
    board_subscription: Option<Subscription>,
    builtin_pending: Option<anynote_core::builtin::ReadingCommand>,
    builtin_request: Option<(anynote_core::builtin::ReadingRequest, u64, uuid::Uuid)>,
    builtin_running: bool,
    builtin_task: Option<Task<()>>,
    preferences_task: Option<Task<()>>,
    expanded_blocks: std::collections::HashSet<anynote_editor::model::BlockId>,
    capture_cards: HashMap<anynote_editor::model::BlockId, anynote_editor::capture_card::CardNode>,
}
impl DocumentEditor {
    pub fn new(source: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with_host(source, false, window, cx)
    }
    fn with_host(
        source: String,
        embedded: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let state = DocumentSession::new(source);
        let layout = ListState::new(
            state.projection.rows.len(),
            ListAlignment::Top,
            window.rem_size() * 4.,
        );
        let focus = cx.focus_handle().tab_stop(true);
        focus.focus(window, cx);
        let word_count = state
            .projection
            .text
            .chars()
            .filter(|c| !c.is_whitespace())
            .count();
        let mut this = Self {
            embedded,
            appearance: Default::default(),
            word_count,
            state,
            focus,
            layout,
            table_scroll: HashMap::new(),
            code_scroll: HashMap::new(),
            reveal_selection: false,
            geometry: Default::default(),
            accessible_positions: Default::default(),
            keys: vec![],
            identities: HashMap::new(),
            next_key: 1,
            view_revision: 0,
            projected_generation: 0,
            composition_rows: None,
            last_rem: window.rem_size(),
            last_scale: window.scale_factor(),
            overlay_anchor: point(px(0.), px(0.)),
            dragging_selection: false,
            drag_position: None,
            slash: None,
            slash_first: None,
            slash_start: None,
            source: None,
            source_subscription: None,
            search: cx.new(|cx| InputState::new(window, cx).placeholder("查找正文")),
            menu: (!embedded && !cfg!(target_os = "macos")).then(|| AppMenuBar::new(cx)),
            show_search: false,
            error: None,
            save_task: None,
            debounce_task: None,
            saving: false,
            flush_requested: false,
            closing: false,
            switching: None,
            lifecycle: vec![],
            source_blur: None,
            rich_scroll: None,
            source_scroll: None,
            images: Default::default(),
            pdf: None,
            board: None,
            videos: Default::default(),
            board_pending: None,
            board_subscription: None,
            builtin_pending: None,
            builtin_request: None,
            builtin_running: false,
            builtin_task: None,
            preferences_task: None,
            expanded_blocks: Default::default(),
            capture_cards: Default::default(),
        };
        this.rekey();
        this.install_lifecycle(window, cx);
        this
    }
    pub(crate) fn apply_preferences(
        &mut self,
        preferences: &anynote_core::workspace::Preferences,
        cx: &mut Context<Self>,
    ) {
        let typography_changed = self.appearance.body_font_size != preferences.body_font_size
            || self.appearance.body_font != preferences.body_font
            || self.appearance.ui_font != preferences.ui_font
            || self.appearance.wide_body != preferences.wide_body;
        self.appearance = preferences.clone();
        if typography_changed {
            self.view_revision += 1;
            self.layout.remeasure();
            self.geometry.borrow_mut().leaves.clear();
            self.accessible_positions.borrow_mut().clear();
        }
        cx.notify();
    }
    fn body_width(&self) -> Rems {
        rems(if self.appearance.wide_body { 64. } else { 47.5 })
    }
    fn body_font(&self, cx: &App) -> SharedString {
        if self.appearance.body_font.is_empty() {
            cx.theme().font_family.clone()
        } else {
            self.appearance.body_font.clone().into()
        }
    }
    pub fn source(&self) -> &str {
        self.state.editor.document().source()
    }
    pub fn text(&self) -> &str {
        &self.state.projection.text
    }
    pub fn is_composing(&self) -> bool {
        self.state.composition.is_some()
    }
    pub fn undo_steps(&self) -> usize {
        self.state.editor.undo_steps()
    }
    pub fn selection(&self) -> std::ops::Range<usize> {
        self.state.range()
    }

    fn rekey(&mut self) {
        self.capture_cards = self
            .state
            .editor
            .document()
            .blocks()
            .iter()
            .filter_map(|block| {
                anynote_editor::capture_card::parse(&self.source()[block.span()])
                    .map(|card| (block.id(), card))
            })
            .collect();
        let mut identities = HashMap::new();
        self.keys = self
            .state
            .projection
            .leaves
            .iter()
            .map(|leaf| {
                let key = *self.identities.get(&leaf.id).unwrap_or_else(|| {
                    let key = self.next_key;
                    self.next_key += 1;
                    identities.entry(leaf.id.clone()).or_insert(key)
                });
                identities.insert(leaf.id.clone(), key);
                key
            })
            .collect();
        self.identities = identities;
        let code_keys: std::collections::HashSet<_> = self
            .state
            .projection
            .leaves
            .iter()
            .enumerate()
            .filter(|(_, leaf)| matches!(leaf.kind, NodeKind::Code { .. }))
            .map(|(ix, _)| self.keys[ix])
            .collect();
        self.code_scroll.retain(|key, _| code_keys.contains(key));
        for key in code_keys {
            self.code_scroll.entry(key).or_default();
        }
        self.table_scroll.retain(|(block, path), _| {
            self.state.projection.rows.iter().any(|row| {
                row.table
                    .as_ref()
                    .is_some_and(|(id, p, ..)| id == block && p == path)
            })
        });
    }
    fn changed(&mut self, result: Result<()>, window: &mut Window, cx: &mut Context<Self>) {
        self.error = result.err();
        self.view_revision += 1;
        self.accessible_positions.borrow_mut().clear();
        self.reveal_selection = !self.dragging_selection;
        let generation = self.state.editor.document().generation();
        let composition_rows = self.state.composition.as_ref().map(|c| {
            self.state.projection.row_for(c.leaf)..self.state.projection.row_for(c.last_leaf) + 1
        });
        let previous_rows = std::mem::replace(&mut self.composition_rows, composition_rows.clone());
        if generation != self.projected_generation {
            self.word_count = self.text().chars().filter(|c| !c.is_whitespace()).count();
            self.stop_video(cx);
        }
        if generation != self.projected_generation
            || self.keys.len() != self.state.projection.leaves.len()
        {
            let scroll = self.layout.logical_scroll_top();
            self.rekey();
            self.layout.reset(self.state.projection.rows.len());
            self.layout.scroll_to(scroll);
            self.projected_generation = generation;
        } else if let Some(rows) = composition_rows.or(previous_rows) {
            self.layout.remeasure_items(rows);
        }
        let (leaf, _) = self.state.display_at(self.state.display_head());
        let row = self.state.projection.row_for(leaf);
        if self.dragging_selection {
            // Edge dragging owns scrolling until release; revealing the active
            // row here would undo the next autoscroll step.
        } else if self.geometry.borrow().leaves.contains_key(&self.keys[leaf]) {
            self.layout.scroll_to_reveal_item(row);
        } else {
            // Unmeasured rows have no reliable pixel height yet. Jump by model
            // index, then use the next prepaint's geometry for precise placement.
            self.layout.scroll_to(ListOffset {
                item_ix: row,
                offset_in_item: px(0.),
            });
        }
        self.geometry.borrow_mut().leaves.clear();
        self.update_slash(window, cx);
        self.schedule_save(window, cx);
        window.notify_text_input_changed(&self.focus);
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }
    fn update_slash(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.slash = None;
        self.slash_first = None;
        self.slash_start = None;
        if self.is_composing() || !self.state.range().is_empty() || self.source.is_some() {
            return;
        }
        let (ix, at) = self.state.projection.at(self.state.head);
        let leaf = &self.state.projection.leaves[ix];
        if leaf.kind != NodeKind::Paragraph {
            return;
        }
        let prefix = &leaf.text[..at];
        let Some(slash) = prefix.rfind('/') else {
            return;
        };
        if slash > 0 && !prefix[..slash].ends_with(char::is_whitespace) {
            return;
        }
        let query = &prefix[slash + 1..];
        if query.chars().any(char::is_whitespace) {
            return;
        }
        let matching = COMMANDS
            .iter()
            .filter(|(id, label, _)| id.contains(query) || label.contains(query))
            .copied()
            .collect::<Vec<_>>();
        self.slash_first = matching.first().map(|(name, _, _)| (*name).into());
        self.slash_start = Some(leaf.logical.start + slash);
        let focus = self.focus.clone();
        self.slash = Some(PopupMenu::build(window, cx, move |menu, window, _| {
            matching.iter().copied().fold(
                menu.action_context(focus.clone())
                    .min_w(window.rem_size() * 18.)
                    .label("插入内容 · Esc 关闭"),
                |menu, (id, label, icon)| {
                    let hint = match id {
                        "h1" => ("大节章节标题", "#"),
                        "h2" => ("子章节标题", "##"),
                        "h3" => ("三级章节标题", "###"),
                        "task" => ("交互式勾选框", "[]"),
                        "code" => ("语法高亮代码片段", "```"),
                        "quote" => ("引用段落", ">"),
                        "bullet" => ("无序条目", "-"),
                        "ordered" => ("编号条目", "1."),
                        _ => ("", ""),
                    };
                    menu.menu_element(Box::new(RunCommand::new(id)), move |_, cx| {
                        div()
                            .flex()
                            .items_center()
                            .w_full()
                            .gap_3()
                            .py_1()
                            .child(Icon::new(icon).small().text_color(cx.theme().primary))
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .text_xs()
                                    .child(label)
                                    .when(!hint.0.is_empty(), |view| {
                                        view.child(
                                            div()
                                                .text_color(cx.theme().muted_foreground)
                                                .child(hint.0),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(hint.1),
                            )
                    })
                },
            )
        }));
    }

    fn source_composing(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.source.as_ref().is_some_and(|source| {
            source.update(cx, |source, cx| {
                source.marked_text_range(window, cx).is_some()
            })
        })
    }
    fn run(&mut self, action: &RunCommand, window: &mut Window, cx: &mut Context<Self>) {
        if self.board.is_some() {
            return;
        }
        self.stop_video(cx);
        if action.name == "video" {
            self.insert_video(window, cx);
            return;
        }
        if action.name == "board" {
            self.insert_board(window, cx);
            return;
        }
        if self.run_builtin(&action.name, window, cx) {
            return;
        }
        if action.name == "save" {
            self.retry_save(window, cx);
            return;
        }
        if action.name == "image" {
            self.choose_images(window, cx);
            return;
        }
        if self.source.is_some() && !matches!(action.name.as_str(), "undo" | "redo") {
            self.source_format(&action.name, window, cx);
            return;
        }
        if self.source_composing(window, cx) {
            self.error = Some("请先完成当前输入".into());
            cx.notify();
            return;
        }
        if let Some(start) = self.slash_start.take() {
            let end = self.state.head;
            let result = self
                .state
                .select(start, end)
                .and_then(|_| self.state.replace(""));
            if result.is_err() {
                self.changed(result, window, cx);
                return;
            }
        }
        self.slash = None;
        if action.name == "link" {
            self.edit_link(window, cx);
            return;
        }
        let result = self.state.command(&action.name);
        self.changed(result, window, cx);
        self.sync_source(window, cx);
        if self.source.is_none() {
            self.focus.focus(window, cx);
        }
    }
    fn edit_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_composing() || self.state.range().is_empty() {
            self.error = Some("请先选择链接文字".into());
            cx.notify();
            return;
        }
        let url = self
            .state
            .marks
            .link()
            .map_or("https://", |link| link.url())
            .to_owned();
        let input = cx.new(|cx| {
            let mut input = InputState::new(window, cx);
            input.set_value(url, window, cx);
            input
        });
        let owner = cx.weak_entity();
        window.open_dialog(cx, move |dialog, _, _| {
            let input = input.clone();
            let owner = owner.clone();
            dialog
                .title("编辑链接")
                .child(Input::new(&input).focus_ring(false).aria_label("链接地址"))
                .footer(
                    DialogFooter::new()
                        .child(DialogClose::new().trigger(|b| b.focus_ring(false).label("取消")))
                        .child(
                            DialogAction::new().child(
                                Button::new("apply-link")
                                    .focus_ring(false)
                                    .primary()
                                    .label("应用"),
                            ),
                        ),
                )
                .on_ok(move |_, window, cx| {
                    let url = input.read(cx).value().to_string();
                    owner
                        .update(cx, |this, cx| {
                            let result = if url.is_empty() {
                                Ok(None)
                            } else {
                                anynote_editor::inline::Link::new(url, None)
                                    .map(Some)
                                    .map_err(state::error)
                            }
                            .and_then(|link| {
                                this.state
                                    .format(anynote_editor::inline::Format::Link(link))
                            });
                            let done = result.is_ok();
                            this.changed(result, window, cx);
                            done
                        })
                        .unwrap_or(true)
                })
        });
    }
    pub fn find_text(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if query.is_empty() || self.is_composing() {
            return false;
        }
        let text = &self.state.projection.text;
        let next = text[self.state.range().end..]
            .find(query)
            .map(|at| at + self.state.range().end)
            .or_else(|| text.find(query));
        let Some(at) = next else {
            self.error = Some("未找到匹配内容".into());
            cx.notify();
            return false;
        };
        let result = self.state.select(at, at + query.len());
        self.changed(result, window, cx);
        self.slash = None;
        self.focus.focus(window, cx);
        true
    }
    fn copy(&mut self, cut: bool, window: &mut Window, cx: &mut Context<Self>) {
        let range = self.state.range();
        if range.is_empty() || self.is_composing() {
            return;
        }
        let text = self.state.projection.text[range].to_owned();
        let item = if let Some(markdown) = self.state.selected_markdown() {
            ClipboardItem::new_string_with_json_metadata(
                text,
                serde_json::json!({"anynote.markdown":markdown}),
            )
        } else {
            ClipboardItem::new_string(text)
        };
        cx.write_to_clipboard(item);
        if cut {
            let result = self.state.replace("");
            self.changed(result, window, cx);
        }
    }
    fn paste_item(&mut self, item: ClipboardItem, window: &mut Window, cx: &mut Context<Self>) {
        if self.paste_images(&item, window, cx) {
            return;
        }
        let markdown = item
            .metadata()
            .and_then(|m| serde_json::from_str::<serde_json::Value>(m).ok())
            .and_then(|v| {
                v.get("anynote.markdown")
                    .and_then(|s| s.as_str())
                    .map(str::to_owned)
            });
        let text = markdown.as_ref().cloned().or_else(|| item.text());
        if let Some(text) = text {
            let result = self.state.paste(&text, markdown.is_some());
            self.changed(result, window, cx);
        }
    }
    fn render_leaf(&self, ix: usize, window: &mut Window, cx: &mut App) -> AnyElement {
        let leaf = &self.state.projection.leaves[ix];
        let mut paragraph = Paragraph::default();
        let composing = self.state.composing_leaf(ix);
        let completed = leaf.task.as_ref().is_some_and(|(_, checked)| *checked);
        let base_mark = TextMark {
            strikethrough: completed,
            ..Default::default()
        };
        if composing {
            let text = self.state.display_leaf_text(ix).into_owned();
            let len = text.len();
            paragraph.push(InlineNode::new(text).marks(vec![(0..len, base_mark)]));
        } else if leaf.runs.is_empty() {
            paragraph.push(
                InlineNode::new(leaf.text.clone()).marks(vec![(0..leaf.text.len(), base_mark)]),
            );
        } else {
            for run in &leaf.runs {
                let marks = run.marks();
                let mut mark = base_mark.clone();
                if marks.has(anynote_editor::inline::Mark::Strong) {
                    mark = mark.bold();
                }
                if marks.has(anynote_editor::inline::Mark::Emphasis) {
                    mark = mark.italic();
                }
                if marks.has(anynote_editor::inline::Mark::Strike) {
                    mark = mark.strikethrough();
                }
                if marks.has(anynote_editor::inline::Mark::Code) {
                    mark = mark.code();
                }
                if let Some(link) = marks.link() {
                    mark = mark.link(LinkMark {
                        url: link.url().to_owned().into(),
                        identifier: None,
                        title: link.title().map(|t| t.to_owned().into()),
                    });
                }
                paragraph.push(
                    InlineNode::new(run.text().to_owned()).marks(vec![(0..run.text().len(), mark)]),
                );
            }
        }
        let paragraph = paragraph.with_leaf_key(self.keys[ix]);
        let block = match &leaf.kind {
            NodeKind::Heading(level) => BlockNode::Heading {
                level: *level,
                children: paragraph,
                span: None,
            },
            NodeKind::Code { language } if !composing => BlockNode::CodeBlock(
                CodeBlock::from_code(leaf.text.clone(), language.clone())
                    .with_leaf_key(self.keys[ix]),
            ),
            _ => BlockNode::Paragraph(paragraph),
        };
        let render_context = theme::text_context(cx);
        let foreground = if completed {
            cx.theme().muted_foreground
        } else if matches!(leaf.kind, NodeKind::Heading(_)) {
            cx.theme().foreground
        } else {
            render_context.style().foreground()
        };
        let style = render_context.style().clone().with_foreground(foreground);
        let render_context = render_context
            .with_style(style)
            .with_body_font_size(window.rem_size() * (self.appearance.body_font_size / 16.))
            .on_link_click(|url, event, _, cx| {
                let follow = if cfg!(target_os = "macos") {
                    event.modifiers().platform
                } else {
                    event.modifiers().control
                };
                if follow {
                    cx.open_url(url);
                }
            });
        let flow = FlowPosition::at(&[&block], 0, true);
        let content = block.render_with_id(
            ("content", self.keys[ix]),
            flow,
            &render_context,
            window,
            cx,
        );
        let content = if let Some(scroll) = self.code_scroll.get(&self.keys[ix]) {
            div()
                .w_full()
                .min_w_0()
                .relative()
                .child(
                    div()
                        .id(("code-scroll", self.keys[ix]))
                        .test_support()
                        .w_full()
                        .max_h(rems(20.))
                        .overflow_y_scroll()
                        .track_scroll(scroll)
                        .child(content),
                )
                .child(
                    gpui_kit::base::ScrollableMask::new(Axis::Vertical, scroll)
                        .id(("code-mask", self.keys[ix])),
                )
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .child(gpui_kit::base::Scrollbar::vertical(scroll)),
                )
                .into_any_element()
        } else {
            content
        };
        div()
            .id(("leaf", self.keys[ix]))
            .text_color(foreground)
            .line_height(relative(1.75))
            .role(Role::Paragraph)
            .a11y_synthetic_children(|builder| builder.parent_node().set_hidden())
            .test_support()
            .child(content)
            .into_any_element()
    }
    fn render_row(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let row = self.state.projection.rows[ix].clone();
        let first = row.leaves.start;
        let leaf = self.state.projection.leaves[first].clone();
        let key = self.keys[first];
        if self.state.composing_leaf(first) && matches!(leaf.kind, NodeKind::Atom | NodeKind::Rule)
        {
            return div()
                .w_full()
                .px_6()
                .py_2()
                .child(self.render_leaf(first, window, cx))
                .into_any_element();
        }
        if let Some(video) = self.render_video(first, key, window, cx) {
            return video;
        }
        if let Some(board) = self.render_board_block(first, key, window, cx) {
            return board;
        }
        if let Some(image) = self.render_image_block(first, window, cx) {
            return image;
        }
        let mut content = div()
            .id(("row", key))
            .test_support()
            .relative()
            .flex()
            .items_start()
            .gap_2()
            .px_10()
            .py_2()
            .when(
                window.viewport_size().width < window.rem_size() * 70.,
                |view| view.px_6(),
            )
            .when(leaf.task.is_some(), |view| view.py_1())
            .w_full()
            .when(leaf.indent > 0, |div| {
                div.pl(rems(2.5 + leaf.indent as f32))
            })
            .when(leaf.quote, |div| {
                div.w_auto()
                    .ml(rems(2.5 + leaf.indent as f32))
                    .mr_10()
                    .px_4()
                    .border_l_2()
                    .border_color(cx.theme().border)
                    .bg(cx.theme().muted)
                    .rounded_r(cx.theme().radius)
            });
        let pending_task = self
            .state
            .pending_task
            .filter(|_| first == self.state.projection.at(self.state.head).0);
        if let Some(checked) = pending_task {
            content = content.child(
                Checkbox::new(("pending-task", key))
                    .focus_ring(false)
                    .mt_1()
                    .checked(checked)
                    .aria_label("完成任务")
                    .on_click(cx.listener(|this, next, _, cx| {
                        this.state.pending_task = Some(*next);
                        cx.notify();
                    })),
            );
        } else if let Some((_, checked)) = leaf.task {
            content = content.child(
                Checkbox::new(("task", key))
                    .focus_ring(false)
                    .mt_1()
                    .checked(checked)
                    .aria_label("完成任务")
                    .on_click(cx.listener(move |this, next, window, cx| {
                        let result = this.state.toggle_task(first, *next);
                        this.changed(result, window, cx);
                    })),
            );
        } else if let Some(marker) = leaf.marker {
            content = content.child(div().text_color(cx.theme().muted_foreground).child(marker));
        }
        if let Some(block) = self.render_builtin(first, key, cx) {
            content = content.child(div().flex_1().min_w_0().child(block));
        } else if let Some((block, path, row_ix, row_count, columns)) = &row.table {
            let scroll = self
                .table_scroll
                .entry((*block, path.clone()))
                .or_default()
                .clone();
            let mut cells = div().flex().items_stretch().w(rems(12. * *columns as f32));
            for leaf_ix in row.leaves {
                cells = cells.child(
                    div()
                        .id(("cell", self.keys[leaf_ix]))
                        .w(rems(12.))
                        .flex_shrink_0()
                        .border_1()
                        .border_color(cx.theme().border)
                        .p_2()
                        .child(self.render_leaf(leaf_ix, window, cx)),
                );
            }
            content = content.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .relative()
                    .child(
                        div()
                            .id(("table-scroll", key))
                            .test_support()
                            .w_full()
                            .overflow_x_scroll()
                            .track_scroll(&scroll)
                            .child(cells),
                    )
                    .child(
                        gpui_kit::base::ScrollableMask::new(Axis::Horizontal, &scroll)
                            .id(("table-mask", key)),
                    )
                    .when(row_ix + 1 == *row_count, |view| {
                        view.child(
                            div()
                                .absolute()
                                .inset_0()
                                .child(gpui_kit::base::Scrollbar::horizontal(&scroll)),
                        )
                    }),
            );
        } else {
            content = content.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .when(matches!(leaf.kind, NodeKind::Code { .. }), |view| {
                        view.child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .px_3()
                                .py_1()
                                .border_1()
                                .border_color(cx.theme().border)
                                .rounded_t(cx.theme().radius)
                                .bg(cx.theme().muted)
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(cx.theme().primary)
                                        .child(match &leaf.kind {
                                            NodeKind::Code { language } => language
                                                .clone()
                                                .filter(|s| !s.is_empty())
                                                .unwrap_or_else(|| "纯文本".into()),
                                            _ => String::new(),
                                        }),
                                )
                                .child(
                                    icon_button(("copy-code", key), IconName::Copy, "复制代码")
                                        .label("复制代码")
                                        .disabled(self.is_composing())
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            if let Some(ix) = this
                                                .keys
                                                .iter()
                                                .position(|candidate| *candidate == key)
                                                && matches!(
                                                    this.state.projection.leaves[ix].kind,
                                                    NodeKind::Code { .. }
                                                )
                                            {
                                                cx.write_to_clipboard(ClipboardItem::new_string(
                                                    this.state.projection.leaves[ix].text.clone(),
                                                ));
                                                this.focus.focus(window, cx);
                                            }
                                        })),
                                ),
                        )
                    })
                    .child(self.render_leaf(first, window, cx)),
            );
        }
        if matches!(leaf.kind, NodeKind::Atom | NodeKind::Rule) {
            if let Some(block) = leaf.id.block {
                content = content.child(
                    icon_button(("copy-source-block", key), IconName::Copy, "复制原文").on_click(
                        cx.listener(move |this, _, _, cx| {
                            if let Some(block) = this.state.editor.document().block(block) {
                                cx.write_to_clipboard(ClipboardItem::new_string(
                                    this.source()[block.span()].to_owned(),
                                ));
                            }
                        }),
                    ),
                );
                content =
                    content.child(
                        icon_button(
                            ("export-source-block", key),
                            IconName::Download,
                            "导出原文…",
                        )
                        .on_click(cx.listener(
                            move |this, _, window, cx| this.export_block(block, window, cx),
                        )),
                    );
            }
            let label = if leaf.kind == NodeKind::Rule {
                "分隔线"
            } else {
                "原文块"
            };
            content = content.child(
                icon_button(
                    ("source-block", key),
                    IconName::FilePen,
                    format!("编辑{label}…"),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    let range = this.state.projection.leaves[first].logical.clone();
                    let _ = this.state.select(range.start, range.end);
                    this.toggle_source(window, cx);
                })),
            );
        }
        if leaf.task.is_some() {
            let is_peer = |candidate: &projection::Leaf| {
                candidate.task.is_some()
                    && candidate.id.block == leaf.id.block
                    && candidate.indent == leaf.indent
            };
            let first_in_group = first == 0 || !is_peer(&self.state.projection.leaves[first - 1]);
            let last_in_group = self
                .state
                .projection
                .leaves
                .get(first + 1)
                .is_none_or(|next| !is_peer(next));
            let mut card = div()
                .id(("task-card", key))
                .test_support()
                .mx_10()
                .px_3()
                .when(
                    window.viewport_size().width < window.rem_size() * 70.,
                    |view| view.mx_6(),
                )
                .border_x_1()
                .border_color(cx.theme().border)
                .bg(cx.theme().sidebar)
                .when(first_in_group, |view| {
                    view.mt_2()
                        .pt_3()
                        .border_t_1()
                        .rounded_t(cx.theme().radius_lg)
                })
                .when(last_in_group, |view| {
                    view.mb_2()
                        .pb_3()
                        .border_b_1()
                        .rounded_b(cx.theme().radius_lg)
                });
            if first_in_group {
                let group = self.state.projection.leaves[first..]
                    .iter()
                    .take_while(|candidate| is_peer(candidate));
                let (total, completed) = group.fold((0, 0), |(total, done), task| {
                    (
                        total + 1,
                        done + usize::from(task.task.as_ref().is_some_and(|(_, checked)| *checked)),
                    )
                });
                card = card.child(
                    div()
                        .id(("task-progress", key))
                        .test_support()
                        .aria_label(format!("已完成 {completed} / {total}"))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .pb_2()
                        .text_xs()
                        .child("待办清单")
                        .child(
                            div()
                                .text_color(cx.theme().success)
                                .child(format!("已完成 {completed} / {total}")),
                        ),
                );
            }
            return card.child(content.px_1()).into_any_element();
        }
        content.into_any_element()
    }
}
impl Focusable for DocumentEditor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
impl Render for DocumentEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(video) = self.video_view(cx) {
            return video;
        }
        if let Some(pdf) = &self.pdf {
            return div()
                .id("document-pdf-reader")
                .size_full()
                .child(pdf.clone());
        }
        if let Some(board) = &self.board {
            return div()
                .id("document-board-session")
                .size_full()
                .bg(cx.theme().background)
                .text_color(cx.theme().foreground)
                .child(board.clone());
        }
        self.images.previews.clear();
        if self.last_rem != window.rem_size() || self.last_scale != window.scale_factor() {
            let (leaf, _) = self.state.projection.at(self.state.head);
            let selected_was_visible = self.geometry.borrow().leaves.contains_key(&self.keys[leaf]);
            self.layout.remeasure();
            if selected_was_visible {
                self.layout.scroll_to(ListOffset {
                    item_ix: self.state.projection.row_for(leaf),
                    offset_in_item: px(0.),
                });
            }
            self.geometry.borrow_mut().leaves.clear();
            self.last_rem = window.rem_size();
            self.last_scale = window.scale_factor();
        }
        let entity = cx.entity();
        let source = self.source.clone();
        let content = if let Some(image) = &self.images.active {
            let image = image.clone();
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .child(
                    icon_button("close-image-reader", IconName::ArrowLeft, "返回正文")
                        .on_click(cx.listener(|this, _, window, cx| this.close_image(window, cx))),
                )
                .child(image)
                .into_any_element()
        } else if let Some(source) = source {
            div()
                .id("source-editor")
                .flex_1()
                .min_h_0()
                .child(
                    SourceEditor::new(&source)
                        .h(relative(1.))
                        .aria_label("Markdown 原文"),
                )
                .into_any_element()
        } else {
            let owner = entity.clone();
            let content = list(self.layout.clone(), move |ix, window, cx| {
                owner.update(cx, |this, cx| {
                    div()
                        .w_full()
                        .child(
                            div()
                                .w_full()
                                .max_w(this.body_width())
                                .mx_auto()
                                .child(this.render_row(ix, window, cx)),
                        )
                        .into_any_element()
                })
            })
            .flex_1()
            .size_full();
            element::EditorElement::new(
                content.into_any_element(),
                entity,
                self.geometry.clone(),
                self.view_revision,
                self.decorations(cx),
            )
            .into_any_element()
        };
        let accessible = (window.is_a11y_active() && self.source.is_none())
            .then(|| accessibility::Snapshot::new(&self.state, &self.keys));
        let accessible_positions = self.accessible_positions.clone();
        div()
            .id("document-editor")
            .key_context("AnyNoteDocument")
            .flex()
            .flex_col()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .on_action(cx.listener(Self::run))
            .child(self.render_image_status(cx))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.import_images(
                    paths
                        .0
                        .iter()
                        .cloned()
                        .map(images::ImageInput::File)
                        .collect(),
                    None,
                    window,
                    cx,
                )
            }))
            .on_action(
                cx.listener(|this, _: &crate::shell::CloseWindow, window, cx| {
                    if this.embedded {
                        cx.propagate();
                    } else {
                        this.request_close(window, cx);
                    }
                }),
            )
            .capture_action(cx.listener(|this, _: &kit_input::Undo, window, cx| {
                if this.focus.is_focused(window)
                    || this
                        .source
                        .as_ref()
                        .is_some_and(|s| s.focus_handle(cx).is_focused(window))
                {
                    cx.stop_propagation();
                    this.run(&RunCommand::new("undo"), window, cx);
                } else {
                    cx.propagate();
                }
            }))
            .capture_action(cx.listener(|this, _: &kit_input::Redo, window, cx| {
                if this.focus.is_focused(window)
                    || this
                        .source
                        .as_ref()
                        .is_some_and(|s| s.focus_handle(cx).is_focused(window))
                {
                    cx.stop_propagation();
                    this.run(&RunCommand::new("redo"), window, cx);
                } else {
                    cx.propagate();
                }
            }))
            .when_some(self.menu.clone(), |view, menu| {
                view.child(gpui_kit::div().h_8().flex_shrink_0().child(menu))
            })
            .when(!self.embedded, |view| view.child(self.render_toolbar(cx)))
            .when(self.show_search, |div| {
                div.child(
                    gpui_kit::div()
                        .flex()
                        .gap_2()
                        .p_2()
                        .child(
                            Input::new(&self.search)
                                .focus_ring(false)
                                .aria_label("查找正文"),
                        )
                        .child(
                            icon_button("find-next", IconName::ArrowDown, "查找下一个").on_click(
                                cx.listener(|this, _, window, cx| {
                                    let query = this.search.read(cx).value().to_string();
                                    this.find_text(&query, window, cx);
                                }),
                            ),
                        ),
                )
            })
            .child(
                gpui_kit::div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .px_8()
                    .py_5()
                    .when(
                        window.viewport_size().width < window.rem_size() * 70.,
                        |view| view.px_3().py_4(),
                    )
                    .bg(theme::canvas(cx))
                    .when(
                        self.source.is_none() && self.images.active.is_none(),
                        |view| {
                            view.when_some(self.state.save.as_ref(), |view, save| {
                                view.child(
                                    div()
                                        .w_full()
                                        .max_w(self.body_width())
                                        .mx_auto()
                                        .bg(cx.theme().background)
                                        .border_t_1()
                                        .border_x_1()
                                        .border_color(cx.theme().border)
                                        .rounded_t(cx.theme().radius_2xl())
                                        .id("document-title")
                                        .test_support()
                                        .px_10()
                                        .pt_10()
                                        .pb_4()
                                        .when(
                                            window.viewport_size().width < window.rem_size() * 70.,
                                            |view| view.px_6().pt_4(),
                                        )
                                        .child(
                                            div()
                                                .text_size(rems(1.875))
                                                .when(
                                                    window.viewport_size().width
                                                        >= window.rem_size() * 90.,
                                                    |title| title.text_size(rems(2.125)),
                                                )
                                                .line_height(relative(1.25))
                                                .font_weight(FontWeight::BOLD)
                                                .child(save.base().content().title().to_owned()),
                                        ),
                                )
                            })
                        },
                    )
                    .child(
                        div()
                            .id("document-content")
                            .w_full()
                            .max_w(self.body_width())
                            .mx_auto()
                            .bg(cx.theme().background)
                            .border_x_1()
                            .border_b_1()
                            .border_color(cx.theme().border)
                            .rounded_b(cx.theme().radius_2xl())
                            .shadow_sm()
                            .when(
                                self.source.is_some()
                                    || self.images.active.is_some()
                                    || self.state.save.is_none(),
                                |view| view.border_t_1().rounded_t(cx.theme().radius_2xl()),
                            )
                            .flex()
                            .flex_col()
                            .role(Role::MultilineTextInput)
                            .aria_label("文档内容")
                            .test_support()
                            .a11y_synthetic_children(move |builder| {
                                if let Some(snapshot) = accessible {
                                    let controls = builder.parent_node().children().to_vec();
                                    let tree = snapshot
                                        .clone()
                                        .build(|key| builder.synthetic_node_id(key));
                                    for (id, node) in tree.nodes {
                                        builder.push_child(id, node);
                                    }
                                    builder.parent_node().set_children(
                                        tree.roots.into_iter().chain(controls).collect::<Vec<_>>(),
                                    );
                                    if let Some(selection) = tree.selection {
                                        builder.parent_node().set_text_selection(selection);
                                    }
                                    *accessible_positions.borrow_mut() = tree.positions;
                                }
                            })
                            .on_a11y_action(AccessibleAction::SetTextSelection, {
                                let owner = cx.entity();
                                move |data, window, cx| {
                                    if let Some(accesskit::ActionData::SetTextSelection(
                                        selection,
                                    )) = data
                                    {
                                        owner.update(cx, |this, cx| {
                                            let positions = this.accessible_positions.borrow();
                                            let range = positions
                                                .position(selection.anchor)
                                                .zip(positions.position(selection.focus));
                                            drop(positions);
                                            if let Some((anchor, head)) = range {
                                                if this.is_composing() {
                                                    let text = this.state.display_text();
                                                    use anynote_editor::selection::{
                                                        TextUnit, offset_from_byte,
                                                    };
                                                    if let (Ok(start), Ok(end)) = (
                                                        offset_from_byte(
                                                            &text,
                                                            anchor.min(head),
                                                            TextUnit::Utf16,
                                                        ),
                                                        offset_from_byte(
                                                            &text,
                                                            anchor.max(head),
                                                            TextUnit::Utf16,
                                                        ),
                                                    ) {
                                                        this.set_selected_text_range(
                                                            start..end,
                                                            window,
                                                            cx,
                                                        );
                                                    }
                                                } else {
                                                    let result = this.state.select(anchor, head);
                                                    this.changed(result, window, cx);
                                                }
                                            }
                                        });
                                    }
                                }
                            })
                            .track_focus(&self.focus)
                            .key_context("AnyNoteDocument")
                            .flex_1()
                            .min_h_0()
                            .relative()
                            .overflow_hidden()
                            .on_key_down(cx.listener(Self::key_down))
                            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
                            .on_mouse_up(
                                MouseButton::Left,
                                cx.listener(|this, _, _, _| this.stop_selection_drag()),
                            )
                            .on_mouse_up_out(
                                MouseButton::Left,
                                cx.listener(|this, _, _, _| this.stop_selection_drag()),
                            )
                            .on_action(cx.listener(|this, _: &kit_input::Copy, window, cx| {
                                if this.source.is_none() {
                                    this.copy(false, window, cx);
                                } else {
                                    cx.propagate();
                                }
                            }))
                            .on_action(cx.listener(|this, _: &kit_input::Cut, window, cx| {
                                if this.source.is_none() {
                                    this.copy(true, window, cx);
                                } else {
                                    cx.propagate();
                                }
                            }))
                            .on_action(cx.listener(|this, _: &kit_input::Paste, window, cx| {
                                if this.source.is_none() {
                                    if let Some(item) = cx.read_from_clipboard() {
                                        this.paste_item(item, window, cx);
                                    }
                                } else {
                                    cx.propagate();
                                }
                            }))
                            .on_action(cx.listener(|this, _: &kit_input::SelectAll, window, cx| {
                                if this.source.is_none() {
                                    let result = this.state.select(0, this.text().len());
                                    this.changed(result, window, cx);
                                } else {
                                    cx.propagate();
                                }
                            }))
                            .font_family(self.body_font(cx))
                            .text_size(rems(self.appearance.body_font_size / 16.))
                            .child(content)
                            .when_some(self.slash.clone(), |div, menu| {
                                div.child(
                                    deferred(anchored().position(self.overlay_anchor).child(menu))
                                        .with_priority(1),
                                )
                            })
                            .when(
                                !self.state.range().is_empty()
                                    && self.source.is_none()
                                    && self.slash.is_none(),
                                |div| {
                                    let mut toolbar = gpui_kit::div()
                                        .flex()
                                        .gap_1()
                                        .p_1()
                                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                            cx.stop_propagation()
                                        })
                                        .border_1()
                                        .border_color(cx.theme().border)
                                        .bg(cx.theme().popover)
                                        .rounded(cx.theme().radius_lg)
                                        .shadow_lg()
                                        .child(self.block_style("selection-block-style"))
                                        .child(
                                            gpui_kit::div()
                                                .h_4()
                                                .mx_1()
                                                .border_l_1()
                                                .border_color(cx.theme().border),
                                        );
                                    for &(id, label, icon) in FORMATTING {
                                        toolbar =
                                            toolbar.child(
                                                self.format_button(
                                                    SharedString::from(format!("selection-{id}")),
                                                    id,
                                                    label,
                                                    icon,
                                                )
                                                .on_click(cx.listener(move |this, _, w, cx| {
                                                    this.run(&RunCommand::new(id), w, cx)
                                                })),
                                            );
                                    }
                                    div.child(
                                        deferred(
                                            anchored().position(self.overlay_anchor).child(toolbar),
                                        )
                                        .with_priority(1),
                                    )
                                },
                            ),
                    ),
            )
            .child(self.render_save_status(cx))
            .when_some(self.error.clone(), |div, error| {
                div.child(
                    gpui_kit::div()
                        .id("editor-error")
                        .role(Role::Status)
                        .aria_label(error.clone())
                        .text_color(cx.theme().danger)
                        .px_4()
                        .py_2()
                        .child(error),
                )
            })
    }
}
