//! Backend management adapter. One admitted job owns configuration; notebook writes
//! still use the application's existing WriteQueue. TaskHistory remains host-owned.
mod cloud;
mod local;
use crate::{cloud::*, credentials::SecretStore};
use anynote_core::{backend::TaskStatus, management::*};
use anynote_storage::{notebook::*, runtime_state::RuntimeState};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tokio_util::sync::CancellationToken;

#[derive(Clone, Default)]
pub struct ManagementCancellation {
    storage: Cancellation,
    network: CancellationToken,
}
impl ManagementCancellation {
    pub fn cancel(&self) {
        self.storage.cancel();
        self.network.cancel();
    }
}
pub struct Outcome {
    status: TaskStatus,
    report: Report,
}
impl Outcome {
    pub fn new(status: TaskStatus, report: Report) -> Self {
        Self { status, report }
    }
    pub fn status(&self) -> TaskStatus {
        self.status
    }
    pub fn report(&self) -> &Report {
        &self.report
    }
}
#[derive(Clone, Serialize, Deserialize)]
struct LocalTarget {
    name: String,
    target: crate::local_backup::Target,
}
#[derive(Clone, Serialize, Deserialize)]
struct CloudTarget {
    id: String,
    name: String,
    identity: TransferIdentity,
}
#[derive(Default, Serialize, Deserialize)]
struct Settings {
    local: Option<LocalTarget>,
    cloud: Vec<CloudTarget>,
}
const SETTINGS: &str = "management.settings.v2";
struct Manager<'a> {
    directory: &'a Path,
    queue: &'a WriteQueue,
    state: RuntimeState,
    settings: Settings,
    vault: &'a dyn SecretStore,
    cancel: &'a ManagementCancellation,
    progress: &'a dyn Fn(Report),
}
fn local_error(e: crate::local_backup::Error) -> CloudError {
    CloudError::new(&e.code)
}
impl Manager<'_> {
    fn save(&self) -> CloudResult<()> {
        self.state
            .write(SETTINGS, &serde_json::to_vec(&self.settings)?)?;
        Ok(())
    }
    fn temporary(&self) -> CloudResult<PathBuf> {
        let path = self.directory.join("management.temporary");
        std::fs::create_dir_all(&path)?;
        Ok(path)
    }
    fn books(&self) -> CloudResult<Vec<CatalogEntry>> {
        Ok(self
            .queue
            .submit(|catalog| {
                let mut entries = catalog.catalog_entries()?;
                for entry in &mut entries {
                    if let Ok(book) = catalog.notebook(&entry.id) {
                        entry.metadata = Some(book.read().metadata().clone());
                        entry.name = book.read().metadata().name.clone();
                        entry.unavailable = false;
                        entry.error = None;
                    }
                }
                Ok(entries)
            })?
            .wait()?)
    }
    fn local(&self, id: &str) -> CloudResult<LocalTarget> {
        self.settings
            .local
            .iter()
            .find(|t| t.target.id == id)
            .cloned()
            .ok_or_else(|| CloudError::new("TARGET_NOT_FOUND"))
    }
    fn cloud(&self, id: &str) -> CloudResult<CloudTarget> {
        self.settings
            .cloud
            .iter()
            .find(|t| t.id == id)
            .cloned()
            .ok_or_else(|| CloudError::new("TARGET_NOT_FOUND"))
    }
    fn client(&self, id: &str) -> CloudResult<CloudClient> {
        let connection = recovery_connections(&self.state)?
            .into_iter()
            .find(|c| c.id == id)
            .ok_or_else(|| CloudError::new("CONNECTION_NOT_FOUND"))?;
        CloudClient::from_vault(connection, self.vault)
    }
    fn overview(&self) -> CloudResult<Report> {
        let mut report = Report::default();
        if let Some(t) = &self.settings.local {
            let status = t.target.status(&crate::local_backup::NativeVolumes);
            report = report.choice(
                Choice::new(
                    &t.target.id,
                    anynote_core::tr!("management.local_backup"),
                    ChoiceKind::LocalTarget,
                )
                .with_target(TargetDetails::new(
                    t.target.path.display().to_string(),
                    status.message,
                )),
            );
        }
        for c in recovery_connections(&self.state)? {
            report = report.choice(
                Choice::new(
                    &c.id,
                    anynote_core::tr!("management.cloud_backup"),
                    ChoiceKind::Connection,
                )
                .with_target(TargetDetails::new(
                    &c.endpoint,
                    anynote_core::tr!("management.configured"),
                )),
            );
        }
        Ok(report)
    }
    async fn execute(&mut self, operation: Operation) -> CloudResult<Outcome> {
        use Operation::*;
        self.cancel.storage.check()?;
        let report = match operation.clone() {
            Overview => self.overview()?,
            AttachRestored { .. }
            | LocalContents { .. }
            | Integrity { .. }
            | CleanupPreview { .. }
            | CleanupApply { .. }
            | CleanupRecover { .. }
            | CleanupPurge { .. }
            | ConfigureLocal { .. }
            | LocalBackup { .. }
            | LocalVerify { .. }
            | LocalRestoreBatch { .. }
            | LocalRestore { .. }
            | ArchiveRestore { .. } => return self.execute_local(operation),
            _ => return self.execute_cloud(operation).await,
        };
        Ok(Outcome::new(TaskStatus::Completed, report))
    }
}

