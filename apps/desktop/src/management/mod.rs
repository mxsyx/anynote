//! Local backup and cloud synchronization consume backend progress and typed reports.
mod confirmation;
mod devices;
mod forms;
mod history;
mod render;
mod sync_history;
mod targets;
use crate::{
    backend_client::{BackendClient, Response},
    backend_session::BackendSession,
};
use anynote_core::{backend::*, management::*};
use gpui_kit::{
    App, AppContext, Context, Entity, FocusHandle, IntoElement, ParentElement, Styled, Window,
    actions,
    component::{
        WindowExt,
        button::{Button, ButtonVariants},
    },
};
use std::time::Duration;
use uuid::Uuid;
actions!(management, [OpenManagement]);
pub fn install_actions(cx: &mut App) {
    crate::workspace::shortcuts::bind_defaults(cx, |s| s.id() == "app.backup");
    cx.on_action(|_: &OpenManagement, cx| {
        let _ = open(cx);
    });
}
pub fn open(cx: &mut App) -> gpui_kit::Result<()> {
    if let Some(window) = cx.active_window() {
        window.update(cx, |_, window, cx| {
            open_dialog(window, cx);
        })?;
    }
    Ok(())
}
pub fn open_dialog(window: &mut Window, cx: &mut App) {
    open_page(Page::Cloud, window, cx);
}
pub(crate) fn open_page(page: Page, window: &mut Window, cx: &mut App) {
    if window.has_active_dialog(cx) {
        return;
    }
    let view = cx.new(|cx| {
        let mut view = ManagementView::new(window, cx);
        view.page = page;
        view
    });
    window.open_dialog(cx, move |dialog, window, cx| {
        let compact = view.read(cx).confirmation.is_some();
        let cancel = view.clone();
        let submit = view.clone();
        dialog
            .centered()
            .width(window.rem_size() * if compact { 35. } else { 60. })
            .p_0()
            .gap_0()
            .close_button(false)
            .overlay_closable(false)
            .entrance(gpui_kit::component::dialog::DialogEntrance::None)
            .on_cancel(move |_, window, cx| cancel.update(cx, |view, cx| !view.back(window, cx)))
            .on_ok(move |_, window, cx| {
                submit.update(cx, |view, cx| view.submit_surface(window, cx));
                false
            })
            .content({
                let view = view.clone();
                move |content, _, _| content.p_0().gap_0().child(view.clone())
            })
    });
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Page {
    Local,
    Cloud,
    Devices,
}
pub struct ManagementView {
    client: Option<BackendClient>,
    focus: FocusHandle,
    triggers: std::collections::HashMap<String, FocusHandle>,
    page: Page,
    jobs: Vec<JobDetails>,
    overview: Report,
    selected: Option<Uuid>,
    error: String,
    history: Entity<gpui_kit::component::list::ListState<history::BackupHistory>>,
    sync_records: Entity<gpui_kit::component::list::ListState<sync_history::SyncHistory>>,
    submitting: bool,
    polling: bool,
    report_page: usize,
    action_page: usize,
    selected_target: Option<String>,
    cloud_form: forms::Form,
    confirmation: Option<confirmation::Confirmation>,
    devices: Option<devices::CaptureDevices>,
    return_focus: Option<FocusHandle>,
    _poll: gpui_kit::Task<()>,
}
impl ManagementView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let client = cx
            .try_global::<BackendSession>()
            .map(|s| s.client().clone());
        let focus = cx.focus_handle();
        let poll = cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(600))
                    .await;
                if this
                    .update_in(cx, |this, window, cx| this.refresh(window, cx))
                    .is_err()
                {
                    break;
                }
            }
        });
        let owner = cx.weak_entity();
        let history = cx.new(|cx| {
            gpui_kit::component::list::ListState::new(
                history::BackupHistory::new(owner),
                window,
                cx,
            )
            .searchable(false)
            .selectable(false)
        });
        let sync_records = cx.new(|cx| {
            gpui_kit::component::list::ListState::new(sync_history::SyncHistory::new(), window, cx)
                .searchable(false)
                .selectable(false)
        });
        let mut view = Self {
            client,
            focus,
            triggers: Default::default(),
            page: Page::Local,
            jobs: vec![],
            overview: Report::default(),
            selected: None,
            error: String::new(),
            history,
            sync_records,
            submitting: false,
            polling: false,
            report_page: 0,
            action_page: 0,
            selected_target: None,
            cloud_form: forms::Form::new(window, cx),
            confirmation: None,
            devices: None,
            return_focus: None,
            _poll: poll,
        };
        view.start(Operation::Overview, false, window, cx);
        view
    }
    fn trigger(&mut self, id: &str, cx: &mut Context<Self>) -> FocusHandle {
        self.triggers
            .entry(id.to_owned())
            .or_insert_with(|| cx.focus_handle().tab_stop(true))
            .clone()
    }
    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.polling {
            return;
        }
        if let Some(session) = cx.try_global::<BackendSession>() {
            self.client = Some(session.client().clone());
        }
        let Some(client) = self.client.clone() else {
            self.error = anynote_core::tr!("management.backend_disconnected_try_again").into();
            return;
        };
        self.polling = true;
        cx.spawn_in(window, async move |this, cx| {
            let jobs = request(&client, Command::Management(ManagementCommand::Jobs)).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.polling = false;
                match jobs {
                    Ok(Reply::Management(ManagementReply::Jobs(jobs))) => {
                        if let Some(job) = jobs.iter().rev().find(|j| {
                            matches!(j.operation(), Some(Operation::Overview))
                                && j.task().status() == TaskStatus::Completed
                        }) {
                            if this
                                .jobs
                                .iter()
                                .find(|old| old.task().id() == job.task().id())
                                .is_none_or(|old| old.task().status().is_active())
                            {
                                this.selected_target = None;
                            }
                            this.overview = job.report().clone();
                            this.cloud_form.sync(&this.overview, &jobs, window, cx);
                        }
                        let refresh_overview = jobs.iter().any(|job| {
                            !job.task().status().is_active()
                                && (this.selected == Some(job.task().id())
                                    || this
                                        .jobs
                                        .iter()
                                        .any(|old| old.task().id() == job.task().id()))
                                && this
                                    .jobs
                                    .iter()
                                    .find(|old| old.task().id() == job.task().id())
                                    .is_none_or(|old| old.task().status().is_active())
                                && (job.is_connection_save()
                                    || matches!(
                                        job.operation(),
                                        Some(
                                            Operation::LocalBackup { .. }
                                                | Operation::ConfigureLocal { .. }
                                                | Operation::SyncCloudAll { .. }
                                                | Operation::ResolveSync { .. }
                                                | Operation::LocalRestoreBatch { .. }
                                                | Operation::LocalRestore { .. }
                                                | Operation::ArchiveRestore { .. }
                                        )
                                    ))
                        });
                        this.jobs = jobs;
                        this.sync_history(window, cx);
                        this.sync_records(window, cx);
                        if refresh_overview
                            && !this.jobs.iter().any(|j| j.task().status().is_active())
                        {
                            this.start(Operation::Overview, false, window, cx);
                            cx.notify();
                            return;
                        }
                    }
                    Err(e) => this.error = message(&e).into(),
                    _ => (),
                }
                if this.page == Page::Devices
                    && !this.busy()
                    && this.current_target().is_some_and(|choice| {
                        this.devices
                            .as_ref()
                            .is_none_or(|devices| devices.connection != choice.id())
                    })
                {
                    this.refresh_devices(window, cx);
                }
                if this.selected_target.is_none()
                    && !this.jobs.iter().any(|j| j.task().status().is_active())
                    && let Some(choice) = this.current_target().cloned()
                {
                    this.browse(choice, window, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn start(
        &mut self,
        operation: Operation,
        confirmed: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.submitting {
            return;
        }
        self.send(
            Command::Management(ManagementCommand::Start {
                operation,
                confirmed,
            }),
            window,
            cx,
        );
    }
    fn send(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        if self.submitting {
            return;
        }
        let Some(client) = self.client.clone() else {
            self.error = anynote_core::tr!("management.backend_disconnected_try_again").into();
            cx.notify();
            return;
        };
        let connection_endpoint = match &command {
            Command::Management(ManagementCommand::Start {
                operation: Operation::SaveConnection { endpoint, .. },
                ..
            }) => Some(endpoint.clone()),
            _ => None,
        };
        let pairing = matches!(
            &command,
            Command::Management(ManagementCommand::Start {
                operation: Operation::PairDevice { .. },
                ..
            })
        );
        self.submitting = true;
        self.error.clear();
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = request(&client, command).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.submitting = false;
                match result {
                    Ok(Reply::Management(ManagementReply::Started(task))) => {
                        this.selected = Some(task.id());
                        if pairing && let Some(devices) = &mut this.devices {
                            devices.pairing_job = Some(task.id());
                        }
                        if let Some(endpoint) = connection_endpoint {
                            this.cloud_form.started(task.id(), endpoint);
                        }
                        this.report_page = 0;
                        this.action_page = 0;
                        this.error.clear();
                    }
                    Ok(_) => this.error.clear(),
                    Err(e) => this.error = message(&e).into(),
                }
                this.refresh(window, cx);
                cx.notify();
            });
        })
        .detach();
    }
    fn activate(&mut self, mut operation: Operation, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(operation, Operation::RevokeDevice { .. }) {
            self.confirm_revoke_device(operation, window, cx);
            return;
        }
        if let Operation::LocalRestoreBatch { destination, .. }
        | Operation::LocalRestore { destination, .. } = &mut operation
            && destination.as_os_str().is_empty()
        {
            self.pick_restore(operation, window, cx);
            return;
        }
        if operation.confirmation().is_some() {
            self.return_focus = window.focused(cx);
            self.confirmation = Some(confirmation::Confirmation::new(
                operation,
                &self.jobs,
                self.selected,
            ));
            self.focus.focus(window, cx);
            cx.notify();
        } else {
            self.start(operation, false, window, cx);
        }
    }
    fn pick_restore(&mut self, operation: Operation, window: &mut Window, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(anynote_core::tr!("management.choose_restore_destination").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let selected = prompt.await;
            let _ = this.update_in(cx, |this, window, cx| {
                match selected {
                    Ok(Ok(Some(paths))) if !paths.is_empty() => {
                        let mut operation = operation;
                        match &mut operation {
                            Operation::LocalRestoreBatch { destination, .. }
                            | Operation::LocalRestore { destination, .. }
                            | Operation::ArchiveRestore { destination, .. } => {
                                *destination = paths[0].clone()
                            }
                            _ => return,
                        }
                        this.activate(operation, window, cx);
                    }
                    Ok(Ok(None)) => (),
                    _ => this.error = anynote_core::tr!(
                        "management.could_not_select_restore_directory_check_permissions_and_try"
                    )
                    .into(),
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn reconnect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(session) = cx.try_global::<BackendSession>()
            && session.client().is_connected()
        {
            self.client = Some(session.client().clone());
            self.start(Operation::Overview, false, window, cx);
            return;
        }
        let Some(client) = self.client.clone() else {
            return;
        };
        if !BackendSession::begin_reconnect(cx) {
            return;
        }
        let reconnect = client.reconnect();
        cx.spawn_in(window, async move |this, cx| {
            let result = reconnect.recv().await;
            let _ = this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(Ok(client)) => {
                        BackendSession::end_reconnect(Some(client.clone()), cx);
                        this.client = Some(client);
                        this.start(Operation::Overview, false, window, cx);
                    }
                    _ => {
                        BackendSession::end_reconnect(None, cx);
                        this.error = anynote_core::tr!(
                            "management.could_not_reconnect_close_and_restart_the_app"
                        )
                        .into();
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}
async fn request(client: &BackendClient, command: Command) -> ServiceResult<Reply> {
    match client
        .submit(command, Duration::from_secs(15))?
        .receive()
        .await?
    {
        Response::Reply(reply) => Ok(reply),
        _ => Err(ServiceError::new(ErrorCode::InvalidRequest)),
    }
}
fn message(error: &ServiceError) -> &'static str {
    match error.code() {
        ErrorCode::Busy => {
            anynote_core::tr!("management.another_operation_is_running_wait_and_try_again")
        }
        ErrorCode::Disconnected | ErrorCode::StaleSession => anynote_core::tr!(
            "management.backend_disconnected_reconnect_and_check_the_backup_result"
        ),
        ErrorCode::InvalidRequest => {
            anynote_core::tr!("management.invalid_or_unconfirmed_input_check_the_form")
        }
        ErrorCode::Conflict => {
            anynote_core::tr!("management.task_state_changed_refresh_and_try_again")
        }
        _ => anynote_core::tr!(
            "management.operation_incomplete_check_permissions_connection_and_backup_status"
        ),
    }
}
fn status_name(status: TaskStatus) -> &'static str {
    match status {
        TaskStatus::Running => anynote_core::tr!("management.running"),
        TaskStatus::Committing => anynote_core::tr!("management.submitting"),
        TaskStatus::Completed => anynote_core::tr!("management.completed"),
        TaskStatus::Cancelled => anynote_core::tr!("management.cancelled"),
        TaskStatus::Failed => anynote_core::tr!("management.failed"),
        TaskStatus::Interrupted => anynote_core::tr!("management.interrupted_review_required"),
    }
}
