//! Backend management adapter. One admitted job owns configuration; notebook writes
//! still use the application's existing WriteQueue. TaskHistory remains host-owned.
mod cloud;
mod local;
use crate::{cloud::*, config_migration::credentials::SecretStore};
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
                Choice::new(&t.target.id, "本地备份", ChoiceKind::LocalTarget).with_target(
                    TargetDetails::new(t.target.path.display().to_string(), status.message),
                ),
            );
        }
        for c in recovery_connections(&self.state)? {
            report = report.choice(
                Choice::new(&c.id, "云端备份", ChoiceKind::Connection)
                    .with_target(TargetDetails::new(&c.endpoint, "已配置")),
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
            Report::new(error_message(&e)).line("错误代码", &e.code),
        ),
    }
}
fn error_message(e: &CloudError) -> &'static str {
    match e.code.as_str() {
        "BACKUP_SETS_UNSUPPORTED" => "云服务尚不支持整次备份，请更新云服务后重试。",
        "BACKUP_SET_INCOMPLETE" => "本次备份不完整，无法整次恢复。",
        "BACKUP_SET_NOT_FOUND" => "未找到本次备份，请刷新列表。",
        "BACKUP_SET_INVALID" | "BACKUP_DISCOVERY_INCOMPLETE" => {
            "备份记录无法完整读取或校验，请检查备份和连接后重试。"
        }
        "CANCELLED" => "任务已取消。已提交的结果会保留。",
        "TARGET_OFFLINE" => "备份磁盘未连接。连接原磁盘后重试。",
        "CREDENTIAL_UNAVAILABLE" | "TOKEN" => "无法读取凭据。解锁系统凭据库，或添加新的云连接。",
        "NETWORK" | "NETWORK_TIMEOUT" => "网络连接失败。检查连接后重试，未完成的云传输会保留。",
        "CONFIRMATION_REQUIRED" => "此操作需要先查看详情并确认。",
        "WRITER_REBIND_REQUIRED" => "写入身份已改变。请核对接管结果。",
        "TARGET_NOT_FOUND" => "备份目标已变化。刷新管理页后重新选择。",
        _ if matches!(e.status, Some(401 | 403)) => {
            "云连接权限已改变。检查令牌权限并添加有效连接。"
        }
        _ => "操作未完成。检查目标、权限及错误代码；可重试的任务会显示重试按钮。",
    }
}
