use super::*;
use gpui_kit::{
    SharedString, WeakEntity,
    assets::IconName,
    component::{
        ActiveTheme, Disableable, IndexPath, Sizable,
        list::{ListDelegate, ListItem, ListState},
    },
    div,
};

pub(super) struct BackupHistory {
    owner: WeakEntity<ManagementView>,
    entries: Vec<(BackupVersion, FocusHandle)>,
    source: Option<(Uuid, u64)>,
}

impl BackupHistory {
    pub(super) fn new(owner: WeakEntity<ManagementView>) -> Self {
        Self {
            owner,
            entries: vec![],
            source: None,
        }
    }
}

impl ManagementView {
    pub(super) fn sync_history(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let source = self
            .history_job()
            .map(|job| (job.task().id(), job.task().sequence()));
        if self.history.read(cx).delegate().source != source {
            let backups = self
                .history_job()
                .map(|job| job.report().backups().to_vec())
                .unwrap_or_default();
            let entries = backups
                .into_iter()
                .map(|backup| {
                    let focus = self.trigger(&restore_id(&backup), cx);
                    (backup, focus)
                })
                .collect();
            self.history.update(cx, |list, cx| {
                list.delegate_mut().entries = entries;
                list.delegate_mut().source = source;
                cx.notify();
            });
        } else {
            self.history.update(cx, |_, cx| cx.notify());
        }
    }
}

fn restore_id(backup: &BackupVersion) -> String {
    format!(
        "management-restore-version-{}",
        serde_json::to_string(backup.restore()).unwrap_or_default()
    )
}

impl ListDelegate for BackupHistory {
    type Item = ListItem;

    fn items_count(&self, _: usize, _: &App) -> usize {
        self.entries.len()
    }

    fn render_item(
        &mut self,
        ix: IndexPath,
        _: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> Option<ListItem> {
        let (backup, focus) = self.entries.get(ix.row)?;
        let owner = self.owner.upgrade()?;
        let disabled = owner.read(cx).busy() || backup.status() != TaskStatus::Completed;
        let operation = backup.restore().clone();
        let focus = focus.clone();
        let mut metadata = anynote_core::tr!("management.notebooks", backup.notebooks());
        if let Some(bytes) = backup.bytes() {
            metadata.push_str(&format!(" · {}", targets::backup_size(bytes)));
        }
        Some(
            ListItem::new(SharedString::from(format!(
                "backup-history-{}",
                restore_id(backup)
            )))
            .accessibility_label(format!(
                "{}，{}",
                targets::backup_date(backup.created_at()),
                metadata
            ))
            .h(gpui_kit::rems(3.5))
            .px_2()
            .child(
                div()
                    .flex()
                    .w_full()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .truncate()
                                    .child(targets::backup_date(backup.created_at())),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(metadata),
                            ),
                    )
                    .child(render::status_tag(backup.status()))
                    .child(
                        Button::new(SharedString::from(restore_id(backup)))
                            .track_focus(&focus)
                            .small()
                            .ghost()
                            .icon(IconName::RotateCcw)
                            .accessibility_label(anynote_core::tr!("workspace.restore"))
                            .tooltip(anynote_core::tr!("workspace.restore"))
                            .disabled(disabled)
                            .on_click(cx.listener(move |_, _, window, cx| {
                                focus.focus(window, cx);
                                owner.update(cx, |owner, cx| {
                                    if !owner.busy() {
                                        owner.activate(operation.clone(), window, cx);
                                    }
                                });
                            })),
                    ),
            ),
        )
    }

    fn set_selected_index(
        &mut self,
        _: Option<IndexPath>,
        _: &mut Window,
        _: &mut Context<ListState<Self>>,
    ) {
    }

    fn render_empty(
        &mut self,
        _: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> impl IntoElement {
        div()
            .p_2()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child(anynote_core::tr!("management.no_backups"))
    }
}
