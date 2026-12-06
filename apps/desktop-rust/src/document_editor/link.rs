use super::*;
use gpui_kit::component::popover::Popover;

pub(super) struct LinkEditor {
    trigger: &'static str,
    input: Entity<InputState>,
    error: Option<String>,
    _subscription: Subscription,
}

impl DocumentEditor {
    pub(super) fn edit_link(
        &mut self,
        trigger: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_composing() || self.state.range().is_empty() {
            self.error =
                Some(anynote_core::tr!("document_editor.select_the_link_text_first").into());
            cx.notify();
            return;
        }
        let url = self
            .state
            .marks
            .link()
            .map_or("https://", |link| link.url());
        let input = cx.new(|cx| {
            let mut input = InputState::new(window, cx);
            input.set_value(url, window, cx);
            input
        });
        let subscription = cx.subscribe_in(&input, window, |this, _, event, window, cx| {
            if matches!(event, kit_input::InputEvent::PressEnter { .. }) {
                this.apply_link(window, cx);
            }
        });
        self.link_editor = Some(LinkEditor {
            trigger,
            input,
            error: None,
            _subscription: subscription,
        });
        self.selection_from_search = false;
        cx.notify();
    }

    fn apply_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &self.link_editor else {
            return;
        };
        if editor.input.update(cx, |input, cx| {
            input.marked_text_range(window, cx).is_some()
        }) {
            return;
        }
        let url = editor.input.read(cx).value().to_string();
        let result = if url.is_empty() {
            Ok(None)
        } else {
            anynote_editor::inline::Link::new(url, None)
                .map(Some)
                .map_err(state::error)
        }
        .and_then(|link| {
            self.state
                .format(anynote_editor::inline::Format::Link(link))
        });
        match result {
            Ok(()) => {
                self.link_editor = None;
                self.changed(Ok(()), window, cx);
                self.focus.focus(window, cx);
            }
            Err(error) => {
                if let Some(editor) = &mut self.link_editor {
                    editor.error = Some(error);
                }
                cx.notify();
            }
        }
    }

    pub(super) fn link_popover(
        &self,
        trigger: &'static str,
        icon_size: Rems,
        cx: &mut Context<Self>,
    ) -> Popover {
        let editor = self
            .link_editor
            .as_ref()
            .filter(|editor| editor.trigger == trigger);
        Popover::new((ElementId::Name(trigger.into()), "popover"))
            .open(editor.is_some())
            .trigger(self.format_button(
                trigger,
                "link",
                anynote_core::tr!("document_editor.link"),
                IconName::Link,
                icon_size,
            ))
            .on_open_change(cx.listener(move |this, open, window, cx| {
                if *open {
                    this.edit_link(trigger, window, cx);
                    if let Some(editor) = &this.link_editor {
                        editor.input.focus_handle(cx).focus(window, cx);
                    }
                } else if this
                    .link_editor
                    .as_ref()
                    .is_some_and(|editor| editor.trigger == trigger)
                {
                    this.link_editor = None;
                    cx.notify();
                }
            }))
            .when_some(editor, |popover, editor| {
                popover.track_focus(&editor.input.focus_handle(cx)).child(
                    div()
                        .id("link-editor")
                        .test_support()
                        .flex()
                        .flex_col()
                        .w_72()
                        .gap_2()
                        .child(
                            Input::new(&editor.input)
                                .id("link-url")
                                .aria_label(anynote_core::tr!("document_editor.link_url")),
                        )
                        .when_some(editor.error.clone(), |view, error| {
                            view.child(
                                div()
                                    .id("link-error")
                                    .role(Role::Alert)
                                    .test_support()
                                    .aria_label(error.clone())
                                    .text_sm()
                                    .text_color(cx.theme().danger)
                                    .child(error),
                            )
                        })
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap_2()
                                .child(
                                    Button::new("cancel-link")
                                        .label(anynote_core::tr!("shell.cancel"))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.link_editor = None;
                                            this.focus.focus(window, cx);
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    Button::new("apply-link")
                                        .primary()
                                        .label(anynote_core::tr!("shell.apply"))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.apply_link(window, cx)
                                        })),
                                ),
                        ),
                )
            })
    }
}
