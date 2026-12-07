use super::*;
use gpui_kit::{
    base::actions::{Cancel, Confirm, SelectDown, SelectLeft, SelectRight, SelectUp},
    component::{button::ButtonCustomVariant, menu::PopupMenuItem},
};

type ConfirmGrid = Rc<dyn Fn(usize, usize, &mut Window, &mut App)>;

pub(super) struct GridPicker {
    id: &'static str,
    label: SharedString,
    focus: FocusHandle,
    rows: usize,
    columns: usize,
    minimum_cells: usize,
    on_confirm: ConfirmGrid,
    menu_focus: Option<Subscription>,
}

impl GridPicker {
    pub(super) fn new(
        id: &'static str,
        label: impl Into<SharedString>,
        dimensions: (usize, usize),
        minimum_cells: usize,
        on_confirm: impl Fn(usize, usize, &mut Window, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            id,
            label: label.into(),
            focus: cx.focus_handle(),
            rows: dimensions.0,
            columns: dimensions.1,
            minimum_cells,
            on_confirm: Rc::new(on_confirm),
            menu_focus: None,
        }
    }

    pub(super) fn menu(
        menu: PopupMenu,
        picker: Entity<Self>,
        window: &mut Window,
        cx: &mut Context<PopupMenu>,
    ) -> PopupMenu {
        let focus = menu.focus_handle(cx);
        picker.update(cx, |picker, cx| {
            picker.menu_focus = Some(cx.on_focus(&focus, window, |picker, window, cx| {
                picker.focus.focus(window, cx);
            }));
        });
        menu.item(PopupMenuItem::element(move |_, _| picker.clone()).highlight(false))
    }

    fn move_selection(&mut self, rows: isize, columns: isize, cx: &mut Context<Self>) {
        self.rows = self.rows.saturating_add_signed(rows).clamp(1, 10);
        self.columns = self.columns.saturating_add_signed(columns).clamp(1, 10);
        cx.notify();
        cx.stop_propagation();
    }

    fn confirm(&self, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        if self.rows * self.columns < self.minimum_cells {
            return;
        }
        let (rows, columns) = (self.rows, self.columns);
        let on_confirm = self.on_confirm.clone();
        // Dismiss through the enclosing menu/popover before restoring editor focus.
        window.dispatch_action(Box::new(Cancel), cx);
        window.defer(cx, move |window, cx| on_confirm(rows, columns, window, cx));
    }
}

impl Focusable for GridPicker {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for GridPicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (rows, columns) = (self.rows, self.columns);
        div()
            .id(SharedString::from(format!("{}-picker", self.id)))
            .role(Role::Group)
            .aria_label(format!("{} {columns} × {rows}", self.label))
            .test_support()
            .track_focus(&self.focus)
            .key_context("GridPicker")
            .flex()
            .flex_col()
            .gap_0p5()
            .bg(cx.theme().popover)
            .on_action(cx.listener(|this, _: &SelectUp, _, cx| this.move_selection(-1, 0, cx)))
            .on_action(cx.listener(|this, _: &SelectDown, _, cx| this.move_selection(1, 0, cx)))
            .on_action(cx.listener(|this, _: &SelectLeft, _, cx| this.move_selection(0, -1, cx)))
            .on_action(cx.listener(|this, _: &SelectRight, _, cx| this.move_selection(0, 1, cx)))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| this.confirm(window, cx)))
            .child(
                div()
                    .text_sm()
                    .text_center()
                    .mb_2()
                    .child(format!("{columns} × {rows}")),
            )
            .children((1..=10).map(|row| {
                div().flex().gap_0p5().children((1..=10).map(|column| {
                    let selected = row <= rows && column <= columns;
                    let color = if selected {
                        cx.theme().primary
                    } else {
                        cx.theme().muted
                    };
                    Button::new(SharedString::from(format!(
                        "{}-cell-{row}-{column}",
                        self.id
                    )))
                    .small()
                    .size_5()
                    .p_0()
                    .rounded_none()
                    .tab_stop(false)
                    .selected(selected)
                    .toggled(selected)
                    .disabled(row * column < self.minimum_cells)
                    .custom(
                        ButtonCustomVariant::new(cx)
                            .color(color)
                            .hover(color)
                            .active(color),
                    )
                    .bg(color)
                    .accessibility_label(format!("{column} × {row}"))
                    .on_hover(cx.listener(move |this, hovered, window, cx| {
                        if *hovered {
                            this.rows = row;
                            this.columns = column;
                            this.focus.focus(window, cx);
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.rows = row;
                        this.columns = column;
                        this.confirm(window, cx);
                    }))
                }))
            }))
    }
}
