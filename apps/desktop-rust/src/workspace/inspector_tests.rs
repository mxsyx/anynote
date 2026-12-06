use super::Workspace;
use anynote_core::{
    document_session::{DocumentId, DocumentSnapshot},
    workspace::Book,
};
use gpui_kit::component::{IndexPath, list::ListDelegate};
use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AnyWindowHandle, AppContext, Bounds, Entity, EntityInputHandler, Focusable, TestAppContext,
    WindowBounds, WindowOptions, px, size,
};
use uuid::Uuid;

fn open(cx: &mut TestAppContext, body: &str) -> (AnyWindowHandle, Entity<Workspace>) {
    let (handle, workspace) = cx.update(|cx| {
        gpui_kit::init(cx);
        crate::shell::install_actions(cx);
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Default::default(),
                    size(px(1440.), px(900.)),
                ))),
                ..Default::default()
            },
            cx,
            |window, cx| cx.new(|cx| Workspace::new(window, cx)),
        )
        .unwrap()
    });
    cx.update_window(handle, |_, window, cx| {
        workspace.update(cx, |workspace, cx| {
            let id = DocumentId::new(Uuid::new_v4(), Uuid::new_v4());
            let snapshot = DocumentSnapshot::new(
                id.clone(),
                1,
                Uuid::new_v4(),
                anynote_core::document_session::DocumentContent::new("Outline".into(), body.into()),
            );
            workspace.book = Some(id.notebook());
            workspace.books = vec![Book::new(id.notebook(), "Book".into())];
            workspace.mount_editor(&snapshot, window, cx);
            workspace.snapshot = Some(snapshot);
            workspace.sync_outline(window, cx);
            workspace
                .editor
                .as_ref()
                .unwrap()
                .read(cx)
                .focus_handle(cx)
                .focus(window, cx);
        });
        window.render_frame(cx);
    })
    .unwrap();
    (handle, workspace)
}

#[gpui_kit::test]
fn outline_keyboard_browses_before_confirming_and_pointer_returns_to_editor(
    cx: &mut TestAppContext,
) {
    let (handle, workspace) = open(cx, "Intro\n\n# First\n\nBody\n\n## Second");
    cx.update_window(handle, |_, window, cx| {
        let editor = workspace.read(cx).editor.clone().unwrap();
        let before = editor.read(cx).selection();
        window.press("f6", cx);
        assert!(workspace.read(cx).outline_focus.is_focused(window));
        window.press("down", cx);
        window.press("down", cx);
        assert_eq!(
            workspace.read(cx).outline.read(cx).selected_index(),
            Some(IndexPath::new(2))
        );
        assert_eq!(editor.read(cx).selection(), before);
        assert_eq!(editor.read(cx).active_heading(), None);
        window.press("enter", cx);
    })
    .unwrap();
    cx.update_window(handle, |_, window, cx| {
        let editor = workspace.read(cx).editor.clone().unwrap();
        let second = editor.read(cx).headings().nth(1).unwrap().0;
        assert_eq!(editor.read(cx).active_heading(), Some(second));
        assert!(editor.read(cx).focus_handle(cx).is_focused(window));
        window.click("workspace-outline-title", cx);
    })
    .unwrap();
    cx.update_window(handle, |_, window, cx| {
        let editor = workspace.read(cx).editor.clone().unwrap();
        assert_eq!(editor.read(cx).selection(), 0..0);
        assert!(editor.read(cx).focus_handle(cx).is_focused(window));
        assert_eq!(
            editor.read(cx).source(),
            "Intro\n\n# First\n\nBody\n\n## Second"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn outline_updates_after_heading_edits_and_document_switch(cx: &mut TestAppContext) {
    let (handle, workspace) = open(cx, "Intro\n\n# First\n\n## Second");
    cx.update_window(handle, |_, window, cx| {
        window.press("f6", cx);
        window.press("down", cx);
        window.press("down", cx);
        let editor = workspace.read(cx).editor.clone().unwrap();
        editor.update(cx, |editor, cx| {
            editor.replace_text_in_range(Some(6..11), "Renamed", window, cx);
        });
    })
    .unwrap();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let editor = workspace.read(cx).editor.clone().unwrap();
        let first = editor.read(cx).headings().next().unwrap().0;
        assert_eq!(
            window.find(("outline-heading", first)).label(),
            Some("定位标题：Renamed")
        );
        assert_eq!(
            workspace.read(cx).outline.read(cx).selected_index(),
            Some(IndexPath::new(2))
        );
        editor.update(cx, |editor, cx| editor.focus_start(window, cx));
        window.dispatch_action(Box::new(crate::document_editor::RunCommand::new("h1")), cx);
        workspace.read(cx).outline_focus.clone().focus(window, cx);
    })
    .unwrap();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            workspace
                .read(cx)
                .outline
                .read(cx)
                .delegate()
                .items_count(0, cx),
            4
        );
        window.press("f6", cx);
        window.press("down", cx);
        window.press("down", cx);
        assert_eq!(
            workspace.read(cx).outline.read(cx).selected_index(),
            Some(IndexPath::new(3))
        );
        window.press("enter", cx);
    })
    .unwrap();
    cx.update_window(handle, |_, window, cx| {
        let editor = workspace.read(cx).editor.clone().unwrap();
        assert_eq!(
            editor.read(cx).headings().last().unwrap().0,
            editor.read(cx).active_heading().unwrap()
        );
        window.dispatch_action(
            Box::new(crate::document_editor::RunCommand::new("paragraph")),
            cx,
        );
        workspace.read(cx).outline_focus.clone().focus(window, cx);
    })
    .unwrap();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            workspace
                .read(cx)
                .outline
                .read(cx)
                .delegate()
                .items_count(0, cx),
            3
        );
        assert_eq!(
            workspace.read(cx).outline.read(cx).selected_index(),
            Some(IndexPath::new(2))
        );
        workspace.update(cx, |workspace, cx| {
            let snapshot = DocumentSnapshot::new(
                DocumentId::new(Uuid::new_v4(), Uuid::new_v4()),
                1,
                Uuid::new_v4(),
                anynote_core::document_session::DocumentContent::new(
                    "Other".into(),
                    "Plain body".into(),
                ),
            );
            workspace.mount_editor(&snapshot, window, cx);
            workspace.snapshot = Some(snapshot);
            workspace.sync_outline(window, cx);
        });
        window.render_frame(cx);
        assert_eq!(
            workspace
                .read(cx)
                .outline
                .read(cx)
                .delegate()
                .items_count(0, cx),
            1
        );
        assert_eq!(
            workspace.read(cx).outline.read(cx).selected_index(),
            Some(IndexPath::new(0))
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn outline_blocks_navigation_during_composition(cx: &mut TestAppContext) {
    let (handle, workspace) = open(cx, "Intro\n\n# First\n\n## Second");
    cx.update_window(handle, |_, window, cx| {
        let editor = workspace.read(cx).editor.clone().unwrap();
        editor.update(cx, |editor, cx| {
            editor.replace_and_mark_text_in_range(None, "中文", None, window, cx);
        });
    })
    .unwrap();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let editor = workspace.read(cx).editor.clone().unwrap();
        let first = editor.read(cx).headings().next().unwrap().0;
        assert!(
            editor.read(cx).focus_handle(cx).is_focused(window),
            "before outline click"
        );
        window.click(("outline-heading", first), cx);
        assert!(
            editor.read(cx).focus_handle(cx).is_focused(window),
            "after outline click"
        );
        window.press("f6", cx);
        assert!(editor.read(cx).is_composing());
        assert!(editor.read(cx).focus_handle(cx).is_focused(window));
        assert_eq!(editor.read(cx).active_heading(), None);
        editor.update(cx, |editor, cx| editor.unmark_text(window, cx));
    })
    .unwrap();
    cx.update_window(handle, |_, window, cx| {
        window.press("f6", cx);
        window.press("down", cx);
        window.press("enter", cx);
    })
    .unwrap();
    cx.update_window(handle, |_, window, cx| {
        let editor = workspace.read(cx).editor.clone().unwrap();
        assert!(editor.read(cx).active_heading().is_some());
        assert!(editor.read(cx).focus_handle(cx).is_focused(window));
    })
    .unwrap();
}

