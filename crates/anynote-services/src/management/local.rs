use super::*;
use crate::local_backup::{Checkpoint, LocalBackupService, NativeVolumes, Observer};
impl Manager<'_> {
    pub(super) fn execute_local(&mut self, operation: Operation) -> CloudResult<Outcome> {
        use Operation::*;
        let purge = matches!(operation, Operation::CleanupPurge { .. });
        let report = match operation {
            AttachRestored { path } => {
                let meta = self
                    .queue
                    .submit(move |catalog| catalog.attach_directory(&path))?
                    .wait()?;
                Report::new("已恢复的笔记本已登记到工作区").line("笔记本", meta.name)
            }
            LocalContents { target, offset } => {
                let t = self.local(&target)?;
                let batches = crate::local_backup::list_batches(&t.target, &NativeVolumes)
                    .map_err(local_error)?;
                let mut report = Report::new(format!("{} 次本地备份", batches.len()));
                for batch in batches.iter().skip(offset).take(25) {
                    let complete =
                        crate::local_backup::batch_complete(&t.target, batch, &NativeVolumes)
                            .map_err(local_error)?;
                    report = report.backup(
                        BackupVersion::new(
                            "手动备份",
                            &batch.set.created_at,
                            LocalRestoreBatch {
                                target: target.clone(),
                                batch: batch.set.id.clone(),
                                destination: PathBuf::new(),
                            },
                        )
                        .with_notebooks(batch.set.notebooks.len())
                        .with_status(if complete {
                            TaskStatus::Completed
                        } else {
                            TaskStatus::Interrupted
                        }),
                    );
                }
                if offset + 25 < batches.len() {
                    report = report.action(
                        "下一页",
                        LocalContents {
                            target,
                            offset: offset + 25,
                        },
                    );
                }
                report
            }
            Integrity { notebook } => {
                let temporary = self.temporary()?;
                let cancel = self.cancel.storage.clone();
                (self.progress)(Report::new("正在捕获一致切面并检查数据库和资源"));
                let mut cut = self
                    .queue
                    .submit(move |s| s.capture_snapshot(&notebook, &temporary, &cancel))?
                    .wait()?;
                cut.prepare(SnapshotMode::Preservation, &self.cancel.storage)?;
                ReadonlyNotebook::open(cut.path(), Some(cut.notebook_id()))?.integrity_check()?;
                Report::new("完整性检查通过")
            }
            CleanupPreview {
                notebook,
                keep,
                days,
            } => {
                let id = notebook.clone();
                let p = self
                    .queue
                    .submit(move |s| s.preview_cleanup(&id, keep, days))?
                    .wait()?;
                let mut r = Report::new(format!(
                    "可隔离 {} 份快照，共 {} 字节。预览 5 分钟内有效。",
                    p.files.len(),
                    p.bytes
                ));
                for f in p.files.iter().take(200) {
                    r = r.line(&f.path, format!("{} 字节", f.size));
                }
                if !p.files.is_empty() {
                    r = r.action(
                        "隔离这些快照",
                        CleanupApply {
                            notebook,
                            plan: p.id,
                        },
                    );
                }
                r
            }
            CleanupApply { notebook, plan } => {
                let id = notebook.clone();
                let p = plan.clone();
                // Save the recovery identity before mutation, including failure/partial rollback.
                (self.progress)(Report::new("正在隔离快照").action(
                    "恢复隔离快照",
                    CleanupRecover {
                        notebook: notebook.clone(),
                        plan: plan.clone(),
                    },
                ));
                match self
                    .queue
                    .submit(move |s| s.apply_cleanup(&id, &p, true))?
                    .wait()
                {
                    Ok(r) => Report::new(format!(
                        "已隔离 {} 份快照（{} 字节），尚未永久删除。",
                        r.quarantined, r.bytes
                    ))
                    .action(
                        "恢复隔离快照",
                        CleanupRecover {
                            notebook: notebook.clone(),
                            plan: plan.clone(),
                        },
                    )
                    .action("永久删除隔离快照", CleanupPurge { notebook, plan }),
                    Err(e) => {
                        return Ok(Outcome::new(
                            TaskStatus::Failed,
                            Report::new(format!("隔离未完成：{e}。保留回执供恢复。"))
                                .action("恢复隔离快照", CleanupRecover { notebook, plan }),
                        ));
                    }
                }
            }
            CleanupRecover { notebook, plan } | CleanupPurge { notebook, plan } => {
                let id = notebook.clone();
                let path = self.queue.submit(move |s| s.notebook_path(&id))?.wait()?;
                if purge {
                    let r = purge_cleanup(&path, &notebook, &plan, true)?;
                    let report = Report::new(format!(
                        "已释放 {} 字节；剩余 {} 个文件。",
                        r.reclaimed_bytes,
                        r.pending.len()
                    ));
                    if let Some(error) = r.error {
                        return Ok(Outcome::new(
                            TaskStatus::Failed,
                            report
                                .line("失败原因", error)
                                .action("恢复剩余快照", CleanupRecover { notebook, plan }),
                        ));
                    }
                    report
                } else {
                    Report::new(format!(
                        "已恢复 {} 份快照",
                        recover_cleanup(&path, &notebook, &plan)?
                    ))
                }
            }
            ConfigureLocal { directory } => {
                let sources = self
                    .books()?
                    .into_iter()
                    .map(|b| b.path)
                    .chain(std::iter::once(self.directory.join("workspace")))
                    .collect::<Vec<_>>();
                let target =
                    crate::local_backup::initialize_target(&directory, &sources, &NativeVolumes)
                        .map_err(local_error)?;
                self.settings.local = Some(LocalTarget {
                    name: "本地备份".into(),
                    target,
                });
                self.save()?;
                Report::new("备份目录已保存")
            }
            LocalBackup { target } => return self.backup_local(&target),
            LocalVerify { target, notebook } => {
                let t = self.local(&target)?;
                let r = LocalBackupService::default()
                    .verify(
                        &t.target,
                        &notebook,
                        &self.temporary()?,
                        &self.cancel.storage,
                        &NativeVolumes,
                    )
                    .map_err(local_error)?;
                let mut report = Report::new(format!(
                    "校验{}：{} / {} 个文件",
                    if r.status == "passed" {
                        "通过"
                    } else {
                        "未通过"
                    },
                    r.verified_files,
                    r.checked_files
                ))
                .line("数据库", &r.database_check);
                for issue in r.issues.iter().take(200) {
                    report = report.line(&issue.path, &issue.message);
                }
                return Ok(Outcome::new(
                    if r.status == "passed" {
                        TaskStatus::Completed
                    } else if r.status == "interrupted" {
                        TaskStatus::Cancelled
                    } else {
                        TaskStatus::Failed
                    },
                    report,
                ));
            }
            LocalRestoreBatch {
                target,
                batch,
                destination,
            } => {
                let t = self.local(&target)?;
                let batch = crate::local_backup::open_batch(&t.target, &batch, &NativeVolumes)
                    .map_err(local_error)?;
                ensure(
                    crate::local_backup::batch_complete(&t.target, &batch, &NativeVolumes)
                        .map_err(local_error)?,
                    "BACKUP_SET_INCOMPLETE",
                )?;
                let source = batch.target(&t.target).map_err(local_error)?;
                let mut report = Report::new("正在恢复备份");
                for (ix, notebook) in batch.set.notebooks.iter().enumerate() {
                    (self.progress)(report.clone().with_progress(ix, batch.set.notebooks.len()));
                    let result = LocalBackupService::default()
                        .restore(
                            &source,
                            notebook,
                            &destination,
                            &self.cancel.storage,
                            &NativeVolumes,
                        )
                        .map_err(local_error);
                    let outcome = match result {
                        Ok(meta) => self.restored_outcome(&destination, &meta),
                        Err(e) => {
                            return Ok(Outcome::new(
                                if e.cancelled() {
                                    TaskStatus::Cancelled
                                } else {
                                    TaskStatus::Failed
                                },
                                report
                                    .with_summary("恢复未全部完成，已恢复的笔记本已保留")
                                    .line("错误", error_message(&e)),
                            ));
                        }
                    };
                    for (label, value) in outcome.report().lines() {
                        report = report.line(label, value);
                    }
                    for action in outcome.report().actions() {
                        report = report.action(action.label(), action.operation().clone());
                    }
                    if outcome.status() != TaskStatus::Completed {
                        return Ok(Outcome::new(
                            outcome.status(),
                            report.with_summary("恢复未全部完成，已恢复的笔记本已保留"),
                        ));
                    }
                }
                return Ok(Outcome::new(
                    TaskStatus::Completed,
                    report
                        .with_summary("本次备份已恢复")
                        .with_progress(batch.set.notebooks.len(), batch.set.notebooks.len()),
                ));
            }
            LocalRestore {
                target,
                notebook,
                destination,
            } => {
                let t = self.local(&target)?;
                let meta = LocalBackupService::default()
                    .restore(
                        &t.target,
                        &notebook,
                        &destination,
                        &self.cancel.storage,
                        &NativeVolumes,
                    )
                    .map_err(local_error)?;
                return Ok(self.restored_outcome(&destination, &meta));
            }
            ArchiveRestore {
                archive,
                destination,
            } => {
                let meta =
                    crate::archive::import_archive(&archive, &destination, &self.cancel.storage)?;
                return Ok(self.restored_outcome(&destination, &meta));
            }
            _ => return Err(CloudError::new("INVALID_OPERATION")),
        };
        Ok(Outcome::new(TaskStatus::Completed, report))
    }
    pub(super) fn restored_outcome(&self, destination: &Path, meta: &NotebookMeta) -> Outcome {
        let path = destination.join(&meta.id);
        let report = Report::new("备份已恢复为新笔记本")
            .line("笔记本", &meta.name)
            .line("位置", path.display());
        match self.register_restored(destination, meta) {
            Ok(()) => Outcome::new(TaskStatus::Completed, report),
            Err(e) => Outcome::new(
                TaskStatus::Interrupted,
                report
                    .line(
                        "登记未完成",
                        format!("{}；新库已保存，请勿重复恢复。", e.code),
                    )
                    .action("登记已恢复笔记本", Operation::AttachRestored { path }),
            ),
        }
    }
    pub(super) fn register_restored(
        &self,
        destination: &Path,
        meta: &NotebookMeta,
    ) -> CloudResult<()> {
        let path = destination.join(&meta.id);
        self.queue
            .submit(move |catalog| {
                catalog.refresh_catalog()?;
                catalog.attach_directory(&path)
            })?
            .wait()?;
        Ok(())
    }
    pub(super) fn backup_local(&self, target: &str) -> CloudResult<Outcome> {
        let t = self.local(target)?;
        let books = self.books()?;
        ensure(!books.is_empty(), "NOTEBOOK_SELECTION")?;
        let set = crate::backup_set::BackupSet::new(books.iter().map(|b| b.id.clone()).collect())?;
        let batch = crate::local_backup::create_batch(&t.target, set, &NativeVolumes)
            .map_err(local_error)?;
        let batch_target = batch.target(&t.target).map_err(local_error)?;
        let mut service = LocalBackupService::default();
        let temporary = self.temporary()?;
        let mut report = Report::new("正在备份全部笔记本");
        let mut status = TaskStatus::Completed;
        let mut completed = 0;
        for (ix, book) in books.iter().enumerate() {
            let notebook = &book.id;
            (self.progress)(report.clone().with_progress(ix * 6, books.len() * 6));
            let mut observer = Progress {
                progress: self.progress,
                notebook: &book.name,
                completed: ix,
                total: books.len(),
            };
            let result = service.backup_observed(
                &batch_target,
                self.queue,
                notebook,
                &temporary,
                &self.cancel.storage,
                &NativeVolumes,
                &mut observer,
            );
            report = match result {
                Ok(r) => {
                    completed += 1;
                    report.line(
                        &book.name,
                        format!(
                            "已提交 · 复制 {} 字节 · {}",
                            r.copied_bytes,
                            if r.pending_cleanup {
                                "旧文件清理待续"
                            } else {
                                "完成"
                            }
                        ),
                    )
                }
                Err(e) => {
                    status = match e.code.as_str() {
                        "CANCELLED" if status != TaskStatus::Failed => TaskStatus::Cancelled,
                        "TARGET_OFFLINE" if status != TaskStatus::Failed => TaskStatus::Interrupted,
                        _ => TaskStatus::Failed,
                    };
                    report.line(&book.name, format!("{}：{}", e.code, e.message))
                }
            };
            if self.cancel.storage.check().is_err() {
                if ix + 1 < books.len() {
                    if status != TaskStatus::Failed {
                        status = TaskStatus::Cancelled;
                    }
                    for remaining in &books[ix + 1..] {
                        report = report.line(&remaining.name, "未执行（已取消）");
                    }
                }
                break;
            }
        }
        let summary = match status {
            TaskStatus::Completed => "全部笔记本本地备份已完成",
            TaskStatus::Cancelled => "本地备份已取消，已提交的备份已保留",
            _ => "本地备份未全部完成，请检查失败的笔记本后重试",
        };
        Ok(Outcome::new(
            status,
            report
                .with_summary(summary)
                .with_progress(completed * 6, books.len() * 6),
        ))
    }
}
struct Progress<'a> {
    progress: &'a dyn Fn(Report),
    notebook: &'a str,
    completed: usize,
    total: usize,
}
impl Observer for Progress<'_> {
    fn checkpoint(&mut self, point: Checkpoint) -> crate::local_backup::Result<()> {
        let stage = match point {
            Checkpoint::PendingWritten => "已记录备份计划",
            Checkpoint::BeforeFileWrite => "正在复制文件",
            Checkpoint::FilesWritten => "正在校验文件",
            Checkpoint::BeforeManifest => "正在提交备份",
            Checkpoint::ManifestPublished => "备份已提交",
            Checkpoint::BeforeCleanup => "正在清理旧备份文件",
        };
        let fraction = match point {
            Checkpoint::PendingWritten => 0,
            Checkpoint::BeforeFileWrite => 1,
            Checkpoint::FilesWritten => 2,
            Checkpoint::BeforeManifest => 3,
            Checkpoint::ManifestPublished => 4,
            Checkpoint::BeforeCleanup => 5,
        };
        (self.progress)(
            Report::new(stage)
                .line("笔记本", self.notebook)
                .with_progress(self.completed * 6 + fraction, self.total * 6),
        );
        Ok(())
    }
}
