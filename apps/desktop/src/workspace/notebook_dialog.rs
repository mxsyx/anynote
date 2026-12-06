use super::*;
use gpui_kit::{
    assets::IconName,
    component::{
        Colorize, FocusableExt, Icon,
        color_picker::{ColorPickerState, ColorSelect},
        form::{Field, Form},
    },
};

pub(super) fn notebook_icon(symbol: &str, color: &str, cx: &App) -> AnyElement {
    let color = Hsla::parse_hex(color).unwrap_or(cx.theme().muted_foreground);
    div()
        .size_5()
        .flex()
        .items_center()
        .justify_center()
        .text_color(color)
        .when(symbol.is_empty(), |view| {
            view.child(Icon::new(IconName::BookOpen).small())
        })
        .when(!symbol.is_empty(), |view| {
            view.font_family(super::theme::symbol_font())
                .child(symbol.to_owned())
        })
        .into_any_element()
}

impl Workspace {
    pub(super) fn create_book(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_notebook_dialog(None, window, cx);
    }

    pub(super) fn edit_book(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(book) = self
            .books
            .iter()
            .find(|book| Some(book.id) == self.book && !book.unavailable)
            .cloned()
        else {
            return;
        };
        self.open_notebook_dialog(Some(book), window, cx);
    }

    fn open_notebook_dialog(
        &mut self,
        book: Option<Book>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || window.has_active_dialog(cx) {
            return;
        }
        let owner = cx.weak_entity();
        let view = cx.new(|cx| NotebookDialog::new(owner, book.clone(), window, cx));
        let content = view.clone();
        let initial_focus = std::cell::Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if initial_focus.replace(false) {
                content.read(cx).name.focus_handle(cx).focus(window, cx);
            }
            let submit = content.clone();
            let cancel = content.clone();
            let busy = content.read(cx).busy;
            dialog
                .title(if book.is_some() {
                    anynote_core::tr!("workspace.notebook_settings")
                } else {
                    anynote_core::tr!("workspace.new_notebook")
                })
                .centered()
                .w(window.rem_size() * 27.5)
                .overlay_closable(false)
                .close_button(!busy)
                .child(content.clone())
                .footer(content.update(cx, |view, cx| view.footer(cx)))
                .on_ok(move |_, window, cx| {
                    submit.update(cx, |view, cx| view.submit(window, cx));
                    false
                })
                .on_cancel(move |_, _, cx| !cancel.read(cx).busy)
        });
    }
}

struct NotebookDialog {
    owner: WeakEntity<Workspace>,
    book: Option<Book>,
    name: Entity<InputState>,
    color: Entity<ColorPickerState>,
    busy: bool,
    error: String,
    _subscriptions: Vec<Subscription>,
}