#[gpui_kit::test]
fn outline_virtualizes_long_documents_and_keeps_selected_row_visible_at_zoom(
    cx: &mut TestAppContext,
) {
    let body = (0..500)
        .map(|ix| format!("# Heading {ix}\n\nBody\n\n"))
        .collect::<String>();
    let (handle, workspace) = open(cx, &body);
    cx.update_window(handle, |_, window, cx| {
        let editor = workspace.read(cx).editor.clone().unwrap();
        let last = editor.read(cx).headings().last().unwrap().0;
        assert!(window.try_find(("outline-heading", last)).is_none());
        window.press("f6", cx);
        for _ in 0..30 {
            window.press("down", cx);
        }
        let selected = workspace
            .read(cx)
            .outline
            .read(cx)
            .selected_index()
            .unwrap()
            .row;
        let key = editor.read(cx).headings().nth(selected - 1).unwrap().0;
        let viewport = window.find("workspace-outline").bounds();
        let row = window.find(("outline-heading", key)).bounds();
        assert!(row.top() >= viewport.top() && row.bottom() <= viewport.bottom());
    })
    .unwrap();
    cx.simulate_window_resize(handle, size(px(2880.), px(1200.)));
    cx.update_window(handle, |_, window, cx| {
        workspace.update(cx, |workspace, cx| {
            workspace.preferences.font_size = 32.;
            workspace.apply_theme(window, cx);
        });
        window.render_frame(cx);
        window.press("down", cx);
        let editor = workspace.read(cx).editor.clone().unwrap();
        let selected = workspace
            .read(cx)
            .outline
            .read(cx)
            .selected_index()
            .unwrap()
            .row;
        let key = editor.read(cx).headings().nth(selected - 1).unwrap().0;
        let viewport = window.find("workspace-outline").bounds();
        let row = window.find(("outline-heading", key)).bounds();
        assert_eq!(row.size.height, window.rem_size() * 1.75);
        assert!(row.top() >= viewport.top() && row.bottom() <= viewport.bottom());
    })
    .unwrap();
}

#[gpui_kit::test]
fn outline_is_reachable_as_one_tab_stop(cx: &mut TestAppContext) {
    let (handle, workspace) = open(cx, "Intro\n\n# First\n\n## Second");
    cx.update_window(handle, |_, window, _| window.activate_window())
        .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        let mut reached = false;
        for _ in 0..80 {
            window.focus_next(cx);
            window.render_frame(cx);
            if workspace
                .read(cx)
                .outline_region_focus
                .contains_focused(window, cx)
            {
                reached = true;
                break;
            }
        }
        assert!(reached, "Tab must reach the outline");
    })
    .unwrap();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(workspace.read(cx).outline_focus.is_focused(window));
        window.press("down", cx);
        assert_eq!(
            workspace.read(cx).outline.read(cx).selected_index(),
            Some(IndexPath::new(1))
        );
        window.press("tab", cx);
        assert!(
            !workspace
                .read(cx)
                .outline_region_focus
                .contains_focused(window, cx)
        );
    })
    .unwrap();
}
