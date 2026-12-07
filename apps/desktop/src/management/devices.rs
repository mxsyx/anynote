use super::*;
use anynote_core::workspace::{Book, WorkspaceCommand, WorkspaceReply};
use gpui_kit::{
    InteractiveElement, SharedString, Subscription,
    component::{
        ActiveTheme, Disableable,
        form::Field,
        scroll::ScrollableElement,
        select::{Select, SelectEvent, SelectItem, SelectState},
    },
    div,
};

#[derive(Clone)]
struct Notebook(Book);

impl SelectItem for Notebook {
    type Value = Uuid;

    fn title(&self) -> SharedString {
        self.0.title.clone().into()
    }

    fn value(&self) -> &Uuid {
        &self.0.id
    }
}

pub(super) struct CaptureDevices {
    pub(super) connection: String,
    pub(super) pairing_job: Option<Uuid>,
    notebooks: Entity<SelectState<Vec<Notebook>>>,
    loading: bool,
    _subscriptions: Vec<Subscription>,
}

impl ManagementView {
    pub(super) fn open_devices(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() || self.cloud_form.dirty(cx) {
            return;
        }
        let Some(connection) = self.current_target().map(|choice| choice.id().to_owned()) else {
            return;
        };
        let notebooks = cx.new(|cx| SelectState::new(Vec::<Notebook>::new(), None, window, cx));
        let subscriptions = vec![
            cx.observe(&notebooks, |_, _, cx| cx.notify()),
            cx.subscribe(&notebooks, |this, _, event, cx| {
                if matches!(event, SelectEvent::Confirm(_))
                    && let Some(devices) = &mut this.devices
                    && devices.pairing_job.take() == this.selected
                {
                    this.selected = None;
                }
                cx.notify();
            }),
        ];
        self.devices = Some(CaptureDevices {
            connection: connection.clone(),
            pairing_job: None,
            notebooks,
            loading: false,
            _subscriptions: subscriptions,
        });
        self.page = Page::Devices;
        self.selected = None;
        self.error.clear();
        self.focus.focus(window, cx);
        self.load_capture_notebooks(window, cx);
        self.start(Operation::Devices { connection }, false, window, cx);
        cx.notify();
    }

    fn load_capture_notebooks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let Some(devices) = &mut self.devices else {
            return;
        };
        if devices.loading {
            return;
        }
        devices.loading = true;
        let notebooks = devices.notebooks.clone();
        cx.spawn_in(window, async move |this, cx| {
            let result = request(&client, Command::Workspace(WorkspaceCommand::Books)).await;
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(devices) = &mut this.devices else {
                    return;
                };
                if devices.notebooks != notebooks {
                    return;
                }
                devices.loading = false;
                match result {
                    Ok(Reply::Workspace(WorkspaceReply::Books(books))) => {
                        notebooks.update(cx, |state, cx| {
                            state.set_items(
                                books
                                    .into_iter()
                                    .filter(|book| !book.unavailable)
                                    .map(Notebook)
                                    .collect(),
                                window,
                                cx,
                            );
                        });
                    }
                    Err(error) => this.error = message(&error).into(),
                    _ => this.error = anynote_core::tr!("management.capture.load_failed").into(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn refresh_devices(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let Some(connection) = self
            .devices
            .as_ref()
            .map(|devices| devices.connection.clone())
        else {
            return;
        };
        self.load_capture_notebooks(window, cx);
        self.start(Operation::Devices { connection }, false, window, cx);
    }

    fn pair_device(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let Some(devices) = &self.devices else { return };
        if devices.loading {
            return;
        }
        let Some(notebook) = devices.notebooks.read(cx).selected_value().copied() else {
            return;
        };
        self.start(
            Operation::PairDevice {
                connection: devices.connection.clone(),
                notebook: notebook.to_string(),
            },
            false,
            window,
            cx,
        );
    }

    pub(super) fn devices_view(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let devices = self.devices.as_ref().expect("capture devices page");
        let disabled = self.busy() || devices.loading;
        let pair_disabled = disabled || devices.notebooks.read(cx).selected_value().is_none();
        let controls = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                Field::new()
                    .label(anynote_core::tr!("workspace.notebook"))
                    .child(
                        Select::new(&devices.notebooks)
                            .id("management-capture-notebook")
                            .accessibility_label(anynote_core::tr!("workspace.notebook"))
                            .placeholder(anynote_core::tr!("management.capture.choose_notebook"))
                            .disabled(disabled),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        Button::new("management-pair-device")
                            .label(anynote_core::tr!("management.capture.generate_code"))
                            .disabled(pair_disabled)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.pair_device(window, cx)),
                            ),
                    )
                    .child(
                        Button::new("management-refresh-devices")
                            .label(anynote_core::tr!("management.capture.refresh"))
                            .disabled(disabled)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.refresh_devices(window, cx)),
                            ),
                    ),
            );
        let mut body = div().p_6().flex().flex_col().gap_4().child(controls).child(
            div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(anynote_core::tr!("management.capture.sync_required")),
        );
        if !self.error.is_empty() {
            body = body.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(self.error.clone()),
            );
        }
        body = body.child(self.report_view(cx));
        self.surface(
            anynote_core::tr!("management.capture_devices"),
            false,
            window,
            cx,
        )
        .child(
            div()
                .id("management-devices-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scrollbar()
                .child(body),
        )
        .child(
            div().px_6().py_3().flex().justify_end().child(
                Button::new("management-devices-back")
                    .label(anynote_core::tr!("management.back"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.back(window, cx);
                    })),
            ),
        )
    }
}

#[cfg(all(test, feature = "ui-tests"))]
mod tests;