impl NotebookDialog {
    fn new(
        owner: WeakEntity<Workspace>,
        book: Option<Book>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = cx.new(|cx| {
            let mut state = InputState::new(window, cx)
                .placeholder(anynote_core::tr!("workspace.notebook_name"));
            if let Some(book) = &book {
                state.set_value(book.title.clone(), window, cx);
            }
            state
        });
        let color = cx.new(|cx| {
            let mut state = ColorPickerState::new(window, cx);
            if let Some(color) = book
                .as_ref()
                .and_then(|book| Hsla::parse_hex(&book.color).ok())
            {
                state.set_value(color, window, cx);
            }
            state
        });
        let subscriptions = vec![
            cx.observe(&name, |_, _, cx| cx.notify()),
            cx.observe(&color, |_, _, cx| cx.notify()),
        ];
        Self {
            owner,
            book,
            name,
            color,
            busy: false,
            error: String::new(),
            _subscriptions: subscriptions,
        }
    }
    fn action_label(&self) -> &'static str {
        if self.book.is_some() {
            anynote_core::tr!("document_editor.save")
        } else {
            anynote_core::tr!("workspace.create")
        }
    }

    fn is_valid(&self, cx: &App) -> bool {
        let name = self.name.read(cx).value();
        (1..=240).contains(&name.trim().encode_utf16().count())
    }
    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || !self.is_valid(cx) {
            return;
        }
        let composing = self.name.update(cx, |input, cx| {
            input.marked_text_range(window, cx).is_some()
        });
        if composing {
            return;
        }
        let action = self.action_label();
        let creating = self.book.is_none();
        let owner = self.owner.clone();
        let client = owner
            .update(cx, |owner, cx| {
                if owner.busy {
                    return None;
                }
                let client = owner.client(cx)?;
                owner.busy = true;
                cx.notify();
                Some(client)
            })
            .ok()
            .flatten();
        let Some(client) = client else {
            self.error = anynote_core::tr!(
                "workspace.could_not_right_now_try_again_later",
                action = action
            );
            cx.notify();
            return;
        };
        let title = self.name.read(cx).value().trim().to_owned();
        let color = self.color.read(cx).value_hex().unwrap_or_default();
        let command = match &self.book {
            Some(book) => WorkspaceCommand::RenameBook {
                book: book.id,
                title,
                icon: book.icon.clone(),
                color,
            },
            None => WorkspaceCommand::CreateBook {
                title,
                icon: String::new(),
                color,
            },
        };
        self.color.update(cx, |color, cx| color.set_open(false, cx));
        self.busy = true;
        self.error.clear();
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = if super::commands::flush_drafts(cx).await {
                call(&client, command).await.map_err(|error| {
                    anynote_core::tr!("workspace.could_not", error_text(&error), action = action)
                })
            } else {
                Err(
                    anynote_core::tr!("workspace.draft_not_saved_resolve_the_editor_error_first")
                        .into(),
                )
            };
            let _ = owner.update_in(cx, |owner, window, cx| {
                owner.busy = false;
                if let Ok(WorkspaceReply::Book(book)) = &result {
                    if creating {
                        owner.activate_book(book.id, window, cx);
                    }
                    owner.refresh(window, cx);
                }
                cx.notify();
            });
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match result {
                    Ok(WorkspaceReply::Book(_)) => window.close_dialog(cx),
                    Ok(_) => {
                        this.error = anynote_core::tr!(
                            "workspace.invalid_response_for_refresh_the_notebook_list_and_try",
                            action = action
                        )
                    }
                    Err(error) => this.error = error,
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn footer(&self, cx: &mut Context<Self>) -> DialogFooter {
        DialogFooter::new()
            .child(
                Button::new("notebook-cancel")
                    .label(anynote_core::tr!("shell.cancel"))
                    .w_16()
                    .focus_ring(true)
                    .disabled(self.busy)
                    .on_click(|_, window, cx| window.close_dialog(cx)),
            )
            .child(
                Button::new("notebook-submit")
                    .primary()
                    .min_w_16()
                    .label(self.action_label())
                    .focus_ring(true)
                    .loading(self.busy)
                    .disabled(self.busy || !self.is_valid(cx))
                    .on_click(cx.listener(|view, _, window, cx| view.submit(window, cx))),
            )
    }
}
impl Render for NotebookDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let name = self.name.read(cx).value();
        let color = self.color.read(cx).value();
        div()
            .id("notebook-form")
            .test_support()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                Form::new()
                    .gap_4()
                    .child(
                        Field::new()
                            .label(anynote_core::tr!("workspace.notebook_name"))
                            .child(
                                Input::new(&self.name)
                                    .id("notebook-name")
                                    .aria_label(anynote_core::tr!("workspace.notebook_name"))
                                    .focus_ring(true)
                                    .disabled(self.busy),
                            )
                            .when(name.trim().encode_utf16().count() > 240, |view| {
                                view.child(div().text_xs().text_color(cx.theme().danger).child(
                                    anynote_core::tr!("workspace.name_up_to_240_characters"),
                                ))
                            }),
                    )
                    .child(
                        Field::new()
                            .label(anynote_core::tr!("workspace.color"))
                            .child(
                                div()
                                    .id("notebook-color")
                                    .test_support()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(if self.busy {
                                        Button::new("notebook-color-busy")
                                            .label(self.color.read(cx).value_hex().unwrap_or_else(
                                                || {
                                                    anynote_core::tr!("document_editor.default")
                                                        .into()
                                                },
                                            ))
                                            .disabled(true)
                                            .flex_1()
                                            .into_any_element()
                                    } else {
                                        ColorSelect::new(&self.color)
                                            .placeholder(anynote_core::tr!(
                                                "document_editor.default"
                                            ))
                                            .accessibility_label(anynote_core::tr!(
                                                "workspace.notebook_color"
                                            ))
                                            .flex_1()
                                            .min_w_0()
                                            .into_any_element()
                                    })
                                    .child(
                                        Button::new("notebook-color-reset")
                                            .label(anynote_core::tr!("document_editor.default"))
                                            .disabled(self.busy || color.is_none())
                                            .on_click(cx.listener(|view, _, window, cx| {
                                                view.color.update(cx, |color, cx| {
                                                    color.clear_value(window, cx)
                                                });
                                            })),
                                    ),
                            ),
                    ),
            )
            .when(!self.error.is_empty(), |view| {
                view.child(
                    div()
                        .id("notebook-error")
                        .test_support()
                        .role(Role::Alert)
                        .aria_label(self.error.clone())
                        .text_sm()
                        .text_color(cx.theme().danger)
                        .child(self.error.clone()),
                )
            })
    }
}
