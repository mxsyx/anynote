use crate::probe::Probe;
use gpui_kit::component::FocusableExt;
use gpui_kit::{
    App, AppContext, Bounds, Context, Entity, FocusHandle, InteractiveElement, IntoElement,
    KeyBinding, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled,
    Subscription, Task, TestSupportExt, TitlebarOptions, Window, WindowBounds, WindowOptions,
    actions,
    component::{
        ActiveTheme, Theme, ThemeMode, WindowExt,
        button::{Button, ButtonVariants},
        dialog::{DialogAction, DialogClose, DialogFooter},
        input::{Input, InputEvent, InputState},
        scroll::ScrollableElement,
    },
    div, px, size,
};

actions!(
    anynote,
    [
        Quit,
        CloseWindow,
        ChooseFile,
        EditText,
        ToggleTheme,
        FollowSystemTheme,
        ZoomIn,
        ZoomOut,
        ResetZoom,
        OpenDocumentEditor,
        OpenLastDocument,
        Hide,
        HideOthers,
        ShowAll,
        About
    ]
);

pub fn install_actions(cx: &mut App) {
    crate::management::install_actions(cx);
    crate::document_editor::install_actions(cx);
    crate::workspace::install_actions(cx);
    fn key(mac: &'static str, other: &'static str) -> &'static str {
        if cfg!(target_os = "macos") {
            mac
        } else {
            other
        }
    }
    crate::workspace::shortcuts::bind_defaults(cx, |s| {
        s.id().starts_with("app.") && !matches!(s.id(), "app.settings" | "app.backup")
    });
    cx.bind_keys([
        KeyBinding::new(key("cmd-o", "ctrl-o"), ChooseFile, Some("AnyNote")),
        KeyBinding::new(
            key("cmd-shift-e", "ctrl-shift-e"),
            EditText,
            Some("AnyNote"),
        ),
        KeyBinding::new(
            key("cmd-shift-t", "ctrl-shift-t"),
            ToggleTheme,
            Some("AnyNote"),
        ),
    ]);
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &About, cx| {
        if let Some(window) = cx.windows().first().copied() {
            let _ = window.update(cx, |_, window, cx| {
                window.open_dialog(cx, |dialog, _, _| {
                    dialog
                        .title(anynote_core::tr!("shell.about_anynote"))
                        .child(anynote_core::tr!(
                            "shell.anynote_a_local_first_notebook_workspace"
                        ))
                })
            });
        }
    });
    cx.on_action(|_: &Quit, cx| crate::backend_session::request_quit(cx));
}

pub fn open_or_activate(cx: &mut App, probe: Probe) -> gpui_kit::Result<()> {
    if !probe.is_active() && crate::workspace::activate(cx) {
        return Ok(());
    }
    if probe.is_active()
        && let Some(window) = cx.windows().first()
    {
        window.update(cx, |_, window, cx| {
            window.activate_window();
            cx.activate(true);
        })?;
        probe.record("activated", true);
        return Ok(());
    }
    // These are physical platform window constraints; content uses the rem scale.
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(1200.), px(800.)),
            cx,
        ))),
        window_min_size: Some(size(px(800.), px(560.))),
        titlebar: Some(TitlebarOptions {
            title: Some("Anynote".into()),
            ..Default::default()
        }),
        app_id: Some("app.anynote.desktop".into()),
        ..Default::default()
    };
    if probe.is_active() {
        gpui_kit::open_window(options, cx, move |window, cx| {
            cx.new(|cx| Shell::new(window, cx, probe))
        })?;
    } else {
        gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| crate::workspace::Workspace::new(window, cx))
        })?;
    }
    cx.activate(true);
    Ok(())
}

pub struct Shell {
    input: Entity<InputState>,
    focus: FocusHandle,
    selected: SharedString,
    picking: bool,
    follow_system: bool,
    probe: Probe,
    _subscriptions: Vec<Subscription>,
    picker_task: Option<Task<()>>,
}

