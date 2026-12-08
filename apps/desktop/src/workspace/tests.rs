use super::{Workspace, install_actions, reading};
use anynote_core::{
    document_session::DocumentId,
    workspace::{Book, Entry},
};
use gpui_kit::component::WindowExt;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AppContext, Bounds, TestAppContext, WindowBounds, WindowOptions, px, size};
use uuid::Uuid;

#[gpui_kit::test]
fn custom_editor_keys_dispatch_formatting_and_history(cx: &mut TestAppContext) {
    let (window, editor) = cx.update(|cx| {
        gpui_kit::init(cx);
        crate::shell::install_actions(cx);
        let mut prefs = anynote_core::workspace::Preferences::default();
        prefs
            .shortcuts
            .insert("document.bold".into(), "ctrl-alt-7".into());
        prefs
            .shortcuts
            .insert("document.italic".into(), "ctrl-alt-8".into());
        prefs
            .shortcuts
            .insert("document.undo".into(), "ctrl-alt-9".into());
        super::shortcuts::apply(&prefs, cx);
        gpui_kit::open_window(WindowOptions::default(), cx, |w, cx| {
            cx.new(|cx| crate::document_editor::DocumentEditor::new("Hello".into(), w, cx))
        })
        .unwrap()
    });
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-a"
            } else {
                "ctrl-a"
            },
            cx,
        );
        w.press("ctrl-alt-7", cx);
        assert!(editor.read(cx).source().starts_with("**"));
        assert_eq!(editor.read(cx).text(), "Hello");
        let bold = editor.read(cx).source().to_owned();
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-z"
            } else {
                "ctrl-z"
            },
            cx,
        );
        assert_eq!(editor.read(cx).source(), bold);
        w.press("ctrl-alt-9", cx);
        assert_eq!(editor.read(cx).text(), "Hello");
        assert!(!editor.read(cx).source().contains("**"));
        let plain = editor.read(cx).source().to_owned();
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-b"
            } else {
                "ctrl-b"
            },
            cx,
        );
        assert_eq!(editor.read(cx).source(), plain);
        w.press("ctrl-alt-8", cx);
        assert_ne!(editor.read(cx).source(), plain);
        w.press("ctrl-alt-9", cx);
        assert_eq!(editor.read(cx).source(), plain);
        w.remove_window();
    })
    .unwrap();
}

#[gpui_kit::test]
fn shortcuts_record_cancel_rebind_and_restore(cx: &mut TestAppContext) {
    let (window, view) = cx.update(|cx| {
        gpui_kit::init(cx);
        crate::shell::install_actions(cx);
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Default::default(),
                    size(px(1200.), px(900.)),
                ))),
                ..Default::default()
            },
            cx,
            |w, cx| cx.new(|cx| Workspace::new(w, cx)),
        )
        .unwrap()
    });
    let default = if cfg!(target_os = "macos") {
        "cmd-,"
    } else {
        "ctrl-,"
    };
    cx.update_window(window, |_, w, cx| {
        view.update(cx, |view, cx| {
            view.open_settings(super::settings::Page::Shortcuts, w, cx)
        });
        w.render_frame(cx);
        w.click("settings-shortcut-app.settings", cx);
        w.press("a", cx);
        assert!(w.try_find("settings-shortcut-error").is_some());
        assert!(view.read(cx).preferences.shortcuts.is_empty());
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-n"
            } else {
                "ctrl-n"
            },
            cx,
        );
        assert!(
            w.find("settings-shortcut-error")
                .label()
                .unwrap()
                .contains("新建笔记")
        );
        w.press("escape", cx);
        assert!(w.has_active_dialog(cx));
        assert!(view.read(cx).preferences.shortcuts.is_empty());
        w.click("settings-shortcut-app.settings", cx);
        w.press("ctrl-alt-9", cx);
        assert_eq!(
            view.read(cx).preferences.shortcuts["app.settings"],
            "ctrl-alt-9"
        );
        assert_eq!(
            w.find("settings-shortcut-app.settings").focused(),
            Some(true)
        );
        let count = cx.key_bindings().borrow().bindings().len();
        w.click("settings-shortcut-app.settings", cx);
        w.press("ctrl-alt-8", cx);
        assert_eq!(cx.key_bindings().borrow().bindings().len(), count);
        w.click("settings-done", cx);
    })
    .unwrap();
    cx.update_window(window, |_, w, cx| {
        w.press(default, cx);
        assert!(!view.read(cx).settings_open);
        w.press("ctrl-alt-9", cx);
        assert!(!view.read(cx).settings_open);
        w.press("ctrl-alt-8", cx);
    })
    .unwrap();
    cx.update_window(window, |_, w, cx| {
        assert!(view.read(cx).settings_open);
        w.click("settings-nav-shortcuts", cx);
        w.click("settings-shortcut-app.settings", cx);
        w.press(default, cx);
        assert!(view.read(cx).preferences.shortcuts.is_empty());
        w.click("settings-done", cx);
    })
    .unwrap();
    cx.update_window(window, |_, w, cx| {
        w.press(default, cx);
    })
    .unwrap();
    cx.update_window(window, |_, w, cx| {
        assert!(view.read(cx).settings_open);
        w.remove_window();
    })
    .unwrap();
}

