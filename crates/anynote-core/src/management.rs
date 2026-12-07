//! Typed management commands and presentation data shared by the backend and GPUI.
use crate::backend::{TaskRecord, TaskStatus};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use uuid::Uuid;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    Overview,
    AttachRestored {
        path: PathBuf,
    },
    Integrity {
        notebook: String,
    },
    CleanupPreview {
        notebook: String,
        keep: usize,
        days: u32,
    },
    CleanupApply {
        notebook: String,
        plan: String,
    },
    CleanupRecover {
        notebook: String,
        plan: String,
    },
    CleanupPurge {
        notebook: String,
        plan: String,
    },
    ConfigureLocal {
        directory: PathBuf,
    },
    LocalContents {
        target: String,
        offset: usize,
    },
    LocalBackup {
        target: String,
    },
    LocalVerify {
        target: String,
        notebook: String,
    },
    LocalRestore {
        target: String,
        notebook: String,
        destination: PathBuf,
    },
    LocalRestoreBatch {
        target: String,
        batch: String,
        destination: PathBuf,
    },
    CloudRestoreBatch {
        connection: String,
        batch: String,
        destination: PathBuf,
    },
    ArchiveRestore {
        archive: PathBuf,
        destination: PathBuf,
    },
    SaveConnection {
        name: String,
        endpoint: String,
        token: String,
    },
    TestConnection {
        connection: String,
    },
    Discover {
        connection: String,
        cursor: Option<String>,
    },
    SyncCloudAll {
        connection: String,
    },
    BackupCloudAll {
        connection: String,
    },
    CloudBackup {
        target: String,
    },
    CloudStatus {
        target: String,
    },
    CloudRestore {
        connection: String,
        notebook: String,
        lineage: String,
        generation: String,
        destination: PathBuf,
    },
    WriterPreview {
        target: String,
    },
    WriterTakeover {
        target: String,
        head: String,
        epoch: u64,
        request: String,
    },
    WriterResume {
        target: String,
    },
    RetentionSave {
        target: String,
        keep: u16,
        days: u16,
        weeks: u16,
        months: u16,
    },
    RetentionPreview {
        target: String,
    },
    RetentionApply {
        target: String,
        plan: String,
    },
    RetentionResume {
        target: String,
    },
    RetentionRecover {
        target: String,
        plan: String,
    },
    Maintenance {
        target: String,
    },
    Devices {
        connection: String,
    },
    PairDevice {
        target: String,
    },
    RevokeDevice {
        connection: String,
        device: String,
    },
    ConsumeCaptures {
        target: String,
    },
}
impl Operation {
    pub fn title(&self) -> &'static str {
        match self {
            Self::ConfigureLocal { .. } => tr!("management.save_backup_directory"),
            Self::SyncCloudAll { .. } => tr!("management.sync_now"),
            Self::BackupCloudAll { .. } => tr!("management.back_up_to_cloud"),
            Self::Overview => tr!("management.refresh_backup_view"),
            Self::AttachRestored { .. } => tr!("management.register_restored_notebook"),
            Self::Integrity { .. } => tr!("management.check_notebook_integrity"),
            Self::CleanupPreview { .. } => tr!("management.preview_local_cleanup"),
            Self::CleanupApply { .. } => tr!("management.quarantine_expired_snapshots"),
            Self::CleanupRecover { .. } => tr!("backend.recover_quarantined_snapshots"),
            Self::CleanupPurge { .. } => tr!("management.permanently_delete_quarantined_snapshots"),
            Self::LocalContents { .. } => tr!("management.browse_local_backups"),
            Self::LocalBackup { .. } => tr!("management.back_up_to_local_disk"),
            Self::LocalVerify { .. } => tr!("management.verify_local_backup"),
            Self::LocalRestore { .. } | Self::LocalRestoreBatch { .. } => {
                tr!("management.restore_from_local_backup")
            }
            Self::ArchiveRestore { .. } => tr!("management.restore_from_archive"),
            Self::SaveConnection { .. } => tr!("management.save_cloud_connection"),
            Self::TestConnection { .. } => tr!("management.test_cloud_connection"),
            Self::Discover { .. } => tr!("management.browse_cloud_backups"),
            Self::CloudBackup { .. } => tr!("management.back_up_to_cloud"),
            Self::CloudStatus { .. } => tr!("management.view_cloud_backup_status"),
            Self::CloudRestore { .. } | Self::CloudRestoreBatch { .. } => {
                tr!("management.restore_from_cloud_backup")
            }
            Self::WriterPreview { .. } => tr!("management.view_cloud_writer"),
            Self::WriterTakeover { .. } => tr!("management.take_over_cloud_writes"),
            Self::WriterResume { .. } => tr!("management.review_write_takeover_result"),
            Self::RetentionSave { .. } => tr!("management.save_cloud_retention_policy"),
            Self::RetentionPreview { .. } => tr!("management.preview_cloud_cleanup"),
            Self::RetentionApply { .. } => tr!("management.run_cloud_cleanup"),
            Self::RetentionResume { .. } => tr!("management.resume_confirmed_cloud_cleanup"),
            Self::RetentionRecover { .. } => tr!("management.recover_cloud_maintenance_task"),
            Self::Maintenance { .. } => tr!("management.check_cloud_maintenance"),
            Self::Devices { .. } => tr!("management.view_capture_devices"),
            Self::PairDevice { .. } => tr!("management.pair_capture_device"),
            Self::RevokeDevice { .. } => tr!("management.revoke_capture_device"),
            Self::ConsumeCaptures { .. } => tr!("management.receive_captured_content"),
        }
    }
    pub fn confirmation(&self) -> Option<String> {
        Some(match self {
            Self::CleanupApply { notebook, plan } => {
                tr!(
                    "management.move_the_snapshots_in_preview_for_notebook_to_quarantine",
                    notebook = notebook,
                    plan = plan
                )
            }
            Self::CleanupPurge { notebook, plan } => {
                tr!(
                    "management.permanently_delete_the_files_in_quarantine_for_notebook_this",
                    notebook = notebook,
                    plan = plan
                )
            }
            Self::WriterTakeover { target, epoch, .. } => tr!(
                "management.take_over_cloud_writes_for_target_current_version_other",
                target = target,
                epoch = epoch
            ),
            Self::RetentionApply { target, plan } => tr!(
                "management.run_cleanup_plan_for_target_only_the_previewed_versions",
                target = target,
                plan = plan
            ),
            Self::RetentionRecover { target, plan } => {
                tr!(
                    "management.resume_confirmed_cloud_cleanup_plan_for_target",
                    target = target,
                    plan = plan
                )
            }
            Self::RevokeDevice { device, .. } => {
                tr!(
                    "management.revoke_capture_access_for_device_it_will_need_to",
                    device = device
                )
            }
            Self::LocalRestoreBatch { destination, .. }
            | Self::CloudRestoreBatch { destination, .. } => tr!(
                "management.after_verification_restore_all_notebooks_in_this_backup_to",
                destination.display()
            ),
            Self::LocalRestore { destination, .. }
            | Self::ArchiveRestore { destination, .. }
            | Self::CloudRestore { destination, .. } => tr!(
                "management.after_verification_create_a_new_notebook_at_the_source",
                destination.display()
            ),
            _ => return None,
        })
    }
    /// Retry only operations whose services reconcile durable identity or are read-only.
    pub fn retryable(&self) -> bool {
        matches!(
            self,
            Self::Overview
                | Self::Integrity { .. }
                | Self::LocalBackup { .. }
                | Self::LocalVerify { .. }
                | Self::TestConnection { .. }
                | Self::Discover { .. }
                | Self::CloudBackup { .. }
                | Self::BackupCloudAll { .. }
                | Self::SyncCloudAll { .. }
                | Self::CloudStatus { .. }
                | Self::CloudRestore { .. }
                | Self::WriterPreview { .. }
                | Self::WriterResume { .. }
                | Self::RetentionResume { .. }
                | Self::Maintenance { .. }
                | Self::Devices { .. }
                | Self::ConsumeCaptures { .. }
        )
    }
    pub fn durable(&self) -> bool {
        !matches!(self, Self::SaveConnection { .. } | Self::PairDevice { .. })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum ManagementCommand {
    Start {
        operation: Operation,
        confirmed: bool,
    },
    Jobs,
    Retry {
        task: Uuid,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReportAction {
    label: String,
    operation: Operation,
}
impl ReportAction {
    pub fn new(label: impl Into<String>, operation: Operation) -> Self {
        Self {
            label: label.into(),
            operation,
        }
    }
    pub fn label(&self) -> &str {
        &self.label
    }
    pub fn operation(&self) -> &Operation {
        &self.operation
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Report {
    summary: String,
    lines: Vec<(String, String)>,
    actions: Vec<ReportAction>,
    choices: Vec<Choice>,
    backups: Vec<BackupVersion>,
    progress: Option<(usize, usize)>,
}
impl Report {
    pub fn new(summary: impl Into<String>) -> Self {
        Self {
            summary: summary.into(),
            ..Default::default()
        }
    }
    pub fn with_progress(mut self, completed: usize, total: usize) -> Self {
        self.progress = Some((completed.min(total), total));
        self
    }
    pub fn progress(&self) -> Option<(usize, usize)> {
        self.progress
    }
    pub fn with_summary(mut self, summary: impl Into<String>) -> Self {
        self.summary = summary.into();
        self
    }
    pub fn line(mut self, label: impl Into<String>, value: impl ToString) -> Self {
        self.lines.push((label.into(), value.to_string()));
        self
    }
    pub fn action(mut self, label: impl Into<String>, operation: Operation) -> Self {
        self.actions.push(ReportAction::new(label, operation));
        self
    }
    pub fn choice(mut self, choice: Choice) -> Self {
        self.choices.push(choice);
        self
    }
    pub fn choices(&self) -> &[Choice] {
        &self.choices
    }
    pub fn backup(mut self, backup: BackupVersion) -> Self {
        self.backups.push(backup);
        self
    }
    pub fn backups(&self) -> &[BackupVersion] {
        &self.backups
    }
    pub fn compact(&mut self) {
        self.lines.truncate(3);
        self.actions.retain(|a| {
            matches!(
                a.operation,
                Operation::CleanupRecover { .. }
                    | Operation::CleanupPurge { .. }
                    | Operation::WriterResume { .. }
                    | Operation::RetentionResume { .. }
                    | Operation::AttachRestored { .. }
            )
        });
        self.choices.clear();
        self.backups.clear();
    }
    pub fn summary(&self) -> &str {
        &self.summary
    }
    pub fn lines(&self) -> &[(String, String)] {
        &self.lines
    }
    pub fn actions(&self) -> &[ReportAction] {
        &self.actions
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct JobDetails {
    connection_save: bool,
    task: TaskRecord,
    title: String,
    operation: Option<Operation>,
    report: Report,
    cancel_requested: bool,
}
impl JobDetails {
    pub fn new(task: TaskRecord, operation: &Operation) -> Self {
        Self {
            task,
            connection_save: matches!(operation, Operation::SaveConnection { .. }),
            title: operation.title().into(),
            operation: operation.durable().then(|| operation.clone()),
            report: Report::new(tr!("management.waiting_for_service")),
            cancel_requested: false,
        }
    }
    pub fn is_connection_save(&self) -> bool {
        self.connection_save
    }
    pub fn task(&self) -> &TaskRecord {
        &self.task
    }
    pub fn title(&self) -> &str {
        &self.title
    }
    pub fn operation(&self) -> Option<&Operation> {
        self.operation.as_ref()
    }
    pub fn report(&self) -> &Report {
        &self.report
    }
    pub fn cancel_requested(&self) -> bool {
        self.cancel_requested
    }
    pub fn request_cancel(&mut self) {
        self.cancel_requested = true;
    }
    pub fn update(&mut self, task: TaskRecord, report: Report) {
        self.task = task;
        self.report = report;
    }
    pub fn progress(&mut self, report: Report) {
        self.report = report;
    }
    pub fn sync_task(&mut self, task: TaskRecord) {
        self.task = task;
    }
    pub fn persisted(&self, compact: bool) -> Self {
        let mut saved = self.clone();
        if self.operation.is_none() {
            saved.report = Report::new(tr!(
                "management.sensitive_results_are_only_shown_in_this_session_run"
            ));
        }
        if compact {
            saved.report.compact();
        }
        saved
    }
    pub fn can_retry(&self) -> bool {
        matches!(
            self.task.status(),
            TaskStatus::Failed | TaskStatus::Cancelled | TaskStatus::Interrupted
        ) && self.operation.as_ref().is_some_and(Operation::retryable)
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum ManagementReply {
    Started(TaskRecord),
    Jobs(Vec<JobDetails>),
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum ChoiceKind {
    Connection,
    LocalTarget,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Choice {
    id: String,
    name: String,
    kind: ChoiceKind,
    target: Option<TargetDetails>,
}
impl Choice {
    pub fn new(id: impl Into<String>, name: impl Into<String>, kind: ChoiceKind) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            kind,
            target: None,
        }
    }
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn kind(&self) -> &ChoiceKind {
        &self.kind
    }
    pub fn with_target(mut self, target: TargetDetails) -> Self {
        self.target = Some(target);
        self
    }
    pub fn target(&self) -> Option<&TargetDetails> {
        self.target.as_ref()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TargetDetails {
    location: String,
    status: String,
}
impl TargetDetails {
    pub fn new(location: impl Into<String>, status: impl Into<String>) -> Self {
        Self {
            location: location.into(),
            status: status.into(),
        }
    }
    pub fn location(&self) -> &str {
        &self.location
    }
    pub fn status(&self) -> &str {
        &self.status
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BackupVersion {
    name: String,
    created_at: String,
    bytes: Option<u64>,
    restore: Operation,
    status: TaskStatus,
    notebooks: usize,
}
impl BackupVersion {
    pub fn new(name: impl Into<String>, created_at: impl Into<String>, restore: Operation) -> Self {
        Self {
            name: name.into(),
            created_at: created_at.into(),
            bytes: None,
            restore,
            status: TaskStatus::Completed,
            notebooks: 1,
        }
    }
    pub fn with_status(mut self, status: TaskStatus) -> Self {
        self.status = status;
        self
    }
    pub fn status(&self) -> TaskStatus {
        self.status
    }
    pub fn with_notebooks(mut self, notebooks: usize) -> Self {
        self.notebooks = notebooks;
        self
    }
    pub fn notebooks(&self) -> usize {
        self.notebooks
    }
    pub fn with_bytes(mut self, bytes: u64) -> Self {
        self.bytes = Some(bytes);
        self
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn created_at(&self) -> &str {
        &self.created_at
    }
    pub fn bytes(&self) -> Option<u64> {
        self.bytes
    }
    pub fn restore(&self) -> &Operation {
        &self.restore
    }
}
