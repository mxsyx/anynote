#![cfg(feature = "ui-tests")]
use anynote_core::{backend::*, document_session::*, image::*};
use anynote_desktop::{
    backend_session::BackendSession,
    document_editor::{self, DocumentEditor},
};
use core::prelude::v1::test;
use gpui_kit::{
    test::{TestEventExt, TestQueryExt, TestWindowExt},
    *,
};
use std::time::Duration;
use uuid::Uuid;
#[path = "support/media_ui.rs"]
mod media_ui;
use media_ui::{Backend, click_label, reply, spin};

fn assert_image_selection_bounds(w: &Window, label: &str, cx: &App) {
    use gpui_kit::component::ActiveTheme;

    let image = w
        .find_all_by_label(label)
        .into_iter()
        .find(|image| image.selected().is_some())
        .unwrap();
    assert_eq!(image.selected(), Some(true));
    let expected = image.bounds().scale(w.scale_factor());
    let mut outlines = w
        .painted_quads()
        .into_iter()
        .filter(|quad| {
            quad.border_color == cx.theme().primary
                && quad.border_widths.top > ScaledPixels::default()
                && quad.border_widths.bottom > ScaledPixels::default()
        })
        .map(|quad| quad.bounds)
        .collect::<Vec<_>>();
    outlines.dedup();
    assert_eq!(
        outlines,
        vec![expected],
        "selection must outline the clicked image"
    );
    let handle = w.find_by_label("Resize image").bounds();
    assert!((handle.center().y - image.bounds().center().y).abs() < px(1.));
}

fn open_image_document(
    cx: &mut TestAppContext,
    count: usize,
    width: u32,
    height: u32,
) -> (AnyWindowHandle, Backend, Entity<DocumentEditor>) {
    cx.background_executor.allow_parking();
    let backend = Backend::new();
    let Reply::Document(base) = reply(&backend.client, Command::CreateDocument) else {
        panic!()
    };
    let mut encoded = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(width, height)
        .write_to(&mut encoded, image::ImageFormat::Png)
        .unwrap();
    let resources = (0..count).map(|_| Uuid::new_v4()).collect::<Vec<_>>();
    let mut snapshot = base;
    let mut blocks = Vec::new();
    for batch in resources.chunks(32) {
        for resource in batch {
            reply(
                &backend.client,
                Command::Image(ImageCommand::Upload {
                    document: snapshot.id().clone(),
                    resource: *resource,
                    name: "scroll.png".into(),
                    offset: 0,
                    bytes: encoded.get_ref().clone(),
                    complete: true,
                }),
            );
            blocks.push(
                anynote_editor::image::markdown(
                    &resource.to_string(),
                    &format!("Image {}", blocks.len()),
                )
                .unwrap(),
            );
        }
        let Reply::DocumentSaved(saved) = reply(
            &backend.client,
            Command::SaveDocument(
                SaveDocument::new(
                    Uuid::new_v4(),
                    1,
                    DocumentSnapshot::new(
                        snapshot.id().clone(),
                        snapshot.revision(),
                        snapshot.head(),
                        snapshot.content().with_body(blocks.join("\n\n")),
                    ),
                )
                .with_resources(batch.to_vec()),
            ),
        ) else {
            panic!()
        };
        snapshot = saved.snapshot().clone();
        reply(
            &backend.client,
            Command::Image(ImageCommand::Release {
                document: snapshot.id().clone(),
                resources: batch.to_vec(),
            }),
        );
    }
    cx.update(|cx| {
        gpui_kit::init(cx);
        document_editor::install_actions(cx);
        BackendSession::install(backend.client.clone(), cx);
    });
    let (window, editor) = cx.update(|cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Default::default(),
                    size(px(1000.), px(600.)),
                ))),
                ..Default::default()
            },
            cx,
            |w, cx| cx.new(|cx| DocumentEditor::from_snapshot(snapshot, w, cx)),
        )
        .unwrap()
    });
    (window, backend, editor)
}

#[gpui_kit::test]
fn images_and_grids_align_with_text_across_widths_and_zoom(cx: &mut TestAppContext) {
    let (window, _backend, editor) = open_image_document(cx, 2, 1600, 120);
    cx.update_window(window, |_, w, cx| {
        editor.update(cx, |editor, cx| {
            editor.set_selected_text_range(0..0, w, cx);
            editor.focus_handle(cx).focus(w, cx);
        });
        w.input("123\n\n", cx);
    })
    .unwrap();
    spin(cx, window, |w, cx| {
        w.simulate_next_frame(cx);
        w.find_all("image-canvas").len() == 2 && w.find_all("image-loading").is_empty()
    });
    for grouped in [false, true] {
        if grouped {
            cx.update_window(window, |_, w, cx| {
                click_label(w, "Image 0", cx);
                w.change_modifiers(Modifiers::shift(), cx);
                click_label(w, "Image 1", cx);
                w.change_modifiers(Modifiers::default(), cx);
                w.press("secondary-alt-g", cx);
            })
            .unwrap();
            spin(cx, window, |w, _| w.try_find("image-grid").is_some());
        }
        for (width, rem) in [(1400., 16.), (800., 16.), (1400., 20.)] {
            cx.simulate_window_resize(window, size(px(width), px(1000.)));
            cx.update_window(window, |_, w, cx| {
                gpui_kit::component::Theme::update(cx, |theme| theme.font_size = px(rem));
                w.render_frame(cx);
                let paragraph = w.find_all_by_role(Role::Paragraph)[0].bounds();
                let media = if grouped {
                    vec![w.find("image-grid")]
                } else {
                    w.find_all("image-canvas")
                };
                assert!(!media.is_empty());
                for image in media {
                    let bounds = image.bounds();
                    assert!(
                        (bounds.left() - paragraph.left()).abs() < px(0.5)
                            && (bounds.right() - paragraph.right()).abs() < px(0.5),
                        "media {bounds:?} must align with text {paragraph:?} at width {width}, rem {rem}"
                    );
                }
            })
            .unwrap();
        }
    }
    cx.update_window(window, |_, w, _| w.remove_window())
        .unwrap();
}

