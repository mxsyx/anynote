use super::*;
use gpui_kit::{
    base::{
        Popover,
        actions::{Confirm, SelectDown, SelectLeft, SelectRight, SelectUp},
    },
    component::ThemeStyled,
};

pub(super) fn install_actions(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("up", SelectUp, Some("InsertTable")),
        KeyBinding::new("down", SelectDown, Some("InsertTable")),
        KeyBinding::new("left", SelectLeft, Some("InsertTable")),
        KeyBinding::new("right", SelectRight, Some("InsertTable")),
        KeyBinding::new("enter", Confirm { secondary: false }, Some("InsertTable")),
    ]);
}

pub(super) enum InsertionPopup {
    Formula(math::FormulaEditor),
    Table(TablePicker),
}

pub(super) struct TablePicker {
    focus: FocusHandle,
    rows: usize,
    columns: usize,
    generation: u64,
    range: std::ops::Range<usize>,
}

impl DocumentEditor {
    pub(super) fn show_insertion_popup(&mut self, popup: InsertionPopup, cx: &mut Context<Self>) {
        self.insertion_anchor = self.overlay_anchor;
        self.insertion_popup = Some(popup);
        self.slash = None;
        self.slash_first = None;
        cx.notify();
    }

    pub(super) fn close_insertion_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.insertion_popup = None;
        self.update_slash(window, cx);
        self.slash = None;
        self.focus.focus(window, cx);
        cx.notify();
    }

    pub(super) fn render_insertion_popup(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let popup = self.insertion_popup.as_ref()?;
        let (id, focus, content) = match popup {
            InsertionPopup::Formula(editor) => (
                "formula-popup",
                editor.input.focus_handle(cx),
                self.render_formula_editor(editor, cx),
            ),
            InsertionPopup::Table(picker) => (
                "table-popup",
                picker.focus.clone(),
                self.render_table_picker(picker, cx),
            ),
        };
        Some(
            anchored()
                .position(self.insertion_anchor)
                .child(
                    Popover::new(id)
                        .open(true)
                        .track_focus(&focus)
                        // Keep a physical caret anchor measurable even without a visible trigger.
                        .trigger_with(|_, _, _| div().size(px(1.)).into_any_element())
                        .on_open_change(cx.listener(|this, open, window, cx| {
                            if !open {
                                this.close_insertion_popup(window, cx);
                            }
                        }))
                        .content(move |_, _, cx| {
                            div()
                                .popover_style(cx)
                                .p_3()
                                .occlude()
                                .tab_group()
                                .child(content)
                        }),
                )
                .into_any_element(),
        )
    }

    pub(super) fn open_table_picker(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.is_composing() {
            return;
        }
        let range = self
            .slash_start
            .take()
            .map_or_else(|| self.state.range(), |start| start..self.state.head);
        self.show_insertion_popup(
            InsertionPopup::Table(TablePicker {
                focus: cx.focus_handle(),
                rows: 3,
                columns: 3,
                generation: self.state.editor.document().generation(),
                range,
            }),
            cx,
        );
    }

    fn insert_selected_table(
        &mut self,
        rows: usize,
        columns: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(InsertionPopup::Table(picker)) = &self.insertion_popup else {
            return;
        };
        if self.state.editor.document().generation() != picker.generation {
            self.close_insertion_popup(window, cx);
            return;
        }
        let range = picker.range.clone();
        let result = self
            .state
            .select(range.start, range.end)
            .and_then(|_| self.state.insert_table(rows, columns));
        self.insertion_popup = None;
        self.changed(result, window, cx);
        self.focus.focus(window, cx);
    }

    fn move_table_selection(&mut self, rows: isize, columns: isize, cx: &mut Context<Self>) {
        if let Some(InsertionPopup::Table(picker)) = &mut self.insertion_popup {
            picker.rows = picker.rows.saturating_add_signed(rows).clamp(1, 10);
            picker.columns = picker.columns.saturating_add_signed(columns).clamp(1, 10);
            cx.notify();
        }
        cx.stop_propagation();
    }

    fn render_table_picker(&self, picker: &TablePicker, cx: &mut Context<Self>) -> AnyElement {
        let (rows, columns) = (picker.rows, picker.columns);
        div()
            .id("table-picker")
            .role(Role::Group)
            .aria_label(format!(
                "{} {columns} × {rows}",
                anynote_core::tr!("document_editor.table")
            ))
            .test_support()
            .track_focus(&picker.focus)
            .flex()
            .flex_col()
            .gap_0p5()
            .key_context("InsertTable")
            .on_action(
                cx.listener(|this, _: &SelectUp, _, cx| this.move_table_selection(-1, 0, cx)),
            )
            .on_action(
                cx.listener(|this, _: &SelectDown, _, cx| this.move_table_selection(1, 0, cx)),
            )
            .on_action(
                cx.listener(|this, _: &SelectLeft, _, cx| this.move_table_selection(0, -1, cx)),
            )
            .on_action(
                cx.listener(|this, _: &SelectRight, _, cx| this.move_table_selection(0, 1, cx)),
            )
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                if let Some(InsertionPopup::Table(picker)) = &this.insertion_popup {
                    this.insert_selected_table(picker.rows, picker.columns, window, cx);
                }
                cx.stop_propagation();
            }))
            .child(
                div()
                    .id("table-dimensions")
                    .test_support()
                    .text_sm()
                    .text_center()
                    .mb_2()
                    .child(format!("{columns} × {rows}")),
            )
            .children((1..=10).map(|row| {
                div().flex().gap_0p5().children((1..=10).map(|column| {
                    div()
                        .id(SharedString::from(format!("table-hover-{row}-{column}")))
                        .on_hover(cx.listener(move |this, hovered, _, cx| {
                            if *hovered
                                && let Some(InsertionPopup::Table(picker)) =
                                    &mut this.insertion_popup
                            {
                                picker.rows = row;
                                picker.columns = column;
                                cx.notify();
                            }
                        }))
                        .child(
                            Button::new(SharedString::from(format!("table-cell-{row}-{column}")))
                                .small()
                                .size_5()
                                .p_0()
                                .rounded_none()
                                .ghost()
                                .bg(if row <= rows && column <= columns {
                                    cx.theme().primary
                                } else {
                                    cx.theme().muted
                                })
                                .accessibility_label(format!("{column} × {row}"))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.insert_selected_table(row, column, window, cx)
                                })),
                        )
                }))
            }))
            .into_any_element()
    }
}
