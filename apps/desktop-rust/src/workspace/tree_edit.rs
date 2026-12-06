use super::*;

pub(super) struct Rename {
    pub id: DocumentId,
    pub input: Entity<InputState>,
    pub saving: bool,
    pub pending: Option<Entry>,
    next: Option<DocumentId>,
    _subscription: Subscription,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Placement {
    Before,
    Inside,
    After,
}

impl Placement {
    pub fn at(folder: bool, bounds: Bounds<Pixels>, position: Point<Pixels>) -> Self {
        let fraction = (position.y - bounds.top()) / bounds.size.height;
        if folder && (0.25..0.75).contains(&fraction) {
            Self::Inside
        } else if fraction < 0.5 {
            Self::Before
        } else {
            Self::After
        }
    }
}

impl Workspace {
    pub(super) fn begin_create(
        &mut self,
        parent: Option<Uuid>,
        folder: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        if let Some(rename) = &self.rename {
            rename.input.update(cx, |input, cx| input.focus(window, cx));
            return;
        }
        let Some(book) = self.book else {
            self.status = anynote_core::tr!("workspace.create_or_open_a_notebook_first").into();
            cx.notify();
            return;
        };
        if parent.is_some_and(|id| {
            !self
                .nodes
                .iter()
                .any(|node| node.id.note() == id && node.folder && !node.deleted)
        }) {
            return;
        }
        let id = DocumentId::new(book, Uuid::new_v4());
        let mut pending = Entry::new(id.clone(), String::new());
        pending.parent = parent;
        pending.folder = folder;
        if let Some(parent) = parent {
            self.expanded.insert(parent.to_string());
        }
        self.begin_rename(id, String::new(), Some(pending), window, cx);
    }

    pub(super) fn rename_node(
        &mut self,
        id: DocumentId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        let Some(node) = self
            .nodes
            .iter()
            .find(|node| node.id == id && !node.deleted)
        else {
            return;
        };
        let title = node.title.clone();
        self.begin_rename(id, title, None, window, cx);
    }

    fn begin_rename(
        &mut self,
        id: DocumentId,
        title: String,
        pending: Option<Entry>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.note_task = None;
        self.sidebar_visible = true;
        self.focus_mode = false;
        let input = cx.new(|cx| {
            let mut input = InputState::new(window, cx);
            input.set_value(title, window, cx);
            input.select_all(window, cx);
            input
        });
        let subscription = cx.subscribe_in(&input, window, |this, input, event, window, cx| {
            if this
                .rename
                .as_ref()
                .is_none_or(|rename| rename.input != *input)
            {
                return;
            }
            match event {
                InputEvent::PressEnter { .. } => this.finish_rename(true, window, cx),
                InputEvent::Blur => this.finish_rename(false, window, cx),
                _ => {}
            }
        });
        self.rename = Some(Rename {
            id: id.clone(),
            input: input.clone(),
            saving: false,
            pending,
            next: None,
            _subscription: subscription,
        });
        self.rebuild_tree(cx);
        self.tree.update(cx, |tree, cx| {
            let key = id.note().to_string().into();
            tree.reveal_item(&key, ScrollStrategy::Center, cx);
            if let Some(ix) = tree.index_of(&key) {
                tree.set_selected_index(Some(ix), cx);
            }
        });
        // Popup dismissal restores its previous focus after running the menu action.
        window.defer(cx, move |window, cx| {
            input.update(cx, |input, cx| input.focus(window, cx))
        });
        cx.notify();
    }

    pub(super) fn cancel_rename(
        &mut self,
        restore_focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.rename.as_ref().is_some_and(|rename| rename.saving) {
            return;
        }
        let creating = self
            .rename
            .take()
            .is_some_and(|rename| rename.pending.is_some());
        if creating {
            self.rebuild_tree(cx);
        }
        if restore_focus {
            self.tree.update(cx, |tree, cx| tree.focus(window, cx));
        }
        cx.notify();
    }

    pub(super) fn rename_then_open(
        &mut self,
        id: DocumentId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(rename) = &mut self.rename {
            rename.next = Some(id);
            if !rename.saving {
                self.finish_rename(false, window, cx);
            }
        } else {
            self.open_note(id, None, window, cx);
        }
    }