#[gpui_kit::test]
fn app_settings_updates_preferences_switches_sections_and_restores_focus(cx: &mut TestAppContext) {
    let (window, view) = cx.update(|cx| {
        gpui_kit::init(cx);
        install_actions(cx);
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Default::default(),
                    size(px(1200.), px(900.)),
                ))),
                ..Default::default()
            },
            cx,
            |w, cx| cx.new(|cx| Workspace::new(w, cx)),
        )
        .unwrap()
    });
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        w.click("workspace-settings", cx);
    })
    .unwrap();
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        let bounds = w.find("app-settings").bounds();
        assert!(bounds.left() >= px(0.) && bounds.top() >= px(0.));
        assert!(
            bounds.right() <= w.viewport_size().width
                && bounds.bottom() <= w.viewport_size().height
        );
        w.click("settings-nav-appearance", cx);
        w.render_frame(cx);
        w.click("settings-theme-dark", cx);
        w.render_frame(cx);
        assert_eq!(view.read(cx).preferences.theme, "dark");
        w.click("settings-font-size", cx);
        w.press("up", cx);
        w.render_frame(cx);
    })
    .unwrap();
    cx.update(|cx| assert_eq!(view.read(cx).preferences.body_font_size, 17.));
    for (text, key, expected) in [
        (Some("24"), "up", 24.),
        (None, "down", 23.),
        (Some("8"), "blur", 12.),
        (None, "down", 12.),
        (Some("30"), "blur", 24.),
        (Some(""), "blur", 24.),
    ] {
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            w.click("settings-nav-appearance", cx);
            w.click("settings-font-size", cx);
            if let Some(text) = text {
                w.press(
                    if cfg!(target_os = "macos") {
                        "cmd-a"
                    } else {
                        "ctrl-a"
                    },
                    cx,
                );
                w.press("backspace", cx);
                if !text.is_empty() {
                    w.input(text, cx);
                }
            }
            if key == "blur" {
                w.click("settings-nav-general", cx);
            } else {
                w.press(key, cx);
            }
        })
        .unwrap();
        cx.update(|cx| assert_eq!(view.read(cx).preferences.body_font_size, expected));
    }
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        w.click("settings-nav-appearance", cx);
        w.click("settings-reduce-motion", cx);
        w.render_frame(cx);
        assert!(view.read(cx).preferences.reduce_motion);
        assert!(cx.reduce_motion());
        for page in ["general", "shortcuts", "devices", "about", "appearance"] {
            w.click(format!("settings-nav-{page}"), cx);
            w.render_frame(cx);
            assert!(w.try_find("settings-done").is_some());
            if page == "devices" {
                assert!(w.try_find("management-pair-device").is_none());
                assert!(w.try_find("management-tabs").is_none());
                assert!(
                    w.find("settings-nav-devices").bounds().top()
                        > w.find("settings-nav-shortcuts").bounds().top()
                );
            }
        }
    })
    .unwrap();
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        w.press("escape", cx);
        w.render_frame(cx);
    })
    .unwrap();
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        assert!(!view.read(cx).settings_open);
        assert!(!w.has_active_dialog(cx));
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-,"
            } else {
                "ctrl-,"
            },
            cx,
        );
    })
    .unwrap();
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        assert!(view.read(cx).settings_open);
        w.click("settings-done", cx);
        w.render_frame(cx);
        assert!(!view.read(cx).settings_open);
        w.remove_window();
    })
    .unwrap();
}

