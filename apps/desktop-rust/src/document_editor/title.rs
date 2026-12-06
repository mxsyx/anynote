use super::*;
use std::time::Instant;

impl DocumentEditor {
    pub(super) fn install_title(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.lifecycle.push(cx.subscribe_in(
            &self.title,
            window,
            |this, _, event: &kit_input::InputEvent, window, cx| match event {
                kit_input::InputEvent::Change => {
                    if this.observe_title(cx) {
                        this.debounce_save(window, cx);
                    }
                    cx.notify();
                }
                kit_input::InputEvent::PressEnter { .. } => {
                    if !this.title_is_composing(window, cx) {
                        let result = this.state.select(0, 0);
                        this.changed(result, window, cx);
                        this.focus.focus(window, cx);
                        this.flush(window, cx);
                    }
                }
                kit_input::InputEvent::Blur => this.flush(window, cx),
                _ => {}
            },
        ));
    }

    pub(super) fn observe_title(&mut self, cx: &App) -> bool {
        let title = self.title.read(cx).value();
        self.state
            .save
            .as_mut()
            .is_some_and(|save| save.observe_title(&title, Instant::now()))
    }

    pub(super) fn title_is_composing(&self, window: &mut Window, cx: &mut App) -> bool {
        self.title.update(cx, |input, cx| {
            input.marked_text_range(window, cx).is_some()
        })
    }

    pub(super) fn render_title(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id("document-title")
            .test_support()
            .w_full()
            .px_10()
            .pt_6()
            .pb_4()
            .when(
                window.viewport_size().width < window.rem_size() * 70.,
                |view| view.px_6().pt_4(),
            )
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                Input::new(&self.title)
                    .id("document-title-input")
                    .aria_label(anynote_core::tr!("document_editor.note_title"))
                    .appearance(false)
                    .p_0()
                    .h_8()
                    .text_xl()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(cx.theme().foreground),
            )
            .into_any_element()
    }
}
