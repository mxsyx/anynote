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
                Report::new(anynote_core::tr!(
                    "management.restored_notebook_registered_in_workspace"
                ))
                .line(anynote_core::tr!("workspace.notebook"), meta.name)
            }
            LocalContents { target, offset } => {
                let t = self.local(&target)?;
                let batches = crate::local_backup::list_batches(&t.target, &NativeVolumes)
                    .map_err(local_error)?;
                let mut report =
                    Report::new(anynote_core::tr!("management.local_backups", batches.len()));
                for batch in batches.iter().skip(offset).take(25) {
                    let complete =
                        crate::local_backup::batch_complete(&t.target, batch, &NativeVolumes)
                            .map_err(local_error)?;
                    report = report.backup(
                        BackupVersion::new(
                            anynote_core::tr!("management.manual_backup"),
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
                        anynote_core::tr!("workspace.next_page"),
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
                (self.progress)(Report::new(anynote_core::tr!(
                    "management.capturing_a_consistent_snapshot_and_checking_database_and_resources"
                )));
                let mut cut = self
                    .queue
                    .submit(move |s| s.capture_snapshot(&notebook, &temporary, &cancel))?
                    .wait()?;
                cut.prepare(SnapshotMode::Preservation, &self.cancel.storage)?;
                ReadonlyNotebook::open(cut.path(), Some(cut.notebook_id()))?.integrity_check()?;
                Report::new(anynote_core::tr!("management.integrity_check_passed"))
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
                let mut r = Report::new(anynote_core::tr!(
                    "management.snapshots_to_quarantine_bytes_this_preview_is_valid_for",
                    p.files.len(),
                    p.bytes
                ));
                for f in p.files.iter().take(200) {
                    r = r.line(&f.path, anynote_core::tr!("management.bytes", f.size));
                }
                if !p.files.is_empty() {
                    r = r.action(
                        anynote_core::tr!("management.quarantine_these_snapshots"),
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
                (self.progress)(
                    Report::new(anynote_core::tr!("management.quarantining_snapshots")).action(
                        anynote_core::tr!("backend.recover_quarantined_snapshots"),
                        CleanupRecover {
                            notebook: notebook.clone(),
                            plan: plan.clone(),
                        },
                    ),
                );
                match self
                    .queue
                    .submit(move |s| s.apply_cleanup(&id, &p, true))?
                    .wait()
                {
                    Ok(r) => Report::new(anynote_core::tr!("management.quarantined_snapshots_bytes_they_have_not_been_permanently_deleted",
                        r.quarantined, r.bytes
                    ))
                    .action(
                        anynote_core::tr!("backend.recover_quarantined_snapshots"),
                        CleanupRecover {
                            notebook: notebook.clone(),
                            plan: plan.clone(),
                        },
                    )
                    .action(anynote_core::tr!("management.permanently_delete_quarantined_snapshots"), CleanupPurge { notebook, plan }),
                    Err(e) => {
                        return Ok(Outcome::new(
                            TaskStatus::Failed,
                            Report::new(anynote_core::tr!("management.quarantine_incomplete_receipt_retained_for_recovery", e = e))
                                .action(anynote_core::tr!("backend.recover_quarantined_snapshots"), CleanupRecover { notebook, plan }),
                        ));
                    }
                }
            }
            CleanupRecover { notebook, plan } | CleanupPurge { notebook, plan } => {
                let id = notebook.clone();
                let path = self.queue.submit(move |s| s.notebook_path(&id))?.wait()?;
                if purge {
                    let r = purge_cleanup(&path, &notebook, &plan, true)?;
                    let report = Report::new(anynote_core::tr!(
                        "management.freed_bytes_files_remain",
                        r.reclaimed_bytes,
                        r.pending.len()
                    ));
                    if let Some(error) = r.error {
                        return Ok(Outcome::new(
                            TaskStatus::Failed,
                            report
                                .line(anynote_core::tr!("management.failure_reason"), error)
                                .action(
                                    anynote_core::tr!("management.recover_remaining_snapshots"),
                                    CleanupRecover { notebook, plan },
                                ),
                        ));
                    }
                    report
                } else {
                    Report::new(anynote_core::tr!(
                        "management.recovered_snapshots",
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
                    name: anynote_core::tr!("management.local_backup").into(),
                    target,
                });
                self.save()?;
                Report::new(anynote_core::tr!("management.backup_directory_saved"))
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
                let mut report = Report::new(anynote_core::tr!(
                    "management.verification_files",
                    if r.status == "passed" {
                        anynote_core::tr!("management.passed")
                    } else {
                        anynote_core::tr!("management.failed_578")
                    },
                    r.verified_files,
                    r.checked_files
                ))
                .line(anynote_core::tr!("management.database"), &r.database_check);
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
                let mut report = Report::new(anynote_core::tr!("management.restoring_backup"));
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
                                    .with_summary(anynote_core::tr!("management.restore_incomplete_restored_notebooks_are_preserved"))
                                    .line(anynote_core::tr!("management.error"), error_message(&e)),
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
                            report.with_summary(anynote_core::tr!(
                                "management.restore_incomplete_restored_notebooks_are_preserved"
                            )),
                        ));
                    }
                }
                return Ok(Outcome::new(
                    TaskStatus::Completed,
                    report
                        .with_summary(anynote_core::tr!("management.backup_restored"))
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
        let report = Report::new(anynote_core::tr!(
            "management.backup_restored_as_a_new_notebook"
        ))
        .line(anynote_core::tr!("workspace.notebook"), &meta.name)
        .line(anynote_core::tr!("management.location"), path.display());
        match self.register_restored(destination, meta) {
            Ok(()) => Outcome::new(TaskStatus::Completed, report),
            Err(e) => Outcome::new(
                TaskStatus::Interrupted,
                report
                    .line(
                        anynote_core::tr!("management.registration_incomplete"),
                        anynote_core::tr!(
                            "management.the_new_notebook_is_saved_do_not_restore_it",
                            e.code
                        ),
                    )
                    .action(
                        anynote_core::tr!("management.register_restored_notebook"),
                        Operation::AttachRestored { path },
                    ),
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
        let mut report = Report::new(anynote_core::tr!("management.backing_up_all_notebooks"));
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
                        anynote_core::tr!(
                            "management.committed_copied_bytes",
                            r.copied_bytes,
                            if r.pending_cleanup {
                                anynote_core::tr!("management.old_file_cleanup_pending")
                            } else {
                                anynote_core::tr!("workspace.done")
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
                        report = report.line(
                            &remaining.name,
                            anynote_core::tr!("management.skipped_cancelled"),
                        );
                    }
                }
                break;
            }
        }
        let summary = match status {
            TaskStatus::Completed => {
                anynote_core::tr!("management.local_backup_of_all_notebooks_completed")
            }
            TaskStatus::Cancelled => anynote_core::tr!(
                "management.local_backup_cancelled_committed_backups_are_preserved"
            ),
            _ => anynote_core::tr!(
                "management.local_backup_incomplete_check_the_failed_notebooks_and_try"
            ),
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
            Checkpoint::PendingWritten => anynote_core::tr!("management.backup_plan_recorded"),
            Checkpoint::BeforeFileWrite => anynote_core::tr!("management.copying_files"),
            Checkpoint::FilesWritten => anynote_core::tr!("management.verifying_files"),
            Checkpoint::BeforeManifest => anynote_core::tr!("management.committing_backup"),
            Checkpoint::ManifestPublished => anynote_core::tr!("management.backup_committed"),
            Checkpoint::BeforeCleanup => {
                anynote_core::tr!("management.cleaning_up_old_backup_files")
            }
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
                .line(anynote_core::tr!("workspace.notebook"), self.notebook)
                .with_progress(self.completed * 6 + fraction, self.total * 6),
        );
        Ok(())
    }
}