#[gpui_kit::test]
fn pasting_images_preserves_existing_previews_through_save(cx: &mut TestAppContext) {
    let (window, _backend, editor) = open_image_document(cx, 2, 640, 120);
    spin(cx, window, |w, cx| {
        w.simulate_next_frame(cx);
        w.find_all("image-canvas").len() == 2 && w.find_all("image-loading").is_empty()
    });
    let mut encoded = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(24, 16)
        .write_to(&mut encoded, image::ImageFormat::Png)
        .unwrap();
    for expected_count in [3, 4] {
        cx.update_window(window, |_, w, cx| {
            editor.update(cx, |editor, cx| {
                let end = editor.text().encode_utf16().count();
                editor.set_selected_text_range(end..end, w, cx);
                editor.focus_handle(cx).focus(w, cx);
            });
            cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(
                ImageFormat::Png,
                encoded.get_ref().clone(),
            )));
            w.press("ctrl-v", cx);
        })
        .unwrap();
        spin(cx, window, |w, cx| {
            w.simulate_next_frame(cx);
            let canvases = w.find_all("image-canvas");
            for label in ["Image 0", "Image 1"] {
                let image = canvases
                    .iter()
                    .find(|image| image.label() == Some(label))
                    .expect("saving a pasted image must retain the existing previews");
                assert_eq!(image.bounds().size, size(px(640.), px(120.)));
                assert!(
                    !w.find_all("image-loading")
                        .iter()
                        .any(|loading| loading.bounds() == image.bounds()),
                    "an unchanged image must not return to its loading state"
                );
            }
            canvases.len() == expected_count && w.find_all("image-loading").is_empty()
        });
    }
    cx.update_window(window, |_, w, _| w.remove_window())
        .unwrap();
}

#[gpui_kit::test]
fn scrolling_back_reuses_loaded_image_previews(cx: &mut TestAppContext) {
    let (window, _backend, _editor) = open_image_document(cx, 12, 320, 200);
    let mut seen = std::collections::HashSet::new();
    for _ in 0..16 {
        spin(cx, window, |w, cx| {
            w.simulate_next_frame(cx);
            !w.find_all("image-canvas").is_empty() && w.find_all("image-loading").is_empty()
        });
        cx.update_window(window, |_, w, cx| {
            for image in w.find_all("image-canvas") {
                seen.insert(image.label().unwrap().to_owned());
            }
            w.scroll(
                "document-content",
                ScrollDelta::Pixels(point(px(0.), px(-200.))),
                cx,
            );
        })
        .unwrap();
    }
    assert_eq!(
        seen.len(),
        12,
        "the fixture must scroll past the old eight-image limit"
    );
    for _ in 0..16 {
        cx.update_window(window, |_, w, cx| {
            w.scroll(
                "document-content",
                ScrollDelta::Pixels(point(px(0.), px(200.))),
                cx,
            );
            let canvases = w.find_all("image-canvas");
            for image in w
                .find_all_by_role(Role::Image)
                .into_iter()
                .filter(|image| image.selected().is_some())
            {
                assert!(
                    canvases
                        .iter()
                        .any(|canvas| canvas.label() == image.label()),
                    "returning to {:?} must render it in the same frame",
                    image.label()
                );
            }
            assert!(w.find_all("image-loading").is_empty());
        })
        .unwrap();
    }
    cx.update_window(window, |_, w, _| {
        assert!(
            w.find_all("image-canvas")
                .iter()
                .any(|image| image.label() == Some("Image 0")),
            "returning to a loaded image must render it in the same frame"
        );
        assert!(w.find_all("image-loading").is_empty());
        w.remove_window();
    })
    .unwrap();
}

#[gpui_kit::test]
fn evicted_image_keeps_its_dimensions_with_a_skeleton(cx: &mut TestAppContext) {
    let (window, _backend, _editor) = open_image_document(cx, 60, 640, 480);
    let mut seen = std::collections::HashSet::new();
    for _ in 0..160 {
        spin(cx, window, |w, cx| {
            w.simulate_next_frame(cx);
            !w.find_all("image-canvas").is_empty() && w.find_all("image-loading").is_empty()
        });
        cx.update_window(window, |_, w, cx| {
            for image in w.find_all("image-canvas") {
                seen.insert(image.label().unwrap().to_owned());
            }
            w.scroll(
                "document-content",
                ScrollDelta::Pixels(point(px(0.), px(-200.))),
                cx,
            );
        })
        .unwrap();
    }
    assert_eq!(seen.len(), 60);
    cx.update_window(window, |_, w, cx| {
        w.scroll(
            "document-content",
            ScrollDelta::Pixels(point(px(0.), px(100000.))),
            cx,
        );
        let image = w
            .find_all_by_label("Image 0")
            .into_iter()
            .find(|image| image.selected().is_some())
            .unwrap();
        assert_eq!(image.bounds().size, size(px(640.), px(480.)));
        assert!(
            w.find_all("image-loading")
                .iter()
                .any(|loading| loading.bounds() == image.bounds())
        );
    })
    .unwrap();
    spin(cx, window, |w, cx| {
        w.simulate_next_frame(cx);
        w.find_all("image-loading").is_empty()
    });
    cx.update_window(window, |_, w, _| {
        let image = w
            .find_all_by_label("Image 0")
            .into_iter()
            .find(|image| image.selected().is_some())
            .unwrap();
        assert_eq!(image.bounds().size, size(px(640.), px(480.)));
        w.remove_window();
    })
    .unwrap();
}