impl Shell {
    pub fn new(window: &mut Window, cx: &mut Context<Self>, probe: Probe) -> Self {
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(anynote_core::tr!("shell.chinese_english_and_emoji"))
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        let subscription = cx.subscribe_in(&input, window, |this, input, event, _, cx| {
            if matches!(event, InputEvent::Change) {
                this.probe.record("input", input.read(cx).value().as_ref());
            }
        });
        let appearance = cx.observe_window_appearance(window, |this, window, cx| {
            if this.follow_system {
                Theme::sync_system_appearance(Some(window), cx);
            }
        });
        let frame_probe = probe.clone();
        window.on_next_frame(move |window, _| {
            frame_probe.record("window", serde_json::json!({"scale_factor": window.scale_factor(), "rem": f32::from(window.rem_size())}));
        });
        Self {
            input,
            focus: cx.focus_handle(),
            selected: anynote_core::tr!("shell.no_file_selected").into(),
            picking: false,
            follow_system: true,
            probe,
            _subscriptions: vec![subscription, appearance],
            picker_task: None,
        }
    }

    fn open_document(&mut self, last: bool, window: &mut Window, cx: &mut Context<Self>) {
        use crate::{backend_client::Response, backend_session::BackendSession};
        use anynote_core::backend::{Command, Reply};
        let Some(session) = cx.try_global::<BackendSession>() else {
            return;
        };
        if session.is_quitting() {
            return;
        }
        let client = session.client().clone();
        cx.spawn_in(window, async move |this, cx| {
            let result = match client.submit(
                if last {
                    Command::OpenLastDocument
                } else {
                    Command::CreateDocument
                },
                std::time::Duration::from_secs(15),
            ) {
                Ok(request) => request.receive().await,
                Err(error) => Err(error),
            };
            let _ = this.update(cx, |this, cx| {
                if let Ok(Response::Reply(Reply::Document(snapshot))) = result {
                    if cx.global::<BackendSession>().is_quitting() {
                        return;
                    }
                    if let Err(error) = crate::document_editor::open_document(snapshot, cx) {
                        this.selected =
                            anynote_core::tr!("shell.could_not_open_note", error = error).into();
                    }
                } else {
                    this.selected =
                        anynote_core::tr!("shell.could_not_open_note_create_a_note_first_or")
                            .into();
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn choose_file(&mut self, _: &ChooseFile, window: &mut Window, cx: &mut Context<Self>) {
        if self.picking {
            return;
        }
        self.picking = true;
        cx.notify();
        let selection = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(anynote_core::tr!("shell.choose_file").into()),
        });
        self.picker_task = Some(cx.spawn_in(window, async move |this, cx| {
            let result = selection.await;
            let _ = this.update(cx, |this, cx| {
                this.picking = false;
                this.selected = match result {
                    Ok(Ok(Some(paths))) => paths.first().map_or_else(
                        || anynote_core::tr!("shell.selection_cancelled").into(),
                        |path| path.display().to_string().into(),
                    ),
                    Ok(Ok(None)) => anynote_core::tr!("shell.selection_cancelled").into(),
                    Ok(Err(error)) => {
                        anynote_core::tr!("shell.could_not_open_file_picker", error = error).into()
                    }
                    Err(_) => anynote_core::tr!("shell.file_picker_closed_try_again").into(),
                };
                this.probe.record("file_selection", this.selected.as_ref());
                cx.notify();
            });
        }));
    }

    fn edit_text(&mut self, _: &EditText, window: &mut Window, cx: &mut Context<Self>) {
        let value = self.input.read(cx).value();
        let draft = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_value(value, window, cx);
            state
        });
        let owner = cx.weak_entity();
        let closed_probe = self.probe.clone();
        self.probe.record("dialog_open", true);
        window.open_dialog(cx, move |dialog, _, _| {
            let draft = draft.clone();
            let owner = owner.clone();
            dialog
                .title(anynote_core::tr!("shell.edit_test_text"))
                .child(
                    Input::new(&draft)
                        .focus_ring(false)
                        .id("draft-text")
                        .aria_label(anynote_core::tr!("shell.test_text_draft")),
                )
                .footer(
                    DialogFooter::new()
                        .child(DialogClose::new().trigger(|button| {
                            button
                                .focus_ring(false)
                                .label(anynote_core::tr!("shell.cancel"))
                        }))
                        .child(
                            DialogAction::new().child(
                                Button::new("apply-draft")
                                    .focus_ring(false)
                                    .primary()
                                    .label(anynote_core::tr!("shell.apply")),
                            ),
                        ),
                )
                .on_ok(move |_, window, cx| {
                    let value = draft.read(cx).value();
                    let _ = owner.update(cx, |this, cx| {
                        this.input
                            .update(cx, |input, cx| input.set_value(value.clone(), window, cx));
                        this.probe.record("dialog_apply", value.as_ref());
                        cx.notify();
                    });
                    true
                })
                .on_close({
                    let probe = closed_probe.clone();
                    move |_, _, _| probe.record("dialog_close", true)
                })
        });
    }

    fn toggle_theme(&mut self, _: &ToggleTheme, window: &mut Window, cx: &mut Context<Self>) {
        self.follow_system = false;
        let mode = if cx.theme().mode.is_dark() {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        };
        Theme::change(mode, Some(window), cx);
        self.probe.record("theme_dark", cx.theme().mode.is_dark());
    }

    fn zoom(&mut self, delta: f32, cx: &mut Context<Self>) {
        Theme::update(cx, |theme| {
            theme.font_size = px((f32::from(theme.font_size) + delta).clamp(12., 24.))
        });
        self.probe.record("zoom", f32::from(cx.theme().font_size));
    }
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use gpui_kit::component::Disableable;
        div()
            .id("platform-shell")
            .key_context("AnyNote")
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::choose_file))
            .on_action(cx.listener(Self::edit_text))
            .on_action(cx.listener(|this, _: &OpenDocumentEditor, window, cx| {
                this.open_document(false, window, cx)
            }))
            .on_action(cx.listener(|this, _: &OpenLastDocument, window, cx| {
                this.open_document(true, window, cx)
            }))
            .on_action(cx.listener(Self::toggle_theme))
            .on_action(|_: &CloseWindow, window, _| window.remove_window())
            .on_action(cx.listener(|this, _: &FollowSystemTheme, window, cx| {
                this.follow_system = true;
                Theme::sync_system_appearance(Some(window), cx);
            }))
            .on_action(cx.listener(|this, _: &ZoomIn, _, cx| this.zoom(2., cx)))
            .on_action(cx.listener(|this, _: &ZoomOut, _, cx| this.zoom(-2., cx)))
            .on_action(cx.listener(|this, _: &ResetZoom, _, cx| {
                let delta = 16. - f32::from(cx.theme().font_size);
                this.zoom(delta, cx);
            }))
            .flex()
            .flex_col()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .p_6()
                    .gap_4()
                    .child(
                        div()
                            .text_xl()
                            .child(anynote_core::tr!("shell.platform_check")),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child(anynote_core::tr!(
                                "shell.this_input_is_only_for_platform_checks_and_is"
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(anynote_core::tr!("shell.test_text"))
                            .child(
                                Input::new(&self.input)
                                    .focus_ring(false)
                                    .id("test-text")
                                    .aria_label(anynote_core::tr!("shell.test_text")),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                Button::new("open-document-editor")
                                    .focus_ring(false)
                                    .label(anynote_core::tr!("shell.new_note"))
                                    .on_click(|_, window, cx| {
                                        window.dispatch_action(Box::new(OpenDocumentEditor), cx)
                                    }),
                            )
                            .child(
                                Button::new("open-last-document")
                                    .focus_ring(false)
                                    .label(anynote_core::tr!("shell.continue_editing"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_document(true, window, cx)
                                    })),
                            )
                            .child(
                                Button::new("choose-file")
                                    .focus_ring(false)
                                    .label(anynote_core::tr!("shell.choose_file"))
                                    .disabled(self.picking)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.choose_file(&ChooseFile, window, cx)
                                    })),
                            )
                            .child(
                                Button::new("edit-text")
                                    .focus_ring(false)
                                    .label(anynote_core::tr!("shell.edit_test_text"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.edit_text(&EditText, window, cx)
                                    })),
                            )
                            .child(
                                Button::new("toggle-theme")
                                    .focus_ring(false)
                                    .label(anynote_core::tr!("shell.toggle_theme"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.toggle_theme(&ToggleTheme, window, cx)
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .id("file-selection")
                            .role(gpui_kit::Role::Status)
                            .test_support()
                            .aria_label(self.selected.clone())
                            .text_sm()
                            .child(self.selected.clone()),
                    )
                    .overflow_y_scrollbar(),
            )
    }
}