#[gpui_kit::test]
fn app_settings_selects_release_focus_after_confirmation_and_background_click(
    cx: &mut TestAppContext,
) {
    let (window, view) = cx.update(|cx| {
        gpui_kit::init(cx);
        install_actions(cx);
        gpui_kit::open_window(WindowOptions::default(), cx, |w, cx| {
            cx.new(|cx| Workspace::new(w, cx))
        })
        .unwrap()
    });
    cx.update_window(window, |_, w, cx| {
        view.update(cx, |view, cx| view.settings(w, cx));
        w.render_frame(cx);
    })
    .unwrap();
    for (page, control) in [
        ("appearance", "settings-zoom"),
        ("appearance", "settings-ui-font"),
        ("appearance", "settings-body-font"),
        ("general", "settings-startup"),
    ] {
        let trigger = cx
            .update_window(window, |_, w, cx| {
                w.click(format!("settings-nav-{page}"), cx);
                w.render_frame(cx);
                w.click(control, cx);
                w.render_frame(cx);
                w.press("escape", cx);
                w.render_frame(cx);
                w.focused(cx).expect("Escape returns focus to the select")
            })
            .unwrap();
        cx.update_window(window, |_, w, cx| {
            w.click("settings-page-title", cx);
            w.render_frame(cx);
            assert!(
                !trigger.is_focused(w),
                "{control} must blur on background click"
            );
            w.click(control, cx);
            w.render_frame(cx);
            w.press("down", cx);
            w.press("enter", cx);
        })
        .unwrap();
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            assert!(
                !trigger.is_focused(w),
                "{control} must blur after confirmation"
            );
            assert!(view.read(cx).settings_open);
            let content_focus = w.focused(cx).expect("focus stays inside the dialog");
            w.press("tab", cx);
            w.render_frame(cx);
            assert!(
                !content_focus.is_focused(w),
                "Tab must still reach controls"
            );
        })
        .unwrap();
    }
    cx.update_window(window, |_, w, cx| {
        w.press("escape", cx);
        w.render_frame(cx);
        assert!(!view.read(cx).settings_open);
        w.remove_window();
    })
    .unwrap();
}

#[gpui_kit::test]
fn app_settings_fits_a_narrow_window_at_double_zoom(cx: &mut TestAppContext) {
    let (window, view) = cx.update(|cx| {
        gpui_kit::init(cx);
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Default::default(),
                    size(px(800.), px(600.)),
                ))),
                ..Default::default()
            },
            cx,
            |w, cx| cx.new(|cx| Workspace::new(w, cx)),
        )
        .unwrap()
    });
    cx.update_window(window, |_, w, cx| {
        view.update(cx, |v, cx| {
            v.preferences.font_size = 32.;
            v.apply_theme(w, cx);
            v.settings(w, cx);
        });
        w.render_frame(cx);
        let bounds = w.find("app-settings").bounds();
        assert!(bounds.top() >= px(0.) && bounds.left() >= px(0.));
        assert!(
            bounds.right() <= w.viewport_size().width
                && bounds.bottom() <= w.viewport_size().height
        );
        let done = w.find("settings-done").bounds();
        assert!(
            done.bottom() <= w.viewport_size().height && done.right() <= w.viewport_size().width
        );
        w.click("settings-nav-appearance", cx);
        w.render_frame(cx);
        for id in ["settings-zoom", "settings-ui-font", "settings-body-font"] {
            let control = w.find(id).bounds();
            assert!(
                control.left() >= bounds.left() && control.right() <= bounds.right(),
                "{id}"
            );
        }
        w.remove_window();
    })
    .unwrap();
}

