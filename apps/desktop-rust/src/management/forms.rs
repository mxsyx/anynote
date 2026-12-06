use super::*;
use gpui_kit::{
    SharedString, Subscription,
    component::{
        ActiveTheme,
        form::{Field, Form as FormLayout},
        input::{Input, InputState},
    },
    div,
};

pub(super) struct Form {
    endpoint: Entity<InputState>,
    token: Entity<InputState>,
    saved_endpoint: Option<String>,
    pending: Option<(Uuid, String)>,
    error: String,
    _subscriptions: Vec<Subscription>,
}

impl Form {
    pub(super) fn new(window: &mut Window, cx: &mut Context<ManagementView>) -> Self {
        let endpoint = cx.new(|cx| InputState::new(window, cx));
        let token = cx.new(|cx| {
            let mut input = InputState::new(window, cx);
            input.set_masked(true, window, cx);
            input
        });
        let subscriptions = vec![
            cx.observe(&endpoint, |_, _, cx| cx.notify()),
            cx.observe(&token, |_, _, cx| cx.notify()),
        ];
        Self {
            endpoint,
            token,
            saved_endpoint: None,
            pending: None,
            error: String::new(),
            _subscriptions: subscriptions,
        }
    }

    pub(super) fn sync(
        &mut self,
        overview: &Report,
        jobs: &[JobDetails],
        window: &mut Window,
        cx: &mut Context<ManagementView>,
    ) {
        if self.saved_endpoint.is_none() {
            let endpoint = overview
                .choices()
                .iter()
                .find(|choice| *choice.kind() == ChoiceKind::Connection)
                .and_then(|choice| choice.target())
                .map(|target| target.location())
                .unwrap_or("")
                .to_owned();
            if self.endpoint.read(cx).value().is_empty() {
                self.endpoint.update(cx, |input, cx| {
                    input.set_value(endpoint.clone(), window, cx)
                });
            }
            self.saved_endpoint = Some(endpoint);
        }
        if let Some((id, endpoint)) = &self.pending
            && let Some(job) = jobs
                .iter()
                .find(|job| job.task().id() == *id && !job.task().status().is_active())
        {
            if job.task().status() == TaskStatus::Completed {
                self.saved_endpoint = Some(endpoint.clone());
                self.token
                    .update(cx, |input, cx| input.set_value("", window, cx));
            }
            self.pending = None;
        }
    }

    pub(super) fn started(&mut self, id: Uuid, endpoint: String) {
        self.pending = Some((id, endpoint));
    }

    pub(super) fn saving(&self) -> bool {
        self.pending.is_some()
    }

    pub(super) fn dirty(&self, cx: &App) -> bool {
        self.endpoint.read(cx).value().trim() != self.saved_endpoint.as_deref().unwrap_or("")
            || !self.token.read(cx).value().is_empty()
    }

    fn operation(&self, cx: &App) -> Result<Operation, String> {
        let endpoint = self.endpoint.read(cx).value().trim().to_owned();
        let token = self.token.read(cx).value().trim().to_owned();
        if !endpoint.starts_with("https://") || token.is_empty() {
            return Err(anynote_core::tr!(
                "management.enter_an_https_service_url_and_access_token"
            )
            .into());
        }
        Ok(Operation::SaveConnection {
            name: anynote_core::tr!("management.cloud_backup").into(),
            endpoint,
            token,
        })
    }

    pub(super) fn view(&self, busy: bool, cx: &App) -> gpui_kit::Div {
        let mut fields = FormLayout::new().gap_3();
        for (ix, (label, state)) in [
            (
                anynote_core::tr!("management.service_url_https"),
                &self.endpoint,
            ),
            (anynote_core::tr!("management.access_token"), &self.token),
        ]
        .into_iter()
        .enumerate()
        {
            fields = fields.child(
                Field::new().label(label).child(
                    Input::new(state)
                        .id(SharedString::from(format!("management-field-{ix}")))
                        .aria_label(label)
                        .disabled(busy),
                ),
            );
        }
        let mut view = div().flex().flex_col().gap_3().child(fields);
        if !self.error.is_empty() {
            view = view.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(self.error.clone()),
            );
        }
        view
    }
}

impl ManagementView {
    pub(super) fn submit_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        match self.cloud_form.operation(cx) {
            Ok(operation) => {
                self.cloud_form.error.clear();
                self.start(operation, false, window, cx);
            }
            Err(error) => {
                self.cloud_form.error = error;
                cx.notify();
            }
        }
    }
}
