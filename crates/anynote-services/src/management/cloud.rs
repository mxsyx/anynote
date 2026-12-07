use super::*;
impl Manager<'_> {
    pub(super) async fn execute_cloud(&mut self, operation: Operation) -> CloudResult<Outcome> {
        use Operation::*;
        let cancel = &self.cancel.network;
        let report = match operation {
            SaveConnection {
                name,
                endpoint,
                token,
            } => {
                let token = zeroize::Zeroizing::new(token);
                let connection = RecoveryConnection {
                    id: recovery_connections(&self.state)?
                        .into_iter()
                        .find(|c| c.endpoint == endpoint)
                        .map(|c| c.id)
                        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
                    name,
                    endpoint,
                    allow_insecure: false,
                };
                // Test before persisting so permission errors remain actionable in the form.
                CloudClient::new(connection.clone(), &token)?
                    .test(cancel)
                    .await?;
                save_recovery_connection(&self.state, self.vault, connection.clone(), &token)?;
                Report::new(anynote_core::tr!(
                    "management.cloud_connection_saved_token_stored_in_system_credential_store"
                ))
                .line(anynote_core::tr!("management.connection"), connection.name)
            }
            TestConnection { connection } => {
                let caps = self.client(&connection)?.test(cancel).await?;
                Report::new(anynote_core::tr!("management.cloud_connection_available")).line(
                    anynote_core::tr!("management.capture_devices"),
                    if caps.has("capture-v1") {
                        anynote_core::tr!("management.supported")
                    } else {
                        anynote_core::tr!(
                            "management.not_supported_by_this_service_backups_remain_available"
                        )
                    },
                )
            }
            Discover { connection, cursor } => {
                let offset = cursor
                    .as_deref()
                    .unwrap_or("0")
                    .parse::<usize>()
                    .map_err(|_| CloudError::new("INVALID_CURSOR"))?;
                let batches = self.cloud_batches(&connection).await?;
                let mut report =
                    Report::new(anynote_core::tr!("management.cloud_backups", batches.len()));
                for batch in batches.iter().skip(offset).take(25) {
                    report = report.backup(
                        BackupVersion::new(
                            anynote_core::tr!("management.manual_backup"),
                            &batch.set.created_at,
                            CloudRestoreBatch {
                                connection: connection.clone(),
                                batch: batch.set.id.clone(),
                                destination: PathBuf::new(),
                            },
                        )
                        .with_notebooks(batch.set.notebooks.len())
                        .with_bytes(batch.members.iter().map(|m| m.database_bytes).sum())
                        .with_status(if batch.complete() {
                            TaskStatus::Completed
                        } else {
                            TaskStatus::Interrupted
                        }),
                    );
                }
                if offset + 25 < batches.len() {
                    report = report.action(
                        anynote_core::tr!("workspace.next_page"),
                        Discover {
                            connection,
                            cursor: Some((offset + 25).to_string()),
                        },
                    );
                }
                report
            }
            CloudRestoreBatch {
                connection,
                batch,
                destination,
            } => {
                let batches = self.cloud_batches(&connection).await?;
                let batch = batches
                    .into_iter()
                    .find(|b| b.set.id == batch)
                    .ok_or_else(|| CloudError::new("BACKUP_SET_NOT_FOUND"))?;
                ensure(batch.complete(), "BACKUP_SET_INCOMPLETE")?;
                let mut report = Report::new(anynote_core::tr!("management.restoring_backup"));
                for (ix, member) in batch.members.iter().enumerate() {
                    (self.progress)(report.clone().with_progress(ix, batch.members.len()));
                    let outcome = match self
                        .restore_cloud(
                            &connection,
                            &member.notebook_id,
                            &member.lineage_id,
                            &member.id,
                            &destination,
                        )
                        .await
                    {
                        Ok(outcome) => outcome,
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
                        .with_progress(batch.members.len(), batch.members.len()),
                ));
            }
            SyncCloudAll { connection } => return self.sync_cloud_all(&connection).await,
            BackupCloudAll { connection } => return self.backup_cloud_all(&connection).await,
            CloudBackup { target } => self.backup_cloud(&target).await?,
            CloudRestore {
                connection,
                notebook,
                lineage,
                generation,
                destination,
            } => {
                return self
                    .restore_cloud(&connection, &notebook, &lineage, &generation, &destination)
                    .await;
            }
            Devices { connection } => {
                let devices = self.client(&connection)?.capture_devices(cancel).await?;
                let mut r = Report::new(anynote_core::tr!(
                    "management.capture_devices_608",
                    devices.len()
                ));
                for d in devices {
                    r = r.line(
                        &d.id,
                        anynote_core::tr!(
                            "management.notebook_expires",
                            d.notebook_id,
                            if d.revoked == 0 {
                                anynote_core::tr!("management.available")
                            } else {
                                anynote_core::tr!("management.revoked")
                            },
                            d.expires_at
                        ),
                    );
                    if d.revoked == 0 {
                        r = r.action(
                            anynote_core::tr!("management.revoke", d.id),
                            RevokeDevice {
                                connection: connection.clone(),
                                device: d.id,
                            },
                        );
                    }
                }
                r
            }
            RevokeDevice { connection, device } => {
                let client = self.client(&connection)?;
                ensure(
                    client
                        .capture_devices(cancel)
                        .await?
                        .iter()
                        .any(|d| d.id == device && d.revoked == 0),
                    "DEVICE_CHANGED",
                )?;
                client.revoke_capture_device(&device, cancel).await?;
                Report::new(anynote_core::tr!(
                    "management.device_capture_access_revoked"
                ))
            }
            RetentionSave {
                target,
                keep,
                days,
                weeks,
                months,
            } => {
                self.cloud(&target)?;
                save_remote_retention(
                    &self.state,
                    &target,
                    &RetentionPolicy {
                        keep,
                        calendar: CalendarRetention {
                            daily_days: days,
                            weekly_weeks: weeks,
                            monthly_months: months,
                        },
                    },
                )?;
                Report::new(anynote_core::tr!(
                    "management.retention_policy_saved_preview_and_confirmation_are_still_required"
                ))
            }
            other => self.cloud_target_operation(other).await?,
        };
        Ok(Outcome::new(TaskStatus::Completed, report))
    }
    async fn cloud_target_operation(&mut self, operation: Operation) -> CloudResult<Report> {
        use Operation::*;
        let target = match &operation {
            CloudStatus { target }
            | WriterPreview { target }
            | WriterTakeover { target, .. }
            | WriterResume { target }
            | RetentionPreview { target }
            | RetentionApply { target, .. }
            | RetentionResume { target }
            | RetentionRecover { target, .. }
            | Maintenance { target }
            | PairDevice { target }
            | ConsumeCaptures { target } => target.clone(),
            _ => return Err(CloudError::new("INVALID_OPERATION")),
        };
        let t = self.cloud(&target)?;
        let client = self.client(&t.identity.connection_id)?;
        let mut session = TransferSession::open(self.directory, t.identity.clone())?;
        let cancel = &self.cancel.network;
        Ok(match operation {
            CloudStatus { .. } => {
                let c = session.cursor()?;
                let mut r = Report::new(anynote_core::tr!("management.local_cloud_backup_state"))
                    .line(
                        anynote_core::tr!("management.last_confirmed_version"),
                        &c.last_generation,
                    )
                    .line(
                        anynote_core::tr!("management.confirmed_sequence"),
                        c.last_ack_seq,
                    )
                    .line(
                        anynote_core::tr!("management.unconfirmed_version"),
                        c.pending_generation
                            .as_deref()
                            .unwrap_or(anynote_core::tr!("document_editor.none")),
                    );
                if c.pending_generation.is_some() {
                    r = r.action(
                        anynote_core::tr!("management.verify_and_resume_upload"),
                        CloudBackup {
                            target: target.clone(),
                        },
                    );
                }
                if pending_takeover(&session)?.is_some() {
                    r = r.action(
                        anynote_core::tr!("management.review_takeover_result"),
                        WriterResume {
                            target: target.clone(),
                        },
                    );
                }
                if let Some(p) = pending_retention(&session)? {
                    r = r.line(
                        anynote_core::tr!("management.cleanup_plan"),
                        format!("{} · {:?}", p.plan_id, p.phase),
                    );
                    if p.phase != RetentionPhase::Planned {
                        r = r.action(
                            anynote_core::tr!("management.resume_confirmed_cleanup"),
                            RetentionResume { target },
                        );
                    }
                }
                r
            }
            WriterPreview { .. } => {
                let w = remote_writer(&client, &session, cancel).await?;
                let mut r = Report::new(if w.owns(&t.identity) {
                    anynote_core::tr!("management.this_device_can_write_to_the_cloud")
                } else {
                    anynote_core::tr!("management.another_device_can_write_to_the_cloud")
                })
                .line(anynote_core::tr!("management.device"), &w.device_id)
                .line(anynote_core::tr!("management.version"), w.writer_epoch)
                .line(anynote_core::tr!("management.latest_backup"), &w.head);
                if !w.owns(&t.identity) {
                    r = r.action(
                        anynote_core::tr!("management.take_over_cloud_writes"),
                        WriterTakeover {
                            target,
                            head: w.head,
                            epoch: w.writer_epoch,
                            request: uuid::Uuid::new_v4().to_string(),
                        },
                    );
                }
                r
            }
            WriterTakeover {
                head,
                epoch,
                request,
                ..
            } => {
                let outcome = takeover_writer(
                    &client,
                    &mut session,
                    &TakeoverRequest {
                        request_id: request,
                        expected_head: head,
                        expected_writer_epoch: epoch,
                    },
                    true,
                    cancel,
                )
                .await?;
                self.rebind_writer(&target, outcome)?
            }
            WriterResume { .. } => {
                let outcome = resume_takeover(&client, &mut session, cancel).await?;
                self.rebind_writer(&target, outcome)?
            }
            RetentionPreview { .. } => {
                let policy = remote_retention_policy(&self.state, &target)?;
                let p = preview_retention(&client, &mut session, &policy, cancel).await?;
                let mut r = Report::new(anynote_core::tr!(
                    "management.versions_to_delete_estimated_bytes_freed_protected_versions_grace",
                    p.remove.len(),
                    p.reclaim_bytes,
                    p.protected.len(),
                    p.grace_hours
                ));
                for v in p.remove.iter().take(200) {
                    r = r.line(&v.id, format!("{} · {}", v.created_at, v.status));
                }
                if p.remove.len() > 200 {
                    r = r.line(
                        anynote_core::tr!("management.remaining_versions"),
                        anynote_core::tr!("management.more_versions_narrow_the_retention_policy_and_preview_again",
                            p.remove.len() - 200
                        ),
                    );
                } else {
                    r = r.action(
                        anynote_core::tr!("management.run_this_cleanup_plan"),
                        RetentionApply { target, plan: p.id },
                    );
                }
                r
            }
            RetentionApply { plan, .. } => retention_report(
                &target,
                apply_retention(&client, &mut session, &plan, true, cancel).await?,
            ),
            RetentionResume { .. } => retention_report(
                &target,
                resume_retention(&client, &mut session, cancel).await?,
            ),
            RetentionRecover { plan, .. } => retention_report(
                &target,
                recover_retention(&client, &mut session, &plan, true, cancel).await?,
            ),
            Maintenance { .. } => {
                let d = maintenance_diagnostics(&client, &session, cancel).await?;
                let state = remote_retention_state(&client, &session, cancel).await?;
                let mut r = Report::new(if d.notebook_locked {
                    anynote_core::tr!("management.cloud_maintenance_in_progress")
                } else {
                    anynote_core::tr!("management.cloud_is_currently_unlocked")
                });
                if let Some(p) = state.active_plan {
                    r = r
                        .line(anynote_core::tr!("management.active_plan"), &p.id)
                        .action(
                            anynote_core::tr!("management.recover_maintenance_task"),
                            RetentionRecover {
                                target: target.clone(),
                                plan: p.id,
                            },
                        );
                }
                if let Some(p) = d.plan {
                    r = r
                        .line(
                            anynote_core::tr!("management.objects_processed"),
                            p.object_cursor,
                        )
                        .line(
                            anynote_core::tr!("management.versions_processed"),
                            p.generation_cursor,
                        );
                }
                r
            }
            PairDevice { .. } => {
                let p = client
                    .pair_capture_device(&t.identity.notebook_id, &t.identity.lineage_id, cancel)
                    .await?;
                Report::new(anynote_core::tr!(
                    "management.enter_the_pairing_code_in_the_capture_extension_generate"
                ))
                .line(anynote_core::tr!("management.pairing_code"), p.code)
                .line(anynote_core::tr!("management.expires"), p.expires_at)
            }
            ConsumeCaptures { .. } => {
                let count = consume_captures(
                    &client,
                    &session,
                    self.queue,
                    &t.identity.notebook_id,
                    &self.temporary()?,
                    cancel,
                )
                .await?;
                Report::new(anynote_core::tr!(
                    "management.captured_items_received_they_will_be_marked_as_backed",
                    count = count
                ))
            }
            _ => return Err(CloudError::new("INVALID_OPERATION")),
        })
    }
    fn rebind_writer(&mut self, target: &str, outcome: TakeoverOutcome) -> CloudResult<Report> {
        let t = self
            .settings
            .cloud
            .iter_mut()
            .find(|t| t.id == target)
            .ok_or_else(|| CloudError::new("TARGET_NOT_FOUND"))?;
        t.identity = outcome.identity;
        self.save()?;
        Ok(Report::new(anynote_core::tr!(
            "management.this_device_now_owns_cloud_writes_you_can_resume"
        )))
    }
    fn ensure_cloud_target(
        &mut self,
        connection: &str,
        book: &CatalogEntry,
    ) -> CloudResult<String> {
        let id = book.id.clone();
        let revision = self
            .queue
            .submit(move |s| s.notebook(&id)?.lease_revision())?
            .wait()?;
        let c = recovery_connections(&self.state)?
            .into_iter()
            .find(|c| c.id == connection)
            .ok_or_else(|| CloudError::new("CONNECTION_NOT_FOUND"))?;
        if let Some(t) = self.settings.cloud.iter().find(|t| {
            t.identity.connection_id == connection
                && t.identity.notebook_id == book.id
                && t.identity.lineage_id == revision.lineage_id
                && t.identity.endpoint == c.endpoint
        }) {
            return Ok(t.id.clone());
        }
        let device_key = "management.device.id";
        let device = match self.state.read(device_key)? {
            Some(b) => serde_json::from_slice(&b)?,
            None => {
                let id = uuid::Uuid::new_v4().to_string();
                self.state.write(device_key, &serde_json::to_vec(&id)?)?;
                id
            }
        };
        let target = CloudTarget {
            id: uuid::Uuid::new_v4().to_string(),
            name: book.name.clone(),
            identity: TransferIdentity {
                connection_id: connection.into(),
                endpoint: c.endpoint,
                notebook_id: book.id.clone(),
                lineage_id: revision.lineage_id,
                direction: Direction::Upload,
                writer: Some(WriterIdentity {
                    device_id: device,
                    epoch: 1,
                }),
            },
        };
        target.identity.validate()?;
        let id = target.id.clone();
        self.settings.cloud.push(target);
        self.save()?;
        Ok(id)
    }
    async fn restore_cloud(
        &self,
        connection: &str,
        notebook: &str,
        lineage: &str,
        generation: &str,
        destination: &Path,
    ) -> CloudResult<Outcome> {
        ensure(
            destination.is_absolute() && destination.is_dir(),
            "RESTORE_DESTINATION",
        )?;
        let c = recovery_connections(&self.state)?
            .into_iter()
            .find(|c| c.id == connection)
            .ok_or_else(|| CloudError::new("CONNECTION_NOT_FOUND"))?;
        let client = CloudClient::from_vault(c.clone(), self.vault)?;
        let identity = TransferIdentity {
            connection_id: connection.into(),
            endpoint: c.endpoint,
            notebook_id: notebook.into(),
            lineage_id: lineage.into(),
            direction: Direction::Download,
            writer: None,
        };
        let mut session = TransferSession::open(self.directory, identity)?;
        let meta = restore(
            &client,
            &mut session,
            generation,
            destination,
            &self.cancel.network,
        )
        .await?;
        Ok(self.restored_outcome(destination, &meta))
    }
    async fn cloud_batches(&self, connection: &str) -> CloudResult<Vec<CloudBatch>> {
        let client = self.client(connection)?;
        let mut cursor = None;
        let mut seen = std::collections::BTreeSet::new();
        let mut batches = std::collections::BTreeMap::<String, CloudBatch>::new();
        loop {
            let page = client
                .discover(cursor.as_deref(), &self.cancel.network)
                .await?;
            ensure(page.warnings.is_empty(), "BACKUP_DISCOVERY_INCOMPLETE")?;
            for member in page.backups {
                let Some(set) = member.backup_set.clone() else {
                    continue;
                };
                set.validate()?;
                ensure(
                    set.notebooks.contains(&member.notebook_id),
                    "BACKUP_SET_INVALID",
                )?;
                let batch = batches.entry(set.id.clone()).or_insert_with(|| CloudBatch {
                    set: set.clone(),
                    members: vec![],
                });
                ensure(
                    batch.set == set
                        && !batch
                            .members
                            .iter()
                            .any(|m| m.notebook_id == member.notebook_id),
                    "BACKUP_SET_INVALID",
                )?;
                batch.members.push(member);
            }
            cursor = page.cursor;
            let Some(next) = &cursor else { break };
            ensure(
                seen.len() < 1000 && seen.insert(next.clone()),
                "BACKUP_LIMIT",
            )?;
        }
        let mut batches: Vec<_> = batches.into_values().collect();
        batches.sort_by(|a, b| {
            b.set
                .created_at
                .cmp(&a.set.created_at)
                .then(b.set.id.cmp(&a.set.id))
        });
        Ok(batches)
    }
    async fn sync_cloud_all(&mut self, connection: &str) -> CloudResult<Outcome> {
        let client = self.client(connection)?;
        ensure(
            client
                .test(&self.cancel.network)
                .await?
                .has("record-sync-v1"),
            "SYNC_UNSUPPORTED",
        )?;
        let books = self.books()?;
        let remote = synchronized_notebooks(&client, &self.cancel.network).await?;
        let mut report = Report::new(anynote_core::tr!("management.sync_completed"));
        let mut status = TaskStatus::Completed;
        for book in &books {
            (self.progress)(
                Report::new(anynote_core::tr!("management.syncing"))
                    .line(anynote_core::tr!("workspace.notebook"), &book.name),
            );
            match synchronize_notebook(
                &client,
                self.queue,
                self.directory,
                &book.id,
                &self.cancel.network,
            )
            .await
            {
                Ok(()) => {
                    report = report.line(&book.name, anynote_core::tr!("management.sync_completed"))
                }
                Err(e) => {
                    status = if e.cancelled() {
                        TaskStatus::Cancelled
                    } else {
                        TaskStatus::Failed
                    };
                    report = report.line(&book.name, format!("{} ({})", error_message(&e), e.code));
                    if e.cancelled() {
                        break;
                    }
                }
            }
        }
        for id in remote
            .iter()
            .filter(|id| !books.iter().any(|book| &book.id == *id))
        {
            if self.cancel.network.is_cancelled() {
                status = TaskStatus::Cancelled;
                break;
            }
            match download_synced_notebook(
                &client,
                self.queue,
                self.directory,
                id,
                &self.cancel.network,
            )
            .await
            {
                Ok(()) => report = report.line(id, anynote_core::tr!("management.sync_completed")),
                Err(e) => {
                    status = if e.cancelled() {
                        TaskStatus::Cancelled
                    } else {
                        TaskStatus::Failed
                    };
                    report = report.line(id, format!("{} ({})", error_message(&e), e.code));
                }
            }
        }
        if status != TaskStatus::Completed {
            report = report.with_summary(anynote_core::tr!("management.sync_incomplete"));
        }
        Ok(Outcome::new(status, report))
    }
    async fn backup_cloud_all(&mut self, connection: &str) -> CloudResult<Outcome> {
        ensure(
            self.client(connection)?
                .test(&self.cancel.network)
                .await?
                .has("backup-sets-v1"),
            "BACKUP_SETS_UNSUPPORTED",
        )?;
        let books = self.books()?;
        ensure(!books.is_empty(), "NOTEBOOK_SELECTION")?;
        let set = crate::backup_set::BackupSet::new(books.iter().map(|b| b.id.clone()).collect())?;
        let mut completed = 0;
        let mut report = Report::new(anynote_core::tr!(
            "management.cloud_backup_of_all_notebooks_completed"
        ));
        let mut status = TaskStatus::Completed;
        for (ix, book) in books.iter().enumerate() {
            if self.cancel.network.is_cancelled() {
                if status == TaskStatus::Completed {
                    status = TaskStatus::Cancelled;
                }
                for remaining in &books[ix..] {
                    report = report.line(
                        &remaining.name,
                        anynote_core::tr!("management.skipped_cancelled"),
                    );
                }
                break;
            }
            let target = self.ensure_cloud_target(connection, book);
            let progress = |stage: Report| {
                (self.progress)(
                    stage
                        .line(anynote_core::tr!("workspace.notebook"), &book.name)
                        .with_progress(ix, books.len()),
                );
            };
            let result = match &target {
                Ok(target) => self.upload_cloud(target, &progress, Some(&set)).await,
                Err(e) => Err(CloudError::new(&e.code)),
            };
            match result {
                Ok(done) => {
                    completed += 1;
                    report = report.line(&book.name, done.summary());
                }
                Err(e) => {
                    status = if e.cancelled() && status != TaskStatus::Failed {
                        TaskStatus::Cancelled
                    } else {
                        TaskStatus::Failed
                    };
                    report = report.line(&book.name, format!("{}：{}", error_message(&e), e.code));
                    if let Ok(target) = target {
                        report = report.action(
                            anynote_core::tr!("management.view_write_access_for", book.name),
                            Operation::WriterPreview { target },
                        );
                    }
                }
            }
        }
        let summary = match status {
            TaskStatus::Completed => {
                anynote_core::tr!("management.cloud_backup_of_all_notebooks_completed")
            }
            TaskStatus::Cancelled => anynote_core::tr!(
                "management.cloud_backup_cancelled_committed_backups_are_preserved"
            ),
            _ => anynote_core::tr!(
                "management.cloud_backup_incomplete_check_the_failed_notebooks_and_try"
            ),
        };
        Ok(Outcome::new(
            status,
            report
                .with_summary(summary)
                .with_progress(completed, books.len()),
        ))
    }
    pub(super) async fn backup_cloud(&self, target: &str) -> CloudResult<Report> {
        self.upload_cloud(target, self.progress, None).await
    }
    async fn upload_cloud(
        &self,
        target: &str,
        progress: &dyn Fn(Report),
        backup_set: Option<&crate::backup_set::BackupSet>,
    ) -> CloudResult<Report> {
        let t = self.cloud(target)?;
        let client = self.client(&t.identity.connection_id)?;
        let mut session = TransferSession::open(self.directory, t.identity.clone())?;
        // Finish an older immutable upload before capturing this manual backup's generation.
        if backup_set.is_some() && session.cursor()?.pending_generation.is_some() {
            resume_upload(&client, &mut session, &self.cancel.network).await?;
        }
        if session.cursor()?.pending_generation.is_none() {
            (progress)(Report::new(anynote_core::tr!(
                "management.capturing_cloud_backup_snapshot"
            )));
            let caps = client.test(&self.cancel.network).await?;
            let pending = if caps.has("capture-v1") {
                client
                    .pending_capture_acks(
                        &t.identity.notebook_id,
                        &t.identity.lineage_id,
                        &self.cancel.network,
                    )
                    .await?
            } else {
                Vec::new()
            };
            let temporary = self.temporary()?;
            let notebook = t.identity.notebook_id.clone();
            let cancel = self.cancel.storage.clone();
            let mut frozen = self
                .queue
                .submit(move |s| s.capture_snapshot(&notebook, &temporary, &cancel))?
                .wait()?;
            let head = session.cursor()?.last_generation;
            let now: chrono::DateTime<chrono::Utc> = std::time::SystemTime::now().into();
            prepare_upload_with_projection(
                &mut session,
                &mut frozen,
                &head,
                &now.to_rfc3339(),
                UploadProjection {
                    backup_set,
                    browse: caps.has("browse-snapshot-v1"),
                    captures: caps.has("capture-v1").then_some(&pending),
                },
                &self.cancel.storage,
            )?;
        }
        (progress)(Report::new(anynote_core::tr!(
            "management.uploading_and_verifying_cloud_commit"
        )));
        let cursor = resume_upload(&client, &mut session, &self.cancel.network).await?;
        Ok(Report::new(anynote_core::tr!(
            "management.cloud_backup_commit_confirmed"
        ))
        .line(
            anynote_core::tr!("management.version"),
            cursor.last_generation,
        )
        .line(
            anynote_core::tr!("management.sequence"),
            cursor.last_ack_seq,
        ))
    }
}
fn retention_report(target: &str, p: RetentionProgress) -> Report {
    let r = Report::new(if p.completed {
        anynote_core::tr!("management.cloud_cleanup_completed")
    } else {
        anynote_core::tr!("management.this_cleanup_batch_completed_more_content_remains")
    })
    .line(anynote_core::tr!("management.plan"), p.plan_id)
    .line(
        anynote_core::tr!("management.bytes_freed"),
        p.reclaimed_bytes.unwrap_or(0),
    )
    .line(
        anynote_core::tr!("management.versions_processed_in_batch"),
        p.processed_generations.unwrap_or(0),
    );
    if p.completed {
        r
    } else {
        r.action(
            anynote_core::tr!("management.continue_confirmed_cleanup"),
            Operation::RetentionResume {
                target: target.into(),
            },
        )
    }
}

struct CloudBatch {
    set: crate::backup_set::BackupSet,
    members: Vec<DiscoveredBackup>,
}
impl CloudBatch {
    fn complete(&self) -> bool {
        self.members.len() == self.set.notebooks.len()
    }
}