#[gpui_kit::test]
fn adjacent_images_keep_selection_outline_on_clicked_image(cx: &mut TestAppContext) {
    cx.background_executor.allow_parking();
    let backend = Backend::new();
    let Reply::Document(base) = reply(&backend.client, Command::CreateDocument) else {
        panic!()
    };
    let resource = Uuid::new_v4();
    let mut encoded = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(320, 200)
        .write_to(&mut encoded, image::ImageFormat::Png)
        .unwrap();
    reply(
        &backend.client,
        Command::Image(ImageCommand::Upload {
            document: base.id().clone(),
            resource,
            name: "selection.png".into(),
            offset: 0,
            bytes: encoded.into_inner(),
            complete: true,
        }),
    );
    let body = ["Upper image", "Lower image"]
        .map(|label| anynote_editor::image::markdown(&resource.to_string(), label).unwrap())
        .join("\n\n");
    let Reply::DocumentSaved(saved) = reply(
        &backend.client,
        Command::SaveDocument(
            SaveDocument::new(
                Uuid::new_v4(),
                1,
                DocumentSnapshot::new(
                    base.id().clone(),
                    base.revision(),
                    base.head(),
                    base.content().with_body(body.clone()),
                ),
            )
            .with_resources(vec![resource]),
        ),
    ) else {
        panic!()
    };
    cx.update(|cx| {
        gpui_kit::init(cx);
        document_editor::install_actions(cx);
        BackendSession::install(backend.client.clone(), cx);
    });
    let (window, editor) = cx.update(|cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Default::default(),
                    size(px(1000.), px(800.)),
                ))),
                ..Default::default()
            },
            cx,
            |w, cx| cx.new(|cx| DocumentEditor::from_snapshot(saved.snapshot().clone(), w, cx)),
        )
        .unwrap()
    });
    spin(cx, window, |w, cx| {
        w.simulate_next_frame(cx);
        w.find_all("image-canvas").len() == 2
    });
    for scale in [1., 2.] {
        cx.simulate_window_scale_factor_change(window, scale);
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            for label in ["Upper image", "Lower image", "Upper image"] {
                click_label(w, label, cx);
                assert_image_selection_bounds(w, label, cx);
                let other = if label == "Upper image" {
                    "Lower image"
                } else {
                    "Upper image"
                };
                assert!(
                    w.find_all_by_label(other)
                        .iter()
                        .any(|image| image.selected() == Some(false))
                );
            }
            assert_eq!(editor.read(cx).source(), body);
            assert_eq!(editor.read(cx).undo_steps(), 0);
        })
        .unwrap();
    }
    cx.update_window(window, |_, w, _| w.remove_window())
        .unwrap();
}

#[gpui_kit::test]
fn nested_range_paste_save_reopen_preserves_media_resource(cx: &mut TestAppContext) {
    nested_range_save_reopen(cx, false, "nested");
}

#[gpui_kit::test]
fn nested_range_composition_save_reopen_preserves_media_resource(cx: &mut TestAppContext) {
    nested_range_save_reopen(cx, true, "nested");
}

#[gpui_kit::test]
fn atom_endpoint_composition_save_reopen_preserves_media(cx: &mut TestAppContext) {
    nested_range_save_reopen(cx, true, "atom");
}
#[gpui_kit::test]
fn atom_endpoint_paste_save_reopen_preserves_media(cx: &mut TestAppContext) {
    nested_range_save_reopen(cx, false, "atom");
}
#[gpui_kit::test]
fn blank_endpoint_composition_save_reopen_preserves_media(cx: &mut TestAppContext) {
    nested_range_save_reopen(cx, true, "blank");
}
#[gpui_kit::test]
fn blank_endpoint_paste_save_reopen_preserves_media(cx: &mut TestAppContext) {
    nested_range_save_reopen(cx, false, "blank");
}
#[gpui_kit::test]
fn rich_fragment_copy_paste_save_reopen_preserves_media(cx: &mut TestAppContext) {
    nested_range_save_reopen(cx, false, "rich");
}