/// Called on a dedicated backend worker, never on the GPUI or pipe dispatch thread.
pub fn execute(
    directory: &Path,
    queue: &WriteQueue,
    operation: Operation,
    confirmed: bool,
    cancel: &ManagementCancellation,
    vault: &dyn SecretStore,
    progress: &dyn Fn(Report),
) -> Outcome {
    let run = || -> CloudResult<Outcome> {
        if operation.confirmation().is_some() && !confirmed {
            return Err(CloudError::new("CONFIRMATION_REQUIRED"));
        }
        let state = RuntimeState::open(&directory.join("management"))?;
        let settings: Settings = state
            .read(SETTINGS)?
            .map(|b| serde_json::from_slice(&b))
            .transpose()?
            .unwrap_or_default();
        if settings.cloud.len() > 1000 {
            return Err(CloudError::new("TARGET_LIMIT"));
        }
        let mut manager = Manager {
            directory,
            queue,
            state,
            settings,
            vault,
            cancel,
            progress,
        };
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(manager.execute(operation))
    };
    match run() {
        Ok(outcome) => outcome,
        Err(e) => Outcome::new(
            if e.cancelled() {
                TaskStatus::Cancelled
            } else if e.code == "TARGET_OFFLINE" {
                TaskStatus::Interrupted
            } else {
                TaskStatus::Failed
            },
            Report::new(error_message(&e))
                .line(anynote_core::tr!("management.error_code"), &e.code),
        ),
    }
}
fn error_message(e: &CloudError) -> &'static str {
    match e.code.as_str() {
        "SYNC_CONFLICT" | "SYNC_CONFLICT_OR_INVALID_REFERENCES" => {
            anynote_core::tr!("management.sync_conflict")
        }
        "SYNC_UNSUPPORTED" => anynote_core::tr!("management.sync_unsupported"),
        "BACKUP_SETS_UNSUPPORTED" => {
            anynote_core::tr!("management.this_cloud_service_does_not_support_full_backups_yet")
        }
        "BACKUP_SET_INCOMPLETE" => {
            anynote_core::tr!("management.this_backup_is_incomplete_and_cannot_be_fully_restored")
        }
        "BACKUP_SET_NOT_FOUND" => anynote_core::tr!("management.backup_not_found_refresh_the_list"),
        "BACKUP_SET_INVALID" | "BACKUP_DISCOVERY_INCOMPLETE" => {
            anynote_core::tr!("management.could_not_fully_read_or_verify_the_backup_check")
        }
        "CANCELLED" => {
            anynote_core::tr!("management.task_cancelled_committed_results_are_preserved")
        }
        "TARGET_OFFLINE" => anynote_core::tr!(
            "management.backup_disk_disconnected_connect_the_original_disk_and_try"
        ),
        "CREDENTIAL_UNAVAILABLE" | "TOKEN" => anynote_core::tr!(
            "management.could_not_read_credentials_unlock_the_system_credential_store"
        ),
        "NETWORK" | "NETWORK_TIMEOUT" => anynote_core::tr!(
            "management.network_connection_failed_check_the_connection_and_retry_unfinished"
        ),
        "CONFIRMATION_REQUIRED" => {
            anynote_core::tr!("management.review_the_details_and_confirm_this_operation_first")
        }
        "WRITER_REBIND_REQUIRED" => {
            anynote_core::tr!("management.write_identity_changed_review_the_takeover_result")
        }
        "TARGET_NOT_FOUND" => {
            anynote_core::tr!("management.backup_destination_changed_refresh_and_select_it_again")
        }
        _ if matches!(e.status, Some(401 | 403)) => {
            anynote_core::tr!(
                "management.cloud_connection_permissions_changed_check_token_permissions_and_add"
            )
        }
        _ => anynote_core::tr!(
            "management.operation_incomplete_check_the_destination_permissions_and_error_code"
        ),
    }
}
