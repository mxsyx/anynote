use super::grid_picker::GridPicker;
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
        KeyBinding::new("up", SelectUp, Some("GridPicker")),
        KeyBinding::new("down", SelectDown, Some("GridPicker")),
        KeyBinding::new("left", SelectLeft, Some("GridPicker")),
        KeyBinding::new("right", SelectRight, Some("GridPicker")),
        KeyBinding::new("enter", Confirm { secondary: false }, Some("GridPicker")),
    ]);
}

pub(super) enum InsertionPopup {
    Formula(math::FormulaEditor),
    Table(TablePicker),
}

pub(super) struct TablePicker {
    grid: Entity<GridPicker>,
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
                picker.grid.focus_handle(cx),
                picker.grid.clone().into_any_element(),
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

    fn table_picker(&self, cx: &mut Context<Self>) -> Entity<GridPicker> {
        let generation = self.state.editor.document().generation();
        let range = self
            .slash_start
            .map_or_else(|| self.state.range(), |start| start..self.state.head);
        let owner = cx.weak_entity();
        cx.new(|cx| {
            GridPicker::new(
                "table",
                anynote_core::tr!("document_editor.table"),
                (3, 3),
                1,
                move |rows, columns, window, cx| {
                    let _ = owner.update(cx, |this, cx| {
                        if this.is_composing()
                            || this.state.editor.document().generation() != generation
                        {
                            return;
                        }
                        let result = this
                            .state
                            .select(range.start, range.end)
                            .and_then(|_| this.state.insert_table(rows, columns));
                        this.insertion_popup = None;
                        this.changed(result, window, cx);
                        this.focus.focus(window, cx);
                    });
                },
                cx,
            )
        })
    }

    pub(super) fn table_submenu(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<PopupMenu> {
        let picker = self.table_picker(cx);
        PopupMenu::build(window, cx, move |menu, window, cx| {
            GridPicker::menu(menu, picker, window, cx)
        })
    }

    pub(super) fn open_table_picker(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.is_composing() {
            return;
        }
        let grid = self.table_picker(cx);
        self.show_insertion_popup(InsertionPopup::Table(TablePicker { grid }), cx);
    }
}