fn nested_range_save_reopen(cx: &mut TestAppContext, composing: bool, endpoint: &str) {
    cx.background_executor.allow_parking();
    let backend = Backend::new();
    let Reply::Document(base) = reply(&backend.client, Command::CreateDocument) else {
        panic!()
    };
    let resource = Uuid::new_v4();
    let mut encoded = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(2, 2)
        .write_to(&mut encoded, image::ImageFormat::Png)
        .unwrap();
    reply(
        &backend.client,
        Command::Image(ImageCommand::Upload {
            document: base.id().clone(),
            resource,
            name: "range.png".into(),
            offset: 0,
            bytes: encoded.into_inner(),
            complete: true,
        }),
    );
    let image = anynote_editor::image::markdown(&resource.to_string(), "preserved").unwrap();
    let body = match endpoint {
        "atom" => format!(
            "before\n\n<div>opaque</div>\n\n- alpha\n  - nested\n\n> quoted tail\n\n{image}"
        ),
        "blank" => format!("\n\n- alpha\n  - nested\n\n> quoted tail\n\n{image}"),
        "rich" => format!("before\n\n- **alpha**\n\n{image}\n\n> *quoted tail*\n\nafter"),
        _ => format!("before\n\n- alpha\n  - nested\n\n> quoted tail\n\n{image}"),
    };
    let Reply::DocumentSaved(saved) = reply(
        &backend.client,
        Command::SaveDocument(
            SaveDocument::new(
                Uuid::new_v4(),
                1,
                DocumentSnapshot::new(
                    base.id().clone(),
                    base.revision(),
                    base.head(),
                    base.content().with_body(body.clone()),
                ),
            )
            .with_resources(vec![resource]),
        ),
    ) else {
        panic!()
    };
    let snapshot = saved.snapshot().clone();
    cx.update(|cx| {
        gpui_kit::init(cx);
        document_editor::install_actions(cx);
        BackendSession::install(backend.client.clone(), cx);
    });
    let (window, editor) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |w, cx| {
            cx.new(|cx| DocumentEditor::from_snapshot(snapshot.clone(), w, cx))
        })
        .unwrap()
    });
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        editor.update(cx, |editor, cx| {
            let text = editor.text();
            let start = match endpoint {
                "atom" => text[..text.find('\u{fffc}').unwrap()]
                    .encode_utf16()
                    .count(),
                "blank" => 0,
                _ => text[..text.find("alpha").unwrap() + 2]
                    .encode_utf16()
                    .count(),
            };
            let end = text[..text.find("quoted").unwrap() + 3]
                .encode_utf16()
                .count();
            editor.set_selected_text_range(start..end, w, cx);
        });
        if composing {
            editor.update(cx, |editor, cx| {
                editor.replace_and_mark_text_in_range(None, "中文🦀", None, w, cx);
                assert!(editor.is_composing());
                assert_eq!(editor.source(), body);
                assert_eq!(editor.undo_steps(), 0);
            });
            w.render_frame(cx);
            w.press(
                if cfg!(target_os = "macos") {
                    "cmd-s"
                } else {
                    "ctrl-s"
                },
                cx,
            );
            let Reply::Document(stored) = reply(
                &backend.client,
                Command::OpenDocument {
                    id: base.id().clone(),
                },
            ) else {
                panic!()
            };
            assert_eq!(stored.revision(), snapshot.revision());
            assert_eq!(stored.content().body(), body);
            editor.update(cx, |editor, cx| editor.unmark_text(w, cx));
        } else {
            if endpoint == "rich" {
                w.press(
                    if cfg!(target_os = "macos") {
                        "cmd-c"
                    } else {
                        "ctrl-c"
                    },
                    cx,
                );
                let item = cx.read_from_clipboard().unwrap();
                let metadata = item.metadata().expect("balanced rich fragment");
                assert!(metadata.contains(&resource.to_string()));
            } else {
                cx.write_to_clipboard(ClipboardItem::new_string("中文🦀".into()));
            }
            w.press(
                if cfg!(target_os = "macos") {
                    "cmd-v"
                } else {
                    "ctrl-v"
                },
                cx,
            );
        }
        let expected = match endpoint {
            "atom" => "before\n中文🦀ted tail",
            "blank" => "中文🦀ted tail",
            "rich" => "before\nal",
            _ => "before\nal中文🦀ted tail",
        };
        assert!(
            editor.read(cx).text().starts_with(expected),
            "{}",
            editor.read(cx).text()
        );
        assert_eq!(editor.read(cx).undo_steps(), 1);
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-z"
            } else {
                "ctrl-z"
            },
            cx,
        );
        assert_eq!(editor.read(cx).source(), body);
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-shift-z"
            } else {
                "ctrl-shift-z"
            },
            cx,
        );
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-s"
            } else {
                "ctrl-s"
            },
            cx,
        );
    })
    .unwrap();
    spin(
        cx,
        window,
        |_, cx| matches!(reply(&backend.client, Command::OpenDocument { id: base.id().clone() }), Reply::Document(d) if d.content().body() == editor.read(cx).source()),
    );
    let final_source = cx.update(|cx| editor.read(cx).source().to_owned());
    let Reply::Document(reopened) = reply(
        &backend.client,
        Command::OpenDocument {
            id: base.id().clone(),
        },
    ) else {
        panic!()
    };
    assert_eq!(reopened.resources(), snapshot.resources());
    assert_eq!(reopened.content().body(), final_source);
    assert!(final_source.contains(&image));
    spin(cx, window, |w, cx| {
        document_editor::flush_for_navigation(w, cx) == document_editor::FlushState::Ready
    });
    cx.update_window(window, |_, w, cx| {
        editor.focus_handle(cx).focus(w, cx);
        w.dispatch_action(Box::new(anynote_desktop::shell::CloseWindow), cx);
    })
    .unwrap();
    cx.run_until_parked();
    drop(editor);
    cx.run_until_parked();
    let (_, reopened_view) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |w, cx| {
            cx.new(|cx| DocumentEditor::from_snapshot(reopened, w, cx))
        })
        .unwrap()
    });
    cx.update(|cx| {
        assert_eq!(reopened_view.read(cx).source(), final_source);
        assert_eq!(reopened_view.read(cx).undo_steps(), 1);
    });
}