#[gpui_kit::test]
fn ten_thousand_rows_are_virtualized_and_home_end_work_at_double_zoom(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        install_actions(cx);
    });
    let (window, view) = cx.update(|cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Default::default(),
                    size(px(1200.), px(800.)),
                ))),
                ..Default::default()
            },
            cx,
            |w, cx| cx.new(|cx| Workspace::new(w, cx)),
        )
        .unwrap()
    });
    let book = Uuid::new_v4();
    let ids = (0..10_000).map(|_| Uuid::new_v4()).collect::<Vec<_>>();
    cx.update_window(window, |_, w, cx| {
        view.update(cx, |v, cx| {
            v.book = Some(book);
            v.books = vec![Book::new(book, "长目录".into())];
            v.nodes = ids
                .iter()
                .enumerate()
                .map(|(ix, id)| Entry::new(DocumentId::new(book, *id), format!("笔记 {ix}")))
                .collect();
            v.rebuild_tree(cx);
            v.tree.update(cx, |tree, cx| tree.focus(w, cx));
            v.preferences.font_size = 32.;
            v.apply_theme(w, cx);
        });
        w.render_frame(cx);
        assert!(w.try_find(format!("node-{}", ids[0])).is_some());
        assert!(w.try_find(format!("node-{}", ids[500])).is_none());
        w.press("end", cx);
        w.render_frame(cx);
        assert_eq!(view.read(cx).selected(cx).unwrap().id.note(), ids[9999]);
        assert!(w.try_find(format!("node-{}", ids[9999])).is_some());
        w.press("home", cx);
        w.render_frame(cx);
        assert_eq!(view.read(cx).selected(cx).unwrap().id.note(), ids[0]);
        let button = w.find("workspace-settings");
        assert!(button.bounds().right() <= w.viewport_size().width);
        assert!(button.bounds().bottom() <= w.viewport_size().height);
        w.remove_window();
    })
    .unwrap();
}
#[test]
fn reading_projection_preserves_plain_markdown_and_quotes_unknown_source() {
    let plain = "# Heading\n\nA [link](https://example.com)\n\n```rust\nlet a=1;\n```\n";
    assert_eq!(reading::project(plain), plain);
    let source = anynote_editor::builtin::insert("core.details", "detail-1").unwrap();
    let projected = reading::project(&source);
    assert!(projected.contains("```anynote-reading-block"));
    assert!(projected.contains("\\n"));
    assert!(!projected.contains("\n:::anynote"));
}

