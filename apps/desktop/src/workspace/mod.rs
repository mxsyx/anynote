//! Native workspace. The view owns navigation; services own all notebook changes.
mod commands;
mod import;
mod inspector;
mod navigation;
mod notebook_dialog;
mod reading;
mod render;
mod search;
mod settings;
pub(crate) mod shortcuts;
mod sync;
mod theme;
mod trash;
mod tree_edit;
use crate::{
    backend_client::{BackendClient, Response},
    backend_session::BackendSession,
    document_editor::DocumentEditor,
};
use anynote_core::{
    backend::{Command, ErrorCode, Reply, ServiceError, ServiceResult},
    document_session::{DocumentId, DocumentSnapshot},
    workspace::*,
};
use gpui_kit::{
    component::{
        ActiveTheme, Disableable, Selectable, Sizable, Theme, ThemeMode, WindowExt,
        button::{Button, ButtonVariants},
        dialog::{DialogAction, DialogClose, DialogFooter},
        input::{Input, InputEvent, InputState},
        resizable::ResizableState,
        scroll::ScrollableElement,
        text::{TextView, TextViewState},
        tree::{TreeItem, TreeState},
    },
    prelude::FluentBuilder,
    *,
};
use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};
use uuid::Uuid;

actions!(
    workspace,
    [
        NewBook,
        NewNote,
        NewFolder,
        SearchNotes,
        OpenTrash,
        OpenBook,
        CloseNote,
        Settings,
        ImportFiles,
        Refresh,
        TreeFirst,
        TreeLast,
        OpenSelected,
        SearchPrevious,
        SearchNext,
        SearchFirst,
        SearchLast,
        OpenSearchResult,
        RenameSelected,
        TrashSelected,
        FocusNextRegion,
        FocusPreviousRegion,
        ToggleSidebar,
        ToggleOutline,
        ToggleFocusMode,
        SwitchNotebook
    ]
);

#[derive(Clone)]
struct WorkspaceWindow(AnyWindowHandle, WeakEntity<Workspace>);
impl Global for WorkspaceWindow {}
pub(crate) fn activate(cx: &mut App) -> bool {
    let Some(WorkspaceWindow(window, view)) = cx.try_global::<WorkspaceWindow>().cloned() else {
        return false;
    };
    if view.upgrade().is_none() {
        return false;
    }
    window
        .update(cx, |_, window, cx| {
            window.activate_window();
            cx.activate(true);
        })
        .is_ok()
}
fn in_workspace(
    cx: &mut App,
    action: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>),
) {
    let Some(WorkspaceWindow(window, view)) = cx.try_global::<WorkspaceWindow>().cloned() else {
        return;
    };
    let _ = window.update(cx, |_, window, cx| {
        window.activate_window();
        let _ = view.update(cx, |view, cx| action(view, window, cx));
    });
}
pub fn install_actions(cx: &mut App) {
    cx.on_action(|_: &NewBook, cx| in_workspace(cx, |this, w, cx| this.create_book(w, cx)));
    cx.on_action(|_: &NewNote, cx| in_workspace(cx, |this, w, cx| this.create_note(w, cx)));
    cx.on_action(|_: &NewFolder, cx| in_workspace(cx, |this, w, cx| this.create_folder(w, cx)));
    cx.on_action(|_: &OpenBook, cx| in_workspace(cx, |this, w, cx| this.pick(true, w, cx)));
    cx.on_action(|_: &Settings, cx| in_workspace(cx, |this, w, cx| this.settings(w, cx)));
    cx.on_action(|_: &CloseNote, cx| in_workspace(cx, |this, w, cx| this.close_note(w, cx)));
    cx.on_action(|_: &Refresh, cx| in_workspace(cx, |this, w, cx| this.refresh(w, cx)));
    cx.on_action(|_: &ImportFiles, cx| in_workspace(cx, |this, w, cx| this.pick(false, w, cx)));
    cx.on_action(|_: &OpenTrash, cx| in_workspace(cx, |this, w, cx| this.open_trash(w, cx)));
    cx.on_action(|_: &SearchNotes, cx| in_workspace(cx, |this, w, cx| this.open_search(w, cx)));

    shortcuts::bind_defaults(cx, |s| {
        s.id.starts_with("note.")
            || s.id.starts_with("folder.")
            || s.id.starts_with("workspace.")
            || s.id == "app.settings"
    });
    cx.bind_keys([
        KeyBinding::new("up", SearchPrevious, Some("NoteSearch")),
        KeyBinding::new("down", SearchNext, Some("NoteSearch")),
        KeyBinding::new("ctrl-home", SearchFirst, Some("NoteSearch")),
        KeyBinding::new("ctrl-end", SearchLast, Some("NoteSearch")),
        KeyBinding::new("enter", OpenSearchResult, Some("NoteSearch")),
    ]);
    cx.bind_keys([
        KeyBinding::new("home", TreeFirst, Some("Tree")),
        KeyBinding::new("end", TreeLast, Some("Tree")),
        KeyBinding::new("enter", OpenSelected, Some("Tree")),
    ]);
}