#[gpui_kit::test]
fn image_context_menu_clipboard_download_and_resize_use_production_controls(
    cx: &mut TestAppContext,
) {
    cx.background_executor.allow_parking();
    let backend = Backend::new();
    let Reply::Document(snapshot) = reply(&backend.client, Command::CreateDocument) else {
        panic!()
    };
    cx.update(|cx| {
        gpui_kit::init(cx);
        document_editor::install_actions(cx);
        BackendSession::install(backend.client.clone(), cx);
    });
    let (window, editor) = cx.update(|cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Default::default(),
                    size(px(1000.), px(800.)),
                ))),
                ..Default::default()
            },
            cx,
            |w, cx| cx.new(|cx| DocumentEditor::from_snapshot(snapshot.clone(), w, cx)),
        )
        .unwrap()
    });
    let mut bytes = std::io::Cursor::new(vec![]);
    image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
        120,
        80,
        image::Rgba([255, 50, 80, 255]),
    ))
    .write_to(&mut bytes, image::ImageFormat::Png)
    .unwrap();
    let original = bytes.into_inner();
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(
            ImageFormat::Png,
            original.clone(),
        )));
        editor.focus_handle(cx).focus(w, cx);
        w.press("ctrl-v", cx);
    })
    .unwrap();
    spin(cx, window, |w, cx| {
        w.simulate_next_frame(cx);
        w.try_find("image-canvas")
            .is_some_and(|image| (image.bounds().size.width.as_f32() - 120.).abs() < 1.)
    });
    let source = cx.update(|cx| editor.read(cx).source().to_owned());
    let undo_steps = cx.update(|cx| editor.read(cx).undo_steps());
    cx.update_window(window, |_, w, cx| {
        for label in ["查看图片", "显示宽度", "复制图片源码"] {
            assert!(w.try_find_by_label(label).is_none());
        }
        assert!(w.try_find("image-toolbar").is_none());
        w.click("image-canvas", cx);
        let start = w.find_by_label("Resize image").bounds().center();
        w.pointer_down(start, MouseButton::Left, cx);
        w.pointer_move(start + point(px(120.), px(0.)), Some(MouseButton::Left), cx);
        assert_eq!(editor.read(cx).source(), source);
        assert_eq!(editor.read(cx).undo_steps(), undo_steps);
        assert!((w.find("image-canvas").bounds().size.width.as_f32() - 240.).abs() < 1.);
        w.press("escape", cx);
        w.pointer_up(start + point(px(120.), px(0.)), MouseButton::Left, cx);
        assert_eq!(editor.read(cx).source(), source);
        w.right_click("image-canvas", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| w.try_find_by_label("适应宽度").is_some());
    cx.update_window(window, |_, w, cx| {
        click_label(w, "适应宽度", cx);
        let image = w.find("image-canvas").bounds();
        assert!(image.size.width > px(320.));
        assert!((image.size.width / image.size.height - 1.5).abs() < 0.01);
        assert!(image.right() <= w.viewport_size().width);
        assert_eq!(editor.read(cx).undo_steps(), undo_steps + 1);
        assert!(editor.read(cx).source().contains("\"width\":"));
        w.press("secondary-z", cx);
        assert_eq!(editor.read(cx).source(), source);
        w.press("secondary-shift-z", cx);
        w.press("secondary-s", cx);
    })
    .unwrap();
    spin(
        cx,
        window,
        |_, cx| matches!(reply(&backend.client, Command::OpenDocument { id: snapshot.id().clone() }), Reply::Document(saved) if saved.content().body() == editor.read(cx).source()),
    );
    spin(cx, window, |w, cx| {
        w.simulate_next_frame(cx);
        w.try_find("image-canvas").is_some()
    });
    cx.update_window(window, |_, w, cx| w.right_click("image-canvas", cx))
        .unwrap();
    spin(cx, window, |w, _| w.try_find_by_label("下载…").is_some());
    cx.update_window(window, |_, w, cx| click_label(w, "下载…", cx))
        .unwrap();
    for _ in 0..400 {
        cx.run_until_parked();
        if cx.did_prompt_for_new_path() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(cx.did_prompt_for_new_path());
    cx.simulate_new_path_selection(|_| None);
    cx.run_until_parked();
    cx.update_window(window, |_, w, cx| w.right_click("image-canvas", cx))
        .unwrap();
    spin(cx, window, |w, _| {
        w.try_find_by_label("下载…")
            .is_some_and(|item| item.disabled() != Some(true))
    });
    cx.update_window(window, |_, w, cx| click_label(w, "下载…", cx))
        .unwrap();
    for _ in 0..400 {
        cx.run_until_parked();
        if cx.did_prompt_for_new_path() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(cx.did_prompt_for_new_path());
    let export = backend.root.join("download.png");
    cx.simulate_new_path_selection(|_| Some(export.clone()));
    spin(cx, window, |_, _| export.exists());
    assert_eq!(std::fs::read(&export).unwrap(), original);
    cx.update_window(window, |_, w, cx| {
        cx.write_to_clipboard(ClipboardItem { entries: vec![] });
        w.click("image-canvas", cx);
        w.press("secondary-c", cx);
        w.press("secondary-v", cx);
    })
    .unwrap();
    spin(cx, window, |_, cx| {
        cx.read_from_clipboard().is_some_and(|item| {
            item.entries().iter().any(
                |entry| matches!(entry, ClipboardEntry::Image(image) if image.bytes() == original),
            )
        })
    });
    spin(cx, window, |_, cx| {
        let source = editor.read(cx).source();
        source.matches("resourceId").count() + source.matches("anynote-resource:").count() == 2
    });
    spin(
        cx,
        window,
        |_, cx| matches!(reply(&backend.client, Command::OpenDocument { id: snapshot.id().clone() }), Reply::Document(saved) if saved.content().body() == editor.read(cx).source()),
    );
    let Reply::Document(saved) = reply(
        &backend.client,
        Command::OpenDocument {
            id: snapshot.id().clone(),
        },
    ) else {
        panic!()
    };
    assert_eq!(saved.resources().len(), 2);
    let Reply::Document(other) = reply(&backend.client, Command::CreateDocument) else {
        panic!()
    };
    let (other_window, other_editor) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |w, cx| {
            cx.new(|cx| DocumentEditor::from_snapshot(other.clone(), w, cx))
        })
        .unwrap()
    });
    cx.update_window(other_window, |_, w, cx| {
        w.render_frame(cx);
        other_editor.focus_handle(cx).focus(w, cx);
        w.press("ctrl-v", cx);
    })
    .unwrap();
    spin(
        cx,
        other_window,
        |_, cx| matches!(reply(&backend.client, Command::OpenDocument { id: other.id().clone() }), Reply::Document(saved) if saved.content().body() == other_editor.read(cx).source() && saved.resources().len() == 1),
    );
    let Reply::Document(copied) = reply(
        &backend.client,
        Command::OpenDocument {
            id: other.id().clone(),
        },
    ) else {
        panic!()
    };
    let resource = *copied.resources().keys().next().unwrap();
    assert!(!saved.resources().contains_key(&resource));
    let Reply::DocumentResource { bytes } = reply(
        &backend.client,
        Command::DocumentResource {
            id: copied.id().clone(),
            revision: copied.head(),
            resource,
            offset: 0,
            length: original.len() as u32,
        },
    ) else {
        panic!()
    };
    assert_eq!(bytes, original);
    cx.update_window(other_window, |_, w, _| w.remove_window())
        .unwrap();
    cx.update_window(window, |_, w, _| w.remove_window())
        .unwrap();
}

