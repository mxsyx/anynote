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
            ResolveSync {
                connection,
                notebook,
                plan,
                resolution,
            } => {
                let client = self.client(&connection)?;
                match resolve_sync_conflict(
                    &client,
                    self.queue,
                    self.directory,
                    &notebook,
                    cancel,
                    &plan,
                    resolution,
                )
                .await
                {
                    Ok(SyncOutcome::Completed) => return self.sync_cloud_all(&connection).await,
                    Ok(SyncOutcome::Conflict(_)) => return self.sync_cloud_all(&connection).await,
                    Err(e) if e.code == "SYNC_PLAN_CHANGED" => {
                        return self.sync_cloud_all(&connection).await;
                    }
                    Err(e) => return Err(e),
                }
            }
            SyncCloudAll { connection } => return self.sync_cloud_all(&connection).await,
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
            PairDevice {
                connection,
                notebook,
            } => {
                let pairing = self
                    .client(&connection)?
                    .pair_capture_device(&notebook, &notebook, cancel)
                    .await?;
                Report::new(anynote_core::tr!("management.pair_capture_device"))
                    .line(anynote_core::tr!("management.code"), pairing.code)
            }
            ConsumeCaptures {
                connection,
                notebook,
            } => {
                let client = self.client(&connection)?;
                let session = sync_session(&client, self.directory, &notebook)?;
                let count = consume_captures(
                    &client,
                    &session,
                    self.queue,
                    &notebook,
                    &self.temporary()?,
                    cancel,
                )
                .await?;
                Report::new(anynote_core::tr!("management.receive_captured_content"))
                    .line(anynote_core::tr!("management.completed"), count)
            }
            _ => return Err(CloudError::new("INVALID_OPERATION")),
        };
        Ok(Outcome::new(TaskStatus::Completed, report))
    }
    async fn sync_cloud_all(&mut self, connection: &str) -> CloudResult<Outcome> {
        let client = self.client(connection)?;
        let capabilities = client.test(&self.cancel.network).await?;
        ensure(capabilities.has("record-sync-v1"), "SYNC_UNSUPPORTED")?;
        let books = self.books()?;
        let remote = synchronized_notebooks(&client, &self.cancel.network).await?;
        let mut report = Report::new(anynote_core::tr!("management.sync_completed"));
        let mut status = TaskStatus::Completed;
        for book in &books {
            (self.progress)(
                Report::new(anynote_core::tr!("management.syncing"))
                    .line(anynote_core::tr!("workspace.notebook"), &book.name),
            );
            let mut result = synchronize_notebook(
                &client,
                self.queue,
                self.directory,
                &book.id,
                &self.cancel.network,
            )
            .await;
            if matches!(result, Ok(SyncOutcome::Completed)) && capabilities.has("capture-v1") {
                let session = sync_session(&client, self.directory, &book.id)?;
                let received = consume_captures(
                    &client,
                    &session,
                    self.queue,
                    &book.id,
                    &self.temporary()?,
                    &self.cancel.network,
                )
                .await;
                drop(session);
                result = match received {
                    Ok(count) if count > 0 => {
                        synchronize_notebook(
                            &client,
                            self.queue,
                            self.directory,
                            &book.id,
                            &self.cancel.network,
                        )
                        .await
                    }
                    Ok(_) => Ok(SyncOutcome::Completed),
                    Err(e) => Err(e),
                };
            }
            match result {
                Ok(SyncOutcome::Completed) => {
                    report = report.line(&book.name, anynote_core::tr!("management.sync_completed"))
                }
                Ok(SyncOutcome::Conflict(conflict)) => {
                    status = TaskStatus::Failed;
                    report = report.line(&book.name, conflict.subjects().join("、"));
                    for resolution in [
                        SyncResolution::KeepLocal,
                        SyncResolution::UseCloud,
                        SyncResolution::KeepBoth,
                    ] {
                        report = report.action(
                            format!("{} · {}", book.name, resolution.label()),
                            Operation::ResolveSync {
                                connection: connection.into(),
                                notebook: book.id.clone(),
                                plan: conflict.plan().into(),
                                resolution,
                            },
                        );
                    }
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
            let has_conflicts = report
                .actions()
                .iter()
                .any(|a| matches!(a.operation(), Operation::ResolveSync { .. }));
            report = report.with_summary(if has_conflicts {
                anynote_core::tr!("management.sync.conflict_help")
            } else {
                anynote_core::tr!("management.sync_incomplete")
            });
        }
        Ok(Outcome::new(status, report))
    }
}
