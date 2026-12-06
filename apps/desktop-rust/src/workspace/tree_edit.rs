use super::*;

pub(super) struct Rename {
    pub id: DocumentId,
    pub input: Entity<InputState>,
    pub saving: bool,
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
        self.sidebar_visible = true;
        self.focus_mode = false;
        self.tree.update(cx, |tree, cx| {
            tree.reveal_item(&id.note().to_string().into(), ScrollStrategy::Center, cx);
        });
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
            id,
            input: input.clone(),
            saving: false,
            next: None,
            _subscription: subscription,
        });
        // Popup dismissal restores its previous focus after running the menu action.
        window.defer(cx, move |window, cx| {
            input.update(cx, |input, cx| input.focus(window, cx))
        });
        cx.notify();
    }

    pub(super) fn cancel_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.rename.as_ref().is_some_and(|rename| rename.saving) {
            return;
        }
        self.rename = None;
        self.tree.update(cx, |tree, cx| tree.focus(window, cx));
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
        if title.is_empty()
            || self
                .nodes
                .iter()
                .any(|node| node.id == id && node.title == title)
        {
            let next = self.rename.as_mut().and_then(|rename| rename.next.take());
            self.cancel_rename(window, cx);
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
            // Flushing an open note can advance its revision before the rename.
            let Some(node) = this.nodes.iter().find(|node| node.id == id) else {
                this.rename = None;
                cx.notify();
                return;
            };
            let command = WorkspaceCommand::Patch {
                id: id.clone(),
                expected: node.revision,
                title: Some(title),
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
                            let next = this.rename.take().and_then(|rename| rename.next);
                            if let Some(existing) =
                                this.nodes.iter_mut().find(|entry| entry.id == node.id)
                            {
                                *existing = node;
                            }
                            if let Some(next) = next {
                                this.load_note(next, None, window, cx);
                            } else if this
                                .snapshot
                                .as_ref()
                                .is_some_and(|snapshot| snapshot.id() == &id)
                            {
                                this.load_note(id, None, window, cx);
                            } else {
                                this.refresh(window, cx);
                            }
                        }
                        result => {
                            let error = result
                                .err()
                                .unwrap_or_else(|| ServiceError::new(ErrorCode::InvalidRequest));
                            this.status = format!("重命名未完成：{}", error_text(&error));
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
        if self.busy || source.id == target.id || source.id.notebook() != target.id.notebook() {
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
