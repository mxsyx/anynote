use super::*;
use gpui_kit::component::FocusableExt;

impl Workspace {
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
    fn mount_editor(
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
        self.editor_subscription = Some(cx.observe(&editor, |this, editor, cx| {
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
        self.busy = true;
        self.status = "正在保存草稿…".into();
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            if !flush_drafts(cx).await {
                let _ = this.update(cx, |this, cx| {
                    this.busy = false;
                    this.status = "草稿尚未保存，请在编辑器中处理错误后重试".into();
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
        self.save_then(window, cx, move |this, window, cx| {
            this.load_note(id, anchor, window, cx)
        });
    }
    pub(super) fn load_note(
        &mut self,
        id: DocumentId,
        anchor: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.client(cx) else {
            return;
        };
        self.remember_position(window, cx);
        self.clear_editor(cx);
        self.generation += 1;
        let generation = self.generation;
        self.busy = true;
        self.status = "正在打开笔记…".into();
        cx.spawn_in(window, async move |this, cx| {
            let result = request(&client, Command::OpenDocument { id: id.clone() }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.generation != generation {
                    return;
                }
                this.busy = false;
                match result {
                    Ok(Reply::Document(snapshot)) => {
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
                        this.status.clear();
                        this.preferences.active_book = Some(id.notebook());
                        this.persist_preferences(window, cx);
                        if this.book != Some(id.notebook()) {
                            this.book = Some(id.notebook());
                        }
                        this.refresh(window, cx);
                        if let Some(anchor) = anchor {
                            this.follow_anchor(&anchor, window, cx);
                        }
                    }
                    Err(error) => this.status = format!("无法打开笔记：{}", error_text(&error)),
                    _ => this.status = "笔记响应无效".into(),
                }
                cx.notify();
            });
        })
        .detach();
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
            self.status = format!("无法打开阅读器：{error}");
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
        self.status = "正在处理…".into();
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
            WorkspaceCommand::Patch { .. } | WorkspaceCommand::CreateNode { folder: false, .. }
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
                                this.load_note(node.id, None, window, cx);
                                return;
                            }
                            WorkspaceReply::Transferred { id, complete } => {
                                if complete {
                                    this.load_note(id, None, window, cx);
                                    return;
                                } else {
                                    this.status =
                                        "已复制；源或目标已改变，移动未完成，请检查两个笔记本"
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
                            format!("删除未完成：{}", error_text(&error))
                        } else {
                            format!("操作未完成，草稿已保留：{}", error_text(&error))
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
        let title = format!("删除笔记本“{}”？", book.title);
        let description = if book.external {
            "将永久删除外部笔记本目录及其中的全部文件，无法撤销。若要保留文件，请使用“取消登记”。"
        } else {
            "将永久删除此笔记本及其中的全部笔记和附件，无法撤销。"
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
                        .child(DialogClose::new().trigger(|button| button.label("取消")))
                        .child(
                            DialogAction::new().child(
                                Button::new("workspace-delete-book-submit")
                                    .danger()
                                    .label("删除"),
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
                                    "请先关闭此笔记本的独立编辑器或阅读器窗口，再删除笔记本".into();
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
        if self.busy {
            return;
        }
        let Some(book) = self.book else {
            self.status = "请先新建或打开笔记本".into();
            cx.notify();
            return;
        };
        let parent = self.selected(cx).and_then(|node| {
            if node.folder {
                Some(node.id.note())
            } else {
                node.parent
            }
        });
        self.mutate(
            WorkspaceCommand::CreateNode {
                book,
                parent,
                title: "未命名笔记".into(),
                folder: false,
            },
            window,
            cx,
        );
    }

    pub(super) fn create_folder_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let selected = self.selected(cx);
        let book = self.book;
        if book.is_none() {
            self.status = "请先新建或打开笔记本".into();
            cx.notify();
            return;
        }
        let title = "新建目录";
        let field = cx.new(|cx| InputState::new(window, cx));
        let owner = cx.weak_entity();
        window.open_dialog(cx, move |dialog, _, _| {
            let field = field.clone();
            let owner = owner.clone();
            let selected = selected.clone();
            let name_input = Input::new(&field)
                .focus_ring(false)
                .id("workspace-name")
                .aria_label(title);
            dialog
                .title(title)
                .child(name_input)
                .footer(
                    DialogFooter::new()
                        .child(DialogClose::new().trigger(|b| b.focus_ring(false).label("取消")))
                        .child(
                            DialogAction::new().child(
                                Button::new("workspace-name-submit")
                                    .focus_ring(false)
                                    .primary()
                                    .label("保存"),
                            ),
                        ),
                )
                .on_ok(move |_, window, cx| {
                    let value = field.read(cx).value().trim().to_owned();
                    if value.is_empty() {
                        return false;
                    }
                    let command = WorkspaceCommand::CreateNode {
                        book: book.unwrap(),
                        parent: selected.as_ref().and_then(|n| {
                            if n.folder {
                                Some(n.id.note())
                            } else {
                                n.parent
                            }
                        }),
                        title: value,
                        folder: true,
                    };
                    let _ = owner.update(cx, |this, cx| this.mutate(command, window, cx));
                    true
                })
        });
    }
    pub(super) fn pick(&mut self, directory: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || (!directory && self.book.is_none()) {
            return;
        }
        let selection = cx.prompt_for_paths(PathPromptOptions {
            files: !directory,
            directories: directory,
            multiple: false,
            prompt: Some(
                if directory {
                    "打开笔记本目录"
                } else {
                    "导入文件"
                }
                .into(),
            ),
        });
        let book = self.book;
        let parent = self.selected(cx).and_then(|n| {
            if n.folder {
                Some(n.id.note())
            } else {
                n.parent
            }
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
                    this.status = "无法打开文件选择器，请重试".into();
                    cx.notify();
                }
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
                        .find(|node| &node.id == id && !node.folder && !node.deleted)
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
            self.search_message = "后端不可用".into();
            cx.notify();
            return;
        };
        let mut query = Search::new(self.query.read(cx).value().to_string());
        query.kind = self.search_kind.clone();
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
                            "搜索已取消".into()
                        } else if !complete {
                            format!(
                                "搜索未完整扫描，请缩小范围或重新连接离线笔记本。{}",
                                warnings.join("；")
                            )
                        } else if truncated {
                            "此页显示 200 条结果，可继续下一页".into()
                        } else {
                            warnings.join("；")
                        };
                    }
                    Err(error) => this.search_message = format!("搜索失败：{}", error_text(&error)),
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
            self.status = "无法打开此链接".into();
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
                self.status = "未找到此锚点".into();
            }
            cx.notify();
        } else if self.snapshot.is_some() {
            self.pending_anchor = Some(anchor.replace('-', " "));
            self.status = "未找到此锚点；正文加载后会继续定位".into();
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