#[gpui_kit::test]
fn large_document_anchor_waits_for_parse_and_position_restores(cx: &mut TestAppContext) {
    let (window, view) = cx.update(|cx| {
        gpui_kit::init(cx);
        gpui_kit::open_window(WindowOptions::default(), cx, |w, cx| {
            cx.new(|cx| Workspace::new(w, cx))
        })
        .unwrap()
    });
    let source = format!(
        "{}\n# 最后一个锚点\n",
        "A long paragraph with searchable content.\n\n".repeat(2000)
    );
    cx.update(|cx| {
        view.update(cx, |v, cx| {
            let book = Uuid::new_v4();
            v.book = Some(book);
            v.books = vec![Book::new(book, "阅读".into())];
            v.snapshot = Some(anynote_core::document_session::DocumentSnapshot::new(
                DocumentId::new(book, Uuid::new_v4()),
                1,
                Uuid::new_v4(),
                anynote_core::document_session::DocumentContent::new(
                    "长文档".into(),
                    source.clone(),
                ),
            ));
            v.set_reading_text(&source, cx);
            v.pending_anchor = Some("最后一个锚点".into());
            v.restore_reading_target(cx);
        })
    });
    for _ in 0..100 {
        cx.run_until_parked();
        cx.update_window(window, |_, w, cx| w.render_frame(cx))
            .unwrap();
        if cx.read(|cx| {
            view.read(cx).pending_anchor.is_none()
                && view
                    .read(cx)
                    .reader
                    .read(cx)
                    .list_state()
                    .logical_scroll_top()
                    .item_ix
                    > 1000
        }) {
            break;
        }
    }
    cx.read(|cx| {
        let v = view.read(cx);
        assert!(v.pending_anchor.is_none());
        assert!(v.reader.read(cx).list_state().logical_scroll_top().item_ix > 1000);
    });
    cx.update(|cx| {
        view.update(cx, |v, cx| {
            let mut position = anynote_core::workspace::ReadingPosition::default();
            position.block = 100;
            v.pending_position = Some(position);
            v.restore_reading_target(cx);
            assert_eq!(
                v.reader.read(cx).list_state().logical_scroll_top().item_ix,
                100
            );
        })
    });
    cx.update_window(window, |_, w, _| w.remove_window())
        .unwrap();
}

#[test]
fn startup_selects_saved_notebook_and_falls_back_when_unavailable() {
    use anynote_core::workspace::Preferences;
    let first = Book::new(Uuid::new_v4(), "第一本".into());
    let mut saved = Book::new(Uuid::new_v4(), "上次使用".into());
    let mut preferences = Preferences::default();
    preferences.active_book = Some(saved.id);
    let books = [first.clone(), saved.clone()];
    assert_eq!(
        super::preferred_book(&books, None, &preferences),
        Some(saved.id)
    );
    assert_eq!(
        super::preferred_book(&books, Some(first.id), &preferences),
        Some(first.id)
    );
    saved.unavailable = true;
    assert_eq!(
        super::preferred_book(&[first.clone(), saved.clone()], None, &preferences),
        Some(first.id)
    );
    assert_eq!(super::preferred_book(&[saved], None, &preferences), None);
    assert_eq!(super::preferred_book(&[], None, &preferences), None);
    preferences.active_book = Some(Uuid::new_v4());
    preferences
        .recent
        .push(DocumentId::new(first.id, Uuid::new_v4()));
    assert_eq!(
        super::preferred_book(std::slice::from_ref(&first), None, &preferences),
        Some(first.id)
    );
}

#[gpui_kit::test]
fn heading_links_focus_the_editable_document(cx: &mut TestAppContext) {
    let (window, view) = cx.update(|cx| {
        gpui_kit::init(cx);
        gpui_kit::open_window(WindowOptions::default(), cx, |w, cx| {
            cx.new(|cx| Workspace::new(w, cx))
        })
        .unwrap()
    });
    cx.update_window(window, |_, window, cx| {
        view.update(cx, |view, cx| {
            let snapshot = anynote_core::document_session::DocumentSnapshot::new(
                DocumentId::new(Uuid::new_v4(), Uuid::new_v4()),
                1,
                Uuid::new_v4(),
                anynote_core::document_session::DocumentContent::new(
                    "链接定位".into(),
                    "# First\n\nBody\n\n## Target heading\n\nEditable content".into(),
                ),
            );
            let editor = cx.new(|cx| {
                crate::document_editor::DocumentEditor::embedded(snapshot.clone(), window, cx)
            });
            let target = editor.read(cx).headings().nth(1).unwrap().0;
            view.snapshot = Some(snapshot);
            view.editor = Some(editor.clone());
            view.follow_link("#target-heading", window, cx);
            assert_eq!(editor.read(cx).active_heading(), Some(target));
            assert!(gpui_kit::Focusable::focus_handle(editor.read(cx), cx).is_focused(window));
            view.follow_link("#missing", window, cx);
            assert_eq!(editor.read(cx).active_heading(), Some(target));
            assert_eq!(view.status, "未找到此锚点");
        });
        window.remove_window();
    })
    .unwrap();
}

