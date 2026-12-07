use super::*;
use gpui_kit::component::notification::Notification;

impl Workspace {
    pub(super) fn import_pending(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || !self.preferences_loaded || self.pending_imports.is_empty() {
            return;
        }
        let Some(book) = self.book else {
            self.status = anynote_core::tr!("workspace.import.choose_notebook").into();
            cx.notify();
            return;
        };
        let Some(client) = self.client(cx) else {
            return;
        };
        let parent = self.selected(cx).and_then(|node| {
            if node.folder {
                Some(node.id.note())
            } else {
                node.parent
            }
        });
        self.save_then(window, cx, move |this, window, cx| {
            let paths = std::mem::take(&mut this.pending_imports);
            this.busy = true;
            this.status = anynote_core::tr!("workspace.import.working").into();
            cx.notify();
            cx.spawn_in(window, async move |this, cx| {
                let mut failed = Vec::new();
                let mut imported = None;
                for path in paths {
                    let name = path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                    match call(&client, WorkspaceCommand::Import { book, parent, path }).await {
                        Ok(WorkspaceReply::Node(node)) => imported = Some(node.id),
                        _ => failed.push(name),
                    }
                }
                let _ = this.update_in(cx, |this, window, cx| {
                    this.busy = false;
                    if !failed.is_empty() {
                        window.push_notification(
                            Notification::error(anynote_core::tr!(
                                "workspace.import.failed_files",
                                failed.join("、")
                            )),
                            cx,
                        );
                    }
                    if let Some(id) = imported {
                        this.load_note(id, None, true, window, cx);
                    } else {
                        this.refresh(window, cx);
                    }
                });
            })
            .detach();
        });
    }
}
