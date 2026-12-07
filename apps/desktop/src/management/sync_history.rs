use super::*;
use gpui_kit::{
    SharedString, WeakEntity,
    component::{
        ActiveTheme, IndexPath,
        list::{List, ListDelegate, ListItem, ListState},
    },
    div,
};

pub(super) struct SyncHistory {
    owner: WeakEntity<ManagementView>,
    entries: Vec<JobDetails>,
}
impl SyncHistory {
    pub(super) fn new(owner: WeakEntity<ManagementView>) -> Self {
        Self {
            owner,
            entries: vec![],
        }
    }
}
impl ManagementView {
    pub(super) fn sync_records(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let connection = self
            .overview
            .choices()
            .iter()
            .find(|c| *c.kind() == ChoiceKind::Connection)
            .map(|c| c.id());
        let entries = self
            .jobs
            .iter()
            .rev()
            .filter(|job| match job.operation() {
                Some(
                    Operation::SyncCloudAll { connection: id }
                    | Operation::ResolveSync { connection: id, .. },
                ) => Some(id.as_str()) == connection,
                _ => false,
            })
            .cloned()
            .collect::<Vec<_>>();
        self.sync_records.update(cx, |list, cx| {
            let previous = &list.delegate().entries;
            if previous.len() != entries.len()
                || previous.iter().zip(&entries).any(|(a, b)| {
                    a.task().id() != b.task().id() || a.task().sequence() != b.task().sequence()
                })
            {
                list.delegate_mut().entries = entries;
                cx.notify();
            }
        });
    }
    pub(super) fn sync_records_view(&self, cx: &Context<Self>) -> gpui_kit::Div {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_3()
            .pt_4()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .child(anynote_core::tr!("management.sync.history")),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .child(List::new(&self.sync_records)),
            )
    }
}
impl ListDelegate for SyncHistory {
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
        let job = self.entries.get(ix.row)?;
        let id = job.task().id();
        let date = anynote_services::management::sync_time(job.task().created_at_ms());
        let owner = self.owner.upgrade()?;
        Some(
            ListItem::new(SharedString::from(format!("sync-record-{id}")))
                .h(gpui_kit::rems(3.5))
                .px_2()
                .accessibility_label(format!("{} {}", date, job.report().summary()))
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
                                .child(date)
                                .child(
                                    div()
                                        .truncate()
                                        .text_sm()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(job.report().summary().to_owned()),
                                ),
                        )
                        .child(render::status_tag(job.task().status()))
                        .child(
                            Button::new(SharedString::from(format!("sync-record-details-{id}")))
                                .label(anynote_core::tr!("management.sync.details"))
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    owner.update(cx, |owner, cx| {
                                        owner.selected = Some(id);
                                        owner.report_page = 0;
                                        owner.action_page = 0;
                                        cx.notify();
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
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child(anynote_core::tr!("management.sync.empty"))
    }
}

#[cfg(all(test, feature = "ui-tests"))]
mod tests {
    use super::*;
    use gpui_kit::{TestAppContext, WindowOptions, test::TestWindowExt};

    #[gpui_kit::test]
    fn cloud_history_selects_reports_and_exposes_conflict_choices(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let connection = Uuid::new_v4().to_string();
        let mut task = TaskRecord::new(Uuid::new_v4(), RecoveryPolicy::ReadOnly);
        task.transition(TaskStatus::Failed).unwrap();
        let id = task.id();
        let mut job = JobDetails::new(
            task,
            &Operation::SyncCloudAll {
                connection: connection.clone(),
            },
        );
        let mut report = Report::new(anynote_core::tr!("management.sync.conflict_help"));
        let mut buttons = Vec::new();
        for resolution in [
            SyncResolution::KeepLocal,
            SyncResolution::UseCloud,
            SyncResolution::KeepBoth,
        ] {
            let operation = Operation::ResolveSync {
                connection: connection.clone(),
                notebook: Uuid::new_v4().to_string(),
                plan: "a".repeat(64),
                resolution,
            };
            buttons.push(format!(
                "management-result-{}",
                serde_json::to_string(&operation).unwrap()
            ));
            report = report.action(resolution.label(), operation);
        }
        job.progress(report);
        let (window, view) = cx.update(|cx| {
            gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
                cx.new(|cx| {
                    let mut view = ManagementView::new(window, cx);
                    view.page = Page::Cloud;
                    view.error.clear();
                    view.overview = Report::default().choice(
                        Choice::new(&connection, "Cloud", ChoiceKind::Connection)
                            .with_target(TargetDetails::new("https://example.test", "")),
                    );
                    view.cloud_form.sync(&view.overview, &[], window, cx);
                    view.jobs = vec![job];
                    view.sync_records(window, cx);
                    view
                })
            })
            .unwrap()
        });
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("management-backup-now").is_none());
            assert!(window.find("management-sync-now").visible());
            for button in &buttons {
                assert!(window.find(SharedString::from(button.clone())).visible());
                assert_ne!(
                    window.find(SharedString::from(button.clone())).disabled(),
                    Some(true)
                );
            }
            window.click(SharedString::from(format!("sync-record-details-{id}")), cx);
            assert_eq!(view.read(cx).selected, Some(id));
            // A real click reaches the command path even when the backend is unavailable.
            window.click(SharedString::from(buttons[0].clone()), cx);
            assert!(!view.read(cx).error.is_empty());
            view.update(cx, |view, cx| {
                view.submitting = true;
                cx.notify();
            });
            window.render_frame(cx);
            for button in &buttons {
                assert_eq!(
                    window.find(SharedString::from(button.clone())).disabled(),
                    Some(true)
                );
            }
        })
        .unwrap();
    }
}
