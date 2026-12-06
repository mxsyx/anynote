use super::*;
use gpui_kit::{
    InteractiveElement, SharedString,
    component::{ActiveTheme, Disableable, checkbox::Checkbox, scroll::ScrollableElement},
    div,
};

pub(super) struct Confirmation {
    operation: Operation,
    title: String,
    description: String,
    lines: Vec<(String, String)>,
    needs_check: bool,
    checked: bool,
    restore: bool,
    backup: Option<BackupVersion>,
}
impl Confirmation {
    pub(super) fn new(operation: Operation, jobs: &[JobDetails], selected: Option<Uuid>) -> Self {
        let restore = matches!(
            operation,
            Operation::LocalRestoreBatch { .. }
                | Operation::CloudRestoreBatch { .. }
                | Operation::LocalRestore { .. }
                | Operation::CloudRestore { .. }
                | Operation::ArchiveRestore { .. }
        );
        let lines = if restore {
            vec![]
        } else {
            jobs.iter()
                .find(|job| Some(job.task().id()) == selected)
                .map(|job| {
                    let mut lines = vec![(
                        anynote_core::tr!("management.preview").into(),
                        job.report().summary().into(),
                    )];
                    lines.extend_from_slice(job.report().lines());
                    lines
                })
                .unwrap_or_default()
        };
        Self {
            title: if restore {
                anynote_core::tr!("management.restore_as_new_notebooks").into()
            } else {
                operation.title().into()
            },
            description: match &operation {
                Operation::CleanupApply { .. } => {
                    anynote_core::tr!("management.move_the_previewed_snapshots_to_quarantine_they_can_still").into()
                }
                Operation::CleanupPurge { .. } => anynote_core::tr!("management.permanently_delete_these_quarantined_snapshots_this_cannot_be_undone").into(),
                _ => operation.confirmation().unwrap_or_default(),
            },
            backup: jobs
                .iter()
                .rev()
                .flat_map(|job| job.report().backups())
                .find(|backup| same_restore_source(backup.restore(), &operation))
                .cloned(),
            operation,
            lines,
            needs_check: !restore,
            checked: false,
            restore,
        }
    }
}
impl ManagementView {
    pub(super) fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let had_surface = self.confirmation.take().is_some();
        if had_surface {
            if let Some(focus) = self.return_focus.take() {
                window.defer(cx, move |window, cx| focus.focus(window, cx));
            }
            cx.notify();
        }
        had_surface
    }
    pub(super) fn submit_surface(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(confirm) = &self.confirmation else {
            return;
        };
        if self.submitting || (confirm.needs_check && !confirm.checked) {
            return;
        }
        let operation = confirm.operation.clone();
        self.back(window, cx);
        self.start(operation, true, window, cx);
    }
    pub(super) fn confirmation_view(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let confirmation = self.confirmation.as_ref().expect("active confirmation");
        let title = confirmation.title.clone();
        let enabled = !self.submitting && (!confirmation.needs_check || confirmation.checked);
        let restore = confirmation.restore;
        let mut body = div()
            .flex()
            .flex_col()
            .gap_4()
            .p_6()
            .child(confirmation.description.clone());
        if restore && let Some(backup) = &confirmation.backup {
            body = body.child(
                div()
                    .rounded_md()
                    .bg(cx.theme().muted)
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(backup.name().to_owned())
                    .child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child(backup.created_at().to_owned()),
                    ),
            );
        }
        for (label, value) in &confirmation.lines {
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child(label.clone()),
                    )
                    .child(value.clone()),
            );
        }
        if confirmation.needs_check {
            body = body.child(
                Checkbox::new("management-confirm-check")
                    .label(anynote_core::tr!(
                        "management.i_have_checked_the_scope_and_consequences"
                    ))
                    .checked(confirmation.checked)
                    .on_click(cx.listener(|this, checked, _, cx| {
                        if let Some(confirmation) = &mut this.confirmation {
                            confirmation.checked = *checked;
                        }
                        cx.notify();
                    })),
            );
        }
        let button = Button::new("management-confirm-submit")
            .label(if restore {
                anynote_core::tr!("management.start_restore")
            } else {
                anynote_core::tr!("management.confirm")
            })
            .disabled(!enabled)
            .on_click(cx.listener(|this, _, window, cx| this.submit_surface(window, cx)));
        self.surface(SharedString::from(title), true, window, cx)
            .child(
                div()
                    .id("management-confirm-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(body),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .px_6()
                    .py_3()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .child(
                        Button::new("management-confirm-cancel")
                            .label(anynote_core::tr!("shell.cancel"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.back(window, cx);
                            })),
                    )
                    .child(if restore {
                        button.primary()
                    } else {
                        button.danger()
                    }),
            )
    }
}

fn same_restore_source(left: &Operation, right: &Operation) -> bool {
    match (left, right) {
        (
            Operation::LocalRestoreBatch {
                target: a,
                batch: b,
                ..
            },
            Operation::LocalRestoreBatch {
                target: x,
                batch: y,
                ..
            },
        ) => (a, b) == (x, y),
        (
            Operation::CloudRestoreBatch {
                connection: a,
                batch: b,
                ..
            },
            Operation::CloudRestoreBatch {
                connection: x,
                batch: y,
                ..
            },
        ) => (a, b) == (x, y),
        (
            Operation::LocalRestore {
                target: a,
                notebook: b,
                ..
            },
            Operation::LocalRestore {
                target: x,
                notebook: y,
                ..
            },
        ) => (a, b) == (x, y),
        (
            Operation::CloudRestore {
                connection: a,
                notebook: b,
                lineage: c,
                generation: d,
                ..
            },
            Operation::CloudRestore {
                connection: w,
                notebook: x,
                lineage: y,
                generation: z,
                ..
            },
        ) => (a, b, c, d) == (w, x, y, z),
        _ => false,
    }
}
