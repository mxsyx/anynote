use super::*;
use crate::{
    backend_client::{BackendClient, Response},
    backend_session::BackendSession,
};
use anynote_core::{backend::*, document_session::*};
use std::time::{Duration, Instant};

#[derive(Default)]
struct DocumentWindows(Vec<(AnyWindowHandle, WeakEntity<DocumentEditor>)>);
impl Global for DocumentWindows {}

#[derive(Default)]
struct RuntimeSessions(HashMap<(uuid::Uuid, uuid::Uuid), RuntimeSession>);
struct RuntimeSession {
    state: DocumentSession,
    staged: images::StagedImages,
}
impl Global for RuntimeSessions {}

impl RuntimeSessions {
    fn take(
        &mut self,
        snapshot: DocumentSnapshot,
        staged: &mut images::StagedImages,
    ) -> DocumentSession {
        let cached = self
            .0
            .remove(&(snapshot.id().notebook(), snapshot.id().note()))
            .filter(|cached| {
                cached.state.save.as_ref().is_some_and(|save| {
                    !save.dirty()
                        && save.base().content().body() == snapshot.content().body()
                        && save.base().resources() == snapshot.resources()
                        && save.base().primary_image() == snapshot.primary_image()
                        && save.base().primary_pdf() == snapshot.primary_pdf()
                })
            });
        let RuntimeSession {
            mut state,
            staged: retained,
        } = cached.unwrap_or_else(|| RuntimeSession {
            state: DocumentSession::new(snapshot.content().body().to_owned()),
            staged: Default::default(),
        });
        *staged = retained;
        let generation = state.editor.document().generation();
        let save = state
            .save
            .get_or_insert_with(|| session::SaveController::new(snapshot.clone()));
        save.accept_builtin(snapshot, generation);
        let _ = state.editor.set_selection(state.editor.selection());
        state
    }
    fn park(&mut self, state: DocumentSession, staged: images::StagedImages) {
        if let Some(save) = &state.save
            && !save.dirty()
            && state.composition.is_none()
        {
            self.0.insert(
                (save.base().id().notebook(), save.base().id().note()),
                RuntimeSession { state, staged },
            );
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FlushState {
    Ready,
    Waiting,
    Failed,
}

pub fn flush_all(cx: &mut App) -> FlushState {
    flush_documents(cx, true, None)
}
pub fn flush_for_navigation(window: &mut Window, cx: &mut App) -> FlushState {
    flush_documents(cx, false, Some(window))
}
pub(crate) fn has_notebook_window(book: uuid::Uuid, cx: &App) -> bool {
    cx.try_global::<DocumentWindows>().is_some_and(|windows| {
        windows.0.iter().any(|(_, editor)| {
            editor.upgrade().is_some_and(|editor| {
                let editor = editor.read(cx);
                !editor.embedded
                    && editor
                        .state
                        .save
                        .as_ref()
                        .is_some_and(|save| save.base().id().notebook() == book)
            })
        })
    })
}
fn flush_documents(cx: &mut App, close: bool, mut current: Option<&mut Window>) -> FlushState {
    let Some(windows) = cx.try_global::<DocumentWindows>() else {
        return FlushState::Ready;
    };
    let windows = windows.0.clone();
    let mut result = FlushState::Ready;
    for (window, editor) in windows {
        let flush = |window: &mut Window, cx: &mut App| {
            editor.update(cx, |editor, cx| {
                if close {
                    editor.request_close(window, cx);
                } else {
                    editor.finish_pending_input(window, cx);
                    if let Some(board) = editor.board.clone() {
                        board.update(cx, |board, cx| board.close(cx));
                    }
                    editor.flush(window, cx);
                }
                if editor
                    .board
                    .as_ref()
                    .is_some_and(|b| b.read(cx).is_failed())
                    || editor.state.save.as_ref().is_some_and(|s| s.retry_needed())
                {
                    FlushState::Failed
                } else if editor.board.is_some()
                    || editor.is_composing()
                    || editor.title_is_composing(window, cx)
                    || editor.images.importing
                    || editor.state.save.as_ref().is_some_and(|s| s.dirty())
                {
                    FlushState::Waiting
                } else {
                    FlushState::Ready
                }
            })
        };
        // A workspace navigation callback already owns its window; re-entering
        // that handle would skip the embedded editor's save barrier.
        let state = if let Some(current) = current.as_deref_mut()
            && current.window_handle() == window
        {
            flush(current, cx).ok()
        } else {
            window
                .update(cx, |_, window, cx| flush(window, cx))
                .ok()
                .and_then(|result| result.ok())
        };
        if let Some(state) = state {
            if state == FlushState::Failed {
                result = FlushState::Failed;
            } else if state == FlushState::Waiting && result != FlushState::Failed {
                result = FlushState::Waiting;
            }
        }
    }
    result
}
pub(crate) fn cancel_quit(cx: &mut App) {
    let Some(windows) = cx.try_global::<DocumentWindows>() else {
        return;
    };
    for (window, editor) in windows.0.clone() {
        let _ = window.update(cx, |_, _, cx| {
            let _ = editor.update(cx, |editor, cx| {
                editor.closing = false;
                cx.notify();
            });
        });
    }
}
pub fn open_document(snapshot: DocumentSnapshot, cx: &mut App) -> gpui_kit::Result<()> {
    let existing = cx.try_global::<DocumentWindows>().and_then(|windows| {
        windows.0.iter().find_map(|(window, weak)| {
            weak.upgrade()
                .filter(|editor| {
                    editor
                        .read(cx)
                        .state
                        .save
                        .as_ref()
                        .is_some_and(|s| s.base().id() == snapshot.id())
                })
                .map(|editor| (*window, editor))
        })
    });
    if let Some((window, _editor)) = existing {
        window.update(cx, |_, window, cx| {
            window.activate_window();
            cx.activate(true);
        })?;
    } else {
        gpui_kit::open_window(
            WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some(format!("Anynote · {}", snapshot.content().title()).into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            cx,
            |window, cx| cx.new(|cx| DocumentEditor::from_snapshot(snapshot, window, cx)),
        )?;
    }
    Ok(())
}
pub(super) async fn request(client: &BackendClient, command: Command) -> ServiceResult<Reply> {
    match client
        .submit(command, Duration::from_secs(15))?
        .receive()
        .await?
    {
        Response::Reply(reply) => Ok(reply),
        _ => Err(ServiceError::new(ErrorCode::InvalidRequest)),
    }
}
impl DocumentEditor {
    fn restore_session(
        &mut self,
        snapshot: DocumentSnapshot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.title.update(cx, |input, cx| {
            input.set_value(snapshot.content().title().to_owned(), window, cx);
        });
        if !self.embedded {
            window.set_window_title(&format!("Anynote · {}", snapshot.content().title()));
        }
        if cx.try_global::<RuntimeSessions>().is_none() {
            cx.set_global(RuntimeSessions::default());
        }
        self.state = cx
            .global_mut::<RuntimeSessions>()
            .take(snapshot, &mut self.images.staged);
        self.sync_color_pickers(window, cx);
        self.math = Default::default();
        self.refresh_math(window, cx);
        self.layout.reset(self.state.projection.rows.len());
        self.rekey();
    }
    pub(crate) fn park_session(&mut self, cx: &mut App) {
        if self.state.save.is_none() {
            return;
        }
        let state = std::mem::replace(&mut self.state, DocumentSession::new(String::new()));
        if cx.try_global::<RuntimeSessions>().is_none() {
            cx.set_global(RuntimeSessions::default());
        }
        cx.global_mut::<RuntimeSessions>()
            .park(state, std::mem::take(&mut self.images.staged));
    }
    pub(crate) fn embedded(
        snapshot: DocumentSnapshot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut editor = Self::with_host(snapshot.content().body().to_owned(), true, window, cx);
        editor.restore_session(snapshot, window, cx);
        editor
    }
    pub(crate) fn saved_snapshot(&self) -> Option<&DocumentSnapshot> {
        self.state.save.as_ref().map(|save| save.base())
    }
    pub fn from_snapshot(
        snapshot: DocumentSnapshot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut editor = Self::new(snapshot.content().body().to_owned(), window, cx);
        editor.restore_session(snapshot, window, cx);
        editor.open_pdf(window, cx);
        editor
    }
    fn open_pdf(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(pdf) = self.pdf.take() {
            pdf.update(cx, |pdf, cx| pdf.close(cx));
        }
        let Some(base) = self.state.save.as_ref().map(|s| s.base()) else {
            return;
        };
        let Some(resource) = base.primary_pdf() else {
            return;
        };
        let Some(client) = cx
            .try_global::<BackendSession>()
            .map(|s| s.client().clone())
        else {
            return;
        };
        let scope = anynote_core::asset::AssetScope::new(base.id().clone(), base.head(), resource);
        let view = cx.new(|cx| crate::pdf::PdfView::new(scope, client, window, cx));
        view.focus_handle(cx).focus(window, cx);
        self.pdf = Some(view);
    }
    pub fn resource_request(
        &self,
        resource: uuid::Uuid,
        offset: u64,
        length: u32,
    ) -> Option<Command> {
        let base = self.state.save.as_ref()?.base();
        Some(Command::DocumentResource {
            id: base.id().clone(),
            revision: base.head(),
            resource,
            offset,
            length,
        })
    }
    fn save_copy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving || self.is_composing() || self.title_is_composing(window, cx) {
            return;
        }
        let Some(client) = cx
            .try_global::<BackendSession>()
            .map(|s| s.client().clone())
        else {
            return;
        };
        let Some(base) = self.state.save.as_ref().map(|s| s.base().clone()) else {
            return;
        };
        let remote = self
            .state
            .save
            .as_ref()
            .and_then(|save| save.remote.clone());
        let mut staged = self.images.staged.clone();
        self.saving = true;
        self.save_task = Some(cx.spawn_in(window, async move |this, cx| {
            let result = async {
                use crate::image::service;
                use sha2::{Digest, Sha256};
                let cancel = std::sync::atomic::AtomicBool::new(false);
                let mut total = staged.values().map(|(_, bytes)| bytes.len()).sum::<usize>();
                for (resource, expected_hash) in base.resources() {
                    if staged.contains_key(resource) {
                        continue;
                    }
                    let source = remote
                        .as_ref()
                        .filter(|remote| remote.resources().get(resource) == Some(expected_hash))
                        .unwrap_or(&base);
                    let scope = anynote_core::image::ImageScope {
                        document: source.id().clone(),
                        revision: source.head(),
                        resource: *resource,
                    };
                    let (hash, bytes) = service::read(&client, &scope, &cancel).await?;
                    if &hash != expected_hash {
                        return Err(anynote_core::tr!(
                            "document_editor.the_image_changed_your_draft_is_preserved"
                        )
                        .to_string());
                    }
                    total += bytes.len();
                    if total > 100 * 1024 * 1024 || staged.len() >= 32 {
                        return Err(anynote_core::tr!(
                            "document_editor.draft_images_exceed_the_copy_limit_your_draft_is"
                        )
                        .to_string());
                    }
                    staged.insert(*resource, ("image".into(), std::sync::Arc::new(bytes)));
                }
                let Reply::Document(snapshot) = request(&client, Command::CreateDocument)
                    .await
                    .map_err(|_| {
                        anynote_core::tr!("document_editor.could_not_create_draft_copy").to_string()
                    })?
                else {
                    return Err(
                        anynote_core::tr!("document_editor.invalid_draft_copy_response").into(),
                    );
                };
                let inputs = staged.clone();
                let hashes = cx
                    .background_spawn(async move {
                        inputs
                            .iter()
                            .map(|(id, (_, bytes))| {
                                (*id, format!("{:x}", Sha256::digest(bytes.as_slice())))
                            })
                            .collect::<Vec<_>>()
                    })
                    .await;
                Ok((snapshot, hashes))
            }
            .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.saving = false;
                match result {
                    Ok((snapshot, hashes)) => {
                        this.reset_images(window, cx);
                        this.images.staged = staged;
                        let mut save = session::SaveController::new(snapshot);
                        for (id, hash) in hashes {
                            save.stage_resource(id, hash);
                        }
                        if let Some(id) = base.primary_image() {
                            let body = anynote_editor::image::markdown(
                                &id.to_string(),
                                base.content().title(),
                            )
                            .unwrap();
                            this.state = DocumentSession::new(body);
                            this.math = Default::default();
                            this.refresh_math(window, cx);
                            this.layout.reset(this.state.projection.rows.len());
                            this.rekey();
                        }
                        this.state.save = Some(save);
                        this.closing = false;
                        this.switching = None;
                        this.flush(window, cx);
                    }
                    Err(error) => {
                        this.error = Some(error);
                        cx.notify();
                    }
                }
            });
        }));
    }
    pub(super) fn install_lifecycle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.lifecycle
            .push(cx.on_release(|this, cx| this.park_session(cx)));
        self.lifecycle
            .push(cx.on_release_in(window, |this, window, cx| {
                this.stop_video(cx);
                this.reset_images(window, cx);
            }));
        if cx.try_global::<DocumentWindows>().is_none() {
            cx.set_global(DocumentWindows::default());
        }
        let weak = cx.weak_entity();
        let windows = &mut cx.global_mut::<DocumentWindows>().0;
        windows.retain(|(_, editor)| editor.is_upgradable());
        windows.push((window.window_handle(), weak.clone()));
        if !self.embedded {
            window.on_window_should_close(cx, move |window, cx| {
                weak.update(cx, |this, cx| this.request_close(window, cx))
                    .is_err()
            });
        }
        self.lifecycle
            .push(cx.on_focus_out(&self.focus, window, |this, _, window, cx| {
                this.flush(window, cx)
            }));
        self.lifecycle
            .push(cx.observe_window_activation(window, |this, window, cx| {
                if !window.is_window_active() {
                    this.flush(window, cx);
                }
            }));
    }
    pub(super) fn schedule_save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let generation = self.state.editor.document().generation();
        if let Some(save) = &mut self.state.save {
            if !save.observe(generation, Instant::now()) {
                return;
            }
        } else {
            return;
        }
        self.debounce_save(window, cx);
    }
    pub(super) fn debounce_save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.debounce_task = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(session::SAVE_DELAY).await;
            let _ = this.update_in(cx, |this, window, cx| this.pump_save(false, window, cx));
        }));
    }
    pub fn flush(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.flush_requested = true;
        self.pump_save(true, window, cx);
    }
    fn finish_pending_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if (self.is_composing() || self.title_is_composing(window, cx))
            && !window.finish_composition()
        {
            self.error = Some(
                anynote_core::tr!(
                    "document_editor.finish_the_current_input_before_closing_the_note"
                )
                .into(),
            );
            cx.notify();
        }
    }
    pub(super) fn request_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(pdf) = self.pdf.take() {
            pdf.update(cx, |pdf, cx| pdf.close(cx));
        }
        self.finish_pending_input(window, cx);
        self.stop_video(cx);
        self.closing = true;
        if let Some(board) = self.board.clone() {
            board.update(cx, |b, cx| b.close(cx));
            return;
        }
        self.board_pending = None;
        self.flush(window, cx);
    }
    /// The caller may load another note in advance; it cannot replace a dirty session.
    pub fn switch_document(
        &mut self,
        snapshot: DocumentSnapshot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.stop_video(cx);
        self.switching = Some(snapshot);
        if let Some(board) = self.board.clone() {
            board.update(cx, |b, cx| b.close(cx));
            return;
        }
        self.board_pending = None;
        self.flush(window, cx);
    }
    fn complete_flush(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_composing()
            || self.title_is_composing(window, cx)
            || self.images.importing
            || self.state.save.as_ref().is_some_and(|s| s.dirty())
        {
            return;
        }
        self.flush_requested = false;
        if self.video_pending() {
            self.start_video(window, cx);
            return;
        }
        if self.board_pending.is_some() {
            self.start_board(window, cx);
            return;
        }
        if self.closing {
            self.park_session(cx);
            self.reset_images(window, cx);
            window.remove_window();
            return;
        }
        if let Some(snapshot) = self.switching.take() {
            self.park_session(cx);
            self.reset_images(window, cx);
            self.expanded_blocks.clear();
            self.restore_session(snapshot, window, cx);
            self.layout.reset(self.state.projection.rows.len());
            self.layout.scroll_to(ListOffset::default());
            self.rekey();
            self.changed(Ok(()), window, cx);
            self.focus.focus(window, cx);
            self.open_pdf(window, cx);
        }
        cx.notify();
    }
    fn pump_save(&mut self, force: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.board.is_some() {
            return;
        }
        self.observe_title(cx);
        let composing =
            self.is_composing() || self.title_is_composing(window, cx) || self.images.importing;
        let force = force || self.flush_requested;
        if composing {
            if let Some(save) = &mut self.state.save {
                save.wait_for_input();
            }
            if force {
                self.debounce_task = Some(cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(50))
                        .await;
                    let _ = this.update_in(cx, |this, window, cx| this.pump_save(true, window, cx));
                }));
            }
            cx.notify();
            return;
        }
        if self.saving {
            return;
        }
        let body = self.state.editor.document().source();
        let Some(save) = &mut self.state.save else {
            self.complete_flush(window, cx);
            return;
        };
        save.observe(self.state.editor.document().generation(), Instant::now());
        save.input_finished();
        let Some(pending) = save.prepare(body, false, force, Instant::now()) else {
            self.complete_flush(window, cx);
            return;
        };
        let Some(client) = cx
            .try_global::<BackendSession>()
            .map(|s| s.client().clone())
        else {
            save.fail(
                pending.epoch(),
                pending.generation(),
                ErrorCode::Disconnected,
            );
            cx.notify();
            return;
        };
        let uploads = pending
            .resources()
            .iter()
            .filter_map(|id| {
                self.images
                    .staged
                    .get(id)
                    .map(|(name, bytes)| (*id, name.clone(), bytes.clone()))
            })
            .collect::<Vec<_>>();
        self.saving = true;
        self.save_task = Some(cx.spawn_in(window, async move |this, cx| {
            let mut lease = crate::image::service::UploadLease {
                client: client.clone(),
                document: pending.snapshot().id().clone(),
                resources: vec![],
            };
            let result = async {
                if uploads.len() != pending.resources().len() {
                    return Err(ServiceError::new(ErrorCode::InvalidRequest));
                }
                for (resource, name, bytes) in uploads {
                    lease.resources.push(resource);
                    crate::image::service::upload(
                        &client,
                        pending.snapshot().id().clone(),
                        resource,
                        name,
                        &bytes,
                    )
                    .await
                    .map_err(|_| ServiceError::new(ErrorCode::Storage))?;
                }
                request(&client, Command::SaveDocument(pending.clone())).await
            }
            .await;
            drop(lease);
            let _ = this.update_in(cx, |this, window, cx| {
                this.saving = false;
                let Some(save) = &mut this.state.save else {
                    return;
                };
                let previous = save.base().clone();
                match result {
                    Ok(Reply::DocumentSaved(ack)) => {
                        if !save.acknowledge(&ack) {
                            save.fail(
                                pending.epoch(),
                                pending.generation(),
                                ErrorCode::InvalidRequest,
                            );
                        }
                    }
                    Ok(_) => save.fail(
                        pending.epoch(),
                        pending.generation(),
                        ErrorCode::InvalidRequest,
                    ),
                    Err(error) => save.fail(pending.epoch(), pending.generation(), error.code()),
                }
                if !this.embedded {
                    window
                        .set_window_title(&format!("Anynote · {}", save.base().content().title()));
                }
                if save.retry_needed() {
                    this.reconcile_save(false, window, cx);
                } else {
                    this.images_saved(&previous, window, cx);
                    this.pump_save(true, window, cx);
                }
                cx.notify();
            });
        }));
        cx.notify();
    }
    fn reconcile_save(&mut self, resume: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        let Some(save) = &self.state.save else {
            return;
        };
        let (epoch, id) = (save.epoch(), save.base().id().clone());
        let Some(client) = cx
            .try_global::<BackendSession>()
            .map(|s| s.client().clone())
        else {
            return;
        };
        // Reconnection is explicit. A read on the same pipe is ordered after the
        // uncertain save; a replacement backend must reacquire the write lease.
        if !client.is_connected() {
            cx.notify();
            return;
        }
        self.saving = true;
        self.save_task = Some(cx.spawn_in(window, async move |this, cx| {
            let result = request(&client, Command::OpenDocument { id }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.saving = false;
                let Some(previous) = this.state.save.as_ref().map(|save| save.base().clone())
                else {
                    return;
                };
                if let (Some(save), Ok(Reply::Document(remote))) = (&mut this.state.save, result) {
                    save.reconcile(epoch, remote);
                    if resume {
                        save.retry();
                    }
                }
                if this.state.save.as_ref().is_some_and(|s| !s.retry_needed()) {
                    this.images_saved(&previous, window, cx);
                    this.pump_save(true, window, cx);
                } else {
                    cx.notify();
                }
            });
        }));
    }
    pub(super) fn retry_save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = cx
            .try_global::<BackendSession>()
            .map(|s| s.client().clone())
        else {
            return;
        };
        if self.saving {
            return;
        }
        if !client.is_connected() {
            if !BackendSession::begin_reconnect(cx) {
                return;
            }
            self.saving = true;
            self.save_task = Some(cx.spawn_in(window, async move |this, cx| {
                let result = client.reconnect().recv().await;
                let _ = this.update_in(cx, |this, window, cx| {
                    this.saving = false;
                    BackendSession::end_reconnect(result.ok().and_then(|r| r.ok()), cx);
                    this.reconcile_save(true, window, cx);
                });
            }));
        } else if self.state.save.as_mut().is_some_and(|s| s.retry()) {
            self.flush(window, cx);
        } else if self.state.save.as_ref().is_some_and(|s| s.retry_needed()) {
            self.reconcile_save(true, window, cx);
        } else {
            self.flush(window, cx);
        }
    }
    pub(super) fn render_save_recovery(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(save) = &self.state.save else {
            return div().into_any_element();
        };
        if !save.retry_needed() && save.remote.is_none() {
            return div().into_any_element();
        }
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .px_4()
            .py_1()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .id("document-save-status")
                    .role(Role::Status)
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(save.label()),
            )
            .child(
                icon_button(
                    "save-document",
                    IconName::Save,
                    anynote_core::tr!("document_editor.save"),
                )
                .disabled(self.saving)
                .on_click(cx.listener(|this, _, window, cx| this.retry_save(window, cx))),
            )
            .when(save.dirty(), |bar| {
                bar.child(
                    icon_button(
                        "copy-draft",
                        IconName::Copy,
                        anynote_core::tr!("document_editor.copy_draft"),
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(this.source().to_owned()))
                    })),
                )
            })
            .when(save.remote.is_some(), |bar| {
                bar.child(
                    icon_button(
                        "save-conflict-copy",
                        IconName::SaveAll,
                        anynote_core::tr!("document_editor.save_draft_as"),
                    )
                    .disabled(self.saving)
                    .on_click(cx.listener(|this, _, window, cx| this.save_copy(window, cx))),
                )
            })
            .when(save.remote.is_some(), |bar| {
                bar.child(
                    icon_button(
                        "compare-remote",
                        IconName::FileDiff,
                        anynote_core::tr!("document_editor.view_saved_version"),
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        let Some(remote) = this.state.save.as_ref().and_then(|s| s.remote.clone())
                        else {
                            return;
                        };
                        let text = cx.new(|cx| {
                            EditorState::new(window, cx)
                                .default_value(remote.content().body().to_owned())
                                .language("markdown")
                        });
                        window.open_dialog(cx, move |dialog, _, _| {
                            dialog
                                .title(anynote_core::tr!(
                                    "document_editor.saved_version_draft_preserved"
                                ))
                                .child(SourceEditor::new(&text).readonly(true).h_64())
                                .footer(DialogFooter::new().child(DialogClose::new().trigger(
                                    |b| {
                                        b.focus_ring(false).label(anynote_core::tr!(
                                            "document_editor.return_to_draft"
                                        ))
                                    },
                                )))
                        });
                    })),
                )
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod runtime_tests {
    use super::*;
    use core::prelude::v1::test;

    fn snapshot(body: &str) -> DocumentSnapshot {
        DocumentSnapshot::new(
            DocumentId::new(uuid::Uuid::new_v4(), uuid::Uuid::new_v4()),
            1,
            uuid::Uuid::new_v4(),
            DocumentContent::new("Note".into(), body.into()),
        )
    }

    fn saved(state: &mut DocumentSession, base: &DocumentSnapshot) -> DocumentSnapshot {
        let snapshot = DocumentSnapshot::new(
            base.id().clone(),
            base.revision() + 1,
            uuid::Uuid::new_v4(),
            base.content()
                .with_body(state.editor.document().source().to_owned()),
        );
        state
            .save
            .as_mut()
            .unwrap()
            .accept_builtin(snapshot.clone(), state.editor.document().generation());
        snapshot
    }

    #[test]
    fn runtime_keeps_note_undo_redo_and_restart_starts_empty() {
        let mut runtime = RuntimeSessions::default();
        let initial = snapshot("start");
        let other = snapshot("other");
        let mut state = runtime.take(initial.clone(), &mut Default::default());
        state.select(5, 5).unwrap();
        state.replace(" edited").unwrap();
        let current = saved(&mut state, &initial);
        runtime.park(state, Default::default());
        let other_state = runtime.take(other, &mut Default::default());
        assert_eq!(other_state.editor.undo_steps(), 0);
        runtime.park(other_state, Default::default());
        let mut state = runtime.take(current.clone(), &mut Default::default());
        assert_eq!(state.editor.undo_steps(), 1);
        state.command("undo").unwrap();
        assert_eq!(state.editor.document().source(), "start");
        let undone = saved(&mut state, &current);
        runtime.park(state, Default::default());
        let mut state = runtime.take(undone, &mut Default::default());
        assert_eq!(state.editor.redo_steps(), 1);
        state.command("redo").unwrap();
        assert_eq!(state.projection.text, "start edited");
        let current = saved(&mut state, &current);
        runtime.park(state, Default::default());
        drop(runtime);
        let state = RuntimeSessions::default().take(current, &mut Default::default());
        assert_eq!(state.projection.text, "start edited");
        assert_eq!(state.editor.undo_steps(), 0);
        assert_eq!(state.editor.redo_steps(), 0);
    }

    #[test]
    fn changed_durable_content_does_not_reuse_stale_undo() {
        let mut runtime = RuntimeSessions::default();
        let initial = snapshot("start");
        let mut state = runtime.take(initial.clone(), &mut Default::default());
        state.replace("local").unwrap();
        let current = saved(&mut state, &initial);
        runtime.park(state, Default::default());
        let remote = DocumentSnapshot::new(
            current.id().clone(),
            current.revision() + 1,
            uuid::Uuid::new_v4(),
            current.content().with_body("remote".into()),
        );
        let state = runtime.take(remote, &mut Default::default());
        assert_eq!(state.editor.document().source(), "remote");
        assert_eq!(state.editor.undo_steps(), 0);
    }
}