#[gpui_kit::test]
fn find_replace_card_keeps_editor_actions_and_responsive_placement(cx: &mut TestAppContext) {
    let (handle, workspace) = cx.update(|cx| {
        gpui_kit::init(cx);
        crate::shell::install_actions(cx);
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Default::default(),
                    size(px(1600.), px(900.)),
                ))),
                ..Default::default()
            },
            cx,
            |window, cx| cx.new(|cx| Workspace::new(window, cx)),
        )
        .unwrap()
    });
    cx.update_window(handle, |_, window, cx| {
        workspace.update(cx, |view, cx| {
            let snapshot = anynote_core::document_session::DocumentSnapshot::new(
                DocumentId::new(Uuid::new_v4(), Uuid::new_v4()),
                1,
                Uuid::new_v4(),
                anynote_core::document_session::DocumentContent::new(
                    "查找替换".into(),
                    "# Heading\n\nalpha alpha".into(),
                ),
            );
            view.book = Some(snapshot.id().notebook());
            view.sidebar_visible = false;
            let editor = cx.new(|cx| {
                crate::document_editor::DocumentEditor::embedded(snapshot.clone(), window, cx)
            });
            view.editor_subscription = Some(cx.observe(&editor, |_, _, cx| cx.notify()));
            view.editor = Some(editor);
            view.snapshot = Some(snapshot);
            cx.notify();
        });
        window.render_frame(cx);
        let document_top = window.find("document-content").bounds().top();
        for key in if cfg!(target_os = "macos") {
            ["cmd-f", "cmd-alt-f"]
        } else {
            ["ctrl-f", "ctrl-h"]
        } {
            window.click("document-title-input", cx);
            window.press(key, cx);
            assert!(window.try_find("find-replace").is_some());
            assert_eq!(window.find("find-query").focused(), Some(true));
            window.click("close-find", cx);
            workspace.update(cx, |view, cx| view.focus.focus(window, cx));
            window.press(key, cx);
            assert!(window.try_find("find-replace").is_some());
            assert_eq!(window.find("find-query").focused(), Some(true));
            window.click("close-find", cx);
        }
        window.click("find-text", cx);
        window.render_frame(cx);
        let find = window.find("find-replace").bounds();
        let inspector = window.find("workspace-inspector").bounds();
        assert_eq!(find.left(), inspector.left());
        assert_eq!(find.right(), inspector.right());
        assert!(find.bottom() < inspector.top());
        assert_eq!(window.find("document-content").bounds().top(), document_top);
        window.input("alpha", cx);
        window.click("find-next", cx);
        window.click("replace-value", cx);
        window.input("beta", cx);
        window.click("replace-all", cx);
        assert_eq!(
            workspace.read(cx).editor.as_ref().unwrap().read(cx).text(),
            "Heading\nbeta beta"
        );
        assert_eq!(window.find("replace-all").disabled(), Some(true));
        window.click("workspace-inspector-toggle", cx);
        window.render_frame(cx);
        assert!(window.try_find("workspace-inspector").is_none());
        assert!(window.try_find("find-replace").is_some());
        window.click("close-find", cx);
        window.render_frame(cx);
        assert!(window.try_find("find-replace").is_none());
        assert_eq!(window.find("document-content").focused(), Some(true));
        window.click("workspace-inspector-toggle", cx);
        window.click("find-text", cx);
    })
    .unwrap();
    for width in [720., 1600.] {
        cx.simulate_window_resize(handle, size(px(width), px(700.)));
        cx.update_window(handle, |_, window, cx| {
            gpui_kit::component::Theme::change(
                if width < 1000. {
                    gpui_kit::component::ThemeMode::Dark
                } else {
                    gpui_kit::component::ThemeMode::Light
                },
                Some(window),
                cx,
            );
            window.render_frame(cx);
            let find = window.find("find-replace").bounds();
            assert!(find.left() >= px(0.) && find.right() <= window.viewport_size().width);
            for id in [
                "find-query",
                "find-previous",
                "find-next",
                "close-find",
                "replace-value",
                "replace-next",
                "replace-all",
            ] {
                let control = window.find(id).bounds();
                assert!(
                    control.left() >= find.left() && control.right() <= find.right(),
                    "{id}"
                );
            }
            if width < 1000. {
                assert!(window.try_find("workspace-inspector").is_none());
                assert!(find.bottom() <= window.find("document-content").bounds().top());
            } else {
                assert!(find.bottom() < window.find("workspace-inspector").bounds().top());
            }
        })
        .unwrap();
    }
    cx.update_window(handle, |_, window, cx| {
        window.click("workspace-focus-mode", cx);
        window.render_frame(cx);
        assert!(window.try_find("workspace-inspector").is_none());
        assert!(
            window.find("find-replace").bounds().bottom()
                <= window.find("document-content").bounds().top()
        );
        window.click("find-query", cx);
        window.press("escape", cx);
        window.render_frame(cx);
        assert!(window.try_find("find-replace").is_none());
        assert_eq!(window.find("document-content").focused(), Some(true));
        window.remove_window();
    })
    .unwrap();
}