#[gpui_kit::test]
fn file_selection_external_drop_and_cancel_use_production_import(cx: &mut TestAppContext) {
    cx.background_executor.allow_parking();
    let backend = Backend::new();
    let Reply::Document(snapshot) = reply(&backend.client, Command::CreateDocument) else {
        panic!()
    };
    cx.update(|cx| {
        gpui_kit::init(cx);
        document_editor::install_actions(cx);
        BackendSession::install(backend.client.clone(), cx);
    });
    let (window, editor) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |w, cx| {
            cx.new(|cx| DocumentEditor::from_snapshot(snapshot.clone(), w, cx))
        })
        .unwrap()
    });
    let file = backend.root.join("drop.svg");
    std::fs::write(&file,br#"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="80"><rect width="120" height="80" fill="red"/></svg>"#).unwrap();
    cx.update_window(window, |_, w, cx| {
        editor.read(cx).focus_handle(cx).focus(w, cx);
        w.dispatch_action(Box::new(document_editor::RunCommand::new("image")), cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|options| {
        assert!(options.multiple);
        Some(vec![file.clone()])
    });
    spin(cx, window, |w, cx| {
        w.simulate_next_frame(cx);
        w.try_find("image-canvas").is_some()
    });
    let first = cx.update(|cx| editor.read(cx).source().to_owned());
    cx.update_window(window, |_, w, cx| {
        let position = point(px(100.), px(240.));
        w.dispatch_event(
            PlatformInput::FileDrop(FileDropEvent::Entered {
                position,
                paths: ExternalPaths(vec![file.clone()].into()),
            }),
            cx,
        );
        w.render_frame(cx);
        w.dispatch_event(
            PlatformInput::FileDrop(FileDropEvent::Submit { position }),
            cx,
        );
    })
    .unwrap();
    spin(cx, window, |_, cx| {
        editor
            .read(cx)
            .source()
            .matches("anynote-resource:")
            .count()
            == 2
    });
    spin(
        cx,
        window,
        |_, cx| matches!(reply(&backend.client,Command::OpenDocument{id:snapshot.id().clone()}),Reply::Document(d) if d.content().body()==editor.read(cx).source()),
    );
    assert!(cx.update(|cx| editor.read(cx).source().contains(first.trim())));
    cx.update_window(window, |_, w, cx| {
        editor.read(cx).focus_handle(cx).focus(w, cx);
        w.dispatch_action(Box::new(document_editor::RunCommand::new("image")), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.simulate_path_prompt_response(|_| None);
    cx.run_until_parked();
    assert_eq!(
        cx.update(|cx| editor
            .read(cx)
            .source()
            .matches("anynote-resource:")
            .count()),
        2
    );
    for _ in 0..20 {
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(5));
    }
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.try_find("image-rotate").is_none());
        w.remove_window();
    })
    .unwrap();
}

#[gpui_kit::test]
fn slash_image_picker_cancel_insert_and_undo(cx: &mut TestAppContext) {
    cx.background_executor.allow_parking();
    let backend = Backend::new();
    let Reply::Document(snapshot) = reply(&backend.client, Command::CreateDocument) else {
        panic!()
    };
    cx.update(|cx| {
        gpui_kit::init(cx);
        document_editor::install_actions(cx);
        BackendSession::install(backend.client.clone(), cx);
    });
    let (window, editor) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |w, cx| {
            cx.new(|cx| DocumentEditor::from_snapshot(snapshot.clone(), w, cx))
        })
        .unwrap()
    });
    let file = backend.root.join("drop.svg");
    std::fs::write(&file,br#"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="80"><rect width="120" height="80" fill="red"/></svg>"#).unwrap();
    cx.update_window(window, |_, w, cx| {
        editor.read(cx).focus_handle(cx).focus(w, cx);
        w.input("/image", cx);
        w.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|_| None);
    cx.run_until_parked();
    assert_eq!(cx.update(|cx| editor.read(cx).text().to_owned()), "/image");
    cx.update_window(window, |_, w, cx| {
        w.dispatch_action(Box::new(document_editor::RunCommand::new("save")), cx);
    })
    .unwrap();
    spin(
        cx,
        window,
        |_, cx| matches!(reply(&backend.client, Command::OpenDocument { id: snapshot.id().clone() }), Reply::Document(doc) if doc.content().body() == editor.read(cx).source()),
    );
    cx.update_window(window, |_, w, cx| {
        w.dispatch_action(Box::new(document_editor::RunCommand::new("image")), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.simulate_path_prompt_response(|options| {
        assert!(options.multiple);
        Some(vec![file.clone()])
    });
    spin(cx, window, |w, cx| {
        w.simulate_next_frame(cx);
        w.try_find("image-canvas").is_some()
    });
    assert!(!cx.update(|cx| editor.read(cx).text().contains("/image")));
    cx.update_window(window, |_, w, cx| {
        w.dispatch_action(Box::new(document_editor::RunCommand::new("undo")), cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(cx.update(|cx| editor.read(cx).text().to_owned()), "/image");
    cx.update_window(window, |_, w, _| w.remove_window())
        .unwrap();
}

#[gpui_kit::test]
fn image_grid_context_menu_edit_split_save_and_undo(cx: &mut TestAppContext) {
    let (window, backend, editor) = open_image_document(cx, 3, 120, 80);
    spin(cx, window, |w, cx| {
        w.simulate_next_frame(cx);
        w.find_all("image-canvas").len() == 3 && w.find_all("image-loading").is_empty()
    });
    let source = cx.update(|cx| editor.read(cx).source().to_owned());
    cx.update_window(window, |_, w, cx| {
        click_label(w, "Image 2", cx);
        w.change_modifiers(Modifiers::control(), cx);
        click_label(w, "Image 0", cx);
        w.change_modifiers(Modifiers::default(), cx);
        for label in ["Image 0", "Image 2"] {
            assert!(
                w.find_all_by_label(label)
                    .iter()
                    .any(|image| image.selected() == Some(true))
            );
        }
        assert!(w.try_find_by_label("Resize image").is_none());
        w.change_modifiers(Modifiers::control(), cx);
        click_label(w, "Image 0", cx);
        assert!(w.try_find_by_label("Resize image").is_some());
        click_label(w, "Image 0", cx);
        w.change_modifiers(Modifiers::default(), cx);
        let point = w.find_all_by_label("Image 0")[0].bounds().center();
        w.pointer_down(point, MouseButton::Right, cx);
        w.pointer_up(point, MouseButton::Right, cx);
    })
    .unwrap();
    spin(cx, window, |w, _| w.try_find_by_label("编组").is_some());
    cx.update_window(window, |_, w, cx| click_label(w, "编组", cx))
        .unwrap();
    spin(cx, window, |w, _| w.try_find("image-grid-picker").is_some());
    cx.update_window(window, |_, w, cx| w.click("image-grid-cell-1-2", cx))
        .unwrap();
    spin(cx, window, |w, _| w.try_find("image-grid").is_some());
    cx.update_window(window, |_, w, cx| {
        let document = anynote_editor::model::Document::new(editor.read(cx).source().to_owned());
        let group =
            anynote_editor::image_group::parse(&document.source()[document.blocks()[0].span()])
                .unwrap();
        assert_eq!(
            group
                .images()
                .iter()
                .map(|image| image.alt.as_str())
                .collect::<Vec<_>>(),
            ["Image 0", "Image 2"]
        );
        assert_eq!(
            group.layout(),
            anynote_editor::image_group::ImageGroupLayout::Grid {
                rows: 1,
                columns: 2
            }
        );
        assert_eq!(editor.read(cx).undo_steps(), 1);
        assert_eq!(w.find_by_label("宫格布局").selected(), Some(true));
        assert!(w.try_find_by_label("Image grid layout").is_none());
        assert!(w.find_all_by_role(Role::Dialog).is_empty());
        editor.focus_handle(cx).focus(w, cx);
        w.press("secondary-z", cx);
        assert_eq!(editor.read(cx).source(), source);
        click_label(w, "Image 0", cx);
        w.change_modifiers(Modifiers::shift(), cx);
        click_label(w, "Image 2", cx);
        w.change_modifiers(Modifiers::default(), cx);
        assert_eq!(
            w.find_all_by_role(Role::Image)
                .iter()
                .filter(|image| image.selected() == Some(true))
                .count(),
            3
        );
        w.press("secondary-alt-g", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| w.try_find("image-grid").is_some());
    cx.update_window(window, |_, w, cx| {
        assert!(w.try_find_by_label("Image grid layout").is_none());
        w.right_click("image-grid", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| w.try_find_by_label("拆分").is_some());
    cx.update_window(window, |_, w, cx| {
        let point = w
            .find_all_by_label("宫格布局")
            .into_iter()
            .find(|item| item.role() == Some(Role::MenuItem))
            .unwrap()
            .bounds()
            .center();
        w.pointer_down(point, MouseButton::Left, cx);
        w.pointer_up(point, MouseButton::Left, cx);
    })
    .unwrap();
    spin(cx, window, |w, _| w.try_find("image-grid-picker").is_some());
    cx.update_window(window, |_, w, cx| {
        let grouped = editor.read(cx).source().to_owned();
        w.render_frame(cx);
        assert_eq!(w.find("image-grid-cell-1-2").disabled(), Some(true));
        w.click("image-grid-cell-1-2", cx);
        assert_eq!(editor.read(cx).source(), grouped);
        w.click("image-grid-cell-1-3", cx);
    })
    .unwrap();
    spin(cx, window, |w, cx| {
        w.try_find("image-grid").is_some() && editor.read(cx).source().contains("\"columns\":3")
    });
    cx.update_window(window, |_, w, cx| {
        let grid = w.find("image-grid").bounds();
        assert!(grid.size.width > px(640.));
        let images = w.find_all("image-canvas");
        assert_eq!(images.len(), 3);
        for image in &images {
            assert!((image.bounds().size.height - grid.size.height).abs() < px(1.));
            assert!(image.bounds().size.width > grid.size.width / 4.);
        }
        assert!(images[0].bounds().right() < images[1].bounds().left());
        assert!(images[1].bounds().right() < images[2].bounds().left());
        assert_eq!(editor.read(cx).undo_steps(), 2);
        editor.focus_handle(cx).focus(w, cx);
        w.press("secondary-s", cx);
    })
    .unwrap();
    let id = cx.update(
        |cx| match editor.read(cx).resource_request(Uuid::nil(), 0, 0).unwrap() {
            Command::DocumentResource { id, .. } => id,
            _ => unreachable!(),
        },
    );
    spin(
        cx,
        window,
        |_, cx| matches!(reply(&backend.client, Command::OpenDocument { id: id.clone() }), Reply::Document(saved) if saved.content().body() == editor.read(cx).source() && saved.resources().len() == 3),
    );
    let Reply::Document(saved) = reply(&backend.client, Command::OpenDocument { id: id.clone() })
    else {
        panic!()
    };
    let grouped_source = saved.content().body().to_owned();
    cx.update_window(window, |_, w, _| w.remove_window())
        .unwrap();
    let (window, editor) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |w, cx| {
            cx.new(|cx| DocumentEditor::from_snapshot(saved, w, cx))
        })
        .unwrap()
    });
    cx.simulate_window_resize(window, size(px(600.), px(1600.)));
    spin(cx, window, |w, cx| {
        w.simulate_next_frame(cx);
        w.try_find("image-grid").is_some() && w.find_all("image-canvas").len() == 3
    });
    cx.update_window(window, |_, w, cx| {
        assert_eq!(editor.read(cx).source(), grouped_source);
        assert!(w.try_find_by_label("Image grid layout").is_none());
        let grid = w.find("image-grid").bounds();
        assert!(grid.size.width < px(600.) && grid.size.width > px(450.));
        w.click("image-grid", cx);
        assert_eq!(w.find_by_label("宫格布局").selected(), Some(true));
        assert!(w.try_find_by_label("Image grid layout").is_none());
        w.right_click("image-grid", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| w.try_find_by_label("拆分").is_some());
    cx.update_window(window, |_, w, cx| click_label(w, "拆分", cx))
        .unwrap();
    spin(cx, window, |w, _| {
        w.try_find("image-grid").is_none() && w.find_all("image-canvas").len() == 3
    });
    let split_source = cx.update(|cx| editor.read(cx).source().to_owned());
    cx.update_window(window, |_, w, cx| {
        let images = w.find_all("image-canvas");
        for image in images {
            let bounds = image.bounds();
            assert!(bounds.size.width > px(450.) && bounds.size.width < px(600.));
            assert!((bounds.size.width / bounds.size.height - 1.5).abs() < 0.01);
        }
        w.press("secondary-z", cx);
        assert_eq!(editor.read(cx).source(), grouped_source);
        w.press("secondary-shift-z", cx);
        assert_eq!(editor.read(cx).source(), split_source);
        w.press("secondary-s", cx);
    })
    .unwrap();
    cx.simulate_window_resize(window, size(px(800.), px(1800.)));
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        for image in w.find_all("image-canvas") {
            assert!(image.bounds().size.width > px(650.));
            assert!((image.bounds().size.width / image.bounds().size.height - 1.5).abs() < 0.01);
        }
    })
    .unwrap();
    spin(
        cx,
        window,
        |_, _| matches!(reply(&backend.client, Command::OpenDocument { id: id.clone() }), Reply::Document(saved) if saved.content().body() == split_source && saved.resources().len() == 3),
    );
    cx.update_window(window, |_, w, _| w.remove_window())
        .unwrap();
}

#[gpui_kit::test]
fn image_grid_keyboard_selection_and_escape(cx: &mut TestAppContext) {
    let (window, _backend, editor) = open_image_document(cx, 3, 120, 80);
    spin(cx, window, |w, cx| {
        w.simulate_next_frame(cx);
        w.find_all("image-canvas").len() == 3
    });
    let source = cx.update(|cx| editor.read(cx).source().to_owned());
    cx.update_window(window, |_, w, cx| {
        click_label(w, "Image 0", cx);
        w.press("shift-down", cx);
        w.press("shift-down", cx);
        assert_eq!(
            w.find_all_by_role(Role::Image)
                .iter()
                .filter(|image| image.selected() == Some(true))
                .count(),
            3
        );
        w.press("secondary-alt-g", cx);
    })
    .unwrap();
    spin(cx, window, |w, _| w.try_find("image-grid").is_some());
    cx.update_window(window, |_, w, cx| {
        w.press("escape", cx);
        assert!(w.try_find_by_label("Image grid layout").is_none());
        assert_eq!(w.find_by_label("宫格布局").selected(), Some(false));
        assert!(editor.read(cx).source().contains("core.image.group"));
        w.press("secondary-z", cx);
        assert_eq!(editor.read(cx).source(), source);
    })
    .unwrap();
    cx.update_window(window, |_, w, _| w.remove_window())
        .unwrap();
}
