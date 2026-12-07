use anynote_editor::{history::HistoryBudget, image, model::Document, transaction::Editor};
const ID: &str = "10000000-0000-4000-8000-000000000001";
fn editor(source: &str) -> Editor {
    Editor::new(
        Document::new(source.into()),
        HistoryBudget::new(100, 1024 * 1024, 750),
    )
}
#[test]
fn standalone_images_resize_in_one_undo_and_preserve_neighbors() {
    let image = image::markdown(ID, "a [b] 🦀").unwrap();
    assert_eq!(image::parse(&image).unwrap().alt, "a [b] 🦀");
    let source = format!("before\r\n\r\n{image}\r\n\r\nafter  \r\n");
    let mut e = editor(&source);
    let id = e.document().blocks()[1].id();
    let tx = image::resize(e.document(), id, Some(320), 1).unwrap();
    e.apply(tx).unwrap();
    assert_eq!(e.undo_steps(), 1);
    assert!(
        e.document()
            .source()
            .starts_with("before\r\n\r\n:::anynote")
    );
    assert!(e.document().source().ends_with("\r\n\r\nafter  \r\n"));
    e.undo().unwrap();
    assert_eq!(e.document().source(), source);
    e.redo().unwrap();
    assert!(e.document().source().contains("\"width\":320"));
}
#[test]
fn directive_unknown_fields_attributes_and_large_numbers_survive_auto_width() {
    let source = format!(
        ":::anynote{{type=\"core.image\" version=\"1\" id=\"x\" future=\"yes\"}}\r\n{{\"resourceId\":\"{ID}\",\"width\":4096,\"title\":\"t\",\"future\":{{\"n\":900719925474099312345}}}}\r\n:::\r\n"
    );
    let mut e = editor(&source);
    let id = e.document().blocks()[0].id();
    let tx = image::resize(e.document(), id, None, 1).unwrap();
    e.apply(tx).unwrap();
    assert!(e.document().source().contains("future=\"yes\""));
    assert!(e.document().source().contains("900719925474099312345"));
    assert_eq!(image::parse(e.document().source()).unwrap().width, None);
    e.undo().unwrap();
    assert_eq!(e.document().source(), source);
}
#[test]
fn mixed_remote_future_or_invalid_width_remains_opaque() {
    assert!(image::parse(&format!("text ![x](anynote-resource:{ID})")).is_none());
    assert!(image::parse("![x](https://example.com/image.png)").is_none());
    for (version, width) in [
        ("2", "320"),
        ("1", "31"),
        ("1", "4097"),
        ("1", "1.5"),
        ("1", "null"),
    ] {
        let source = format!(
            ":::anynote{{type=\"core.image\" version=\"{version}\" id=\"x\"}}\n{{\"resourceId\":\"{ID}\",\"width\":{width}}}\n:::"
        );
        assert!(image::parse(&source).is_none(), "{source}");
    }
    let e = editor(&image::markdown(ID, "a").unwrap());
    let id = e.document().blocks()[0].id();
    assert!(image::resize(e.document(), id, Some(31), 1).is_err());
    assert!(image::resize(e.document(), id, Some(4097), 1).is_err());
}

#[test]
fn image_groups_preserve_order_neighbors_metadata_and_history() {
    use anynote_editor::image_group::{self, ImageGroupLayout};
    let first = image::markdown(ID, "first").unwrap();
    let second = String::from(
        ":::anynote{type=\"core.image\" version=\"1\" id=\"second\"}\r\n{\"resourceId\":\"20000000-0000-4000-8000-000000000002\",\"alt\":\"second\",\"width\":320,\"future\":true}\r\n:::",
    );
    let source = format!("before\r\n\r\n{first}\r\n\r\nbetween\r\n\r\n{second}\r\n\r\nafter");
    let mut editor = editor(&source);
    let ids = vec![
        editor.document().blocks()[3].id(),
        editor.document().blocks()[1].id(),
    ];
    let tx = image_group::group(
        editor.document(),
        &ids,
        ImageGroupLayout::Grid {
            rows: 1,
            columns: 2,
        },
        1,
    )
    .unwrap();
    editor.apply(tx).unwrap();
    let block = &editor.document().blocks()[1];
    let group = image_group::parse(&editor.document().source()[block.span()]).unwrap();
    assert_eq!(
        group
            .images()
            .iter()
            .map(|image| image.alt.as_str())
            .collect::<Vec<_>>(),
        ["first", "second"]
    );
    assert_eq!(group.images()[1].width, Some(320));
    assert!(editor.document().source().contains("\"future\":true"));
    assert!(editor.document().source().contains("between\r\n"));
    assert!(editor.document().source().ends_with("\r\n\r\nafter"));
    assert_eq!(editor.undo_steps(), 1);
    let grouped = editor.document().source().to_owned();
    let id = editor.document().blocks()[1].id();
    assert!(
        image_group::set_layout(
            editor.document(),
            id,
            ImageGroupLayout::Grid {
                rows: 1,
                columns: 1
            },
            2
        )
        .is_err()
    );
    let tx = image_group::set_layout(
        editor.document(),
        id,
        ImageGroupLayout::Grid {
            rows: 2,
            columns: 3,
        },
        2,
    )
    .unwrap();
    editor.apply(tx).unwrap();
    assert!(editor.document().source().contains("\"columns\":3"));
    editor.undo().unwrap();
    assert_eq!(editor.document().source(), grouped);
    editor.undo().unwrap();
    assert_eq!(editor.document().source(), source);
    editor.redo().unwrap();
    assert_eq!(editor.document().source(), grouped);
}

