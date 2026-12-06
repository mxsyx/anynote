use super::*;
use core::prelude::v1::test;
use gpui_kit::test::TestWindowExt;

#[gpui_kit::test]
fn outline_uses_parsed_headings_and_navigates_without_editing(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let source = "# 重复标题\n\n正文\n\n```markdown\n# 代码中的标题\n```\n\n## 重复标题\n\n末尾";
    let (window, editor) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |w, cx| {
            cx.new(|cx| DocumentEditor::new(source.into(), w, cx))
        })
        .unwrap()
    });
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        editor.update(cx, |editor, cx| {
            let headings = editor
                .headings()
                .map(|(key, level, title)| (key, level, title.to_owned()))
                .collect::<Vec<_>>();
            assert_eq!(headings.len(), 2);
            assert_ne!(headings[0].0, headings[1].0);
            assert_eq!((headings[1].1, headings[1].2.as_str()), (2, "重复标题"));
            assert_eq!(editor.active_heading(), Some(headings[0].0));
            editor.focus_heading(headings[1].0, w, cx);
            assert_eq!(editor.active_heading(), Some(headings[1].0));
            assert_eq!(
                editor.selection().start,
                editor.text().rfind("重复标题").unwrap()
            );
            assert_eq!(editor.source(), source);
            assert_eq!(editor.undo_steps(), 0);
            assert!(editor.focus.is_focused(w));
            let end = editor.text().len();
            let _ = editor.state.select(end, end);
            assert_eq!(editor.active_heading(), Some(headings[1].0));
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn title_aligns_with_body_and_composition_keeps_body_unchanged(cx: &mut TestAppContext) {
    use anynote_core::document_session::*;
    use gpui_kit::test::TestInput;
    cx.update(|cx| {
        gpui_kit::init(cx);
        install_actions(cx);
    });
    let snapshot = DocumentSnapshot::new(
        DocumentId::new(uuid::Uuid::new_v4(), uuid::Uuid::new_v4()),
        1,
        uuid::Uuid::new_v4(),
        DocumentContent::new("Note".into(), "Body text".into()),
    );
    let (window, editor) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |w, cx| {
            cx.new(|cx| DocumentEditor::from_snapshot(snapshot, w, cx))
        })
        .unwrap()
    });
    for width in [1440., 720., 400.] {
        cx.simulate_window_resize(window, size(px(width), px(600.)));
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            let title = w.find("document-title-input").bounds();
            let view = editor.read(cx);
            let frame = view.geometry.borrow();
            let body = frame.leaves[&view.keys[0]].bounds();
            assert_eq!(title.left(), body.left());
            assert!(title.bottom() < body.top());
            assert!(title.right() <= w.find("document-content").bounds().right());
        })
        .unwrap();
    }
    cx.update_window(window, |_, w, cx| {
        w.click("document-title-input", cx);
        w.press("secondary-a", cx);
        let title = editor.read(cx).title.clone();
        let bounds = w.find("document-title-input").bounds();
        let mut input = TestInput::new(ElementInputHandler::new(bounds, title), w);
        input.compose_text(None, "候选", None, cx);
        assert!(input.marked_text_range(cx).is_some());
        assert_eq!(editor.read(cx).source(), "Body text");
        input.commit_text("确认标题", cx);
        assert!(input.marked_text_range(cx).is_none());
        assert_eq!(editor.read(cx).title.read(cx).value().as_str(), "确认标题");
        assert_eq!(editor.read(cx).source(), "Body text");
    })
    .unwrap();
}
