//! The document session owns editing, history and saving; projection and native
//! input never own a second body.
use gpui_kit::component::FocusableExt;
mod accessibility;
mod boards;
mod builtin;
mod code;
mod element;
mod find_replace;
mod formatting;
mod grid_picker;
mod image_groups;
mod images;
mod input;
mod insertion;
mod link;
mod math;
mod outline;
mod projection;
mod saving;
mod session;
mod state;
mod toolbar;
pub use saving::{FlushState, flush_all, flush_for_navigation, open_document};
#[cfg(all(test, feature = "ui-tests"))]
mod lifecycle_tests;
pub(crate) use saving::{cancel_quit, has_notebook_window};
#[cfg(test)]
mod tests;
mod theme;
mod title;
pub(crate) use theme::canvas as canvas_color;

use anynote_core::protocol::text_style::StyleProperty;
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
        color_picker::ColorPickerState,
        dialog::{DialogAction, DialogClose, DialogFooter},
        input::{self as kit_input, Editor as SourceEditor, EditorState, Input, InputState},
        menu::{DropdownMenu, PopupMenu},
    },
    prelude::FluentBuilder,
    *,
};
use projection::LeafId;
use state::{DocumentSession, Result};
use std::{cell::RefCell, collections::HashMap, rc::Rc};
use toolbar::{commands, formatting, icon_button};

fn content_padding(window: &Window) -> Rems {
    if window.viewport_size().width < window.rem_size() * 70. {
        rems(1.5)
    } else {
        rems(2.5)
    }
}

#[derive(Clone, Copy)]
enum BlockHandle {
    Table,
    Code,
    Quote,
    Tasks,
}

#[derive(Clone, PartialEq, serde::Deserialize, Action)]
#[action(no_json)]
pub struct RunCommand {
    name: String,
}

actions!(image_group, [GroupImagesAsGrid]);
impl RunCommand {
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into() }
    }

    pub(crate) fn name(&self) -> &str {
        &self.name
    }
}

pub fn install_actions(cx: &mut App) {
    crate::board::install_actions(cx);
    insertion::install_actions(cx);
    cx.bind_keys([
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-alt-g"
            } else {
                "ctrl-alt-g"
            },
            GroupImagesAsGrid,
            Some("AnyNoteDocument"),
        ),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-c", kit_input::Copy, Some("AnyNoteDocument")),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-v", kit_input::Paste, Some("AnyNoteDocument")),
        KeyBinding::new("ctrl-c", kit_input::Copy, Some("AnyNoteDocument")),
        KeyBinding::new("ctrl-v", kit_input::Paste, Some("AnyNoteDocument")),
    ]);
    crate::workspace::shortcuts::bind_defaults(cx, |s| s.id().starts_with("document."));
}

