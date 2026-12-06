use super::*;
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Icon, IndexPath,
    list::{List, ListDelegate, ListItem, ListState},
};

impl Workspace {
    pub(super) fn open_trash(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(book) = self.book else { return };
        let Some(client) = self.client(cx) else {
            return;
        };
        let owner = cx.weak_entity();
        let view = cx.new(|cx| TrashDialog::new(book, client, owner, window, cx));
        let content = view.clone();
        window.open_dialog(cx, move |dialog, window, _| {
            dialog
                .title(anynote_core::tr!("workspace.trash"))
                .centered()
                .w(window.rem_size() * 38.)
                .child(content.clone())
        });
        view.update(cx, |view, cx| {
            view.list.update(cx, |list, cx| list.focus(window, cx));
        });
    }
}

struct TrashDialog {
    book: Uuid,
    client: BackendClient,
    owner: WeakEntity<Workspace>,
    entries: Vec<Entry>,
    next: Option<usize>,
    list: Entity<ListState<TrashList>>,
    busy: bool,
    error: String,
    task: Option<Task<()>>,
}

impl TrashDialog {
    fn new(
        book: Uuid,
        client: BackendClient,
        owner: WeakEntity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let weak = cx.weak_entity();
        let list = cx.new(|cx| {
            ListState::new(
                TrashList {
                    owner: weak,
                    selected: None,
                },
                window,
                cx,
            )
        });
        let mut this = Self {
            book,
            client,
            owner,
            entries: vec![],
            next: None,
            list,
            busy: false,
            error: String::new(),
            task: None,
        };
        this.load(0, window, cx);
        this
    }

    fn load(&mut self, offset: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.busy = true;
        self.error.clear();
        let client = self.client.clone();
        let book = self.book;
        self.task = Some(cx.spawn_in(window, async move |this, cx| {
            let result = call(
                &client,
                WorkspaceCommand::Nodes {
                    book,
                    trash: true,
                    offset,
                },
            )
            .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match result {
                    Ok(WorkspaceReply::Nodes { entries, next }) => {
                        if offset == 0 {
                            this.entries.clear();
                        }
                        this.entries.extend(entries);
                        this.next = next;
                        this.list.update(cx, |list, cx| {
                            list.set_selected_index(
                                (!this.entries.is_empty()).then_some(IndexPath::new(0)),
                                window,
                                cx,
                            );
                            cx.notify();
                        });
                    }
                    Err(error) => {
                        this.error =
                            anynote_core::tr!("workspace.could_not_load_trash", error_text(&error))
                    }
                    _ => this.error = anynote_core::tr!("workspace.invalid_trash_response").into(),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn restore(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(entry) = self
            .list
            .read(cx)
            .selected_index()
            .and_then(|ix| self.entries.get(ix.row))
        else {
            return;
        };
        let id = entry.id.clone();
        let client = self.client.clone();
        let owner = self.owner.clone();
        self.busy = true;
        self.error.clear();
        cx.spawn_in(window, async move |this, cx| {
            let result = call(&client, WorkspaceCommand::Trash { id, restore: true }).await;
            if result.is_ok() {
                let _ = owner.update_in(cx, |owner, window, cx| owner.refresh(window, cx));
            }
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match result {
                    Ok(_) => {
                        this.load(0, window, cx);
                    }
                    Err(error) => {
                        this.error =
                            anynote_core::tr!("workspace.could_not_restore", error_text(&error))
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

impl Render for TrashDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("workspace-trash-panel")
            .test_support()
            .flex()
            .flex_col()
            .gap_2()
            .h((window.rem_size() * 26.)
                .min(window.viewport_size().height - window.rem_size() * 10.))
            .min_h_0()
            .when(!self.error.is_empty(), |view| {
                view.child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().danger)
                        .child(self.error.clone())
                        .child(
                            Button::new("trash-retry")
                                .small()
                                .ghost()
                                .label(anynote_core::tr!("workspace.retry"))
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.load(0, window, cx)),
                                ),
                        ),
                )
            })
            .child(div().flex_1().min_h_0().child(List::new(&self.list)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .when_some(self.next, |view, offset| {
                        view.child(
                            Button::new("trash-more")
                                .small()
                                .ghost()
                                .label(anynote_core::tr!("workspace.load_more"))
                                .disabled(self.busy)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.load(offset, window, cx)
                                })),
                        )
                    })
                    .child(div().flex_1())
                    .child(
                        Button::new("trash-restore")
                            .small()
                            .label(anynote_core::tr!("workspace.restore"))
                            .disabled(self.busy || self.list.read(cx).selected_index().is_none())
                            .on_click(cx.listener(|this, _, window, cx| this.restore(window, cx))),
                    ),
            )
    }
}

struct TrashList {
    owner: WeakEntity<TrashDialog>,
    selected: Option<IndexPath>,
}

impl ListDelegate for TrashList {
    type Item = ListItem;

    fn items_count(&self, _: usize, cx: &App) -> usize {
        self.owner
            .upgrade()
            .map_or(0, |owner| owner.read(cx).entries.len())
    }

    fn render_item(
        &mut self,
        ix: IndexPath,
        _: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> Option<ListItem> {
        let owner = self.owner.upgrade()?;
        let owner = owner.read(cx);
        let entry = owner.entries.get(ix.row)?;
        Some(
            ListItem::new(SharedString::from(format!("trash-{}", entry.id.note())))
                .accessibility_label(entry.title.clone())
                .aria_selected(self.selected == Some(ix))
                .disabled(owner.busy)
                .h_10()
                .px_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .w_full()
                        .child(
                            Icon::new(if entry.folder {
                                IconName::Folder
                            } else {
                                IconName::FileText
                            })
                            .small(),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(entry.title.clone()),
                        ),
                ),
        )
    }

    fn set_selected_index(
        &mut self,
        ix: Option<IndexPath>,
        _: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) {
        self.selected = ix;
        cx.notify();
    }

    fn cancel(&mut self, window: &mut Window, cx: &mut Context<ListState<Self>>) {
        window.defer(cx, |window, cx| window.close_dialog(cx));
    }

    fn render_empty(
        &mut self,
        _: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> impl IntoElement {
        let loading = self
            .owner
            .upgrade()
            .is_some_and(|owner| owner.read(cx).busy);
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child(if loading {
                anynote_core::tr!("workspace.loading")
            } else {
                anynote_core::tr!("workspace.trash_is_empty")
            })
    }
}
