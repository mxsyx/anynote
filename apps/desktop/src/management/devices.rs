use super::*;
use gpui_kit::{
    SharedString, StatefulInteractiveElement, Subscription, WeakEntity,
    assets::IconName,
    component::{
        ActiveTheme, Disableable, IndexPath, Sizable,
        dialog::{DialogAction, DialogClose, DialogEntrance, DialogFooter},
        list::{List, ListDelegate, ListItem, ListState},
    },
    div,
    prelude::FluentBuilder,
};

pub(super) struct CaptureDevices {
    pub(super) connection: String,
    pub(super) pairing_job: Option<Uuid>,
    list: Entity<ListState<DeviceList>>,
}

impl ManagementView {
    pub(crate) fn capture_devices(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut view = Self::new(window, cx);
        view.page = Page::Devices;
        view
    }

    pub(super) fn refresh_devices(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() || self.cloud_form.dirty(cx) {
            return;
        }
        let Some(connection) = self.current_target().map(|choice| choice.id().to_owned()) else {
            self.devices = None;
            return;
        };
        let owner = cx.entity();
        let list = cx.new(|cx| {
            let subscription = cx.observe_in(
                &owner,
                window,
                |list: &mut ListState<DeviceList>, owner, window, cx| {
                    let selected = list.delegate().selected.as_ref().and_then(|selected| {
                        owner
                            .read(cx)
                            .current_job()?
                            .report()
                            .lines()
                            .iter()
                            .position(|(device, _)| device == selected)
                            .map(IndexPath::new)
                    });
                    if list.selected_index() != selected {
                        list.set_selected_index(selected, window, cx);
                    }
                    cx.notify();
                },
            );
            ListState::new(
                DeviceList {
                    owner: owner.downgrade(),
                    selected: None,
                    _subscription: subscription,
                },
                window,
                cx,
            )
        });
        self.devices = Some(CaptureDevices {
            connection: connection.clone(),
            pairing_job: None,
            list,
        });
        self.selected = None;
        self.start(Operation::Devices { connection }, false, window, cx);
    }

    fn pair_device(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() || self.cloud_form.dirty(cx) {
            return;
        }
        let Some(devices) = &self.devices else { return };
        self.start(
            Operation::PairDevice {
                connection: devices.connection.clone(),
            },
            false,
            window,
            cx,
        );
    }

    pub(super) fn confirm_revoke_device(
        &mut self,
        operation: Operation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy() {
            return;
        }
        let owner = cx.weak_entity();
        let focus = window.focused(cx);
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let owner = owner.clone();
            let operation = operation.clone();
            let focus = focus.clone();
            dialog
                .title(operation.title())
                .description(operation.confirmation().unwrap_or_default())
                .confirm()
                .centered()
                .entrance(DialogEntrance::None)
                .on_close(move |_, window, cx| {
                    if let Some(focus) = &focus {
                        focus.focus(window, cx);
                    }
                })
                .footer(
                    DialogFooter::new()
                        .child(
                            DialogClose::new().child(
                                Button::new("management-revoke-cancel")
                                    .label(anynote_core::tr!("shell.cancel")),
                            ),
                        )
                        .child(
                            DialogAction::new().child(
                                Button::new("management-revoke-submit")
                                    .danger()
                                    .label(anynote_core::tr!("management.capture.revoke")),
                            ),
                        ),
                )
                .on_ok(move |_, window, cx| {
                    owner
                        .update(cx, |this, cx| {
                            if this.busy() {
                                return false;
                            }
                            this.start(operation.clone(), true, window, cx);
                            true
                        })
                        .unwrap_or(true)
                })
        });
    }

    pub(super) fn device_list_view(&self, count: usize) -> gpui_kit::Div {
        div()
            .min_w_0()
            .h(gpui_kit::rems(count.clamp(1, 6) as f32 * 2.5))
            .when_some(self.devices.as_ref(), |view, devices| {
                view.child(List::new(&devices.list))
            })
    }

    pub(super) fn devices_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let disabled = self.busy() || self.devices.is_none() || self.cloud_form.dirty(cx);
        let controls = div().flex().flex_wrap().gap_2().child(
            Button::new("management-pair-device")
                .label(anynote_core::tr!("management.capture.generate_code"))
                .disabled(disabled)
                .on_click(cx.listener(|this, _, window, cx| this.pair_device(window, cx))),
        );
        let mut body = div()
            .flex()
            .flex_col()
            .gap_4()
            .when(self.current_target().is_some(), |body| body.child(controls));
        if self.current_target().is_none() || self.cloud_form.dirty(cx) {
            body = body.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(anynote_core::tr!("management.capture.connection_required")),
            );
        }
        if !self.error.is_empty() {
            body = body.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(self.error.clone()),
            );
        }
        body = body.child(self.report_view(cx));
        body
    }
}

struct DeviceList {
    owner: WeakEntity<ManagementView>,
    selected: Option<String>,
    _subscription: Subscription,
}

impl ListDelegate for DeviceList {
    type Item = ListItem;

    fn items_count(&self, _: usize, cx: &App) -> usize {
        self.owner.upgrade().map_or(0, |owner| {
            owner
                .read(cx)
                .current_job()
                .map_or(0, |job| job.report().lines().len())
        })
    }

    fn render_item(
        &mut self,
        ix: IndexPath,
        _: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> Option<ListItem> {
        let owner = self.owner.upgrade()?;
        let view = owner.read(cx);
        let job = view.current_job()?;
        let (device, expires) = job.report().lines().get(ix.row)?;
        let disabled = view.busy();
        let mut content = div().flex().items_center().gap_2().w_full().child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(format!("{device}：{expires}")),
        );
        if let Some(action) = job.report().actions().iter().find(|action| {
            matches!(action.operation(), Operation::RevokeDevice { device: id, .. } if id == device)
        }) {
            let operation = action.operation().clone();
            let identity = serde_json::to_string(&operation).unwrap_or_default();
            let owner = owner.clone();
            content = content.child(
                Button::new(SharedString::from(format!("management-result-{identity}")))
                    .small().ghost().icon(IconName::Trash)
                    .accessibility_label(action.label().to_owned())
                    .tooltip(anynote_core::tr!("management.revoke_capture_device"))
                    .disabled(disabled)
                    .on_click(cx.listener(move |list, _, window, cx| {
                        list.focus(window, cx);
                        owner.update(cx, |view, cx| view.activate(operation.clone(), window, cx));
                    })),
            );
        }
        Some(
            ListItem::new(SharedString::from(format!("management-device-{device}")))
                .accessibility_label(format!("{device}：{expires}"))
                .aria_selected(self.selected.as_ref() == Some(device))
                .disabled(disabled)
                .h_10()
                .px_2()
                .child(content),
        )
    }

    fn set_selected_index(
        &mut self,
        ix: Option<IndexPath>,
        _: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) {
        self.selected = ix.and_then(|ix| {
            let owner = self.owner.upgrade()?;
            owner
                .read(cx)
                .current_job()?
                .report()
                .lines()
                .get(ix.row)
                .map(|(device, _)| device.clone())
        });
        cx.notify();
    }

    fn render_empty(
        &mut self,
        _: &mut Window,
        _: &mut Context<ListState<Self>>,
    ) -> impl IntoElement {
        div()
    }
}

#[cfg(all(test, feature = "ui-tests"))]
mod tests;