/// One document, history and save controller back the native editor.
pub struct DocumentEditor {
    embedded: bool,
    appearance: anynote_core::workspace::Preferences,
    state: DocumentSession,
    focus: FocusHandle,
    layout: ListState,
    table_scroll: HashMap<(anynote_editor::model::BlockId, Vec<usize>), ScrollHandle>,
    code_scroll: HashMap<u64, ScrollHandle>,
    reveal_selection: bool,
    geometry: Rc<RefCell<element::GeometryFrame>>,
    accessible_positions: Rc<RefCell<accessibility::TextMap>>,
    keys: Vec<u64>,
    hovered_block_row: Option<u64>,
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
    slash_dismiss: Option<Subscription>,
    slash_first: Option<String>,
    slash_start: Option<usize>,
    search: Entity<InputState>,
    title: Entity<InputState>,
    show_search: bool,
    selection_from_search: bool,
    replacement: Entity<InputState>,
    error: Option<String>,
    link_editor: Option<link::LinkEditor>,
    insertion_popup: Option<insertion::InsertionPopup>,
    insertion_anchor: Point<Pixels>,
    text_color: Entity<ColorPickerState>,
    highlight_color: Entity<ColorPickerState>,
    math: math::MathState,
    save_task: Option<Task<()>>,
    debounce_task: Option<Task<()>>,
    saving: bool,
    flush_requested: bool,
    closing: bool,
    switching: Option<anynote_core::document_session::DocumentSnapshot>,
    lifecycle: Vec<Subscription>,
    images: images::Images,
    pdf: Option<Entity<crate::pdf::PdfView>>,
    board: Option<Entity<crate::board::BoardSession>>,
    board_pending: Option<anynote_editor::model::BlockId>,
    board_subscription: Option<Subscription>,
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
        let mut this = Self {
            embedded,
            appearance: Default::default(),
            state,
            focus,
            layout,
            table_scroll: HashMap::new(),
            code_scroll: HashMap::new(),
            reveal_selection: false,
            geometry: Default::default(),
            accessible_positions: Default::default(),
            keys: vec![],
            hovered_block_row: None,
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
            slash_dismiss: None,
            slash_first: None,
            slash_start: None,
            search: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(anynote_core::tr!("document_editor.find_in_note"))
            }),
            title: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(anynote_core::tr!("document_editor.untitled"))
            }),
            show_search: false,
            selection_from_search: false,
            replacement: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(anynote_core::tr!("document_editor.replace_with"))
            }),
            error: None,
            link_editor: None,
            insertion_popup: None,
            insertion_anchor: Point::default(),
            text_color: cx.new(|cx| ColorPickerState::new(window, cx).alpha(false)),
            highlight_color: cx.new(|cx| ColorPickerState::new(window, cx).alpha(false)),
            math: Default::default(),
            save_task: None,
            debounce_task: None,
            saving: false,
            flush_requested: false,
            closing: false,
            switching: None,
            lifecycle: vec![],
            images: Default::default(),
            pdf: None,
            board: None,
            board_pending: None,
            board_subscription: None,
            expanded_blocks: Default::default(),
            capture_cards: Default::default(),
        };
        this.lifecycle.push(cx.subscribe(
            &this.search,
            |_, _, event: &kit_input::InputEvent, cx| {
                if matches!(event, kit_input::InputEvent::Change) {
                    cx.notify();
                }
            },
        ));
        this.lifecycle
            .push(
                cx.observe_global_in::<crate::i18n::Locale>(window, |this, window, cx| {
                    for (state, key) in [
                        (&this.title, "document_editor.untitled"),
                        (&this.search, "document_editor.find_in_note"),
                        (&this.replacement, "document_editor.replace_with"),
                    ] {
                        state.update(cx, |input, cx| {
                            input.set_placeholder(anynote_core::i18n::text(key), window, cx)
                        });
                    }
                    this.slash = None;
                    cx.notify();
                }),
            );
        this.refresh_math(window, cx);
        this.install_color_pickers(window, cx);
        this.rekey();
        this.install_title(window, cx);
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
        let (leaf, _) = self.state.display_at(self.state.display_head());
        let row = self.state.projection.row_for(leaf);
        let row_was_visible = self
            .layout
            .bounds_for_item(row)
            .is_some_and(|bounds| bounds.intersects(&self.geometry.borrow().bounds));
        self.sync_color_pickers(window, cx);
        self.refresh_math(window, cx);
        self.clear_image_selection(cx);
        self.selection_from_search = false;
        self.error = result.err();
        self.view_revision += 1;
        self.accessible_positions.borrow_mut().clear();
        self.reveal_selection = !self.dragging_selection;
        let generation = self.state.editor.document().generation();
        let composition_rows = self.state.composition.as_ref().map(|c| {
            self.state.projection.row_for(c.leaf)..self.state.projection.row_for(c.last_leaf) + 1
        });
        let previous_rows = std::mem::replace(&mut self.composition_rows, composition_rows.clone());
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
        if self.dragging_selection {
            // Edge dragging owns scrolling until release; revealing the active
            // row here would undo the next autoscroll step.
        } else if !row_was_visible {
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
        if self.is_composing() || !self.state.range().is_empty() {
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
        let matching = commands()
            .iter()
            .filter(|(id, label, _)| id.contains(query) || label.contains(query))
            .copied()
            .collect::<Vec<_>>();
        self.slash_first = matching.first().map(|(name, _, _)| (*name).into());
        self.slash_start = Some(leaf.logical.start + slash);
        let focus = self.focus.clone();
        let table_menu = matching
            .iter()
            .any(|(id, _, _)| *id == "table")
            .then(|| self.table_submenu(window, cx));
        self.slash = Some(PopupMenu::build(window, cx, move |menu, window, _| {
            matching.iter().copied().fold(
                menu.action_context(focus.clone())
                    .min_w(window.rem_size() * 18.),
                |menu, (id, label, icon)| {
                    let hint = match id {
                        "h1" => "#",
                        "h2" => "##",
                        "h3" => "###",
                        "h4" => "####",
                        "h5" => "#####",
                        "h6" => "######",
                        "task" => "[]",
                        "code" => "```",
                        "quote" => ">",
                        "bullet" => "-",
                        "ordered" => "1.",
                        _ => "",
                    };
                    let render = move |_: &mut Window, cx: &mut App| {
                        div()
                            .flex()
                            .items_center()
                            .w_full()
                            .gap_3()
                            .py_1()
                            .child(Icon::new(icon).small().text_color(cx.theme().primary))
                            .child(div().flex_1().text_xs().child(label))
                            .when(id == "table", |row| {
                                row.child(
                                    Icon::new(IconName::ChevronRight)
                                        .xsmall()
                                        .text_color(cx.theme().muted_foreground),
                                )
                            })
                            .when(id != "table", |row| {
                                row.child(
                                    div()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(hint),
                                )
                            })
                    };
                    if id == "table" {
                        menu.item(gpui_kit::component::menu::PopupMenuItem::submenu_element(
                            label,
                            table_menu.as_ref().unwrap().clone(),
                            render,
                        ))
                    } else {
                        menu.menu_element(Box::new(RunCommand::new(id)), render)
                    }
                },
            )
        }));
        self.slash_dismiss = self.slash.as_ref().map(|menu| {
            cx.subscribe_in(menu, window, |this, _, _: &DismissEvent, _, cx| {
                this.slash = None;
                this.slash_first = None;
                cx.notify();
            })
        });
    }

    fn run(&mut self, action: &RunCommand, window: &mut Window, cx: &mut Context<Self>) {
        if self.title.focus_handle(cx).is_focused(window)
            && !matches!(action.name.as_str(), "save" | "find")
        {
            return;
        }
        if self.board.is_some() {
            return;
        }
        if matches!(action.name.as_str(), "math" | "inlineMath") {
            let source = self.math_at_selection();
            self.edit_formula(source, action.name == "math", window, cx);
            return;
        }
        if action.name == "find" {
            self.open_find_replace(window, cx);
            return;
        }
        if matches!(action.name.as_str(), "findNext" | "findPrevious") {
            self.find_match(action.name == "findPrevious", window, cx);
            return;
        }
        if action.name == "table" {
            self.open_table_picker(window, cx);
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
            self.edit_link("selection-link", window, cx);
            return;
        }
        let result = self.state.command(&action.name);
        self.changed(result, window, cx);
        self.focus.focus(window, cx);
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
            self.error = Some(anynote_core::tr!("document_editor.no_matches_found").into());
            cx.notify();
            return false;
        };
        let result = self.state.select(at, at + query.len());
        self.changed(result, window, cx);
        self.slash = None;
        self.selection_from_search = true;
        true
    }
    fn copy(&mut self, cut: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !cut && self.copy_selected_image(window, cx) {
            return;
        }
        let range = self.state.range();
        if range.is_empty() || self.is_composing() {
            return;
        }
        let mut text = self.state.projection.text[range.clone()].to_owned();
        for formula in anynote_editor::math::formulas(self.state.editor.document())
            .into_iter()
            .rev()
        {
            let at = self.state.projection.logical_at(formula.source().start);
            let end = at + '\u{fffc}'.len_utf8();
            if range.start <= at
                && end <= range.end
                && self.state.projection.text.get(at..end) == Some("\u{fffc}")
                && self.state.projection.source_at(at) == formula.source().start
            {
                text.replace_range(
                    at - range.start..end - range.start,
                    &self.source()[formula.source()],
                );
            }
        }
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
    fn paste_from_clipboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.defer_image_paste()
            && let Some(item) = cx.read_from_clipboard()
        {
            self.paste_item(item, window, cx);
        }
    }
    fn paste_item(&mut self, item: ClipboardItem, window: &mut Window, cx: &mut Context<Self>) {
        if self.defer_image_paste() {
            return;
        }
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
    fn render_leaf(&self, ix: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let leaf = &self.state.projection.leaves[ix];
        let mut paragraph = Paragraph::default();
        let composing = self.state.composing_leaf(ix);
        let rule = leaf.kind == NodeKind::Rule && !composing;
        let block_formula = (leaf.kind == NodeKind::Atom)
            .then(|| self.formula_node(leaf.span.clone(), cx))
            .flatten();
        let display_formula = block_formula.is_some();
        let completed = leaf.task.as_ref().is_some_and(|(_, checked)| *checked);
        let table_header = leaf.kind == NodeKind::Cell
            && self.state.projection.rows[self.state.projection.row_for(ix)]
                .table
                .as_ref()
                .is_some_and(|(_, _, row, _, _)| *row == 0);
        let base_mark = TextMark {
            strikethrough: completed,
            bold: table_header,
            ..Default::default()
        };
        if composing {
            let text = self.state.display_leaf_text(ix).into_owned();
            let len = text.len();
            paragraph.push(InlineNode::new(text).marks(vec![(0..len, base_mark)]));
        } else if let Some(node) = block_formula {
            paragraph.push(node);
        } else if leaf.runs.is_empty() {
            paragraph.push(
                InlineNode::new(leaf.text.clone()).marks(vec![(0..leaf.text.len(), base_mark)]),
            );
        } else {
            let mut offset = 0;
            for run in &leaf.runs {
                let start = offset;
                offset += run.text().len();
                if run.math().is_some()
                    && let Some((_, span)) = leaf.scalars.iter().find(|(at, _)| *at == start)
                    && let Some(node) = self.formula_node(span.clone(), cx)
                {
                    paragraph.push(node);
                    continue;
                }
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
                mark = self.styled_mark(mark, marks.style(), &leaf.kind);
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
                    .language_label(false)
                    .with_leaf_key(self.keys[ix]),
            ),
            _ => BlockNode::Paragraph(paragraph),
        };
        let mut render_context =
            theme::text_context(cx).with_markdown_extensions(math::extensions());
        if self.state.code_selected(ix) {
            let style = render_context
                .style()
                .clone()
                .with_code_background(cx.theme().selection);
            render_context = render_context.with_style(style);
        }
        let foreground = if rule {
            cx.theme().foreground.opacity(0.)
        } else if completed {
            cx.theme().muted_foreground
        } else if table_header || matches!(leaf.kind, NodeKind::Heading(_)) {
            cx.theme().foreground
        } else {
            render_context.style().foreground()
        };
        let body_font_size = window.rem_size() * (self.appearance.body_font_size / 16.);
        let line_height = if let Some(StyleProperty::LineHeight(height)) = leaf
            .runs
            .first()
            .and_then(|r| r.marks().style().get("line-height"))
        {
            Some(f32::from(*height) / 100.)
        } else {
            None
        };
        let style = render_context
            .style()
            .clone()
            .with_foreground(foreground)
            .with_heading(move |level| {
                let mut style = StyleRefinement::default()
                    .text_size(body_font_size * theme::heading_scale(level));
                if let Some(height) = line_height {
                    style = style.line_height(relative(height));
                }
                style
            });
        let render_context = render_context
            .with_style(style)
            .with_body_font_size(body_font_size)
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
        let content = if rule {
            let key = self.keys[ix];
            let selection = self.state.display_selection();
            let selected = self.focus.is_focused(window)
                && if selection.is_empty() {
                    self.state.display_at(self.state.display_head()).0 == ix
                } else {
                    selection.start < leaf.logical.end && selection.end > leaf.logical.start
                };
            let rule = BlockNode::HorizontalRule { span: None };
            let rule_context = if leaf.quote {
                render_context.clone().with_style(
                    render_context
                        .style()
                        .clone()
                        .with_border(cx.theme().muted_foreground.opacity(0.4)),
                )
            } else {
                render_context.clone()
            };
            // Retain endpoint geometry for keyboard navigation and IME, while
            // presenting the rule as a block rather than a text insertion point.
            div()
                .id(("horizontal-rule", key))
                .test_support()
                .aria_selected(selected)
                .relative()
                .w_full()
                .when(selected, |view| view.bg(cx.theme().selection))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        if this.is_composing() {
                            return;
                        }
                        if let Some(ix) = this.keys.iter().position(|candidate| *candidate == key) {
                            let range = this.state.projection.leaves[ix].logical.clone();
                            let anchor = if event.modifiers.shift {
                                this.state.anchor
                            } else {
                                range.start
                            };
                            this.focus.focus(window, cx);
                            this.dragging_selection = true;
                            this.drag_position = Some(event.position);
                            let result = this.state.select(anchor, range.end);
                            this.changed(result, window, cx);
                            this.slash = None;
                        }
                        cx.stop_propagation();
                    }),
                )
                .child(content)
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .flex_col()
                        .justify_center()
                        .child(rule.render_with_id(
                            ("rule-line", self.keys[ix]),
                            FlowPosition::at(&[&rule], 0, true),
                            &rule_context,
                            window,
                            cx,
                        )),
                )
                .into_any_element()
        } else {
            content
        };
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
        let paragraph_style = self.paragraph_style(ix);
        div()
            .id(("leaf", self.keys[ix]))
            .text_color(foreground)
            .line_height(relative(paragraph_style.0))
            .text_align(paragraph_style.1)
            .when(display_formula, |view| view.text_align(TextAlign::Center))
            .pl(rems(paragraph_style.2))
            .role(Role::Paragraph)
            .a11y_synthetic_children(|builder| builder.parent_node().set_hidden())
            .test_support()
            .child(content)
            .into_any_element()
    }
    fn block_handle(
        &self,
        key: u64,
        kind: BlockHandle,
        selected: bool,
        cx: &Context<Self>,
    ) -> Button {
        let hovered = self
            .hovered_block_row
            .and_then(|hovered| self.keys.iter().position(|key| *key == hovered))
            .zip(self.keys.iter().position(|candidate| *candidate == key))
            .is_some_and(|(hovered, first)| {
                let leaf = &self.state.projection.leaves[first];
                let hovered_leaf = &self.state.projection.leaves[hovered];
                match kind {
                    BlockHandle::Code => hovered == first,
                    BlockHandle::Quote => {
                        leaf.id.block == hovered_leaf.id.block
                            && leaf.quote_path == hovered_leaf.quote_path
                    }
                    BlockHandle::Table => {
                        let row = &self.state.projection.rows[self.state.projection.row_for(first)];
                        let hovered_row =
                            &self.state.projection.rows[self.state.projection.row_for(hovered)];
                        row.table
                            .as_ref()
                            .zip(hovered_row.table.as_ref())
                            .is_some_and(
                                |((block, path, ..), (hovered_block, hovered_path, ..))| {
                                    block == hovered_block && path == hovered_path
                                },
                            )
                    }
                    BlockHandle::Tasks => {
                        hovered >= first
                            && (first..=hovered)
                                .all(|ix| self.state.task_group(ix) == self.state.task_group(first))
                    }
                }
            });
        let (id, icon, label) = match kind {
            BlockHandle::Table => (
                "select-table",
                IconName::Table,
                anynote_core::tr!("document_editor.select_table"),
            ),
            BlockHandle::Code => (
                "select-code",
                IconName::SquareCode,
                anynote_core::tr!("document_editor.select_code"),
            ),
            BlockHandle::Quote => (
                "select-quote",
                IconName::Quote,
                anynote_core::tr!("document_editor.select_quote"),
            ),
            BlockHandle::Tasks => (
                "select-tasks",
                IconName::ListTodo,
                anynote_core::tr!("document_editor.select_tasks"),
            ),
        };
        let color = if selected {
            cx.theme().primary
        } else {
            cx.theme().muted_foreground.opacity(0.65)
        };
        toolbar::action_button(
            (id, key),
            crate::assets::toolbar_icon(icon).text_color(color),
            label,
        )
        .size_5()
        .when(!hovered, |button| button.invisible())
        .selected(selected)
        .disabled(self.is_composing())
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |this, _, window, cx| {
            let Some(ix) = this.keys.iter().position(|candidate| *candidate == key) else {
                return;
            };
            let result = match kind {
                BlockHandle::Table => {
                    let row = &this.state.projection.rows[this.state.projection.row_for(ix)];
                    let Some((block, path, ..)) = row.table.clone() else {
                        return;
                    };
                    this.state.select_table(block, &path)
                }
                BlockHandle::Code => this.state.select_code(ix),
                BlockHandle::Quote => this.state.select_quote(ix),
                BlockHandle::Tasks => this.state.select_tasks(ix),
            };
            this.stop_selection_drag();
            this.changed(result, window, cx);
            this.reveal_selection = false;
            this.focus.focus(window, cx);
        }))
    }

    fn block_hover_region(
        &self,
        key: u64,
        content: impl IntoElement,
        cx: &Context<Self>,
    ) -> AnyElement {
        div()
            .id(("block-hover", key))
            .w_full()
            .on_hover(cx.listener(move |this, hovered, _, cx| {
                let next = if *hovered {
                    Some(key)
                } else if this.hovered_block_row == Some(key) {
                    None
                } else {
                    this.hovered_block_row
                };
                if this.hovered_block_row != next {
                    this.hovered_block_row = next;
                    cx.notify();
                }
            }))
            .child(content)
            .into_any_element()
    }

    fn render_row(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let row = self.state.projection.rows[ix].clone();
        let first = row.leaves.start;
        let leaf = self.state.projection.leaves[first].clone();
        let key = self.keys[first];
        let code_selected = self.state.code_selected(first);
        let row_selected = self.state.selection_covers(row.leaves.clone());
        let quote_selected = self
            .state
            .selected_quote
            .as_ref()
            .is_some_and(|(block, path)| {
                leaf.id.block == Some(*block) && leaf.id.path.starts_with(path)
            });
        let task_group = self.state.task_group(first);
        if self.state.composing_leaf(first) && matches!(leaf.kind, NodeKind::Atom | NodeKind::Rule)
        {
            return div()
                .w_full()
                .px_6()
                .py_2()
                .child(self.render_leaf(first, window, cx))
                .into_any_element();
        }
        if let Some(board) = self.render_board_block(first, key, window, cx) {
            return board;
        }
        if let Some(group) = self.render_image_group(first, window, cx) {
            return group;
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
            .px(content_padding(window))
            .py_2()
            .when(task_group.is_some(), |view| view.py_1())
            .when(row.table.is_some(), |view| view.py_0())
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
                    .aria_selected(row_selected || quote_selected)
                    .when(row_selected || quote_selected, |view| {
                        view.bg(cx.theme().selection)
                    })
            });
        if leaf.quote_path.is_some()
            && (first == 0 || {
                let previous = &self.state.projection.leaves[first - 1];
                previous.id.block != leaf.id.block || previous.quote_path != leaf.quote_path
            })
        {
            content = content.child(div().absolute().left(rems(-1.5)).top_0().child(
                self.block_handle(key, BlockHandle::Quote, row_selected || quote_selected, cx),
            ));
        }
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
                    .aria_label(anynote_core::tr!("document_editor.complete_task"))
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
                    .aria_label(anynote_core::tr!("document_editor.complete_task"))
                    .on_click(cx.listener(move |this, next, window, cx| {
                        let result = this.state.toggle_task(first, *next);
                        this.changed(result, window, cx);
                    })),
            );
        } else if let Some(marker) = leaf.marker {
            content = content.child(
                div()
                    .id(("list-marker", key))
                    .test_support()
                    .w_6()
                    .flex_shrink_0()
                    .text_right()
                    .whitespace_nowrap()
                    .font_features(FontFeatures(std::sync::Arc::new(vec![("tnum".into(), 1)])))
                    .line_height(relative(self.paragraph_style(first).0))
                    .text_color(cx.theme().muted_foreground)
                    .child(marker),
            );
        }
        if let Some(block) = self.render_builtin(first, key, cx) {
            content = content.child(div().flex_1().min_w_0().child(block));
        } else if let Some((block, path, row_ix, row_count, columns)) = &row.table {
            let selected = self
                .state
                .selected_table
                .as_ref()
                .is_some_and(|(id, p)| id == block && p == path)
                || self.state.selection_covers(
                    first - row_ix * columns..first + (row_count - row_ix) * columns,
                );
            if *row_ix == 0 {
                content = content.child(
                    div()
                        .absolute()
                        .left(content_padding(window) - rems(1.5))
                        .top_0()
                        .child(self.block_handle(key, BlockHandle::Table, selected, cx)),
                );
            }
            let scroll = self
                .table_scroll
                .entry((*block, path.clone()))
                .or_default()
                .clone();
            let mut cells = div()
                .flex()
                .items_stretch()
                .w_full()
                .min_w(rems(12. * *columns as f32))
                .border_x_1()
                .border_b_1()
                .border_color(cx.theme().border)
                .when(selected, |view| view.bg(cx.theme().selection))
                .when(*row_ix == 0, |view| view.border_t_1());
            for (column, leaf_ix) in row.leaves.enumerate() {
                cells = cells.child(
                    div()
                        .id(("cell", self.keys[leaf_ix]))
                        .flex_1()
                        .min_w_0()
                        .px_3()
                        .py_3()
                        .when(column + 1 < *columns, |view| {
                            view.border_r_1().border_color(cx.theme().border)
                        })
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
                            .aria_selected(selected)
                            .test_support()
                            .w_full()
                            .overflow_hidden()
                            .track_scroll(&scroll)
                            .child(cells),
                    )
                    .child(
                        gpui_kit::base::ScrollableMask::new(Axis::Horizontal, &scroll)
                            .require_shift(true)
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
            content =
                content.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .when(matches!(leaf.kind, NodeKind::Code { .. }), |view| {
                            view.child(div().absolute().left(rems(-1.5)).top_0().child(
                                self.block_handle(key, BlockHandle::Code, code_selected, cx),
                            ))
                            .child(
                                div()
                                    .id(("code-header", key))
                                    .test_support()
                                    .aria_selected(code_selected)
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .px_3()
                                    .py_1()
                                    .border_1()
                                    .border_color(cx.theme().border)
                                    .rounded_t(cx.theme().radius)
                                    .bg(cx.theme().muted)
                                    .when(code_selected, |view| {
                                        view.bg(cx.theme().selection)
                                            .border_color(cx.theme().primary)
                                    })
                                    .child(self.code_language_menu(
                                        key,
                                        match &leaf.kind {
                                            NodeKind::Code { language } => language.as_deref(),
                                            _ => None,
                                        },
                                    ))
                                    .child(
                                        icon_button(
                                            ("copy-code", key),
                                            IconName::Copy,
                                            anynote_core::tr!("document_editor.copy_code"),
                                        )
                                        .disabled(self.is_composing())
                                        .on_click(
                                            cx.listener(move |this, _, window, cx| {
                                                if let Some(ix) = this
                                                    .keys
                                                    .iter()
                                                    .position(|candidate| *candidate == key)
                                                    && matches!(
                                                        this.state.projection.leaves[ix].kind,
                                                        NodeKind::Code { .. }
                                                    )
                                                {
                                                    cx.write_to_clipboard(
                                                        ClipboardItem::new_string(
                                                            this.state.projection.leaves[ix]
                                                                .text
                                                                .clone(),
                                                        ),
                                                    );
                                                    this.focus.focus(window, cx);
                                                }
                                            }),
                                        ),
                                    ),
                            )
                        })
                        .child(self.render_leaf(first, window, cx)),
                );
        }
        if leaf.kind == NodeKind::Atom
            && !self.is_formula(leaf.span.clone())
            && let Some(block) = leaf.id.block
        {
            content = content.child(
                icon_button(
                    ("copy-source-block", key),
                    IconName::Copy,
                    anynote_core::tr!("document_editor.copy_source"),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(block) = this.state.editor.document().block(block) {
                        cx.write_to_clipboard(ClipboardItem::new_string(
                            this.source()[block.span()].to_owned(),
                        ));
                    }
                })),
            );
            content = content.child(
                icon_button(
                    ("export-source-block", key),
                    IconName::Download,
                    anynote_core::tr!("document_editor.export_source"),
                )
                .on_click(
                    cx.listener(move |this, _, window, cx| this.export_block(block, window, cx)),
                ),
            );
        }
        if task_group.is_some() {
            let selected = self
                .state
                .selected_tasks
                .as_ref()
                .is_some_and(|range| range.contains(&first))
                || row_selected;
            let is_peer = |ix| self.state.task_group(ix) == task_group;
            let first_in_group = first == 0 || !is_peer(first - 1);
            let last_in_group = !is_peer(first + 1);
            let mut card = div()
                .id(("task-card", key))
                .test_support()
                .relative()
                .aria_selected(selected)
                .mx_10()
                .px_3()
                .when(
                    window.viewport_size().width < window.rem_size() * 70.,
                    |view| view.mx_6(),
                )
                .border_x_1()
                .border_color(cx.theme().border)
                .bg(cx.theme().sidebar)
                .when(selected, |view| view.bg(cx.theme().selection))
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
                card = card.child(
                    div()
                        .absolute()
                        .left(rems(-1.5))
                        .top_0()
                        .child(self.block_handle(key, BlockHandle::Tasks, selected, cx)),
                );
                let group = (first..self.state.projection.leaves.len())
                    .take_while(|ix| is_peer(*ix))
                    .filter_map(|ix| self.state.projection.leaves[ix].task.as_ref());
                let (total, completed) = group.fold((0, 0), |(total, done), (_, checked)| {
                    (total + 1, done + usize::from(*checked))
                });
                card = card.child(
                    div()
                        .id(("task-progress", key))
                        .test_support()
                        .aria_label(anynote_core::tr!(
                            "document_editor.completed",
                            completed = completed,
                            total = total
                        ))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .pb_2()
                        .text_xs()
                        .child(anynote_core::tr!("document_editor.task_checklist"))
                        .child(
                            div()
                                .text_color(cx.theme().success)
                                .child(anynote_core::tr!(
                                    "document_editor.completed",
                                    completed = completed,
                                    total = total
                                )),
                        ),
                );
            }
            return self.block_hover_region(key, card.child(content.px_1()), cx);
        }
        self.block_hover_region(key, content, cx)
    }
}
impl Focusable for DocumentEditor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
impl Render for DocumentEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
        let content = if let Some(resource) = self
            .state
            .save
            .as_ref()
            .and_then(|save| save.base().primary_image())
        {
            self.render_primary_image(resource, window, cx)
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
                                .when(ix == 0 && this.state.save.is_some(), |row| {
                                    row.child(this.render_title(window, cx))
                                })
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
        let accessible = window
            .is_a11y_active()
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
            .on_action(cx.listener(Self::set_code_language))
            .on_action(cx.listener(|this, _: &GroupImagesAsGrid, window, cx| {
                let selected = this
                    .images
                    .selected_blocks
                    .iter()
                    .copied()
                    .collect::<Vec<_>>();
                if selected.len() >= 2 {
                    this.group_images(&selected, window, cx);
                }
            }))
            .child(self.render_save_recovery(cx))
            .child(self.render_image_status(cx))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                let (captures, images): (Vec<_>, Vec<_>) = paths
                    .paths()
                    .iter()
                    .cloned()
                    .partition(|path| crate::file_open::capture_path(path).is_ok());
                if !captures.is_empty() {
                    cx.defer(move |cx| {
                        if let Err(error) = crate::file_open::open(captures, cx) {
                            eprintln!("open dropped capture: {error}");
                        }
                    });
                }
                if !images.is_empty() {
                    this.import_images(
                        images.into_iter().map(images::ImageInput::File).collect(),
                        window,
                        cx,
                    );
                }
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
                if this.focus.is_focused(window) {
                    cx.stop_propagation();
                    this.run(&RunCommand::new("undo"), window, cx);
                } else {
                    cx.propagate();
                }
            }))
            .capture_action(cx.listener(|this, _: &kit_input::Redo, window, cx| {
                if this.focus.is_focused(window) {
                    cx.stop_propagation();
                    this.run(&RunCommand::new("redo"), window, cx);
                } else {
                    cx.propagate();
                }
            }))
            .when(!self.embedded, |view| view.child(self.render_toolbar(cx)))
            .when(self.show_search && !self.embedded, |view| {
                view.child(self.render_find_replace(cx))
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
                    .child(
                        div()
                            .id("document-content")
                            .cursor_text()
                            .w_full()
                            .max_w(self.body_width())
                            .mx_auto()
                            .bg(cx.theme().background)
                            .border_1()
                            .border_color(cx.theme().border)
                            .rounded(cx.theme().radius_2xl())
                            .shadow_sm()
                            .flex()
                            .flex_col()
                            .role(Role::MultilineTextInput)
                            .aria_label(anynote_core::tr!("document_editor.document_content"))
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
                            .on_action(cx.listener(Self::run))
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
                                this.copy(false, window, cx);
                            }))
                            .on_action(cx.listener(|this, _: &kit_input::Cut, window, cx| {
                                this.copy(true, window, cx);
                            }))
                            .on_action(cx.listener(|this, _: &kit_input::Paste, window, cx| {
                                this.paste_from_clipboard(window, cx);
                            }))
                            .on_action(cx.listener(|this, _: &kit_input::SelectAll, window, cx| {
                                let result = this.state.select(0, this.text().len());
                                this.changed(result, window, cx);
                            }))
                            .font_family(self.body_font(cx))
                            .text_size(rems(self.appearance.body_font_size / 16.))
                            .child(content)
                            .children(self.render_insertion_popup(cx))
                            .when_some(self.slash.clone(), |div, menu| {
                                div.child(
                                    deferred(anchored().position(self.overlay_anchor).child(menu))
                                        .with_priority(1),
                                )
                            })
                            .when(
                                !self.state.range().is_empty()
                                    && self.slash.is_none()
                                    && self.insertion_popup.is_none()
                                    && !self.selection_from_search,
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
                                    for &(id, label, icon) in &formatting() {
                                        if id == "link" {
                                            toolbar = toolbar.child(self.link_popover(
                                                "selection-link",
                                                rems(14. / 16.),
                                                cx,
                                            ));
                                            continue;
                                        }
                                        toolbar =
                                            toolbar.child(
                                                self.format_button(
                                                    SharedString::from(format!("selection-{id}")),
                                                    id,
                                                    label,
                                                    icon,
                                                    rems(15. / 16.),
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