#[gpui_kit::test]
fn shortcut_regions_skip_hidden_panels_and_tree_commands_keep_scope(cx: &mut TestAppContext) {
    use gpui_kit::Focusable;
    let (handle, workspace) = cx.update(|cx| {
        gpui_kit::init(cx);
        crate::shell::install_actions(cx);
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Default::default(),
                    size(px(1600.), px(900.)),
                ))),
                ..Default::default()
            },
            cx,
            |window, cx| cx.new(|cx| Workspace::new(window, cx)),
        )
        .unwrap()
    });
    cx.update_window(handle, |_, window, cx| {
        let id = DocumentId::new(Uuid::new_v4(), Uuid::new_v4());
        workspace.update(cx, |view, cx| {
            let snapshot = anynote_core::document_session::DocumentSnapshot::new(
                id.clone(),
                1,
                Uuid::new_v4(),
                anynote_core::document_session::DocumentContent::new(
                    "Title".into(),
                    "# Heading\n\nBody".into(),
                ),
            );
            view.editor = Some(cx.new(|cx| {
                crate::document_editor::DocumentEditor::embedded(snapshot.clone(), window, cx)
            }));
            view.snapshot = Some(snapshot);
            view.book = Some(id.notebook());
            view.nodes = vec![Entry::new(id.clone(), "Title".into())];
            view.rebuild_tree(cx);
            view.tree
                .update(cx, |tree, cx| tree.set_selected_index(Some(0), cx));
        });
        window.render_frame(cx);
        let editor = workspace.read(cx).editor.clone().unwrap();
        editor.read(cx).focus_handle(cx).focus(window, cx);
        let primary = if cfg!(target_os = "macos") {
            "cmd"
        } else {
            "ctrl"
        };
        window.press(&format!("{primary}-\\"), cx);
        assert!(!workspace.read(cx).sidebar_visible);
        window.press(&format!("{primary}-\\"), cx);
        assert!(workspace.read(cx).sidebar_visible);
        window.press(&format!("{primary}-alt-l"), cx);
        assert!(!workspace.read(cx).inspector_visible);
        window.press(&format!("{primary}-alt-l"), cx);
        assert!(workspace.read(cx).inspector_visible);
        window.press(&format!("{primary}-shift-f"), cx);
        window.render_frame(cx);
        assert!(workspace.read(cx).focus_mode);
        assert!(window.try_find("workspace-notebooks").is_none());
        window.press(&format!("{primary}-shift-p"), cx);
        for _ in 0..3 {
            window.simulate_next_frame(cx);
            window.render_frame(cx);
        }
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let primary = if cfg!(target_os = "macos") {
            "cmd"
        } else {
            "ctrl"
        };
        let editor = workspace.read(cx).editor.clone().unwrap();
        assert!(!workspace.read(cx).focus_mode);
        assert!(window.try_find("新建笔记本").is_some());
        window.press("escape", cx);
        window.render_frame(cx);
        editor.read(cx).focus_handle(cx).focus(window, cx);
        window.press("f6", cx);
        assert!(workspace.read(cx).outline_focus.is_focused(window));
        window.press(&format!("{primary}-alt-l"), cx);
        assert!(editor.read(cx).focus_handle(cx).is_focused(window));
        window.press(&format!("{primary}-alt-l"), cx);
        window.render_frame(cx);
        window.press("f6", cx);
        assert!(workspace.read(cx).outline_focus.is_focused(window));
        window.press("f6", cx);
        assert!(
            workspace
                .read(cx)
                .tree_region_focus
                .contains_focused(window, cx)
        );
        window.press("f6", cx);
        assert!(editor.read(cx).focus_handle(cx).is_focused(window));
        window.press("shift-f6", cx);
        window.press("f2", cx);
        assert_eq!(
            &workspace.read(cx).rename.as_ref().unwrap().id,
            workspace.read(cx).snapshot.as_ref().unwrap().id()
        );
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.press("delete", cx);
        assert!(workspace.read(cx).rename.is_some());
        window.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        assert!(workspace.read(cx).rename.is_none());
        window.press(
            if cfg!(target_os = "macos") {
                "cmd-shift-n"
            } else {
                "ctrl-shift-n"
            },
            cx,
        );
        assert!(
            workspace
                .read(cx)
                .rename
                .as_ref()
                .unwrap()
                .pending
                .as_ref()
                .unwrap()
                .folder
        );
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        let editor = workspace.read(cx).editor.clone().unwrap();
        workspace.update(cx, |view, cx| {
            view.sidebar_visible = false;
            view.inspector_visible = false;
            cx.notify();
        });
        window.render_frame(cx);
        editor.read(cx).focus_handle(cx).focus(window, cx);
        window.press("f6", cx);
        assert!(editor.read(cx).focus_handle(cx).is_focused(window));
        window.press("f2", cx);
        assert!(workspace.read(cx).rename.is_none());
        window.remove_window();
    })
    .unwrap();
}

