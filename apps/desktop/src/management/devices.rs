use super::*;
use gpui_kit::{
    component::{ActiveTheme, Disableable, IconName},
    div,
    prelude::FluentBuilder,
};

pub(super) struct CaptureDevices {
    pub(super) connection: String,
    pub(super) pairing_job: Option<Uuid>,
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
        self.devices = Some(CaptureDevices {
            connection: connection.clone(),
            pairing_job: None,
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

    pub(super) fn devices_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let disabled = self.busy() || self.devices.is_none() || self.cloud_form.dirty(cx);
        let controls = div()
            .flex()
            .flex_wrap()
            .gap_2()
            .child(
                Button::new("management-pair-device")
                    .label(anynote_core::tr!("management.capture.generate_code"))
                    .disabled(disabled)
                    .on_click(cx.listener(|this, _, window, cx| this.pair_device(window, cx))),
            )
            .child(
                Button::new("management-refresh-devices")
                    .ghost()
                    .icon(IconName::RefreshCw)
                    .accessibility_label(anynote_core::tr!("management.capture.refresh"))
                    .disabled(
                        self.busy() || self.current_target().is_none() || self.cloud_form.dirty(cx),
                    )
                    .on_click(cx.listener(|this, _, window, cx| this.refresh_devices(window, cx))),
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

#[cfg(all(test, feature = "ui-tests"))]
mod tests;