pub fn import_files(paths: Vec<std::path::PathBuf>, cx: &mut App) {
    in_workspace(cx, move |this, window, cx| {
        this.pending_imports.extend(paths);
        this.import_pending(window, cx);
    });
}

pub struct Workspace {
    focus: FocusHandle,
    notebook_focus: FocusHandle,
    sidebar_focus: FocusHandle,
    backup_focus: FocusHandle,
    tree_region_focus: FocusHandle,
    document_region_focus: FocusHandle,
    outline_region_focus: FocusHandle,
    outline_focus: FocusHandle,
    outline: Entity<gpui_kit::component::list::ListState<inspector::Outline>>,
    books: Vec<Book>,
    book: Option<Uuid>,
    nodes: Vec<Entry>,
    tree: Entity<TreeState>,
    rename: Option<tree_edit::Rename>,
    drop_target: Option<(Uuid, tree_edit::Placement)>,
    expanded: HashSet<String>,
    snapshot: Option<DocumentSnapshot>,
    editor: Option<Entity<DocumentEditor>>,
    editor_subscription: Option<Subscription>,
    note_task: Option<Task<()>>,
    backend_epoch: Option<Uuid>,
    workspace_changes: Option<Task<()>>,
    reader: Entity<TextViewState>,
    pending_anchor: Option<String>,
    pending_position: Option<ReadingPosition>,
    reading_extensions: gpui_kit::component::text::MarkdownExtensions,
    query: Entity<InputState>,
    show_search: bool,
    sidebar_visible: bool,
    focus_mode: bool,
    sidebar_split: Entity<ResizableState>,
    sidebar_width_rem: f32,
    inspector_visible: bool,
    hits: Vec<Hit>,
    search_results: Entity<gpui_kit::component::list::ListState<search::SearchResults>>,
    search_message: String,
    search_token: Option<Uuid>,
    search_cursor: Option<SearchCursor>,
    search_task: Option<Task<()>>,
    generation: u64,
    busy: bool,
    exporting: bool,
    pending_imports: Vec<std::path::PathBuf>,
    status: String,
    preferences: Preferences,
    preferences_loaded: bool,
    preferences_saving: bool,
    preferences_pending: bool,
    preferences_error: Option<String>,
    settings_open: bool,
    subscriptions: Vec<Subscription>,
    operation: Option<WorkspaceCommand>,
}
async fn request(client: &BackendClient, command: Command) -> ServiceResult<Reply> {
    match client
        .submit(command, Duration::from_secs(30))?
        .receive()
        .await?
    {
        Response::Reply(reply) => Ok(reply),
        _ => Err(ServiceError::new(ErrorCode::InvalidRequest)),
    }
}
async fn call(client: &BackendClient, command: WorkspaceCommand) -> ServiceResult<WorkspaceReply> {
    match request(client, Command::Workspace(command)).await? {
        Reply::Workspace(reply) => Ok(reply),
        _ => Err(ServiceError::new(ErrorCode::InvalidRequest)),
    }
}
impl Workspace {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.set_global(WorkspaceWindow(window.window_handle(), cx.weak_entity()));
        let query = cx.new(|cx| {
            InputState::new(window, cx).placeholder(anynote_core::tr!("workspace.search_notes"))
        });
        let tree = cx.new(|cx| TreeState::new(cx));
        let focus = cx.focus_handle().tab_stop(true);
        focus.focus(window, cx);
        let owner = cx.weak_entity();
        let search_results = cx.new(|cx| {
            gpui_kit::component::list::ListState::new(search::SearchResults::new(owner), window, cx)
        });
        let owner = cx.weak_entity();
        let outline = cx.new(|cx| {
            gpui_kit::component::list::ListState::new(inspector::Outline::new(owner), window, cx)
        });
        let outline_focus = outline.read(cx).focus_handle(cx);
        let mut this = Self {
            focus,
            notebook_focus: cx.focus_handle().tab_stop(true),
            sidebar_focus: cx.focus_handle().tab_stop(true),
            backup_focus: cx.focus_handle().tab_stop(true),
            tree_region_focus: cx.focus_handle(),
            document_region_focus: cx.focus_handle(),
            outline_region_focus: cx.focus_handle().tab_stop(true),
            outline_focus,
            outline,
            books: vec![],
            book: None,
            nodes: vec![],
            tree: tree.clone(),
            rename: None,
            drop_target: None,
            expanded: HashSet::new(),
            snapshot: None,
            editor: None,
            editor_subscription: None,
            note_task: None,
            backend_epoch: None,
            workspace_changes: None,
            reading_extensions: reading::extensions(),
            reader: cx.new(|cx| TextViewState::markdown("", cx)),
            pending_anchor: None,
            pending_position: None,
            query: query.clone(),
            show_search: false,
            sidebar_visible: true,
            focus_mode: false,
            sidebar_split: cx.new(|_| ResizableState::default()),
            sidebar_width_rem: 16.,
            inspector_visible: true,
            hits: vec![],
            search_results,
            search_message: String::new(),
            search_token: None,
            search_cursor: None,
            search_task: None,
            generation: 0,
            busy: false,
            exporting: false,
            pending_imports: Vec::new(),
            status: String::new(),
            preferences: Default::default(),
            preferences_loaded: false,
            preferences_saving: false,
            preferences_pending: false,
            preferences_error: None,
            settings_open: false,
            subscriptions: vec![],
            operation: None,
        };
        this.subscriptions.push(cx.on_focus(
            &this.outline_region_focus,
            window,
            |this, window, cx| {
                this.sync_outline(window, cx);
                this.outline_focus.focus(window, cx);
            },
        ));
        crate::i18n::apply(this.preferences.language, cx);
        this.subscriptions
            .push(
                cx.observe_global_in::<crate::i18n::Locale>(window, |this, window, cx| {
                    this.query.update(cx, |input, cx| {
                        input.set_placeholder(
                            anynote_core::tr!("workspace.search_notes"),
                            window,
                            cx,
                        )
                    });
                    cx.notify();
                }),
            );
        this.subscriptions.push(
            cx.subscribe_in(&query, window, |this, _, event, window, cx| {
                if this.show_search && matches!(event, InputEvent::Change) {
                    this.search(window, cx);
                }
            }),
        );
        this.subscriptions
            .push(cx.observe(&tree, |_, _, cx| cx.notify()));
        let reader = this.reader.clone();
        this.subscriptions
            .push(cx.observe(&reader, |this, _, cx| this.restore_reading_target(cx)));
        this.subscriptions
            .push(cx.subscribe(&tree, |this, _, event, _| {
                use gpui_kit::component::tree::TreeEvent;
                match event {
                    TreeEvent::Expanded(id) => {
                        this.expanded.insert(id.to_string());
                    }
                    TreeEvent::Collapsed(id) => {
                        this.expanded.remove(id.as_ref());
                    }
                }
            }));
        this.subscriptions
            .push(cx.observe_window_appearance(window, |this, window, cx| {
                if this.preferences.theme == "system" {
                    this.apply_theme(window, cx);
                }
            }));
        this.subscriptions
            .push(cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() && !this.busy {
                    this.refresh(window, cx);
                }
            }));
        this.subscriptions.push(
            cx.observe_global_in::<BackendSession>(window, |this, window, cx| {
                this.watch_workspace_changes(window, cx)
            }),
        );
        this.watch_workspace_changes(window, cx);
        let weak = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            weak.update(cx, |this, cx| this.close_window(window, cx))
                .is_err()
        });
        this.refresh(window, cx);
        this
    }
    fn client(&self, cx: &App) -> Option<BackendClient> {
        cx.try_global::<BackendSession>()
            .filter(|s| !s.is_quitting())
            .map(|s| s.client().clone())
    }
    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.note_task = None;
        let Some(client) = self.client(cx) else {
            self.status = anynote_core::tr!("workspace.backend_unavailable").into();
            return;
        };
        if !client.is_connected() {
            if !BackendSession::begin_reconnect(cx) {
                return;
            }
            self.busy = true;
            self.status = anynote_core::tr!("workspace.reconnecting").into();
            cx.notify();
            cx.spawn_in(window, async move |this, cx| {
                let result = client.reconnect().recv().await;
                let _ = this.update_in(cx, |this, window, cx| {
                    this.busy = false;
                    match result {
                        Ok(Ok(client)) => {
                            BackendSession::end_reconnect(Some(client), cx);
                            this.refresh(window, cx);
                        }
                        _ => {
                            BackendSession::end_reconnect(None, cx);
                            this.status =
                                anynote_core::tr!("workspace.could_not_reconnect_try_again").into();
                            cx.notify();
                        }
                    }
                });
            })
            .detach();
            return;
        }
        self.busy = true;
        self.status = anynote_core::tr!("workspace.loading").into();
        let generation = self.generation;
        let book = self.book;
        let load_preferences = !self.preferences_loaded;
        let preferences = self.preferences.clone();
        cx.spawn_in(window, async move |this, cx| {
            let result = async {
                let preferences = if load_preferences {
                    match call(&client, WorkspaceCommand::Preferences).await? {
                        WorkspaceReply::Preferences(prefs) => prefs,
                        _ => return Err(ServiceError::new(ErrorCode::InvalidRequest)),
                    }
                } else {
                    preferences
                };
                let WorkspaceReply::Books(books) = call(&client, WorkspaceCommand::Books).await?
                else {
                    return Err(ServiceError::new(ErrorCode::InvalidRequest));
                };
                let selected = preferred_book(&books, book, &preferences);
                let mut entries = Vec::new();
                if let Some(book) = selected {
                    let mut offset = 0;
                    loop {
                        match call(
                            &client,
                            WorkspaceCommand::Nodes {
                                book,
                                trash: false,
                                offset,
                            },
                        )
                        .await?
                        {
                            WorkspaceReply::Nodes {
                                entries: page,
                                next,
                            } => {
                                entries.extend(page);
                                if let Some(next) = next {
                                    offset = next;
                                } else {
                                    break;
                                }
                            }
                            _ => return Err(ServiceError::new(ErrorCode::InvalidRequest)),
                        }
                    }
                }
                Ok((books, entries, selected, preferences))
            }
            .await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.generation != generation {
                    return;
                }
                this.busy = false;
                match result {
                    Ok((books, nodes, selected, preferences)) => {
                        if load_preferences {
                            this.preferences = preferences;
                            crate::i18n::apply(this.preferences.language, cx);
                            this.preferences_loaded = true;
                            shortcuts::apply(&this.preferences, cx);
                            this.apply_theme(window, cx);
                        }
                        if this.book != selected {
                            this.reset_book(selected, cx);
                        }
                        this.books = books;
                        this.nodes = nodes;
                        this.status.clear();
                        this.rebuild_tree(cx);
                        if this.show_search && this.query.read(cx).value().trim().is_empty() {
                            this.search(window, cx);
                        }
                        if this.preferences.active_book != selected {
                            this.preferences.active_book = selected;
                            this.persist_preferences(window, cx);
                        }
                        this.import_pending(window, cx);
                    }
                    Err(error) => {
                        this.status = anynote_core::tr!(
                            "workspace.could_not_load_try_again",
                            error_text(&error)
                        )
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn rebuild_tree(&mut self, cx: &mut Context<Self>) {
        let selected = self
            .tree
            .read(cx)
            .selected_item()
            .map(|item| item.id.clone())
            .or_else(|| {
                self.snapshot
                    .as_ref()
                    .map(|s| SharedString::from(s.id().note().to_string()))
            });
        let items = {
            fn branch(
                parent: Option<Uuid>,
                children: &HashMap<Option<Uuid>, Vec<&Entry>>,
                expanded: &HashSet<String>,
                seen: &mut HashSet<Uuid>,
            ) -> Vec<TreeItem> {
                children
                    .get(&parent)
                    .into_iter()
                    .flatten()
                    .filter_map(|n| {
                        if !seen.insert(n.id.note()) {
                            return None;
                        }
                        Some(
                            TreeItem::new(n.id.note().to_string(), n.title.clone())
                                .children(branch(Some(n.id.note()), children, expanded, seen))
                                .expanded(expanded.contains(&n.id.note().to_string())),
                        )
                    })
                    .collect()
            }
            let mut children: HashMap<Option<Uuid>, Vec<&Entry>> = HashMap::new();
            for n in self.nodes.iter().chain(
                self.rename
                    .as_ref()
                    .and_then(|rename| rename.pending.as_ref()),
            ) {
                children.entry(n.parent).or_default().push(n);
            }
            branch(None, &children, &self.expanded, &mut HashSet::new())
        };
        self.tree.update(cx, |tree, cx| {
            tree.set_items(items, cx);
            if let Some(id) = selected {
                tree.reveal_item(&id, ScrollStrategy::Center, cx);
                if let Some(ix) = tree.index_of(&id) {
                    tree.set_selected_index(Some(ix), cx);
                }
            }
        });
    }
    fn selected(&self, cx: &App) -> Option<Entry> {
        let id = &self.tree.read(cx).selected_item()?.id;
        self.nodes
            .iter()
            .find(|n| n.id.note().to_string() == id.as_ref())
            .cloned()
    }
    fn remember_position(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(snapshot) = &self.snapshot {
            let position = self.reader.read(cx).list_state().logical_scroll_top();
            self.preferences
                .positions
                .retain(|p| p.id.as_ref() != Some(snapshot.id()));
            let mut saved = ReadingPosition::default();
            saved.id = Some(snapshot.id().clone());
            saved.block = position.item_ix;
            saved.offset = f32::from(position.offset_in_item).max(0.);
            self.preferences.positions.insert(0, saved);
            self.preferences.positions.truncate(100);
            self.persist_preferences(window, cx);
        }
    }
    fn persist_preferences(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.preferences_pending = true;
        if self.preferences_saving {
            return;
        }
        if let Some(client) = self.client(cx) {
            self.preferences_saving = true;
            cx.spawn_in(window, async move |this, cx| {
                loop {
                    let Ok(prefs) = this.update(cx, |this, _| {
                        this.preferences_pending = false;
                        this.preferences.clone()
                    }) else {
                        break;
                    };
                    let result = call(&client, WorkspaceCommand::SetPreferences(prefs)).await;
                    let again = this
                        .update(cx, |this, cx| {
                            this.preferences_error = result.err().map(|error| {
                                anynote_core::tr!(
                                    "workspace.could_not_save_settings",
                                    error_text(&error)
                                )
                            });
                            let again =
                                this.preferences_pending && this.preferences_error.is_none();
                            if !again {
                                this.preferences_saving = false;
                            }
                            cx.notify();
                            again
                        })
                        .unwrap_or(false);
                    if !again {
                        break;
                    }
                }
            })
            .detach();
        } else {
            self.preferences_error = Some(
                anynote_core::tr!("workspace.backend_disconnected_settings_have_not_been_saved")
                    .into(),
            );
            cx.notify();
        }
    }
    fn apply_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if window.rem_size() != px(self.preferences.font_size) {
            if let Some(width) = self.sidebar_split.read(cx).sizes().first() {
                self.sidebar_width_rem = (*width / window.rem_size()).clamp(14., 26.);
            }
            // Panel sizes are retained in pixels; seed them again in the new rem scale.
            self.sidebar_split
                .update(cx, |split, _| *split = ResizableState::default());
        }
        match self.preferences.theme.as_str() {
            "dark" => Theme::change(ThemeMode::Dark, Some(window), cx),
            "light" => Theme::change(ThemeMode::Light, Some(window), cx),
            _ => Theme::sync_system_appearance(Some(window), cx),
        }
        theme::paper(cx);
        // Base font anchors the rem scale; content and virtualized rows follow it.
        Theme::update(cx, |theme| {
            theme.font_size = px(self.preferences.font_size);
            theme.mono_font_family = "JetBrains Mono".into();
            theme.font_family = if self.preferences.ui_font.is_empty() {
                "Inter".into()
            } else {
                self.preferences.ui_font.clone().into()
            };
        });
        cx.set_reduce_motion(self.preferences.reduce_motion);
        if let Some(editor) = &self.editor {
            editor.update(cx, |editor, cx| {
                editor.apply_preferences(&self.preferences, cx)
            });
        }
        cx.notify();
    }
}

fn preferred_book(
    books: &[Book],
    current: Option<Uuid>,
    preferences: &Preferences,
) -> Option<Uuid> {
    current
        .into_iter()
        .chain(
            preferences
                .active_book
                .filter(|_| preferences.restore_last_book),
        )
        .chain(
            preferences
                .recent
                .iter()
                .filter(|_| preferences.restore_last_book)
                .map(DocumentId::notebook),
        )
        .chain(books.iter().map(|book| book.id))
        .find(|id| books.iter().any(|book| book.id == *id && !book.unavailable))
}

fn error_text(error: &ServiceError) -> &'static str {
    match error.code() {
        ErrorCode::Conflict => {
            anynote_core::tr!("workspace.the_note_changed_refresh_and_try_again")
        }
        ErrorCode::Busy => anynote_core::tr!("workspace.the_notebook_is_busy_try_again_later"),
        ErrorCode::NotFound => {
            anynote_core::tr!("workspace.note_or_directory_not_found_refresh_to_continue")
        }
        ErrorCode::Disconnected | ErrorCode::StaleSession => {
            anynote_core::tr!("workspace.backend_disconnected_reconnect_to_continue")
        }
        ErrorCode::InvalidRequest => {
            anynote_core::tr!("workspace.invalid_input_check_the_name_destination_or_input")
        }
        ErrorCode::Timeout => {
            anynote_core::tr!("workspace.response_timed_out_refresh_to_check_the_result")
        }
        ErrorCode::Cancelled => anynote_core::tr!("workspace.operation_cancelled"),
        _ => anynote_core::tr!(
            "workspace.could_not_access_notebook_check_the_directory_and_permissions"
        ),
    }
}

#[cfg(all(test, feature = "ui-tests"))]
mod tests;

#[cfg(all(test, feature = "ui-tests"))]
mod inspector_tests;