#[gpui_kit::test]
fn shortcut_aliases_rebind_restore_and_reserve_navigation(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::shell::install_actions(cx);
        let mut prefs = anynote_core::workspace::Preferences::default();
        for shortcut in super::shortcuts::ALL {
            let key =
                gpui_kit::Keystroke::parse_with_os(&shortcut.default_key(), cx.platform_info().os)
                    .unwrap();
            assert!(
                super::shortcuts::validate(shortcut, &key, &prefs, cx).is_ok(),
                "{}: {:?}",
                shortcut.id,
                super::shortcuts::validate(shortcut, &key, &prefs, cx)
            );
        }

        let shortcut = super::shortcuts::ALL
            .iter()
            .find(|s| s.id == "note.search")
            .unwrap();
        let key =
            gpui_kit::Keystroke::parse_with_os(&shortcut.default_key(), cx.platform_info().os)
                .unwrap();
        assert!(super::shortcuts::validate(shortcut, &key, &prefs, cx).is_ok());
        let reserved = gpui_kit::Keystroke::parse_with_os(
            if cfg!(target_os = "macos") {
                "alt-right"
            } else {
                "ctrl-right"
            },
            cx.platform_info().os,
        )
        .unwrap();
        assert!(super::shortcuts::validate(shortcut, &reserved, &prefs, cx).is_err());
        prefs
            .shortcuts
            .insert("document.find.next".into(), "ctrl-alt-g".into());
        super::shortcuts::apply(&prefs, cx);
        let count = cx.key_bindings().borrow().bindings().len();
        super::shortcuts::apply(&prefs, cx);
        assert_eq!(cx.key_bindings().borrow().bindings().len(), count);
        prefs.shortcuts.clear();
        super::shortcuts::apply(&prefs, cx);
        assert!(super::shortcuts::validate(shortcut, &key, &prefs, cx).is_ok());
    });
}
