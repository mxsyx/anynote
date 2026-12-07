use super::*;
use crate::board::{BoardEvent, BoardSession};
use anynote_editor::model::BlockId;

impl DocumentEditor {
    pub(super) fn insert_board(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.state.save.is_none() || self.is_composing() {
            self.error = Some(
                anynote_core::tr!("document_editor.open_a_note_and_finish_the_current_input_first")
                    .into(),
            );
            cx.notify();
            return;
        }
        let id = uuid::Uuid::new_v4();
        let source = anynote_core::board::empty(id);
        let leaf = &self.state.projection.leaves[self.state.projection.at(self.state.head).0];
        let at = leaf
            .id
            .block
            .and_then(|id| self.state.editor.document().block(id))
            .map_or(leaf.span.end, |b| b.span().end);
        let range = if let Some(start) = self.slash_start.take() {
            self.state.projection.source_at(start)..self.state.projection.source_at(self.state.head)
        } else {
            at..at
        };
        self.slash = None;
        let result = self.state.source_edit(range, &format!("\n\n{source}\n"));
        self.changed(result, window, cx);
        if let Some(block) = self
            .state
            .editor
            .document()
            .blocks()
            .iter()
            .find(|b| {
                anynote_core::board::parse(&self.source()[b.span()])
                    .is_some_and(|b| b.id() == id.to_string())
            })
            .map(|b| b.id())
        {
            self.queue_board(block, window, cx);
        }
    }
    pub(super) fn queue_board(
        &mut self,
        block: BlockId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.state.save.is_none() || self.board.is_some() {
            return;
        }
        self.board_pending = Some(block);
        self.flush(window, cx);
    }
    pub(super) fn start_board(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(block) = self.board_pending.take() else {
            return;
        };
        let Some(save) = &self.state.save else { return };
        let Some(block) = self
            .state
            .editor
            .document()
            .block(block)
            .and_then(|b| anynote_core::board::parse(&self.source()[b.span()]))
        else {
            self.error = Some(
                anynote_core::tr!("document_editor.the_whiteboard_block_changed_open_it_again")
                    .into(),
            );
            cx.notify();
            return;
        };
        let (base, epoch, generation) = (
            save.base().clone(),
            save.epoch(),
            self.state.editor.document().generation(),
        );
        let board = cx.new(|cx| BoardSession::new(base.clone(), block, window, cx));
        self.board_subscription =
            Some(
                cx.subscribe_in(&board, window, move |this, _, event, window, cx| {
                    let BoardEvent::Closed(snapshot) = event;
                    this.board = None;
                    this.board_subscription = None;
                    if let Some(snapshot) = snapshot {
                        let current = this.state.save.as_ref().is_some_and(|s| {
                            s.epoch() == epoch
                                && s.base().id() == base.id()
                                && s.base().head() == base.head()
                        }) && this.state.editor.document().generation() == generation;
                        if current {
                            let result = this
                                .state
                                .source_edit(0..this.source().len(), snapshot.content().body());
                            if result.is_ok() {
                                this.state.save.as_mut().unwrap().accept_builtin(
                                    snapshot.clone(),
                                    this.state.editor.document().generation(),
                                );
                            }
                            this.changed(result, window, cx);
                        } else {
                            this.error = Some(anynote_core::tr!("document_editor.whiteboard_saved_the_note_changed_your_draft_is_preserved").into());
                            if let Some(save) = &mut this.state.save {
                                save.remote = Some(snapshot.clone());
                                save.status = session::SaveStatus::Conflict;
                            }
                        }
                    }
                    this.focus.focus(window, cx);
                    this.flush(window, cx);
                }),
            );
        self.board = Some(board);
        cx.notify();
    }
    pub(super) fn render_board_block(
        &mut self,
        first: usize,
        key: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let leaf = &self.state.projection.leaves[first];
        let id = leaf.id.block?;
        let range = leaf.logical.clone();
        let selection = self.state.range();
        let selected = selection.start <= range.start && selection.end >= range.end;
        let block = self.state.editor.document().block(id)?;
        let board = anynote_core::board::parse(&self.source()[block.span()])?;
        let preview = board
            .preview()
            .and_then(|resource| {
                self.render_resource_preview(
                    resource,
                    anynote_core::tr!("document_editor.whiteboard_preview").into(),
                    None,
                    window,
                    cx,
                )
            })
            .map(|(view, _)| view);
        let empty = preview.is_none();
        let board = div()
            .id(("whiteboard-block", key))
            .test_support()
            .role(Role::Image)
            .aria_label(anynote_core::tr!("document_editor.whiteboard"))
            .aria_selected(selected)
            .relative()
            .max_w_full()
            .when(empty, |view| {
                view.w_80()
                    .h_48()
                    .bg(cx.theme().muted)
                    .border_1()
                    .border_color(cx.theme().border)
            })
            .when_some(preview, |view, preview| view.child(preview))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    if this.is_composing() {
                        return;
                    }
                    let result = this.state.select(range.start, range.end);
                    this.stop_selection_drag();
                    let scroll = this.layout.logical_scroll_top();
                    this.changed(result, window, cx);
                    this.layout.scroll_to(scroll);
                    this.reveal_selection = false;
                    this.focus.focus(window, cx);
                    if event.click_count == 2 && !this.saving && this.board_pending.is_none() {
                        this.queue_board(id, window, cx);
                    }
                }),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, cx| {
                        if selected {
                            window.paint_quad(outline(
                                bounds,
                                cx.theme().primary,
                                BorderStyle::Solid,
                            ));
                        }
                    },
                )
                .absolute()
                .inset_0()
                .size_full(),
            );
        Some(
            div()
                .px_6()
                .py_2()
                .flex()
                .flex_col()
                .items_start()
                .child(board)
                .into_any_element(),
        )
    }
}
