use super::*;

impl Workspace {
    pub(super) fn layout_shortcut_available(&self, window: &mut Window, cx: &mut App) -> bool {
        !window.has_active_dialog(cx)
            && self.rename.is_none()
            && !self
                .editor
                .as_ref()
                .is_some_and(|editor| editor.read(cx).is_composing())
    }

    fn focus_document(&self, window: &mut Window, cx: &mut App) {
        if let Some(editor) = &self.editor {
            editor.read(cx).focus_handle(cx).focus(window, cx);
        } else {
            self.focus.focus(window, cx);
        }
    }

    pub(super) fn toggle_sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.focus_mode || !self.layout_shortcut_available(window, cx) {
            return;
        }
        self.sidebar_visible = !self.sidebar_visible;
        if !self.sidebar_visible && self.tree_region_focus.contains_focused(window, cx) {
            self.focus_document(window, cx);
        }
        cx.notify();
    }

    pub(super) fn toggle_outline(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.snapshot.is_none()
            || self.focus_mode
            || window.viewport_size().width < window.rem_size() * 70.
            || !self.layout_shortcut_available(window, cx)
        {
            return;
        }
        self.inspector_visible = !self.inspector_visible;
        if !self.inspector_visible && self.outline_region_focus.contains_focused(window, cx) {
            self.focus_document(window, cx);
        }
        cx.notify();
    }

    pub(super) fn toggle_focus_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.snapshot.is_none() || !self.layout_shortcut_available(window, cx) {
            return;
        }
        self.focus_mode = !self.focus_mode;
        if !self.document_region_focus.contains_focused(window, cx) {
            self.focus_document(window, cx);
        }
        cx.notify();
    }

    pub(super) fn switch_notebook_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || !self.layout_shortcut_available(window, cx) {
            return;
        }
        self.focus_mode = false;
        cx.notify();
        let focus = self.notebook_focus.clone();
        // Focus mode removes the toolbar; its dispatch path must be rendered before opening.
        window.on_next_frame(move |window, cx| {
            focus.focus(window, cx);
            window.on_next_frame(move |window, cx| {
                if focus.is_focused(window) {
                    window.dispatch_action(
                        Box::new(gpui_kit::base::actions::Confirm { secondary: false }),
                        cx,
                    );
                }
            });
        });
    }

    pub(super) fn trash_node(
        &mut self,
        id: DocumentId,
        restore: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || self.rename.is_some() {
            return;
        }
        self.mutate(WorkspaceCommand::Trash { id, restore }, window, cx);
    }

    pub(super) fn focus_region(
        &mut self,
        previous: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if window.has_active_dialog(cx)
            || self.rename.is_some()
            || self
                .editor
                .as_ref()
                .is_some_and(|editor| editor.read(cx).is_composing())
        {
            return;
        }
        let mut regions = Vec::new();
        if self.sidebar_visible && !self.focus_mode {
            regions.push((0, self.tree_region_focus.clone()));
        }
        if self.snapshot.is_some() {
            regions.push((1, self.document_region_focus.clone()));
            if self.inspector_visible
                && !self.focus_mode
                && window.viewport_size().width >= window.rem_size() * 70.
            {
                regions.push((2, self.outline_region_focus.clone()));
            }
        }
        if regions.is_empty() {
            return;
        }
        let current = regions
            .iter()
            .position(|(_, focus)| focus.contains_focused(window, cx));
        let next = match current {
            Some(ix) if previous => (ix + regions.len() - 1) % regions.len(),
            Some(ix) => (ix + 1) % regions.len(),
            None if previous => regions.len() - 1,
            None => 0,
        };
        match regions[next].0 {
            0 => self.tree.update(cx, |tree, cx| tree.focus(window, cx)),
            1 => {
                if let Some(editor) = &self.editor {
                    editor.read(cx).focus_handle(cx).focus(window, cx);
                } else {
                    self.document_region_focus.focus(window, cx);
                }
            }
            _ => {
                self.sync_outline(window, cx);
                self.outline_focus.focus(window, cx);
            }
        }
    }

    pub(super) fn close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save_then(window, cx, |this, window, cx| {
            this.remember_position(window, cx);
            window.remove_window();
        });
    }
    fn clear_editor(&mut self, cx: &mut Context<Self>) {
        if let Some(editor) = &self.editor {
            editor.update(cx, |editor, cx| editor.park_session(cx));
        }
        self.editor_subscription = None;
        self.editor = None;
        if self.snapshot.is_none() {
            self.focus_mode = false;
        }
    }
    pub(super) fn mount_editor(
        &mut self,
        snapshot: &DocumentSnapshot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.clear_editor(cx);
        if snapshot.primary_pdf().is_some() || snapshot.primary_image().is_some() {
            return;
        }
        let editor = cx.new(|cx| DocumentEditor::embedded(snapshot.clone(), window, cx));
        editor.update(cx, |editor, cx| {
            editor.apply_preferences(&self.preferences, cx)
        });
        self.editor_subscription =
            Some(cx.observe_in(&editor, window, |this, editor, window, cx| {
                if let Some(saved) = editor.read(cx).saved_snapshot()
                    && this
                        .snapshot
                        .as_ref()
                        .is_none_or(|current| current.head() != saved.head())
                {
                    let saved = saved.clone();
                    for node in &mut this.nodes {
                        if &node.id == saved.id() {
                            node.revision = saved.revision();
                            node.title = saved.content().title().to_owned();
                        }
                    }
                    this.snapshot = Some(saved);
                }
                this.sync_outline(window, cx);
                cx.notify();
            }));
        self.editor = Some(editor);
    }
    pub(super) fn close_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.snapshot.is_none() {
            return;
        }
        self.save_then(window, cx, |this, window, cx| {
            this.remember_position(window, cx);
            this.snapshot = None;
            this.clear_editor(cx);
            this.focus.focus(window, cx);
            cx.notify();
        });
    }
    pub(super) fn save_then(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        action: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        if self.busy {
            return;
        }
        self.note_task = None;
        self.busy = true;
        self.status = anynote_core::tr!("workspace.saving_draft").into();
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            if !flush_drafts(cx).await {
                let _ = this.update(cx, |this, cx| {
                    this.busy = false;
                    this.status = anynote_core::tr!(
                        "workspace.draft_not_saved_resolve_the_editor_error_and_try"
                    )
                    .into();
                    if let Some(rename) = &mut this.rename {
                        rename.saving = false;
                    }
                    cx.notify();
                });
                return;
            }
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                this.status.clear();
                action(this, window, cx);
            });
        })
        .detach();
    }
    pub(super) fn switch_book(&mut self, book: Uuid, window: &mut Window, cx: &mut Context<Self>) {
        if self.book == Some(book) || !self.books.iter().any(|b| b.id == book && !b.unavailable) {
            return;
        }
        self.save_then(window, cx, move |this, window, cx| {
            this.remember_position(window, cx);
            this.cancel_search(window, cx);
            this.reset_book(Some(book), cx);
            this.preferences.active_book = Some(book);
            this.persist_preferences(window, cx);
            this.refresh(window, cx);
        });
    }
    pub(super) fn activate_book(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>) {
        if self.book != Some(id) {
            self.remember_position(window, cx);
            self.cancel_search(window, cx);
            self.reset_book(Some(id), cx);
        }
        self.preferences.active_book = Some(id);
        self.persist_preferences(window, cx);
    }
    pub(super) fn reset_book(&mut self, book: Option<Uuid>, cx: &mut Context<Self>) {
        self.note_task = None;
        self.rename = None;
        self.drop_target = None;
        self.generation += 1;
        self.book = book;
        self.snapshot = None;
        self.clear_editor(cx);
        self.pending_anchor = None;
        self.pending_position = None;
        self.nodes.clear();
        self.expanded.clear();
        self.tree.update(cx, |tree, cx| tree.set_items(vec![], cx));
    }
    pub(super) fn open_note(
        &mut self,
        id: DocumentId,
        anchor: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.busy {
            self.load_note(id, anchor, false, window, cx);
        }
    }
    pub(super) fn load_note(
        &mut self,
        id: DocumentId,
        anchor: Option<String>,
        refresh_directory: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.client(cx) else {
            return;
        };
        self.remember_position(window, cx);
        self.generation += 1;
        let generation = self.generation;
        self.busy = refresh_directory;
        self.status.clear();
        self.note_task = Some(cx.spawn_in(window, async move |this, cx| {
            let result = request(&client, Command::OpenDocument { id: id.clone() }).await;
            // Keep the current surface mounted while loading, and save any input
            // received during that wait before replacing its session.
            let ready = !matches!(result, Ok(Reply::Document(_))) || flush_drafts(cx).await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.generation != generation {
                    return;
                }
                this.busy = false;
                if !ready {
                    this.status = anynote_core::tr!(
                        "workspace.draft_not_saved_resolve_the_editor_error_and_try"
                    )
                    .into();
                    cx.notify();
                    return;
                }
                match result {
                    Ok(Reply::Document(mut snapshot)) => {
                        if let Some(saved) = this
                            .editor
                            .as_ref()
                            .and_then(|editor| editor.read(cx).saved_snapshot())
                            && saved.id() == snapshot.id()
                            && saved.revision() > snapshot.revision()
                        {
                            snapshot = saved.clone();
                        }
                        this.preferences.recent.retain(|key| key != &id);
                        this.preferences.recent.insert(0, id.clone());
                        this.preferences.recent.truncate(100);
                        this.set_reading_text(snapshot.content().body(), cx);
                        this.pending_position = this
                            .preferences
                            .positions
                            .iter()
                            .find(|p| p.id.as_ref() == Some(&id))
                            .cloned();
                        this.restore_reading_target(cx);
                        this.mount_editor(&snapshot, window, cx);
                        this.snapshot = Some(snapshot);
                        this.sync_outline(window, cx);
                        this.status.clear();
                        this.preferences.active_book = Some(id.notebook());
                        this.persist_preferences(window, cx);
                        let needs_directory = refresh_directory
                            || this.book != Some(id.notebook())
                            || !this.nodes.iter().any(|node| node.id == id);
                        if this.book != Some(id.notebook()) {
                            this.book = Some(id.notebook());
                        }
                        if needs_directory {
                            this.tree.update(cx, |tree, cx| {
                                tree.set_selected_index(None, cx);
                            });
                            this.refresh(window, cx);
                        } else {
                            if let Some(node) = this.nodes.iter_mut().find(|node| node.id == id) {
                                let snapshot = this.snapshot.as_ref().unwrap();
                                node.title = snapshot.content().title().to_owned();
                                node.revision = snapshot.revision();
                            }
                            this.tree.update(cx, |tree, cx| {
                                let key = id.note().to_string().into();
                                if tree.selected_item().is_none_or(|item| item.id != key) {
                                    tree.reveal_item(&key, ScrollStrategy::Nearest, cx);
                                    tree.set_selected_index(tree.index_of(&key), cx);
                                }
                            });
                        }
                        if let Some(anchor) = anchor {
                            this.follow_anchor(&anchor, window, cx);
                        }
                    }
                    Err(error) => {
                        this.status =
                            anynote_core::tr!("workspace.could_not_open_note", error_text(&error))
                    }
                    _ => this.status = anynote_core::tr!("workspace.invalid_note_response").into(),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }
    pub(super) fn open_reader(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let Some(snapshot) = self.snapshot.clone() else {
            return;
        };
        if self.busy {
            return;
        }
        if (snapshot.primary_pdf().is_some() || snapshot.primary_image().is_some())
            && let Err(error) = crate::document_editor::open_document(snapshot, cx)
        {
            self.status = anynote_core::tr!("workspace.could_not_open_reader", error = error);
            cx.notify();
        }
    }
    pub(super) fn mutate(
        &mut self,
        command: WorkspaceCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.save_then(window, cx, move |this, window, cx| {
            this.execute(command, window, cx)
        });
    }
    pub(super) fn execute(
        &mut self,
        command: WorkspaceCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.client(cx) else {
            return;
        };
        self.operation =
            matches!(command, WorkspaceCommand::Transfer { .. }).then(|| command.clone());
        self.busy = true;
        self.status = anynote_core::tr!("workspace.working").into();
        let deleted_book = match &command {
            WorkspaceCommand::DeleteBook { book } => Some(*book),
            _ => None,
        };
        let trash_note = match &command {
            WorkspaceCommand::Trash { id, restore: false } => Some(id.clone()),
            _ => None,
        };
        let refresh_note = matches!(
            command,
            WorkspaceCommand::Patch { .. }
                | WorkspaceCommand::CreateNode { folder: false, .. }
                | WorkspaceCommand::Import { .. }
        );
        cx.spawn_in(window, async move |this, cx| {
            let result = call(&client, command).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match result {
                    Ok(reply) => {
                        this.operation = None;
                        this.status.clear();
                        if let Some(book) = deleted_book {
                            this.cancel_search(window, cx);
                            this.hits.clear();
                            this.preferences.recent.retain(|id| id.notebook() != book);
                            this.preferences.positions.retain(|position| {
                                position.id.as_ref().is_none_or(|id| id.notebook() != book)
                            });
                            this.books.retain(|entry| entry.id != book);
                            if this.book == Some(book) {
                                let next = this
                                    .books
                                    .iter()
                                    .find(|entry| !entry.unavailable)
                                    .map(|entry| entry.id);
                                this.reset_book(next, cx);
                                this.preferences.active_book = next;
                            }
                            this.persist_preferences(window, cx);
                            this.notebook_focus.focus(window, cx);
                        }
                        if trash_note
                            .as_ref()
                            .is_some_and(|id| this.snapshot.as_ref().is_some_and(|s| s.id() == id))
                        {
                            this.snapshot = None;
                            this.clear_editor(cx);
                        }
                        match reply {
                            WorkspaceReply::Book(book) => {
                                this.activate_book(book.id, window, cx);
                            }
                            WorkspaceReply::Node(node)
                                if !node.folder && (refresh_note || this.snapshot.is_none()) =>
                            {
                                this.load_note(node.id, None, true, window, cx);
                                return;
                            }
                            WorkspaceReply::Transferred { id, complete } => {
                                if complete {
                                    this.load_note(id, None, true, window, cx);
                                    return;
                                } else {
                                    this.status =
                                        anynote_core::tr!("workspace.copied_but_the_source_or_destination_changed_the_move")
                                            .into();
                                    cx.notify();
                                    return;
                                }
                            }
                            _ => {}
                        }
                        this.refresh(window, cx);
                    }
                    Err(error) => {
                        this.status = if deleted_book.is_some() {
                            anynote_core::tr!("workspace.deletion_incomplete", error_text(&error))
                        } else {
                            anynote_core::tr!("workspace.operation_incomplete_draft_preserved", error_text(&error))
                        };
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    pub(super) fn delete_book_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(book) = self
            .books
            .iter()
            .find(|book| Some(book.id) == self.book && !book.unavailable)
        else {
            return;
        };
        let id = book.id;
        let title = anynote_core::tr!("workspace.delete_notebook", book.title);
        let description = if book.external {
            anynote_core::tr!(
                "workspace.this_permanently_deletes_the_external_notebook_directory_and_all"
            )
        } else {
            anynote_core::tr!("workspace.this_permanently_deletes_the_notebook_all_its_notes_and")
        };
        let owner = cx.weak_entity();
        let focus = self.notebook_focus.clone();
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let owner = owner.clone();
            let focus = focus.clone();
            dialog
                .title(title.clone())
                .description(description)
                .confirm()
                .centered()
                .on_close(move |_, window, cx| focus.focus(window, cx))
                .footer(
                    DialogFooter::new()
                        .child(DialogClose::new().trigger(|button| button.label(anynote_core::tr!("shell.cancel"))))
                        .child(
                            DialogAction::new().child(
                                Button::new("workspace-delete-book-submit")
                                    .danger()
                                    .label(anynote_core::tr!("workspace.delete")),
                            ),
                        ),
                )
                .on_ok(move |_, window, cx| {
                    owner
                        .update(cx, |this, cx| {
                            if this.busy {
                                return false;
                            }
                            if crate::document_editor::has_notebook_window(id, cx) {
                                this.status =
                                    anynote_core::tr!("workspace.close_this_notebook_s_separate_editor_or_reader_windows").into();
                                cx.notify();
                                return true;
                            }
                            this.mutate(WorkspaceCommand::DeleteBook { book: id }, window, cx);
                            true
                        })
                        .unwrap_or(true)
                })
        });
    }
    pub(super) fn create_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.create_node(false, window, cx);
    }

    pub(super) fn create_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.create_node(true, window, cx);
    }

    fn create_node(&mut self, folder: bool, window: &mut Window, cx: &mut Context<Self>) {
        let parent = self.selected(cx).and_then(|node| {
            if node.folder {
                Some(node.id.note())
            } else {
                node.parent
            }
        });
        self.begin_create(parent, folder, window, cx);
    }

    pub(super) fn pick(&mut self, directory: bool, window: &mut Window, cx: &mut Context<Self>) {
        let parent = self.selected(cx).and_then(|node| {
            if node.folder {
                Some(node.id.note())
            } else {
                node.parent
            }
        });
        self.pick_path(directory, self.book, parent, window, cx);
    }

    pub(super) fn import_into(
        &mut self,
        folder: DocumentId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pick_path(
            false,
            Some(folder.notebook()),
            Some(folder.note()),
            window,
            cx,
        );
    }

    fn pick_path(
        &mut self,
        directory: bool,
        book: Option<Uuid>,
        parent: Option<Uuid>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || (!directory && book.is_none()) {
            return;
        }
        let selection = cx.prompt_for_paths(PathPromptOptions {
            files: !directory,
            directories: directory,
            multiple: false,
            prompt: Some(
                if directory {
                    anynote_core::tr!("workspace.open_notebook_directory")
                } else {
                    anynote_core::tr!("workspace.import_files")
                }
                .into(),
            ),
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = selection.await;
            let _ = this.update_in(cx, |this, window, cx| match result {
                Ok(Ok(Some(paths))) => {
                    if let Some(path) = paths.first() {
                        let command = if directory {
                            WorkspaceCommand::Attach { path: path.clone() }
                        } else {
                            WorkspaceCommand::Import {
                                book: book.unwrap(),
                                parent,
                                path: path.clone(),
                            }
                        };
                        this.mutate(command, window, cx);
                    }
                }
                Ok(Ok(None)) => {}
                _ => {
                    this.status =
                        anynote_core::tr!("workspace.could_not_open_file_picker_try_again").into();
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn export_note(&mut self, node: Entry, window: &mut Window, cx: &mut Context<Self>) {
        if self.exporting || self.busy || node.folder || node.deleted || node.kind != "markdown" {
            return;
        }
        let Some(client) = self.client(cx) else {
            return;
        };
        let name = format!(
            "{}.zip",
            node.title
                .chars()
                .take(60)
                .map(|ch| {
                    if ch.is_control() || "<>:\"/\\|?*".contains(ch) {
                        '_'
                    } else {
                        ch
                    }
                })
                .collect::<String>()
        );
        let prompt = cx.prompt_for_new_path(std::path::Path::new("."), Some(&name));
        self.exporting = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = async {
                let path = prompt
                    .await
                    .map_err(|_| anynote_core::tr!("pdf.could_not_open_export_dialog"))?
                    .map_err(|_| anynote_core::tr!("pdf.could_not_select_export_location"))?;
                let Some(path) = path else {
                    return Ok(false);
                };
                if !flush_drafts(cx).await {
                    return Err(anynote_core::tr!(
                        "workspace.draft_not_saved_resolve_the_editor_error_and_try"
                    ));
                }
                let _ = this.update(cx, |this, cx| {
                    this.status = anynote_core::tr!("workspace.export.working").into();
                    cx.notify();
                });
                call(
                    &client,
                    WorkspaceCommand::ExportMarkdown { id: node.id, path },
                )
                .await
                .map_err(|_| anynote_core::tr!("workspace.export.failed"))?;
                Ok(true)
            }
            .await;
            let _ = this.update(cx, |this, cx| {
                this.exporting = false;
                match result {
                    Ok(true) => this.status = anynote_core::tr!("workspace.export.done").into(),
                    Ok(false) => {}
                    Err(message) => this.status = message.into(),
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn cancel_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(token) = self.search_token.take()
            && let Some(client) = self.client(cx)
        {
            cx.spawn_in(window, async move |_, _| {
                let _ = call(&client, WorkspaceCommand::CancelSearch { token }).await;
            })
            .detach();
        }
        self.search_task = None;
    }
    pub(super) fn search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search_cursor = None;
        self.search_page(window, cx);
    }
    pub(super) fn search_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_search(window, cx);
        self.hits.clear();
        self.search_message.clear();
        self.search_results.update(cx, |list, cx| {
            list.set_selected_index(None, window, cx);
            cx.notify();
        });
        if self.query.read(cx).value().trim().is_empty() {
            let notebook = self
                .books
                .iter()
                .find(|book| Some(book.id) == self.book)
                .map(|book| book.title.clone())
                .unwrap_or_default();
            self.hits = self
                .preferences
                .recent
                .iter()
                .filter_map(|id| {
                    self.nodes
                        .iter()
                        .find(|node| {
                            &node.id == id
                                && node.kind == "markdown"
                                && !node.folder
                                && !node.deleted
                        })
                        .map(|node| Hit::new(node.clone(), String::new(), notebook.clone(), None))
                })
                .collect();
            self.search_results.update(cx, |list, cx| {
                list.set_selected_index(
                    (!self.hits.is_empty()).then_some(gpui_kit::component::IndexPath::new(0)),
                    window,
                    cx,
                );
                list.scroll_to_selected_item(window, cx);
                cx.notify();
            });
            cx.notify();
            return;
        }
        let Some(client) = self.client(cx) else {
            self.search_message = anynote_core::tr!("workspace.backend_unavailable").into();
            cx.notify();
            return;
        };
        let mut query = Search::new(self.query.read(cx).value().to_string());
        query.kind = Some("markdown".into());
        query.after = self.search_cursor.clone();
        let token = query.token;
        self.search_token = Some(token);
        self.search_task = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            let result = call(&client, WorkspaceCommand::Search(query)).await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.search_token != Some(token) {
                    return;
                }
                this.search_token = None;
                match result {
                    Ok(WorkspaceReply::Search {
                        hits,
                        warnings,
                        truncated,
                        complete,
                        cancelled,
                        ..
                    }) => {
                        this.search_cursor = if truncated && complete {
                            hits.last().map(|h| {
                                SearchCursor::new(
                                    h.entry.updated,
                                    h.entry.id.notebook(),
                                    h.entry.id.note(),
                                )
                            })
                        } else {
                            None
                        };
                        this.hits = hits;
                        this.search_results.update(cx, |list, cx| {
                            list.set_selected_index(
                                (!this.hits.is_empty())
                                    .then_some(gpui_kit::component::IndexPath::new(0)),
                                window,
                                cx,
                            );
                            list.scroll_to_selected_item(window, cx);
                            cx.notify();
                        });
                        this.search_message = if cancelled {
                            anynote_core::tr!("workspace.search_cancelled").into()
                        } else if !complete {
                            anynote_core::tr!("workspace.search_incomplete_narrow_the_scope_or_reconnect_offline_notebooks",
                                warnings.join("；")
                            )
                        } else if truncated {
                            anynote_core::tr!("workspace.showing_200_results_continue_to_the_next_page_for").into()
                        } else {
                            warnings.join("；")
                        };
                    }
                    Err(error) => this.search_message = anynote_core::tr!("workspace.search_failed", error_text(&error)),
                    _ => {}
                }
                cx.notify();
            });
        }));
        cx.notify();
    }
    pub(super) fn follow_link(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(anchor) = value.strip_prefix('#') {
            self.follow_anchor(anchor, window, cx);
        } else if let Some((id, anchor)) = navigation::internal_link(value) {
            self.open_note(id, anchor, window, cx);
        } else if value.starts_with("https://")
            || value.starts_with("http://")
            || value.starts_with("mailto:")
        {
            cx.open_url(value);
        } else {
            self.status = anynote_core::tr!("workspace.could_not_open_this_link").into();
            cx.notify();
        }
    }
    fn follow_anchor(&mut self, anchor: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = &self.editor {
            let target = anchor.replace('-', " ");
            let heading = editor
                .read(cx)
                .headings()
                .find_map(|(key, _, title)| title.eq_ignore_ascii_case(&target).then_some(key));
            if let Some(key) = heading {
                editor.update(cx, |editor, cx| editor.focus_heading(key, window, cx));
                self.status.clear();
            } else {
                self.status = anynote_core::tr!("workspace.anchor_not_found").into();
            }
            cx.notify();
        } else if self.snapshot.is_some() {
            self.pending_anchor = Some(anchor.replace('-', " "));
            self.status = anynote_core::tr!(
                "workspace.anchor_not_found_navigation_will_resume_after_the_note"
            )
            .into();
            self.restore_reading_target(cx);
            cx.notify();
        }
    }
}

pub(super) async fn flush_drafts(cx: &mut AsyncWindowContext) -> bool {
    loop {
        match cx.update(crate::document_editor::flush_for_navigation) {
            Ok(crate::document_editor::FlushState::Ready) => return true,
            Ok(crate::document_editor::FlushState::Waiting) => {
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
            }
            _ => return false,
        }
    }
}