    fn finish_rename(&mut self, restore_focus: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(rename) = &self.rename else {
            return;
        };
        if rename.saving
            || rename.input.update(cx, |input, cx| {
                input.marked_text_range(window, cx).is_some()
            })
        {
            return;
        }
        let title = rename.input.read(cx).value().trim().to_owned();
        let id = rename.id.clone();
        let pending = rename.pending.clone();
        if title.is_empty()
            || self
                .nodes
                .iter()
                .any(|node| node.id == id && node.title == title)
        {
            let next = self.rename.as_mut().and_then(|rename| rename.next.take());
            self.cancel_rename(restore_focus, window, cx);
            if let Some(id) = next {
                self.open_note(id, None, window, cx);
            }
            return;
        }
        self.rename.as_mut().unwrap().saving = true;
        if restore_focus {
            self.tree.update(cx, |tree, cx| tree.focus(window, cx));
        }
        self.save_then(window, cx, move |this, window, cx| {
            let creating = pending.is_some();
            let command = if let Some(pending) = &pending {
                WorkspaceCommand::CreateNode {
                    book: pending.id.notebook(),
                    parent: pending.parent,
                    title,
                    folder: pending.folder,
                }
            } else {
                // Flushing an open note can advance its revision before the rename.
                let Some(node) = this.nodes.iter().find(|node| node.id == id) else {
                    this.rename = None;
                    cx.notify();
                    return;
                };
                WorkspaceCommand::Patch {
                    id: id.clone(),
                    expected: node.revision,
                    title: Some(title),
                }
            };
            let Some(client) = this.client(cx) else {
                if let Some(rename) = &mut this.rename {
                    rename.saving = false;
                }
                cx.notify();
                return;
            };
            this.busy = true;
            cx.spawn_in(window, async move |this, cx| {
                let result = call(&client, command).await;
                let _ = this.update_in(cx, |this, window, cx| {
                    this.busy = false;
                    match result {
                        Ok(WorkspaceReply::Node(node)) => {
                            let created_note = creating && !node.folder;
                            let saved_id = node.id.clone();
                            let next = this.rename.take().and_then(|rename| rename.next);
                            if let Some(existing) =
                                this.nodes.iter_mut().find(|entry| entry.id == node.id)
                            {
                                *existing = node;
                            } else if creating {
                                this.nodes.push(node);
                            }
                            this.rebuild_tree(cx);
                            if creating {
                                this.tree.update(cx, |tree, cx| {
                                    let key = saved_id.note().to_string().into();
                                    tree.reveal_item(&key, ScrollStrategy::Center, cx);
                                    if let Some(ix) = tree.index_of(&key) {
                                        tree.set_selected_index(Some(ix), cx);
                                    }
                                });
                            }
                            if let Some(next) = next {
                                this.load_note(next, None, false, window, cx);
                            } else if created_note {
                                this.load_note(saved_id, None, false, window, cx);
                            } else if this
                                .snapshot
                                .as_ref()
                                .is_some_and(|snapshot| snapshot.id() == &id)
                            {
                                this.load_note(id, None, false, window, cx);
                            } else {
                                this.refresh(window, cx);
                            }
                        }
                        result => {
                            let error = result
                                .err()
                                .unwrap_or_else(|| ServiceError::new(ErrorCode::InvalidRequest));
                            let action = if creating {
                                anynote_core::tr!("workspace.new")
                            } else {
                                anynote_core::tr!("workspace.rename")
                            };
                            this.status = anynote_core::tr!(
                                "workspace.could_not_complete",
                                error_text(&error),
                                action = action
                            );
                            if let Some(rename) = &mut this.rename {
                                rename.saving = false;
                                rename.next = None;
                                rename.input.update(cx, |input, cx| input.focus(window, cx));
                            }
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
            cx.notify();
        });
    }

    pub(super) fn drop_location(
        &self,
        source: &Entry,
        target: &Entry,
        placement: Placement,
    ) -> Option<(Option<Uuid>, Option<Uuid>)> {
        if self.busy
            || source.id == target.id
            || source.id.notebook() != target.id.notebook()
            || self.rename.as_ref().is_some_and(|rename| {
                rename.pending.is_some() && (rename.id == source.id || rename.id == target.id)
            })
        {
            return None;
        }
        let parent = if placement == Placement::Inside {
            if !target.folder {
                return None;
            }
            Some(target.id.note())
        } else {
            target.parent
        };
        let mut ancestor = parent;
        while let Some(id) = ancestor {
            if id == source.id.note() {
                return None;
            }
            ancestor = self.nodes.iter().find(|node| node.id.note() == id)?.parent;
        }
        let before = match placement {
            Placement::Before => Some(target.id.note()),
            Placement::Inside => None,
            Placement::After => self
                .nodes
                .iter()
                .skip_while(|node| node.id != target.id)
                .skip(1)
                .find(|node| node.parent == parent && node.id != source.id)
                .map(|node| node.id.note()),
        };
        Some((parent, before))
    }

    pub(super) fn drop_node(
        &mut self,
        source: &Entry,
        target: &Entry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let placement = self.drop_target.take();
        cx.notify();
        let Some((id, placement)) = placement.filter(|(id, _)| *id == target.id.note()) else {
            return;
        };
        let Some((parent, before)) = self.drop_location(source, target, placement) else {
            return;
        };
        let source_id = source.id.clone();
        self.save_then(window, cx, move |this, window, cx| {
            let Some(source) = this.nodes.iter().find(|node| node.id == source_id) else {
                return;
            };
            if placement == Placement::Inside {
                this.expanded.insert(id.to_string());
            }
            this.execute(
                WorkspaceCommand::Place {
                    id: source_id,
                    expected: source.revision,
                    parent,
                    before,
                },
                window,
                cx,
            );
        });
    }
}