#[test]
fn image_groups_reject_invalid_selection_and_layout_without_mutation() {
    use anynote_editor::image_group::{self, ImageGroupLayout};
    let source = format!(
        "{}\n\ntext\n\n{}",
        image::markdown(ID, "one").unwrap(),
        image::markdown(ID, "two").unwrap()
    );
    let editor = editor(&source);
    let ids = editor
        .document()
        .blocks()
        .iter()
        .map(|b| b.id())
        .collect::<Vec<_>>();
    for selected in [
        vec![],
        vec![ids[0]],
        vec![ids[0], ids[0]],
        vec![ids[0], ids[1]],
    ] {
        assert!(
            image_group::group(
                editor.document(),
                &selected,
                ImageGroupLayout::Grid {
                    rows: 1,
                    columns: 2
                },
                1
            )
            .is_err()
        );
    }
    for (rows, columns) in [(0, 2), (2, 0), (33, 1), (1, 33), (1, 1)] {
        assert!(
            image_group::group(
                editor.document(),
                &[ids[0], ids[2]],
                ImageGroupLayout::Grid { rows, columns },
                1
            )
            .is_err()
        );
    }
    assert_eq!(editor.document().source(), source);
}

#[test]
fn adjacent_images_group_without_empty_rows_and_undo_exactly() {
    use anynote_editor::image_group::{self, ImageGroupLayout};
    let source = ["one", "two", "three"]
        .map(|alt| image::markdown(ID, alt).unwrap())
        .join("\n\n");
    let mut editor = editor(&source);
    let ids = editor
        .document()
        .blocks()
        .iter()
        .map(|block| block.id())
        .collect::<Vec<_>>();
    let tx = image_group::group(
        editor.document(),
        &ids,
        ImageGroupLayout::Grid {
            rows: 2,
            columns: 2,
        },
        1,
    )
    .unwrap();
    editor.apply(tx).unwrap();
    assert_eq!(editor.document().blocks().len(), 1);
    let group = image_group::parse(editor.document().source()).unwrap();
    assert_eq!(group.images().len(), 3);
    assert!(editor.document().source().ends_with("\n:::"));
    editor.undo().unwrap();
    assert_eq!(editor.document().source(), source);
}

#[test]
fn splitting_grid_preserves_images_and_makes_each_responsive_with_one_undo() {
    use anynote_editor::image_group::{self, ImageGroupLayout};
    let source = format!(
        "before\n\n{}\n\n{}\n\nafter",
        image::markdown(ID, "first").unwrap(),
        format_args!(
            ":::anynote{{type=\"core.image\" version=\"1\" id=\"x\"}}\n{{\"resourceId\":\"{ID}\",\"alt\":\"second\",\"title\":\"title\",\"width\":320,\"future\":true}}\n:::"
        )
    );
    let mut e = editor(&source);
    let ids = [e.document().blocks()[1].id(), e.document().blocks()[2].id()];
    e.apply(
        image_group::group(
            e.document(),
            &ids,
            ImageGroupLayout::Grid {
                rows: 1,
                columns: 2,
            },
            1,
        )
        .unwrap(),
    )
    .unwrap();
    let grouped = e.document().source().to_owned();
    let id = e.document().blocks()[1].id();
    e.apply(image_group::split(e.document(), id, 2).unwrap())
        .unwrap();
    assert_eq!(e.undo_steps(), 2);
    let images = e
        .document()
        .blocks()
        .iter()
        .filter_map(|b| image::parse(&e.document().source()[b.span()]))
        .collect::<Vec<_>>();
    assert_eq!(
        images.iter().map(|i| i.alt.as_str()).collect::<Vec<_>>(),
        ["first", "second"],
        "{}",
        e.document().source()
    );
    assert!(images.iter().all(|i| i.full_width && i.width.is_none()));
    assert_eq!(images[1].title.as_deref(), Some("title"));
    assert!(e.document().source().contains("\"future\":true"));
    assert!(e.document().source().starts_with("before\n\n"));
    assert!(e.document().source().ends_with("\n\nafter"));
    let split = e.document().source().to_owned();
    e.undo().unwrap();
    assert_eq!(e.document().source(), grouped);
    e.redo().unwrap();
    assert_eq!(e.document().source(), split);
    let id = e.document().blocks()[1].id();
    e.apply(image::resize(e.document(), id, Some(160), 3).unwrap())
        .unwrap();
    let image = image::parse(&e.document().source()[e.document().blocks()[1].span()]).unwrap();
    assert!(!image.full_width);
    assert_eq!(image.width, Some(160));
}
