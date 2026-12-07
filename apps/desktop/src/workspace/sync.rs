use super::*;

impl Workspace {
    pub(super) fn watch_workspace_changes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.client(cx) else {
            return;
        };
        if self.backend_epoch == Some(client.epoch()) {
            return;
        }
        self.backend_epoch = Some(client.epoch());
        let changes = client.workspace_changes();
        self.workspace_changes = Some(cx.spawn_in(window, async move |this, cx| {
            while changes.recv().await.is_ok() {
                loop {
                    let ready = this.update_in(cx, |this, window, cx| {
                        if this.busy || this.rename.is_some() || this.note_task.is_some() {
                            return false;
                        }
                        while changes.try_recv().is_ok() {}
                        this.refresh(window, cx);
                        true
                    });
                    match ready {
                        Ok(true) => break,
                        Err(_) => return,
                        Ok(false) => {
                            cx.background_executor()
                                .timer(Duration::from_millis(50))
                                .await;
                        }
                    }
                }
            }
        }));
    }
}
