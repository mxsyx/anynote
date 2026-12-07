use super::*;

#[core::prelude::v1::test]
fn selected_quotes_delete_whole_container_and_restore_history() {
    for quote in [
        "> first\n>\n> second",
        ">",
        "> first\n>\n> > nested",
        "- keep\n\n  > first\n  >\n  > second\n\n  retained",
        "> ```rust\n> code\n> ```\n>\n> - [ ] task",
    ] {
        for backward in [false, true] {
            let source = format!("before\n\n{quote}\n\nafter");
            let mut state = DocumentSession::new(source.clone());
            let ix = state
                .projection
                .leaves
                .iter()
                .position(|leaf| leaf.quote)
                .unwrap();
            state.select_quote(ix).unwrap();
            assert!(state.selected_quote.is_some());
            state.delete(backward).unwrap();
            assert!(state.projection.leaves.iter().all(|leaf| !leaf.quote));
            assert!(state.projection.text.starts_with("before"));
            assert!(state.projection.text.ends_with("after"));
            if quote.contains("retained") {
                assert!(state.projection.text.contains("keep"));
                assert!(state.projection.text.contains("retained"));
            }
            assert_eq!(state.editor.undo_steps(), 1);
            state.command("undo").unwrap();
            assert_eq!(state.editor.document().source(), source);
            state.command("redo").unwrap();
            assert!(state.selected_quote.is_none());
        }
    }
}

#[core::prelude::v1::test]
fn backspace_below_structured_blocks_deletes_one_block_and_restores_history() {
    for block in [
        "```rust\nlet 中文 = 1;\n```",
        "```\n```",
        "| a | b |\n|---|---|\n| c | d |",
        "| |\n|---|",
        "> quote\n>\n> second paragraph",
        ">",
        "- [ ] first\n- [x] second",
        "- [ ] parent\n  - [x] child",
        "> ```rust\n> nested code\n> ```",
        "> | a | b |\n> |---|---|",
        "> - [ ] nested task",
    ] {
        for before in ["", "before\n\n"] {
            for after in ["", "\n\nafter"] {
                let mut state = DocumentSession::new(format!("{before}{block}{after}"));
                let boundary = state
                    .editor
                    .document()
                    .blocks()
                    .iter()
                    .find(|b| b.span().start >= before.len())
                    .unwrap()
                    .span()
                    .end;
                state.source_edit(boundary..boundary, "\n\n").unwrap();
                let source = state.editor.document().source().to_owned();
                let at = state.head;
                assert!(
                    state.projection.leaves[state.projection.at(at).0]
                        .text
                        .is_empty()
                );
                state.delete(true).unwrap();
                assert!(
                    state.projection.leaves.iter().all(|leaf| {
                        leaf.kind == NodeKind::Paragraph && !leaf.quote && leaf.task.is_none()
                    }),
                    "{source:?} -> {:?}",
                    state.editor.document().source()
                );
                let expected = [
                    (!before.is_empty()).then_some("before"),
                    (!after.is_empty()).then_some("after"),
                ]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>();
                assert_eq!(
                    state
                        .projection
                        .text
                        .lines()
                        .filter(|line| !line.is_empty())
                        .collect::<Vec<_>>(),
                    expected
                );
                assert_eq!(state.editor.undo_steps(), 2);
                state.command("undo").unwrap();
                assert_eq!(state.editor.document().source(), source);
                assert_eq!(state.range(), at..at);
                state.command("redo").unwrap();
                state.replace("replacement").unwrap();
                assert!(state.projection.text.contains("replacement"));
            }
        }
    }
}

#[core::prelude::v1::test]
fn backspace_below_nested_blocks_preserves_container_and_other_items() {
    for (source, removed, retained) in [
        (
            "- ordinary\n- [ ] first\n- [x] second\n\n",
            "first",
            "ordinary",
        ),
        ("- parent\n\n  ```\n  nested\n  ```\n\n", "nested", "parent"),
        ("- parent\n\n  > nested\n\n", "nested", "parent"),
        ("- parent\n  - [ ] nested\n\n", "nested", "parent"),
    ] {
        let mut state = DocumentSession::new(source.into());
        state
            .editor
            .set_selection(anynote_editor::selection::Selection::caret(
                state.editor.document().generation(),
                source.len(),
            ))
            .unwrap();
        state.refresh();
        let at = state.projection.text.len();
        state.select(at, at).unwrap();
        state.delete(true).unwrap();
        assert!(
            !state.projection.text.contains(removed),
            "{source} -> {:?}",
            state.editor.document().source()
        );
        assert!(state.projection.text.contains(retained), "{source}");
        state.command("undo").unwrap();
        assert_eq!(state.editor.document().source(), source);
    }
}

#[core::prelude::v1::test]
fn backspace_does_not_skip_extra_blank_rows_or_delete_while_editing() {
    let mut state = DocumentSession::new("```\ncode\n```\n\n\n\n".into());
    let at = state.projection.text.len();
    state.select(at, at).unwrap();
    state.delete(true).unwrap();
    assert!(
        state
            .projection
            .leaves
            .iter()
            .any(|leaf| matches!(leaf.kind, NodeKind::Code { .. }))
    );
    state.delete(true).unwrap();
    assert!(
        state
            .projection
            .leaves
            .iter()
            .all(|leaf| !matches!(leaf.kind, NodeKind::Code { .. }))
    );

    let mut state = DocumentSession::new("```\ncode\n```\n\ntext".into());
    let at = state.projection.text.len();
    state.select(at, at).unwrap();
    state.delete(true).unwrap();
    assert_eq!(state.projection.text, "code\ntex");
    state.select(4, 4).unwrap();
    state.delete(true).unwrap();
    assert_eq!(state.projection.leaves[0].text, "cod");
    assert!(matches!(
        state.projection.leaves[0].kind,
        NodeKind::Code { .. }
    ));
}

#[core::prelude::v1::test]
fn selected_tasks_delete_as_one_edit_and_preserve_surrounding_content() {
    for tasks in [
        "- [ ] 第一项\n- [x] 第二项",
        "> - [ ] 第一项\n> - [x] 第二项",
        "- parent\n  - [ ] 第一项\n  - [x] 第二项",
        "- ordinary before\n- [ ] 第一项\n- [x] 第二项\n- ordinary after",
    ] {
        for backward in [false, true] {
            let source = format!("before\n\n{tasks}\n\nafter");
            let mut state = DocumentSession::new(source.clone());
            let ix = state
                .projection
                .leaves
                .iter()
                .position(|leaf| leaf.task.is_some())
                .unwrap();
            state.select_tasks(ix).unwrap();
            state.delete(backward).unwrap();
            assert!(
                state
                    .projection
                    .leaves
                    .iter()
                    .all(|leaf| leaf.task.is_none()),
                "{}",
                state.editor.document().source()
            );
            assert!(state.projection.text.starts_with("before"));
            assert!(state.projection.text.ends_with("after"));
            for retained in ["parent", "ordinary before", "ordinary after"] {
                if source.contains(retained) {
                    assert!(state.projection.text.contains(retained));
                }
            }
            assert_eq!(state.editor.undo_steps(), 1);
            state.command("undo").unwrap();
            assert_eq!(state.editor.document().source(), source);
            state.command("redo").unwrap();
            assert!(
                state
                    .projection
                    .leaves
                    .iter()
                    .all(|leaf| leaf.task.is_none())
            );
            state.replace("replacement").unwrap();
            assert!(state.projection.text.contains("replacement"));
        }
    }
}

#[core::prelude::v1::test]
fn selected_tasks_handle_pending_rows_and_separate_checklists() {
    let mut state = DocumentSession::new(String::new());
    state.command("task").unwrap();
    state.select_tasks(0).unwrap();
    state.delete(false).unwrap();
    assert!(state.pending_task.is_none());
    assert!(state.selected_tasks.is_none());
    assert_eq!(state.editor.document().source(), "");

    let source = "- [ ] first\n\nseparator\n\n- [x] second";
    let mut state = DocumentSession::new(source.into());
    let end = state.projection.leaves[0].logical.end;
    state.select(end, end).unwrap();
    state.enter().unwrap();
    assert!(state.pending_task.is_some());
    state.select_tasks(1).unwrap();
    state.delete(true).unwrap();
    assert!(!state.editor.document().source().contains("first"));
    assert!(state.editor.document().source().contains("separator"));
    assert!(state.editor.document().source().contains("- [x] second"));
    state.command("undo").unwrap();
    assert_eq!(state.editor.document().source(), source);
}

#[core::prelude::v1::test]
fn selected_tasks_include_children_but_preserve_the_next_card() {
    let source = "- [ ] parent\n  - [ ] child\n- [x] sibling";
    let mut state = DocumentSession::new(source.into());
    state.select_tasks(0).unwrap();
    assert_eq!(state.selected_tasks, Some(0..2));
    assert_eq!(&state.projection.text[state.range()], "parent\nchild");
    state.delete(true).unwrap();
    assert_eq!(state.projection.text, "sibling");
    assert!(state.projection.leaves[0].task.as_ref().unwrap().1);
    state.command("undo").unwrap();
    assert_eq!(state.editor.document().source(), source);
}

#[core::prelude::v1::test]
fn selected_code_blocks_delete_including_empty_and_nested_blocks() {
    for code in [
        "```rust\nlet 中文 = 1;\n```",
        "```\n```",
        "> keep\n>\n> ```rust\n> code\n> ```\n>\n> retained",
        "- keep\n\n  ```rust\n  code\n  ```\n\n  retained",
    ] {
        for backward in [false, true] {
            let source = format!("before\n\n{code}\n\nafter");
            let mut state = DocumentSession::new(source.clone());
            let ix = state
                .projection
                .leaves
                .iter()
                .position(|leaf| matches!(leaf.kind, NodeKind::Code { .. }))
                .unwrap();
            state.select_code(ix).unwrap();
            state.delete(backward).unwrap();
            assert!(
                state
                    .projection
                    .leaves
                    .iter()
                    .all(|leaf| !matches!(leaf.kind, NodeKind::Code { .. }))
            );
            assert!(state.projection.text.starts_with("before"));
            assert!(state.projection.text.ends_with("after"));
            if code.contains("retained") {
                assert!(state.projection.text.contains("keep"));
                assert!(state.projection.text.contains("retained"));
            }
            assert_eq!(state.editor.undo_steps(), 1);
            state.command("undo").unwrap();
            assert_eq!(state.editor.document().source(), source);
            state.command("redo").unwrap();
            assert!(state.selected_code.is_none());
            state.replace("replacement").unwrap();
            assert!(state.projection.text.contains("replacement"));
        }
    }
}

#[core::prelude::v1::test]
fn selected_tables_delete_as_one_edit_including_empty_and_nested_tables() {
    for table in [
        "| a | b |\n|---|---|\n| c | d |",
        "| |\n|---|",
        "> | a | b |\n> |---|---|\n> | c | d |",
    ] {
        for backward in [false, true] {
            let source = format!("before\n\n{table}\n\nafter");
            let mut state = DocumentSession::new(source.clone());
            let (block, path, ..) = state
                .projection
                .rows
                .iter()
                .find_map(|row| row.table.clone())
                .unwrap();
            state.select_table(block, &path).unwrap();
            state.delete(backward).unwrap();
            assert!(state.projection.rows.iter().all(|row| row.table.is_none()));
            assert!(state.projection.text.starts_with("before"));
            assert!(state.projection.text.ends_with("after"));
            assert_eq!(state.editor.undo_steps(), 1);
            state.command("undo").unwrap();
            assert_eq!(state.editor.document().source(), source);
            state.command("redo").unwrap();
            assert!(state.projection.rows.iter().all(|row| row.table.is_none()));
            state.replace("replacement").unwrap();
            assert!(state.projection.text.contains("replacement"));
        }
    }
}

#[core::prelude::v1::test]
fn code_fence_enter_creates_an_editable_block_and_round_trips() {
    for (prefix, language) in [
        ("```", None),
        ("```rust", Some("rust")),
        ("```python", Some("python")),
    ] {
        for source in [
            "",
            "> paragraph",
            "- paragraph",
            "before\n\nparagraph\n\nafter",
        ] {
            let mut state = DocumentSession::new(source.into());
            let leaf = state
                .projection
                .leaves
                .iter()
                .find(|leaf| leaf.text == "paragraph")
                .unwrap_or(&state.projection.leaves[0]);
            state.select(leaf.logical.start, leaf.logical.end).unwrap();
            state.replace("").unwrap();
            for ch in prefix.chars() {
                state.replace(&ch.to_string()).unwrap();
            }
            let before = state.editor.document().source().to_owned();
            state.enter().unwrap();
            let ix = state.projection.at(state.head).0;
            assert_eq!(
                state.projection.leaves[ix].kind,
                NodeKind::Code {
                    language: language.map(str::to_owned)
                }
            );
            assert!(state.projection.leaves[ix].text.is_empty());
            state.command("undo").unwrap();
            assert_eq!(state.editor.document().source(), before);
            state.command("redo").unwrap();
            state.replace("fn main() { // 中文🦀").unwrap();
            state.enter().unwrap();
            state.replace("}").unwrap();
            assert_eq!(
                state.projection.leaves[ix].text,
                "fn main() { // 中文🦀\n}",
                "prefix={prefix:?}, input={source:?}, saved={:?}",
                state.editor.document().source()
            );
            let saved = state.editor.document().source().to_owned();
            let reopened = DocumentSession::new(saved.clone());
            assert_eq!(
                reopened.projection.text, state.projection.text,
                "prefix={prefix:?}, input={source:?}, saved={saved:?}"
            );
            assert_eq!(
                reopened.projection.leaves[ix].kind,
                state.projection.leaves[ix].kind
            );
            if source.starts_with("before") {
                assert_eq!(reopened.projection.leaves.first().unwrap().text, "before");
                assert_eq!(reopened.projection.leaves.last().unwrap().text, "after");
            }
        }
    }
}

#[core::prelude::v1::test]
fn code_fence_requires_a_complete_paragraph_at_the_caret() {
    for (text, at) in [
        ("```rust", 3),
        ("text ```rust", 12),
        ("```rust extra", 13),
        ("````", 4),
    ] {
        let mut state = DocumentSession::new(String::new());
        state.replace(text).unwrap();
        state
            .select(at.min(text.len()), at.min(text.len()))
            .unwrap();
        state.enter().unwrap();
        assert!(
            state
                .projection
                .leaves
                .iter()
                .all(|leaf| !matches!(leaf.kind, NodeKind::Code { .. }))
        );
    }
}

#[core::prelude::v1::test]
fn code_language_switch_preserves_text_selection_and_history() {
    let mut state =
        DocumentSession::new("before\n\n```rust\nfn main() { /* 中文 */ }\n```\n\nafter".into());
    let leaf = &state.projection.leaves[1];
    let start = leaf.logical.start;
    state.select(start + 3, start + 7).unwrap();
    let text = state.projection.text.clone();
    let source = state.editor.document().source().to_owned();
    for language in [Some("python"), None, Some("rust")] {
        state
            .set_code_language(1, language.map(str::to_owned))
            .unwrap();
        assert_eq!(state.projection.text, text);
        assert_eq!(state.range(), start + 3..start + 7);
        assert_eq!(
            state.projection.leaves[1].kind,
            NodeKind::Code {
                language: language.map(str::to_owned)
            }
        );
        let reopened = DocumentSession::new(state.editor.document().source().to_owned());
        assert_eq!(
            reopened.projection.leaves[1].kind,
            state.projection.leaves[1].kind
        );
    }
    for _ in 0..3 {
        state.command("undo").unwrap();
    }
    assert_eq!(state.editor.document().source(), source);
    for _ in 0..3 {
        state.command("redo").unwrap();
    }
    assert_eq!(state.projection.text, text);
}

#[core::prelude::v1::test]
fn math_typing_atomic_delete_paste_and_reopen() {
    let mut state = DocumentSession::new(String::new());
    for ch in "中文 $x^2$ tail".chars() {
        state.replace(&ch.to_string()).unwrap();
    }
    assert_eq!(state.projection.text, "中文 \u{fffc} tail");
    let at = state.projection.text.find('\u{fffc}').unwrap();
    state.select(at, at + 3).unwrap();
    let copied = state.selected_markdown().unwrap();
    assert_eq!(copied, "$x^2$");
    state.delete(true).unwrap();
    assert!(anynote_editor::math::formulas(state.editor.document()).is_empty());
    state.command("undo").unwrap();
    assert_eq!(
        anynote_editor::math::formulas(state.editor.document()).len(),
        1
    );
    let saved = state.editor.document().source().to_owned();
    let reopened = DocumentSession::new(saved.clone());
    assert_eq!(reopened.projection.text, state.projection.text);
    state.select(at, at + 3).unwrap();
    state.paste(&copied, true).unwrap();
    assert_eq!(
        anynote_editor::math::formulas(state.editor.document()).len(),
        1
    );
    let block = DocumentSession::new("> $$\n> x^2\n> $$\n\nend".into());
    assert_eq!(
        block.projection.text.trim_start_matches('\n'),
        "\u{fffc}\nend"
    );
    let mut table = DocumentSession::new("| f |\n| --- |\n| a |".into());
    let end = table.projection.text.len();
    table.select(end, end).unwrap();
    for ch in " $|x|$".chars() {
        table.replace(&ch.to_string()).unwrap();
    }
    assert_eq!(
        anynote_editor::math::formulas(table.editor.document())[0].latex(),
        "|x|"
    );
}

#[core::prelude::v1::test]
fn enter_keeps_leading_and_consecutive_blank_paragraphs() {
    for (source, at, expected) in [
        ("Hello", 0, "\nHello"),
        ("Hello", 5, "Hello\n"),
        ("", 0, "\n"),
    ] {
        let mut state = DocumentSession::new(source.into());
        state.select(at, at).unwrap();
        state.enter().unwrap();
        assert_eq!(
            state.projection.text,
            expected,
            "source: {:?}",
            state.editor.document().source()
        );
        for _ in 0..3 {
            state.enter().unwrap();
        }
        assert_eq!(state.projection.leaves.len(), 5);
        let saved = state.editor.document().source().to_owned();
        let reopened = DocumentSession::new(saved);
        assert_eq!(reopened.projection.text, state.projection.text);
        state.replace("next").unwrap();
        assert!(state.projection.text.contains("next"));
    }
}

#[core::prelude::v1::test]
fn markdown_prefix_at_start_preserves_existing_text_and_marks() {
    for prefix in ["#", "##", ">", "-", "*", "1.", "[]", "[ ]"] {
        let mut state = DocumentSession::new("**Hello**".into());
        for ch in prefix.chars() {
            state.replace(&ch.to_string()).unwrap();
        }
        state.replace(" ").unwrap();
        assert_eq!(state.projection.text, "Hello", "prefix {prefix}");
        assert!(
            state.projection.leaves[0]
                .runs
                .iter()
                .all(|run| run.marks().has(anynote_editor::inline::Mark::Strong))
        );
        assert_eq!(state.head, 0);
    }
}

#[core::prelude::v1::test]
fn blank_paragraphs_support_editing_deletion_and_history() {
    for source in [
        "\n\n\n\n",
        "before\n\n\n\n\n\nafter",
        "before\r\n\r\n\r\n\r\n\r\nafter",
    ] {
        let mut state = DocumentSession::new(source.into());
        let blanks: Vec<_> = state
            .projection
            .leaves
            .iter()
            .filter(|leaf| leaf.id.block.is_none())
            .map(|leaf| leaf.logical.start)
            .collect();
        assert!(blanks.len() >= 2);
        state.select(blanks[1], blanks[1]).unwrap();
        state.delete(true).unwrap();
        assert_eq!(
            state
                .projection
                .leaves
                .iter()
                .filter(|leaf| leaf.id.block.is_none())
                .count(),
            blanks.len() - 1
        );
        state.replace("text").unwrap();
        assert!(state.projection.text.contains("text"));
        while state.editor.undo_steps() > 0 {
            state.command("undo").unwrap();
        }
        assert_eq!(state.editor.document().source(), source);
    }
}

#[core::prelude::v1::test]
fn toolbar_inline_styles_roundtrip_copy_clear_and_undo() {
    let mut state = DocumentSession::new("前 **alpha** 后".into());
    let start = state.projection.text.find("alpha").unwrap();
    state.select(start, start + 5).unwrap();
    for command in [
        "underline",
        "style:font-family:JetBrains Mono",
        "style:font-size:24px",
        "style:color:#2563eb",
        "style:background-color:#fef08a",
    ] {
        state.command(command).unwrap();
        assert_eq!(state.range(), start..start + 5);
    }
    let source = state.editor.document().source().to_owned();
    assert!(source.contains("font-size:24px"));
    let reopened = DocumentSession::new(source.clone());
    assert_eq!(reopened.projection.text, "前 alpha 后");
    let styled = reopened.projection.leaves[0]
        .runs
        .iter()
        .find(|r| r.text() == "alpha")
        .unwrap();
    assert!(styled.marks().has(anynote_editor::inline::Mark::Strong));
    assert_eq!(styled.marks().style().properties().len(), 5);
    let copied = state.selected_markdown().unwrap();
    let mut pasted = DocumentSession::new(String::new());
    pasted.paste(&copied, true).unwrap();
    assert_eq!(pasted.projection.text, "alpha");
    assert_eq!(pasted.projection.leaves[0].runs[0].marks(), styled.marks());
    state.command("clearFormat").unwrap();
    assert!(
        state.projection.leaves[0]
            .runs
            .iter()
            .all(|r| r.marks() == &anynote_editor::inline::Marks::default())
    );
    state.command("undo").unwrap();
    assert_eq!(state.editor.document().source(), source);
    state.command("redo").unwrap();
    assert_eq!(state.projection.text, "前 alpha 后");
}

#[core::prelude::v1::test]
fn paragraph_styles_expand_selection_and_preserve_other_paragraphs() {
    let mut state = DocumentSession::new("one\n\ntwo\n\nthree".into());
    state.select(1, 6).unwrap();
    state.command("style:text-align:center").unwrap();
    assert_eq!((state.anchor, state.head), (1, 6));
    for leaf in &state.projection.leaves[..2] {
        assert!(leaf.runs.iter().all(|r| matches!(r.marks().style().get("text-align"), Some(StyleProperty::Align(value)) if value == "center")));
    }
    assert!(
        state.projection.leaves[2].runs[0]
            .marks()
            .style()
            .properties()
            .is_empty()
    );
    state.select(5, 5).unwrap();
    state.command("indent").unwrap();
    state.command("style:line-height:2.0").unwrap();
    let source = state.editor.document().source().to_owned();
    let reopened = DocumentSession::new(source);
    let style = reopened.projection.leaves[1].runs[0].marks().style();
    assert_eq!(style.get("margin-left"), Some(&StyleProperty::Indent(1)));
    assert_eq!(
        style.get("line-height"),
        Some(&StyleProperty::LineHeight(200))
    );
    assert_eq!(reopened.projection.text, "one\ntwo\nthree");
}

#[core::prelude::v1::test]
fn pending_styles_type_and_replace_all_is_one_undo_step() {
    let mut state = DocumentSession::new(String::new());
    state.command("underline").unwrap();
    state.command("style:font-size:18px").unwrap();
    state.replace("猫 cat cat").unwrap();
    assert_eq!(state.projection.text, "猫 cat cat");
    let source = state.editor.document().source().to_owned();
    let undo = state.editor.undo_steps();
    assert_eq!(state.replace_matches("cat", "cat猫", true).unwrap(), 2);
    assert_eq!(state.projection.text, "猫 cat猫 cat猫");
    assert_eq!(state.editor.undo_steps(), undo + 1);
    state.command("undo").unwrap();
    assert_eq!(state.editor.document().source(), source);
    assert_eq!(state.replace_matches("missing", "", true).unwrap(), 0);
    state.select(4, 7).unwrap();
    assert_eq!(state.replace_matches("cat", "", false).unwrap(), 1);
    assert_eq!(state.projection.text, "猫  cat");
}

#[core::prelude::v1::test]
fn replace_all_handles_mark_boundaries_tables_code_and_many_matches() {
    let source = "c**a**t cat\n\n| cat | cat |\n|---|---|\n| cat | cat |\n\n> ```\n> cat\n> ```\n>\n> ```\n> cat\n> ```";
    let mut state = DocumentSession::new(source.into());
    assert_eq!(state.replace_matches("cat", "dog", true).unwrap(), 8);
    assert!(!state.projection.text.contains("cat"));
    assert_eq!(state.projection.text.matches("dog").count(), 8);
    state.command("undo").unwrap();
    assert_eq!(state.editor.document().source(), source);
    let source = "cat ".repeat(2000);
    let mut state = DocumentSession::new(source.clone());
    assert_eq!(state.replace_matches("cat", "dog", true).unwrap(), 2000);
    assert_eq!(state.editor.undo_steps(), 1);
    state.command("undo").unwrap();
    assert_eq!(state.editor.document().source(), source);
}

#[core::prelude::v1::test]
fn pending_style_changes_break_typing_history() {
    for command in ["underline", "style:font-size:24px", "clearFormat"] {
        let mut state = DocumentSession::new(String::new());
        state.replace("before").unwrap();
        state.command(command).unwrap();
        state.replace("after").unwrap();
        state.command("undo").unwrap();
        assert_eq!(state.projection.text, "before", "{command}");
    }
}

#[core::prelude::v1::test]
fn rich_style_html_keeps_unknown_and_unbalanced_html_opaque() {
    for html in [
        "<span style=\"color:#ff0000\" onclick=\"bad()\">x</span>",
        "<span style=\"position:fixed\">x</span>",
        "<span style=\"color:url(bad)\">x</span>",
        "<span style=\"color:#ff0000\">x",
        "x</span>",
        "<script>x</script>",
    ] {
        let state = DocumentSession::new(html.into());
        assert_eq!(state.projection.leaves[0].kind, NodeKind::Atom, "{html}");
    }
    let source =
        "| <span style=\"text-decoration:underline\">中</span> | b |\n|---|---|\n| c | d |";
    let mut state = DocumentSession::new(source.into());
    state.select(0, 3).unwrap();
    state.command("style:color:#dc2626").unwrap();
    assert_eq!(state.projection.leaves[0].text, "中");
    state.command("undo").unwrap();
    assert_eq!(state.editor.document().source(), source);
}

#[core::prelude::v1::test]
fn bulk_projection_keeps_opaque_blocks_and_neighbor_source_offsets() {
    let source = "before\n\n<div>preserved</div>\n\n| a | b |\n|:--|--:|\n| c | d |\n\n- **nested**\n\nafter";
    let mut state = DocumentSession::new(source.into());
    assert_eq!(
        state.projection.text,
        "before\n\u{fffc}\na\nb\nc\nd\nnested\nafter"
    );
    assert_eq!(
        state
            .projection
            .leaves
            .iter()
            .filter(|leaf| leaf.kind == NodeKind::Atom)
            .count(),
        1
    );
    let start = state.projection.text.find("nested").unwrap();
    state.select(start, start + 6).unwrap();
    assert_eq!(&source[state.editor.selection().range()], "nested");
    state.replace("changed").unwrap();
    let edited = state.editor.document().source();
    assert!(edited.starts_with(source.split("- **nested**").next().unwrap()));
    assert!(edited.ends_with("\n\nafter"));
    assert_eq!(
        state.projection.text,
        "before\n\u{fffc}\na\nb\nc\nd\nchanged\nafter"
    );
    state.command("undo").unwrap();
    assert_eq!(state.editor.document().source(), source);
}

#[core::prelude::v1::test]
fn nested_ranges_replace_and_format_atomically() {
    let source = "before\n\n- **alpha**\n  - nested\n- omega\n\n> quoted tail\n\nafter";
    let mut state = DocumentSession::new(source.into());
    let start = state.projection.text.find("alpha").unwrap() + 2;
    let end = state.projection.text.find("quoted").unwrap() + 3;
    state.select(start, end).unwrap();
    state.replace("中").unwrap();
    assert_eq!(state.projection.text, "before\nal中ted tail\nafter");
    assert_eq!(state.editor.undo_steps(), 1);
    state.command("undo").unwrap();
    assert_eq!(state.editor.document().source(), source);
    state.select(end, start).unwrap();
    state.command("italic").unwrap();
    assert_eq!(state.anchor, end);
    assert_eq!(state.head, start);
    assert_eq!(state.editor.undo_steps(), 1);
    assert!(state.editor.document().source().contains('*'));
    state.command("undo").unwrap();
    assert_eq!(state.editor.document().source(), source);
    assert_eq!((state.anchor, state.head), (end, start));
    state.command("redo").unwrap();
    assert_eq!((state.anchor, state.head), (end, start));
}

#[core::prelude::v1::test]
fn cell_range_preserves_rectangle_marks_and_one_history_entry() {
    let source = "before\n\n| a | b |\n|---|---|\n| **cat** | dog |\n| eel | fox |\n\nafter";
    let mut state = DocumentSession::new(source.into());
    let start = state.projection.text.find("cat").unwrap() + 1;
    let end = state.projection.text.find("fox").unwrap() + 1;
    state.select(start, end).unwrap();
    state.replace("🦀").unwrap();
    let cells: Vec<_> = state
        .projection
        .leaves
        .iter()
        .filter(|l| l.kind == NodeKind::Cell)
        .map(|l| l.text.as_str())
        .collect();
    assert_eq!(cells, ["a", "b", "c🦀", "", "", "ox"]);
    assert_eq!(state.editor.undo_steps(), 1);
    state.command("undo").unwrap();
    assert_eq!(state.editor.document().source(), source);
    state.select(start, end).unwrap();
    state.command("italic").unwrap();
    assert_eq!(state.editor.undo_steps(), 1);
    state.command("undo").unwrap();
    assert_eq!(state.editor.document().source(), source);
}

#[core::prelude::v1::test]
fn cross_structure_failure_preserves_source_history_and_selection() {
    let start = 1;
    // Inline code cannot cover a hard line break; preparing another leaf first
    // must not publish that partial formatting change.
    let source = "- alpha\n\n> beta  \n> gamma";
    let mut state = DocumentSession::new(source.into());
    let generation = state.editor.document().generation();
    state.select(start, state.projection.text.len()).unwrap();
    let selected = (state.anchor, state.head);
    assert!(state.command("inlineCode").is_err());
    assert_eq!(state.editor.document().source(), source);
    assert_eq!(state.editor.document().generation(), generation);
    assert_eq!(state.editor.undo_steps(), 0);
    assert_eq!((state.anchor, state.head), selected);
}

#[core::prelude::v1::test]
fn decoded_projection_and_source_positions_preserve_marks_entities_and_unicode() {
    let source = "# 标题\n\n原有 __格式__ &amp; e\u{301} 🦀\n\n- one\n  - two\n\n| a | b |\n|---|---|\n| c | |\n\n:::anynote{type=\"future.node\" version=\"9\"}\n{\"unknown\":true}\n:::";
    let mut state = DocumentSession::new(source.into());
    assert!(state.projection.text.contains("原有 格式 & e\u{301} 🦀"));
    let at = state.projection.text.find('🦀').unwrap();
    state.select(at, at + "🦀".len()).unwrap();
    assert_eq!(&source[state.editor.selection().range()], "🦀");
    state.replace("中文").unwrap();
    assert!(state.projection.text.contains("e\u{301} 中文"));
    assert!(
        state
            .editor
            .document()
            .source()
            .ends_with("{\"unknown\":true}\n:::")
    );
    state.command("undo").unwrap();
    assert_eq!(state.editor.document().source(), source);
    let at = state.projection.text.find('&').unwrap();
    state.select(at, at + 1).unwrap();
    state.replace("和").unwrap();
    assert!(state.projection.text.contains("格式 和"));
}

#[core::prelude::v1::test]
fn document_replay_heading_tasks_table_empty_cells_and_history() {
    let mut state = DocumentSession::new(String::new());
    state.replace("##").unwrap();
    state.replace(" ").unwrap();
    state.replace("连续编辑标题").unwrap();
    state.enter().unwrap();
    state.replace("正文第一段").unwrap();
    state.enter().unwrap();
    state.command("task").expect("empty task");
    state.replace("待办事项").unwrap();
    let (ix, _) = state.projection.at(state.head);
    state.toggle_task(ix, true).unwrap();
    state.enter().expect("split task");
    state.enter().expect("exit task");
    state.command("table").unwrap();
    state.command("row").unwrap();
    assert!(state.editor.document().source().contains("[x]"));
    assert!(
        state
            .projection
            .leaves
            .iter()
            .any(|l| l.kind == NodeKind::Heading(2))
    );
    let table_rows = state
        .projection
        .rows
        .iter()
        .filter(|r| r.table.is_some())
        .count();
    assert_eq!(table_rows, 4);
    state.replace("A🦀").unwrap();
    state.tab(false).unwrap();
    state.replace("second").unwrap();
    assert!(state.projection.text.contains("A🦀\nsecond"));
    let final_source = state.editor.document().source().to_owned();
    while state.editor.undo_steps() > 0 {
        state.command("undo").unwrap();
    }
    assert_eq!(state.editor.document().source(), "");
    while state.editor.redo_steps() > 0 {
        state.command("redo").unwrap();
    }
    assert_eq!(state.editor.document().source(), final_source);
}

#[core::prelude::v1::test]
fn composition_is_display_only_then_one_undo_and_cancel_preserves_source() {
    let mut state = DocumentSession::new("**ab**\n\n末尾".into());
    state.select(1, 1).unwrap();
    let initial = state.editor.document().source().to_owned();
    state.begin_or_update_composition(None, "n", 1..1).unwrap();
    state
        .begin_or_update_composition(None, "中文🦀", 10..10)
        .unwrap();
    assert_eq!(state.editor.document().source(), initial);
    assert_eq!(state.editor.undo_steps(), 0);
    assert!(state.display_text().starts_with("a中文🦀b"));
    state.commit_composition(None).unwrap();
    assert_eq!(state.editor.undo_steps(), 1);
    state.command("undo").unwrap();
    assert_eq!(state.editor.document().source(), initial);
    state
        .begin_or_update_composition(None, "取消", 6..6)
        .unwrap();
    state.cancel_composition().unwrap();
    assert_eq!(state.editor.document().source(), initial);
    assert_eq!(state.editor.redo_steps(), 1);
}

#[core::prelude::v1::test]
fn cross_structure_composition_freezes_containers_and_commits_one_transaction() {
    let source = "before\n\n- **alpha**\n  - nested\n- omega\n\n> quoted tail\n\nafter";
    let mut state = DocumentSession::new(source.into());
    let start = state.projection.text.find("alpha").unwrap() + 2;
    let end = state.projection.text.find("quoted").unwrap() + 3;
    state.select(end, start).unwrap();
    state
        .begin_or_update_composition(None, "中🦀", 3..7)
        .unwrap();
    assert_eq!(state.editor.document().source(), source);
    assert_eq!(state.editor.undo_steps(), 0);
    assert_eq!(state.display_text(), "before\nal中🦀\n\n\nted tail\nafter");
    assert_eq!(state.display_selection(), start + 3..start + 7);
    let mut offset = 0;
    for ix in 0..state.projection.leaves.len() {
        assert_eq!(state.display_leaf_start(ix), offset);
        for byte in state
            .display_leaf_text(ix)
            .char_indices()
            .map(|(byte, _)| byte)
        {
            assert_eq!(state.display_at(offset + byte), (ix, byte));
        }
        offset += state.display_leaf_text(ix).len() + 1;
    }
    state.commit_composition(Some("完成")).unwrap();
    assert_eq!(state.projection.text, "before\nal完成ted tail\nafter");
    assert_eq!(state.editor.undo_steps(), 1);
    let committed = state.editor.document().source().to_owned();
    state.command("undo").unwrap();
    assert_eq!(state.editor.document().source(), source);
    assert_eq!((state.anchor, state.head), (end, start));
    state
        .begin_or_update_composition(None, "取消", 6..6)
        .unwrap();
    state.cancel_composition().unwrap();
    assert_eq!(state.display_text(), state.projection.text);
    assert_eq!((state.anchor, state.head), (end, start));
    assert_eq!(state.editor.redo_steps(), 1);
    state.command("redo").unwrap();
    assert_eq!(state.editor.document().source(), committed);
}

#[core::prelude::v1::test]
fn cross_cell_composition_preserves_rectangle_and_accessible_surrounding_text() {
    use std::hash::{Hash, Hasher};
    let source = "before\n\n| a | b |\n|---|---|\n| **cat** | dog |\n| eel | fox |\n\nafter";
    let mut state = DocumentSession::new(source.into());
    let start = state.projection.text.find("cat").unwrap() + 1;
    let end = state.projection.text.find("fox").unwrap() + 1;
    state.select(end, start).unwrap();
    state
        .begin_or_update_composition(None, "中🦀", 3..7)
        .unwrap();
    assert_eq!(state.display_text(), "before\na\nb\nc中🦀\n\n\nox\nafter");
    let keys = (0..state.projection.leaves.len() as u64).collect::<Vec<_>>();
    let tree = accessibility::Snapshot::new(&state, &keys).build(|key| {
        let mut hash = std::hash::DefaultHasher::new();
        key.hash(&mut hash);
        accesskit::NodeId(hash.finish())
    });
    let text: String = tree
        .nodes
        .iter()
        .filter(|(_, n)| n.role() == Role::TextRun)
        .map(|(_, n)| n.value().unwrap_or(""))
        .collect();
    assert_eq!(text, state.display_text());
    let selection = tree.selection.unwrap();
    assert_eq!(tree.positions.position(selection.anchor), Some(start + 3));
    assert_eq!(tree.positions.position(selection.focus), Some(start + 7));
    let table = tree
        .nodes
        .iter()
        .find(|(_, n)| n.role() == Role::Table)
        .unwrap();
    assert_eq!(table.1.row_count(), Some(3));
    assert_eq!(table.1.column_count(), Some(2));
    state.commit_composition(None).unwrap();
    assert_eq!(state.projection.text, "before\na\nb\nc中🦀\n\n\nox\nafter");
    assert_eq!(state.editor.undo_steps(), 1);
    state.command("undo").unwrap();
    assert_eq!(state.editor.document().source(), source);
}

#[core::prelude::v1::test]
fn cross_structure_composition_covers_code_and_interior_atoms_without_rewriting_media() {
    let atom = ":::anynote{type=\"future.node\" version=\"9\"}\n{\"unknown\":true}\n:::";
    let source = format!("before\n\n```rust\nstart\n```\n\n{atom}\n\n> ending\n\nafter");
    let mut state = DocumentSession::new(source.clone());
    let start = state.projection.text.find("start").unwrap() + 2;
    let end = state.projection.text.find("ending").unwrap() + 3;
    state.select(start, end).unwrap();
    state.begin_or_update_composition(None, "中", 3..3).unwrap();
    assert_eq!(state.display_text(), "before\nst中\n\ning\nafter");
    assert_eq!(state.editor.document().source(), source);
    state.cancel_composition().unwrap();
    assert!(state.editor.document().source().contains(atom));
    state.begin_or_update_composition(None, "中", 3..3).unwrap();
    state.commit_composition(None).unwrap();
    assert_eq!(state.projection.text, "before\nst中\ning\nafter");
    assert_eq!(state.editor.undo_steps(), 1);
    state.command("undo").unwrap();
    assert_eq!(state.editor.document().source(), source);
    let atom_start = state.projection.text.find('\u{fffc}').unwrap();
    state.select(atom_start, end).unwrap();
    state.begin_or_update_composition(None, "中", 3..3).unwrap();
    assert_eq!(state.editor.document().source(), source);
    state.cancel_composition().unwrap();
    assert_eq!(state.editor.redo_steps(), 1);
    state.begin_or_update_composition(None, "中", 3..3).unwrap();
    state.commit_composition(None).unwrap();
    assert!(!state.editor.document().source().contains("future.node"));
    assert_eq!(state.editor.undo_steps(), 1);
    state.command("undo").unwrap();
    assert_eq!(state.editor.document().source(), source);
}

#[core::prelude::v1::test]
fn cross_structure_composition_rejects_invalid_ranges_without_starting() {
    let source = "- alpha\n\n> beta";
    let mut state = DocumentSession::new(source.into());
    let start = state.projection.text.find("alpha").unwrap() + 1;
    state
        .select(start, state.projection.text.len() - 1)
        .unwrap();
    let selection = state.editor.selection();
    for (range, text, selected) in [
        (None, "🦀", 1..1),
        (Some(100..101), "x", 1..1),
        (Some(std::ops::Range { start: 5, end: 2 }), "x", 1..1),
    ] {
        assert!(
            state
                .begin_or_update_composition(range, text, selected)
                .is_err()
        );
        assert!(state.composition.is_none());
        assert!(state.editor.composition().is_none());
        assert_eq!(state.editor.selection(), selection);
        assert_eq!(state.editor.document().source(), source);
        assert_eq!(state.editor.undo_steps(), 0);
    }
    state
        .begin_or_update_composition(None, "有效", 6..6)
        .unwrap();
    assert!(state.begin_or_update_composition(None, "🦀", 1..1).is_err());
    assert_eq!(state.editor.composition().unwrap().text(), "有效");
    state.commit_composition(None).unwrap();
    assert_eq!(state.projection.text, "a有效a");

    let mut blank = DocumentSession::new("- alpha\n\ntrailer".into());
    let end = blank.projection.text.find("trailer").unwrap() + 2;
    blank.select(0, end).unwrap();
    blank.begin_or_update_composition(None, "中", 3..3).unwrap();
    assert_eq!(blank.editor.document().source(), "- alpha\n\ntrailer");
    blank.commit_composition(None).unwrap();
    assert_eq!(blank.projection.text, "中ailer");
    blank.command("undo").unwrap();
    assert_eq!(blank.editor.document().source(), "- alpha\n\ntrailer");
}

#[core::prelude::v1::test]
fn markdown_paste_cross_paragraph_replacement_and_code_keep_one_core_history() {
    let mut state = DocumentSession::new("**first**\n\nsecond\n\nlast".into());
    state.select(2, 9).unwrap();
    state.replace("中").unwrap();
    assert!(
        state.projection.text.starts_with("fi中ond"),
        "{}",
        state.projection.text
    );
    state.command("undo").unwrap();
    assert_eq!(
        state.editor.document().source(),
        "**first**\n\nsecond\n\nlast"
    );
    state.select(0, state.projection.text.len()).unwrap();
    state.paste("*formatted*\n\nsecond", false).unwrap();
    assert_eq!(state.projection.text, "formatted\nsecond");
    assert!(
        state.projection.leaves[0].runs[0]
            .marks()
            .has(anynote_editor::inline::Mark::Emphasis)
    );
    state.command("code").unwrap();
    state.replace("```\n中文").unwrap();
    assert!(
        state
            .projection
            .leaves
            .iter()
            .any(|l| matches!(l.kind, NodeKind::Code { .. }))
    );
}

#[core::prelude::v1::test]
fn external_markdown_paste_replaces_blank_rows_and_keeps_table_cells() {
    let mut blank = DocumentSession::new("\n\n\n\n".into());
    blank.select(0, blank.projection.text.len()).unwrap();
    blank.paste("**新内容**", false).unwrap();
    assert_eq!(blank.projection.text, "新内容");
    assert!(
        blank.projection.leaves[0].runs[0]
            .marks()
            .has(anynote_editor::inline::Mark::Strong)
    );
    assert_eq!(blank.editor.undo_steps(), 1);
    blank.command("undo").unwrap();
    assert_eq!(blank.editor.document().source(), "\n\n\n\n");

    let source = "| a | b |\n| --- | --- |\n| c | d |";
    let mut table = DocumentSession::new(source.into());
    let at = table.projection.text.find('a').unwrap();
    table.select(at, at + 1).unwrap();
    table.paste("**新**", false).unwrap();
    assert!(
        table
            .projection
            .leaves
            .iter()
            .any(|leaf| leaf.kind == NodeKind::Cell
                && leaf.runs.iter().any(|run| run.text() == "新"
                    && run.marks().has(anynote_editor::inline::Mark::Strong)))
    );
    table.command("undo").unwrap();
    table.select(at, at + 1).unwrap();
    table.paste("x\ty\nz\tw", false).unwrap();
    assert!(table.projection.text.contains("x\ny\nz\nw"));
    assert_eq!(table.editor.undo_steps(), 1);
    table.command("undo").unwrap();
    assert_eq!(table.editor.document().source(), source);
}

#[core::prelude::v1::test]
fn empty_tasks_compose_cancel_and_commit_without_serializing_a_placeholder() {
    let mut state = DocumentSession::new(String::new());
    state.replace("[]").unwrap();
    state.replace(" ").unwrap();
    assert!(state.pending_task.is_some());
    assert_eq!(state.projection.text, "");
    let source = state.editor.document().source().to_owned();
    state.begin_or_update_composition(None, "中", 3..3).unwrap();
    state.cancel_composition().unwrap();
    assert!(state.pending_task.is_some());
    assert_eq!(state.editor.document().source(), source);
    state
        .begin_or_update_composition(None, "中文任务", 12..12)
        .unwrap();
    state.commit_composition(None).unwrap();
    assert_eq!(state.projection.text, "中文任务");
    assert!(!state.projection.leaves[0].task.as_ref().unwrap().1);
    state.enter().unwrap();
    assert!(state.projection.text.ends_with('\n'));
    state
        .begin_or_update_composition(None, "取消", 6..6)
        .unwrap();
    state.cancel_composition().unwrap();
    assert!(state.projection.text.ends_with('\n'));
    state
        .begin_or_update_composition(None, "下一项", 9..9)
        .unwrap();
    state.commit_composition(None).unwrap();
    assert_eq!(state.projection.text, "中文任务\n下一项");
    state.command("undo").unwrap();
    assert_eq!(state.projection.text, "中文任务");
}

#[core::prelude::v1::test]
fn backspace_after_whiteboard_removes_the_block_and_undo_restores_it() {
    let board = anynote_core::board::empty(uuid::Uuid::new_v4());
    for before in ["", "before\n\n"] {
        for after in ["", "after"] {
            let original = format!("{before}{board}\n\n{after}");
            let mut state = DocumentSession::new(original.clone());
            let board_ix = state
                .projection
                .leaves
                .iter()
                .position(|leaf| leaf.kind == NodeKind::Atom)
                .unwrap();
            let at = state.projection.leaves[board_ix + 1].logical.start;
            state.select(at, at).unwrap();
            state.delete(true).unwrap();
            assert!(!state.editor.document().source().contains("core.whiteboard"));
            assert_eq!(
                state.projection.text,
                format!("{}{after}", if before.is_empty() { "" } else { "before\n" })
            );
            state.command("undo").unwrap();
            assert_eq!(state.editor.document().source(), original);
            state.command("redo").unwrap();
            assert!(!state.editor.document().source().contains("core.whiteboard"));
        }
    }
}

#[core::prelude::v1::test]
fn atom_before_after_delete_and_rich_copy_preserve_source() {
    let original =
        "**strong**\n\n:::anynote{type=\"future.node\" version=\"9\"}\n{\"unknown\":true}\n:::";
    let mut state = DocumentSession::new(original.into());
    state.select(1, 4).unwrap();
    let copied = DocumentSession::new(state.selected_markdown().unwrap());
    assert_eq!(copied.projection.text, "tro");
    assert!(
        copied.projection.leaves[0].runs[0]
            .marks()
            .has(anynote_editor::inline::Mark::Strong)
    );
    let at = state.projection.text.find('\u{fffc}').unwrap();
    state.select(at, at).unwrap();
    state.enter().unwrap();
    state.replace("before").unwrap();
    assert!(state.projection.text.contains("before\n\u{fffc}"));
    state.command("undo").unwrap();
    state.command("undo").unwrap();
    assert_eq!(state.editor.document().source(), original);
    let at = state.projection.text.find('\u{fffc}').unwrap();
    state.select(at, at + '\u{fffc}'.len_utf8()).unwrap();
    state.replace("").unwrap();
    assert!(!state.editor.document().source().contains("future.node"));
    state.command("undo").unwrap();
    assert_eq!(state.editor.document().source(), original);
}

#[core::prelude::v1::test]
fn quote_exit_returns_to_top_level_heading() {
    let mut state = DocumentSession::new(String::new());
    state.replace(">").unwrap();
    state.replace(" ").unwrap();
    state.replace("引用内容").unwrap();
    state.command("quote").unwrap();
    assert!(
        !state.projection.leaves[0].quote,
        "{}",
        state.editor.document().source()
    );
    state.command("quote").unwrap();
    let end = state.projection.text.len();
    state.select(end, end).unwrap();
    state.enter().unwrap();
    state.enter().unwrap();
    state.command("h4").unwrap();
    state.replace("四级标题").unwrap();
    let leaf = &state.projection.leaves[state.projection.at(state.head).0];
    assert!(!leaf.quote);
    assert_eq!(leaf.kind, NodeKind::Heading(4));
}

#[core::prelude::v1::test]
fn accessible_table_structure_and_text_selection_include_offscreen_cells() {
    use std::hash::{Hash, Hasher};
    let mut state =
        DocumentSession::new("# 标题\n\n| one | two |\n|---|---|\n| 中文 | 🦀 |".into());
    let at = state.projection.text.find('🦀').unwrap();
    state.select(at + 4, at).unwrap();
    let keys = (0..state.projection.leaves.len() as u64).collect::<Vec<_>>();
    let tree = accessibility::Snapshot::new(&state, &keys).build(|key| {
        let mut hash = std::hash::DefaultHasher::new();
        key.hash(&mut hash);
        accesskit::NodeId(hash.finish())
    });
    let (_, table) = tree
        .nodes
        .iter()
        .find(|(_, node)| node.role() == Role::Table)
        .unwrap();
    assert_eq!(table.row_count(), Some(2));
    assert_eq!(table.column_count(), Some(2));
    assert_eq!(table.children().len(), 2);
    let nodes = tree
        .nodes
        .iter()
        .map(|(id, node)| (*id, node))
        .collect::<HashMap<_, _>>();
    for row in table.children() {
        let row = nodes[row];
        assert_eq!(row.role(), Role::Row);
        assert_eq!(row.children().len(), 2);
        for cell in row.children() {
            assert_eq!(nodes[cell].children().len(), 1);
        }
    }
    let selection = tree.selection.unwrap();
    assert_eq!(tree.positions.position(selection.anchor), Some(at + 4));
    assert_eq!(tree.positions.position(selection.focus), Some(at));
}

#[core::prelude::v1::test]
fn accessible_nested_lists_links_and_marks_keep_text_order() {
    use std::hash::{Hash, Hasher};
    let mut state = DocumentSession::new("- **bold** [link](https://example.com)\n  - nested\n\n> quoted\n\n| a | b |\n|---|---|\n| c | d |".into());
    state.select(state.projection.text.len(), 2).unwrap();
    let keys = (0..state.projection.leaves.len() as u64).collect::<Vec<_>>();
    let tree = accessibility::Snapshot::new(&state, &keys).build(|key| {
        let mut hash = std::hash::DefaultHasher::new();
        key.hash(&mut hash);
        accesskit::NodeId(hash.finish())
    });
    let nodes = tree
        .nodes
        .iter()
        .map(|(id, node)| (*id, node))
        .collect::<HashMap<_, _>>();
    fn text(id: accesskit::NodeId, nodes: &HashMap<accesskit::NodeId, &accesskit::Node>) -> String {
        let node = nodes[&id];
        if node.role() == Role::TextRun {
            node.value().unwrap_or("").into()
        } else {
            node.children().iter().map(|id| text(*id, nodes)).collect()
        }
    }
    let value: String = tree.roots.iter().map(|id| text(*id, &nodes)).collect();
    assert_eq!(value, state.display_text());
    assert_eq!(
        nodes
            .values()
            .filter(|node| node.role() == Role::List)
            .count(),
        2
    );
    assert_eq!(
        nodes
            .values()
            .filter(|node| node.role() == Role::ListItem)
            .count(),
        2
    );
    assert!(nodes.values().any(|node| node.role() == Role::Blockquote));
    assert!(
        nodes
            .values()
            .any(|node| node.role() == Role::Link && node.url() == Some("https://example.com"))
    );
    assert!(
        nodes
            .values()
            .any(|node| node.value() == Some("bold") && node.font_weight() == Some(700.))
    );
    let selection = tree.selection.unwrap();
    assert_eq!(
        tree.positions.position(selection.anchor),
        Some(state.anchor)
    );
    assert_eq!(tree.positions.position(selection.focus), Some(state.head));
}

#[core::prelude::v1::test]
fn native_utf16_ranges_round_surrogates_without_weakening_core_validation() {
    let text = "a🦀b";
    assert_eq!(state::native_byte_range(text, 2..2).unwrap(), 1..1);
    assert_eq!(state::native_byte_range(text, 2..3).unwrap(), 1..5);
    assert_eq!(state::native_byte_range(text, 1..2).unwrap(), 1..5);
    assert_eq!(state::native_byte_range(text, 4..20).unwrap(), 6..6);
    assert!(
        anynote_editor::selection::byte_range(
            text,
            2..2,
            anynote_editor::selection::TextUnit::Utf16
        )
        .is_err()
    );
}

#[core::prelude::v1::test]
fn formatting_breaks_typing_history() {
    let mut state = DocumentSession::new(String::new());
    state.replace("plain").unwrap();
    state.command("bold").unwrap();
    state.replace("strong").unwrap();
    state.command("undo").unwrap();
    assert_eq!(state.projection.text, "plain");
    state.select(0, 5).unwrap();
    state.command("bold").unwrap();
    state.command("bold").unwrap();
    assert!(
        !state.projection.leaves[0].runs[0]
            .marks()
            .has(anynote_editor::inline::Mark::Strong)
    );
}

#[cfg(feature = "ui-tests")]
mod ui {
    use super::*;
    use core::prelude::v1::test;
    use gpui_kit::test::{TestEventExt, TestQueryExt, TestWindowExt};
    fn primary(mac: &'static str) -> &'static str {
        if cfg!(target_os = "macos") {
            return mac;
        }
        match mac {
            "cmd-a" => "ctrl-a",
            "cmd-c" => "ctrl-c",
            "cmd-v" => "ctrl-v",
            "cmd-z" => "ctrl-z",
            "cmd-shift-z" => "ctrl-shift-z",
            _ => panic!("unknown platform shortcut"),
        }
    }
    fn open(cx: &mut TestAppContext, source: &str) -> (AnyWindowHandle, Entity<DocumentEditor>) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            install_actions(cx);
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                        Default::default(),
                        size(px(800.), px(600.)),
                    ))),
                    ..Default::default()
                },
                cx,
                |window, cx| cx.new(|cx| DocumentEditor::new(source.into(), window, cx)),
            )
            .unwrap()
        })
    }
    fn click_block_handle(window: &mut Window, id: (&'static str, u64), cx: &mut App) {
        let row = window.find(("row", id.1)).bounds();
        window.pointer_move(row.center(), None, cx);
        window.click(id, cx);
    }

    #[gpui_kit::test]
    fn block_handles_stay_close_to_the_top_left_and_select_content(cx: &mut TestAppContext) {
        for (source, handle_id, surface_id) in [
            (
                "before\n\n```rust\ncode\n```\n\nafter",
                "select-code",
                "code-header",
            ),
            (
                "before\n\n| a | b |\n|---|---|\n| c | d |\n\nafter",
                "select-table",
                "table-scroll",
            ),
            (
                "before\n\n> first\n>\n> second\n\nafter",
                "select-quote",
                "row",
            ),
            (
                "before\n\n- [ ] first\n- [x] second\n\nafter",
                "select-tasks",
                "task-card",
            ),
        ] {
            let (handle, editor) = open(cx, source);
            cx.update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                let key = editor.read(cx).keys[1];
                assert!(!window.find((handle_id, key)).visible());
                let last = editor
                    .read(cx)
                    .state
                    .projection
                    .rows
                    .iter()
                    .rev()
                    .find(|row| row.leaves.start > 0 && row.leaves.end < editor.read(cx).keys.len())
                    .unwrap()
                    .leaves
                    .start;
                let last_key = editor.read(cx).keys[last];
                let last_row = window.find(("row", last_key)).bounds();
                window.pointer_move(last_row.center(), None, cx);
                assert!(
                    window.find((handle_id, key)).visible(),
                    "{handle_id}: hover lower row"
                );
                let icon = window.find((handle_id, key)).bounds();
                let surface = window.find((surface_id, key)).bounds();
                let gap = surface.left() - icon.right();
                assert!(gap >= px(2.) && gap <= px(6.), "{handle_id}: {gap:?}");
                assert!((surface.top() - icon.top()).abs() <= px(2.), "{handle_id}");

                window.pointer_move(icon.center(), None, cx);
                assert!(
                    window.find((handle_id, key)).visible(),
                    "{handle_id}: hover icon"
                );
                let outside = window
                    .find(("row", editor.read(cx).keys[0]))
                    .bounds()
                    .center();
                window.pointer_move(outside, None, cx);
                assert!(
                    !window.find((handle_id, key)).visible(),
                    "{handle_id}: leave block"
                );

                click_block_handle(window, (handle_id, key), cx);
                assert_eq!(window.find((surface_id, key)).selected(), Some(true));
                assert!(editor.read(cx).focus.is_focused(window));
                window.press("escape", cx);
                assert_eq!(window.find((surface_id, key)).selected(), Some(false));
                click_block_handle(window, (handle_id, key), cx);
                window.press("backspace", cx);
                assert_eq!(
                    editor
                        .read(cx)
                        .text()
                        .split_whitespace()
                        .collect::<Vec<_>>(),
                    ["before", "after"]
                );
                window.press(primary("cmd-z"), cx);
                assert_eq!(editor.read(cx).source(), source);
            })
            .unwrap();
        }
    }

    #[gpui_kit::test]
    fn empty_quote_handle_selection_and_keyboard_cancel(cx: &mut TestAppContext) {
        let source = "before\n\n>\n\nafter";
        let (handle, editor) = open(cx, source);
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let key = editor.read(cx).keys[1];
            click_block_handle(window, ("select-quote", key), cx);
            assert_eq!(window.find(("row", key)).selected(), Some(true));
            window.press("escape", cx);
            assert!(editor.read(cx).state.selected_quote.is_none());
            window.press("escape", cx);
            assert!(editor.read(cx).state.selected_quote.is_some());
            window.press("delete", cx);
            assert!(
                editor
                    .read(cx)
                    .state
                    .projection
                    .leaves
                    .iter()
                    .all(|leaf| !leaf.quote)
            );
            window.press(primary("cmd-z"), cx);
            assert_eq!(editor.read(cx).source(), source);
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn insert_table_picker_replaces_slash_and_undo_restores_it(cx: &mut TestAppContext) {
        let (handle, editor) = open(cx, "");
        cx.update_window(handle, |_, window, cx| {
            window.input("/table", cx);
            assert!(window.try_find("table-picker").is_none());
            let target = window.find_by_label("表格").bounds().center();
            window.pointer_move(target, None, cx);
            assert!(window.find_all_by_role(Role::Menu).len() >= 2);
            let target = window.find("table-cell-3-3").bounds().center();
            window.pointer_move(target, None, cx);
            assert_eq!(window.find("table-picker").label(), Some("表格 3 × 3"));
            for row in 1..=4 {
                for column in 1..=4 {
                    assert_eq!(
                        window.find(format!("table-cell-{row}-{column}")).checked(),
                        Some(row <= 3 && column <= 3)
                    );
                }
            }
            window.click("table-cell-3-3", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let view = editor.read(cx);
            assert_eq!(
                view.state
                    .projection
                    .leaves
                    .iter()
                    .filter(|leaf| leaf.kind == NodeKind::Cell)
                    .count(),
                9
            );
            assert_eq!(
                view.state
                    .projection
                    .rows
                    .iter()
                    .filter(|row| row.table.is_some())
                    .count(),
                3
            );
            assert!(!view.source().contains("/table"));
            assert!(view.focus.is_focused(window));
            assert!(window.try_find("table-picker").is_none());
            assert!(window.find_all_by_role(Role::Menu).is_empty());
            window.press(primary("cmd-z"), cx);
            assert_eq!(editor.read(cx).text(), "/table");
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn insert_table_picker_keyboard_and_cancel_preserve_source(cx: &mut TestAppContext) {
        let (handle, editor) = open(cx, "");
        cx.update_window(handle, |_, window, cx| {
            window.input("/table", cx);
            window.press("enter", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("table-picker").is_some());
            window.press("escape", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(editor.read(cx).text(), "/table");
            assert!(editor.read(cx).focus.is_focused(window));
            assert!(window.try_find("table-picker").is_none());
            window.dispatch_action(Box::new(RunCommand::new("table")), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.press("left", cx);
            window.press("up", cx);
            window.press("enter", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, _, cx| {
            assert_eq!(
                editor
                    .read(cx)
                    .state
                    .projection
                    .leaves
                    .iter()
                    .filter(|leaf| leaf.kind == NodeKind::Cell)
                    .count(),
                4
            );
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn whiteboard_click_selects_and_backspace_below_deletes(cx: &mut TestAppContext) {
        let board = anynote_core::board::empty(uuid::Uuid::new_v4());
        let source = format!("{board}\n\n");
        let (handle, editor) = open(cx, &source);
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let key = editor.read(cx).keys[0];
            let target = ("whiteboard-block", key);
            assert!(window.find(target).bounds().size.height > px(0.));
            assert!(window.try_find(("edit-board", key)).is_none());
            window.click(target, cx);
            assert_eq!(window.find(target).selected(), Some(true));
            assert_eq!(editor.read(cx).selection(), 0..'\u{fffc}'.len_utf8());
            assert!(editor.read(cx).board.is_none());
            assert!(editor.read(cx).focus.is_focused(window));
            window.press("backspace", cx);
            assert!(!editor.read(cx).source().contains("core.whiteboard"));
            window.press(primary("cmd-z"), cx);
            assert_eq!(editor.read(cx).source(), source);
            window.click(("whiteboard-block", editor.read(cx).keys[0]), cx);
            window.press("right", cx);
            window.press("right", cx);
            assert_eq!(editor.read(cx).selection(), 4..4);
            window.press("backspace", cx);
            assert!(!editor.read(cx).source().contains("core.whiteboard"));
            assert!(editor.read(cx).error.is_none());
            window.press(primary("cmd-z"), cx);
            assert_eq!(editor.read(cx).source(), source);
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn whiteboard_double_click_and_enter_open_editing(cx: &mut TestAppContext) {
        for keyboard in [false, true] {
            let source = anynote_core::board::empty(uuid::Uuid::new_v4());
            let (handle, editor) = open(cx, &source);
            cx.update_window(handle, |_, window, cx| {
                editor.update(cx, |view, cx| {
                    view.switch_document(snapshot(&source), window, cx)
                });
                window.render_frame(cx);
                let target = ("whiteboard-block", editor.read(cx).keys[0]);
                window.click(target, cx);
                assert!(editor.read(cx).board.is_none());
                if keyboard {
                    window.press("enter", cx);
                } else {
                    window.double_click(target, cx);
                }
                assert!(editor.read(cx).board.is_some());
                assert_eq!(editor.read(cx).source(), source);
            })
            .unwrap();
        }
    }

    #[gpui_kit::test]
    fn keyboard_navigation_word_delete_and_find_repeat(cx: &mut TestAppContext) {
        let (handle, editor) = open(cx, "alpha 中文 beta alpha");
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let word_right = if cfg!(target_os = "macos") {
                "alt-right"
            } else {
                "ctrl-right"
            };
            let word_select = if cfg!(target_os = "macos") {
                "alt-shift-right"
            } else {
                "ctrl-shift-right"
            };
            let document_end = if cfg!(target_os = "macos") {
                "cmd-down"
            } else {
                "ctrl-end"
            };
            let document_start = if cfg!(target_os = "macos") {
                "cmd-up"
            } else {
                "ctrl-home"
            };
            window.press(document_start, cx);
            window.press(word_right, cx);
            assert_eq!(editor.read(cx).state.head, 5);
            window.press(word_select, cx);
            assert_eq!(editor.read(cx).state.range(), 5..6);
            window.press(document_end, cx);
            assert_eq!(editor.read(cx).state.head, editor.read(cx).text().len());
            window.press(
                if cfg!(target_os = "macos") {
                    "alt-backspace"
                } else {
                    "ctrl-backspace"
                },
                cx,
            );
            assert_eq!(editor.read(cx).text(), "alpha 中文 beta ");
            window.press(primary("cmd-z"), cx);
            assert_eq!(editor.read(cx).text(), "alpha 中文 beta alpha");
            window.press(document_start, cx);
            window.press(
                if cfg!(target_os = "macos") {
                    "cmd-shift-down"
                } else {
                    "ctrl-shift-end"
                },
                cx,
            );
            assert_eq!(
                editor.read(cx).state.range(),
                0..editor.read(cx).text().len()
            );
            window.press(document_start, cx);
            window.press(
                if cfg!(target_os = "macos") {
                    "cmd-f"
                } else {
                    "ctrl-f"
                },
                cx,
            );
            window.input("alpha", cx);
            window.press("enter", cx);
            assert_eq!(editor.read(cx).state.range(), 0..5);
            assert_eq!(window.find("find-query").focused(), Some(true));
            window.press("f3", cx);
            let end = editor.read(cx).text().len();
            assert_eq!(editor.read(cx).state.range(), end - 5..end);
            window.press("f3", cx);
            assert_eq!(editor.read(cx).state.range(), 0..5);
            window.press("shift-f3", cx);
            assert_eq!(editor.read(cx).state.range(), end - 5..end);
            editor.update(cx, |editor, cx| {
                editor.focus.focus(window, cx);
                let result = editor.state.begin_or_update_composition(None, "中", 0..3);
                editor.changed(result, window, cx);
            });
            let selection = editor.read(cx).state.range();
            window.press(document_start, cx);
            window.press("f3", cx);
            assert_eq!(editor.read(cx).state.range(), selection);
            assert!(editor.read(cx).is_composing());
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn find_shortcuts_open_from_toolbar_and_keep_query_focus(cx: &mut TestAppContext) {
        let (handle, editor) = open(cx, "alpha alpha");
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let find = if cfg!(target_os = "macos") {
                "cmd-f"
            } else {
                "ctrl-f"
            };
            let replace = if cfg!(target_os = "macos") {
                "cmd-alt-f"
            } else {
                "ctrl-h"
            };
            window.press("shift-tab", cx);
            assert!(!editor.read(cx).focus.is_focused(window));
            window.press(replace, cx);
            assert!(editor.read(cx).is_search_visible());
            assert_eq!(window.find("find-query").focused(), Some(true));
            window.input("alpha", cx);
            for target in ["find-query", "replace-value"] {
                window.click(target, cx);
                for key in [find, replace] {
                    window.press(key, cx);
                    assert!(editor.read(cx).is_search_visible());
                    assert_eq!(window.find("find-query").focused(), Some(true));
                    assert_eq!(editor.read(cx).search.read(cx).value().as_str(), "alpha");
                }
            }
            window.click("find-query", cx);
            window.press("enter", cx);
            assert_eq!(editor.read(cx).selection(), 0..5);
            assert_eq!(window.find("find-query").focused(), Some(true));
            assert!(window.try_find("selection-bold").is_none());
            window.press("enter", cx);
            assert_eq!(editor.read(cx).selection(), 6..11);
            assert_eq!(window.find("find-query").focused(), Some(true));
            window.press("shift-enter", cx);
            assert_eq!(editor.read(cx).selection(), 0..5);
            assert_eq!(window.find("find-query").focused(), Some(true));
            window.press("f3", cx);
            assert_eq!(editor.read(cx).selection(), 6..11);
            window.click("find-next", cx);
            assert_eq!(editor.read(cx).selection(), 0..5);
            assert!(window.try_find("selection-bold").is_none());
            window.click("find-previous", cx);
            assert_eq!(editor.read(cx).selection(), 6..11);
            assert!(window.try_find("selection-bold").is_none());
            window.click("replace-value", cx);
            window.input("beta", cx);
            window.press("enter", cx);
            assert_eq!(editor.read(cx).text(), "alpha beta");
            assert_eq!(window.find("replace-value").focused(), Some(true));
            assert!(window.try_find("selection-bold").is_none());
            window.press("escape", cx);
            assert!(!editor.read(cx).is_search_visible());
            window.press(primary("cmd-a"), cx);
            assert!(window.try_find("selection-bold").is_some());
            window.press(find, cx);
            assert!(editor.read(cx).is_search_visible());
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn find_matches_paint_light_and_current_match_dark(cx: &mut TestAppContext) {
        for (mode, width) in [
            (gpui_kit::component::ThemeMode::Light, 1200.),
            (gpui_kit::component::ThemeMode::Dark, 720.),
        ] {
            let (handle, editor) = open(cx, "中文 alpha\n\n**中文** beta\n\n中文");
            cx.simulate_window_resize(handle, size(px(width), px(700.)));
            cx.update_window(handle, |_, window, cx| {
                gpui_kit::component::Theme::change(mode, Some(window), cx);
                window.render_frame(cx);
                window.press(
                    if cfg!(target_os = "macos") {
                        "cmd-f"
                    } else {
                        "ctrl-f"
                    },
                    cx,
                );
                window.input("中文", cx);
                window.render_frame(cx);
                let (light, dark) = theme::search_colors(cx);
                let count = |window: &Window, color: Hsla| {
                    window
                        .painted_quads()
                        .iter()
                        .filter(|quad| quad.background == Background::from(color))
                        .count()
                };
                assert_eq!(count(window, light), 3);
                assert_eq!(count(window, dark), 0);
                window.press("enter", cx);
                assert_eq!(editor.read(cx).selection(), 0..6);
                assert_eq!(count(window, light), 2);
                assert_eq!(count(window, dark), 1);
                let first = window
                    .painted_quads()
                    .into_iter()
                    .find(|quad| quad.background == Background::from(dark))
                    .unwrap()
                    .bounds;
                window.press("f3", cx);
                assert_eq!(count(window, light), 2);
                assert_eq!(count(window, dark), 1);
                let second = window
                    .painted_quads()
                    .into_iter()
                    .find(|quad| quad.background == Background::from(dark))
                    .unwrap()
                    .bounds;
                assert!(second.top() > first.top());
                window.click("find-query", cx);
                window.press(primary("cmd-a"), cx);
                window.input("missing", cx);
                window.render_frame(cx);
                assert_eq!(count(window, light), 0);
                assert_eq!(count(window, dark), 0);
                window.click("close-find", cx);
                assert_eq!(count(window, light), 0);
                assert_eq!(count(window, dark), 0);
            })
            .unwrap();
        }
    }

    #[gpui_kit::test]
    fn horizontal_rules_render_and_support_keyboard_editing(cx: &mut TestAppContext) {
        for (mode, width, marker) in [
            (gpui_kit::component::ThemeMode::Light, 1000., "---"),
            (gpui_kit::component::ThemeMode::Dark, 600., "***"),
            (gpui_kit::component::ThemeMode::Light, 600., "___"),
        ] {
            let source = format!("before\n\n{marker}\n\nafter");
            let (handle, editor) = open(cx, &source);
            cx.simulate_window_resize(handle, size(px(width), px(600.)));
            cx.update_window(handle, |_, window, cx| {
                gpui_kit::component::Theme::change(mode, Some(window), cx);
                window.render_frame(cx);
                let view = editor.read(cx);
                let ix = view
                    .state
                    .projection
                    .leaves
                    .iter()
                    .position(|leaf| leaf.kind == NodeKind::Rule)
                    .unwrap();
                let key = view.keys[ix];
                let range = view.state.projection.leaves[ix].logical.clone();
                let bounds = window.find(("horizontal-rule", key)).bounds();
                assert!(bounds.size.width > px(width / 2.));
                assert!(view.geometry.borrow().leaves.contains_key(&key));
                let painted_bounds = bounds.scale(window.scale_factor());
                let hairline = px(1.).scale(window.scale_factor());
                assert!(window.painted_quads().iter().any(|quad| {
                    quad.background == Background::from(cx.theme().border)
                        && quad.bounds.size.width >= painted_bounds.size.width - hairline
                        && quad.bounds.size.height <= hairline
                        && painted_bounds.contains(&quad.bounds.center())
                }));
                assert!(window.try_find(("copy-source-block", key)).is_none());
                assert!(window.try_find(("export-source-block", key)).is_none());
                window.click(("horizontal-rule", key), cx);
                assert_eq!(editor.read(cx).selection(), range);
                assert_eq!(window.find(("horizontal-rule", key)).selected(), Some(true));
                assert!(window.painted_quads().iter().any(|quad| {
                    quad.background == Background::from(cx.theme().selection)
                        && quad.bounds == painted_bounds
                }));
                window.press("left", cx);
                assert_eq!(editor.read(cx).selection(), range.start..range.start);
                assert_eq!(window.find(("horizontal-rule", key)).selected(), Some(true));
                assert!(!window.painted_quads().iter().any(|quad| {
                    quad.background == Background::from(cx.theme().foreground)
                        && quad.bounds.size.width <= hairline
                        && quad.bounds.size.height > hairline
                        && painted_bounds.contains(&quad.bounds.center())
                }));
                window.press("shift-right", cx);
                assert_eq!(editor.read(cx).selection(), range);
                window.press(primary("cmd-c"), cx);
                let clipboard = cx.read_from_clipboard().unwrap();
                let metadata: serde_json::Value =
                    serde_json::from_str(clipboard.metadata().unwrap()).unwrap();
                assert_eq!(
                    metadata["anynote.markdown"].as_str().unwrap().trim(),
                    marker
                );
                window.press("backspace", cx);
                assert!(
                    !editor
                        .read(cx)
                        .state
                        .projection
                        .leaves
                        .iter()
                        .any(|leaf| leaf.kind == NodeKind::Rule)
                );
                window.press(primary("cmd-z"), cx);
                assert_eq!(editor.read(cx).source(), source);
                window.render_frame(cx);
                let view = editor.read(cx);
                let ix = view
                    .state
                    .projection
                    .leaves
                    .iter()
                    .position(|leaf| leaf.kind == NodeKind::Rule)
                    .unwrap();
                assert!(
                    window
                        .try_find(("horizontal-rule", view.keys[ix]))
                        .is_some()
                );
            })
            .unwrap();
        }
    }

    #[gpui_kit::test]
    fn formatting_shortcuts_preserve_text_and_undo(cx: &mut TestAppContext) {
        let (handle, editor) = open(cx, "alpha");
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let primary = if cfg!(target_os = "macos") {
                "cmd"
            } else {
                "ctrl"
            };
            for (key, expected) in [
                ("shift-x", "~~alpha~~"),
                ("e", "`alpha`"),
                ("alt-1", "# alpha"),
                ("alt-2", "## alpha"),
                ("alt-3", "### alpha"),
                ("alt-4", "#### alpha"),
                ("alt-5", "##### alpha"),
                ("alt-6", "###### alpha"),
                ("shift-7", "1. alpha"),
                ("shift-8", "- alpha"),
                ("shift-9", "- [ ] alpha"),
            ] {
                window.press(&format!("{primary}-a"), cx);
                window.press(&format!("{primary}-{key}"), cx);
                assert_eq!(
                    markdown::to_html(editor.read(cx).source()),
                    markdown::to_html(expected),
                    "{key}"
                );
                assert_eq!(editor.read(cx).text().trim(), "alpha");
                window.press(&format!("{primary}-z"), cx);
                assert_eq!(editor.read(cx).source(), "alpha");
            }
            window.press(&format!("{primary}-alt-2"), cx);
            window.press(&format!("{primary}-alt-0"), cx);
            assert_eq!(markdown::to_html(editor.read(cx).source()), "<p>alpha</p>");
            window.press(&format!("{primary}-a"), cx);
            window.press(&format!("{primary}-shift-k"), cx);
            window.render_frame(cx);
            assert!(window.try_find("apply-link").is_some());
            assert_eq!(editor.read(cx).text().trim(), "alpha");
            window.press("escape", cx);
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn link_popover_applies_edits_and_removes_links(cx: &mut TestAppContext) {
        let (handle, editor) = open(cx, "alpha");
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.press(primary("cmd-a"), cx);
            window.click("link", cx);
            assert_eq!(window.find("link-url").focused(), Some(true));
            assert_eq!(window.find("link-url").value(), Some("https://"));
            assert_eq!(editor.read(cx).selection(), 0..5);
            let trigger = window.find("link").bounds();
            let surface = window.find("link-editor").bounds();
            assert!(surface.top() >= trigger.bottom());
            assert!(surface.right() <= window.viewport_size().width);
            window.press(primary("cmd-a"), cx);
            window.input("https://example.com", cx);
            window.click("apply-link", cx);
            assert!(window.try_find("link-url").is_none());
            assert!(editor.read(cx).focus.is_focused(window));
            assert_eq!(
                markdown::to_html(editor.read(cx).source()),
                "<p><a href=\"https://example.com\">alpha</a></p>"
            );

            window.press(primary("cmd-a"), cx);
            window.click("selection-link", cx);
            assert_eq!(window.find("link-url").value(), Some("https://example.com"));
            assert_eq!(window.find("link-url").focused(), Some(true));
            window.press(primary("cmd-a"), cx);
            window.input("https://example.org", cx);
            window.press("enter", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("link-url").is_none());
            assert_eq!(
                markdown::to_html(editor.read(cx).source()),
                "<p><a href=\"https://example.org\">alpha</a></p>"
            );
            assert!(editor.read(cx).focus.is_focused(window));
            window.press(primary("cmd-a"), cx);
            window.click("selection-link", cx);
            window.press(primary("cmd-a"), cx);
            window.press("backspace", cx);
            window.click("apply-link", cx);
            assert_eq!(markdown::to_html(editor.read(cx).source()), "<p>alpha</p>");
            window.press(primary("cmd-z"), cx);
            assert_eq!(
                markdown::to_html(editor.read(cx).source()),
                "<p><a href=\"https://example.org\">alpha</a></p>"
            );
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn link_popover_validation_and_dismissal_preserve_document(cx: &mut TestAppContext) {
        let (handle, editor) = open(cx, "alpha");
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.click("link", cx);
            assert!(window.try_find("link-url").is_none());
            window.press(primary("cmd-a"), cx);
            window.click("selection-link", cx);
            window.press(primary("cmd-a"), cx);
            window.input("javascript:alert(1)", cx);
            window.click("apply-link", cx);
            assert!(window.find("link-error").visible());
            assert_eq!(editor.read(cx).source(), "alpha");
            assert_eq!(editor.read(cx).selection(), 0..5);
            window.press("escape", cx);
            assert!(window.try_find("link-url").is_none());
            assert!(editor.read(cx).focus.is_focused(window));
            window.click("selection-link", cx);
            assert_eq!(window.find("link-url").value(), Some("https://"));
            window.click("cancel-link", cx);
            assert!(window.try_find("link-url").is_none());
            assert!(editor.read(cx).focus.is_focused(window));
            window.click("selection-link", cx);
            window.click("document-content", cx);
            assert!(window.try_find("link-url").is_none());
            assert_eq!(editor.read(cx).source(), "alpha");
            assert_eq!(editor.read(cx).undo_steps(), 0);
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn link_popover_shortcut_fits_a_narrow_embedded_editor(cx: &mut TestAppContext) {
        let (handle, editor) = open(cx, "alpha");
        cx.simulate_window_resize(handle, size(px(420.), px(400.)));
        cx.update_window(handle, |_, window, cx| {
            editor.update(cx, |editor, cx| {
                editor.embedded = true;
                cx.notify();
            });
            window.render_frame(cx);
            window.press(primary("cmd-a"), cx);
            window.press(
                if cfg!(target_os = "macos") {
                    "cmd-shift-k"
                } else {
                    "ctrl-shift-k"
                },
                cx,
            );
            assert_eq!(window.find("link-url").focused(), Some(true));
            let surface = window.find("link-editor").bounds();
            assert!(surface.left() >= px(0.));
            assert!(surface.right() <= window.viewport_size().width);
            assert!(surface.bottom() <= window.viewport_size().height);
            window.press("escape", cx);
            assert!(window.try_find("link-url").is_none());
            assert!(editor.read(cx).focus.is_focused(window));
            assert_eq!(editor.read(cx).selection(), 0..5);
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn keyboard_page_navigation_moves_and_extends_selection(cx: &mut TestAppContext) {
        let source = (0..100)
            .map(|ix| format!("Paragraph {ix} with words"))
            .collect::<Vec<_>>()
            .join("\n\n");
        let (handle, editor) = open(cx, &source);
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.press("pagedown", cx);
            for _ in 0..4 {
                window.render_frame(cx);
                window.simulate_next_frame(cx);
            }
            let head = editor.read(cx).state.head;
            assert!(head > 0);
            assert!(editor.read(cx).state.range().is_empty());
            window.press("shift-pagedown", cx);
            for _ in 0..4 {
                window.render_frame(cx);
                window.simulate_next_frame(cx);
            }
            assert_eq!(editor.read(cx).state.anchor, head);
            assert!(editor.read(cx).state.head > head);
            window.press("pageup", cx);
            for _ in 0..4 {
                window.render_frame(cx);
                window.simulate_next_frame(cx);
            }
            assert!(editor.read(cx).state.range().is_empty());
            assert_eq!(editor.read(cx).source(), source);
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn code_fence_and_language_menu_support_native_input(cx: &mut TestAppContext) {
        let (handle, editor) = open(cx, "");
        cx.update_window(handle, |_, window, cx| {
            window.input("```rust", cx);
            window.press("enter", cx);
            window.input("fn main() {}", cx);
            assert_eq!(editor.read(cx).text(), "fn main() {}");
            let key = editor.read(cx).keys[0];
            window.click(("code-language", key), cx);
            let item = window.within("popup-menu").find_by_label("Python");
            window
                .within("popup-menu")
                .click(item.path().last().unwrap().clone(), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                editor.read(cx).state.projection.leaves[0].kind,
                NodeKind::Code {
                    language: Some("python".into())
                }
            );
            assert!(editor.read(cx).focus.is_focused(window));
            assert_eq!(editor.read(cx).state.head, "fn main() {}".len());
            let key = editor.read(cx).keys[0];
            window.click(("code-language", key), cx);
            window.press("escape", cx);
            assert!(editor.read(cx).focus.is_focused(window));
            assert_eq!(editor.read(cx).text(), "fn main() {}");
            window.press(primary("cmd-z"), cx);
            assert_eq!(
                editor.read(cx).state.projection.leaves[0].kind,
                NodeKind::Code {
                    language: Some("rust".into())
                }
            );
            let key = editor.read(cx).keys[0];
            window.click(("code-language", key), cx);
            window.press("down", cx);
            window.press("enter", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                editor.read(cx).state.projection.leaves[0].kind,
                NodeKind::Code { language: None }
            );
            window.input(" // still editing", cx);
            assert_eq!(editor.read(cx).text(), "fn main() {} // still editing");
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn native_enter_and_prefix_conversion_keep_blank_rows(cx: &mut TestAppContext) {
        let (handle, editor) = open(cx, "Hello");
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.press("home", cx);
            window.press("enter", cx);
            assert_eq!(editor.read(cx).text(), "\nHello");
            window.press("home", cx);
            window.input("## ", cx);
            assert_eq!(editor.read(cx).text(), "\nHello");
            assert_eq!(
                editor.read(cx).state.projection.leaves[1].kind,
                NodeKind::Heading(2)
            );
            window.press("end", cx);
            for _ in 0..3 {
                window.press("enter", cx);
            }
            assert_eq!(editor.read(cx).text(), "\nHello\n\n\n");
            let view = editor.read(cx);
            let frame = view.geometry.borrow();
            let tops: Vec<_> = view
                .keys
                .iter()
                .map(|key| frame.leaves[key].bounds().top())
                .collect();
            assert!(tops.windows(2).all(|pair| pair[0] < pair[1]));
            drop(frame);
            window.input("next", cx);
            assert_eq!(editor.read(cx).text(), "\nHello\n\n\nnext");
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn list_markers_share_text_columns_and_first_line_height(cx: &mut TestAppContext) {
        let source = "- Hello notebook!\n\n".to_owned()
            + &(1..=12)
                .map(|number| format!("{number}. Hello notebook!"))
                .collect::<Vec<_>>()
                .join("\n");
        let (handle, editor) = open(cx, &source);
        editor.update(cx, |view, _| {
            assert!(
                view.state
                    .projection
                    .leaves
                    .iter()
                    .any(|leaf| leaf.marker.as_deref() == Some("10."))
            );
        });
        for width in [800., 480.] {
            cx.simulate_window_resize(handle, size(px(width), px(900.)));
            cx.update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                let view = editor.read(cx);
                let frame = view.geometry.borrow();
                let mut text_x = None;
                for (ix, leaf) in view.state.projection.leaves.iter().enumerate() {
                    if leaf.marker.is_none() {
                        continue;
                    }
                    let key = view.keys[ix];
                    let marker = window.find(("list-marker", key)).bounds();
                    let body = frame.leaves[&key].bounds();
                    assert!((marker.top() - body.top()).abs() < px(0.01));
                    assert!(
                        (marker.size.height - body.size.height).abs() < px(0.01),
                        "marker {marker:?}, body {body:?}"
                    );
                    assert!(marker.right() < body.left());
                    if let Some(x) = text_x {
                        assert_eq!(body.left(), x);
                    }
                    text_x = Some(body.left());
                }
            })
            .unwrap();
        }
    }

    #[gpui_kit::test]
    fn toolbar_color_pickers_apply_custom_colors_clear_and_undo(cx: &mut TestAppContext) {
        let (handle, editor) = open(cx, "alpha beta");
        cx.simulate_window_resize(handle, size(px(1440.), px(800.)));
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.press("home", cx);
            for _ in 0..5 {
                window.press("shift-right", cx);
            }
            assert_eq!(editor.read(cx).selection(), 0..5);
        })
        .unwrap();
        for (id, property, hex) in [
            ("text-color", "color", "#336699"),
            ("text-highlight", "background-color", "#fef08a"),
        ] {
            cx.update_window(handle, |_, window, cx| {
                window.click(id, cx);
                window.hover(("featured-color", 0usize), cx);
                window.within(id).click("input-state", cx);
                window.press("secondary-a", cx);
                window.input(hex, cx);
                window.press("enter", cx);
            })
            .unwrap();
            cx.update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                assert_eq!(editor.read(cx).selection(), 0..5);
                assert_eq!(
                    editor.read(cx).state.marks.style().get(property),
                    StyleProperty::parse(property, hex).as_ref(),
                );
                assert_eq!(window.find("document-content").focused(), Some(true));
            })
            .unwrap();
        }
        let colored = editor.read_with(cx, |view, _| view.source().to_owned());
        editor.read_with(cx, |view, _| {
            assert_eq!(view.text(), "alpha beta");
            let trailing = view.state.projection.leaves[0].runs.last().unwrap();
            assert!(trailing.marks().style().get("color").is_none());
            assert!(trailing.marks().style().get("background-color").is_none());
        });
        cx.update_window(handle, |_, window, cx| {
            window.click("text-color", cx);
            window.click("clear-color", cx);
        })
        .unwrap();
        cx.update_window(handle, |_, window, cx| {
            assert!(editor.read(cx).state.marks.style().get("color").is_none());
            assert!(
                editor
                    .read(cx)
                    .state
                    .marks
                    .style()
                    .get("background-color")
                    .is_some()
            );
            window.press(primary("cmd-z"), cx);
            assert_eq!(editor.read(cx).source(), colored);
            assert_eq!(
                editor.read(cx).text_color.read(cx).value_hex().as_deref(),
                Some("#336699")
            );
            window.click("text-highlight", cx);
            window.click("clear-color", cx);
        })
        .unwrap();
        cx.update_window(handle, |_, window, cx| {
            assert!(
                editor
                    .read(cx)
                    .state
                    .marks
                    .style()
                    .get("background-color")
                    .is_none()
            );
            assert!(editor.read(cx).state.marks.style().get("color").is_some());
            window.press("end", cx);
            assert!(editor.read(cx).text_color.read(cx).value().is_none());
            assert!(editor.read(cx).highlight_color.read(cx).value().is_none());
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn toolbar_color_pickers_preserve_selection_on_cancel_and_reject_alpha(
        cx: &mut TestAppContext,
    ) {
        let (handle, editor) = open(cx, "alpha");
        cx.simulate_window_resize(handle, size(px(1440.), px(800.)));
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.press(primary("cmd-a"), cx);
            window.click("text-color", cx);
            window.click(("featured-color", 0usize), cx);
        })
        .unwrap();
        let colored = editor.read_with(cx, |view, _| view.source().to_owned());
        assert_ne!(colored, "alpha");
        cx.update_window(handle, |_, window, cx| {
            assert_eq!(editor.read(cx).selection(), 0..5);
            window.click("text-color", cx);
            window.within("text-color").click("input-state", cx);
            window.press("secondary-a", cx);
            window.input("#33669980", cx);
            window.press("enter", cx);
        })
        .unwrap();
        cx.update_window(handle, |_, window, cx| {
            assert_eq!(editor.read(cx).source(), colored);
            window.press("escape", cx);
            assert_eq!(editor.read(cx).source(), colored);
            assert_eq!(editor.read(cx).selection(), 0..5);
            assert_eq!(window.find("document-content").focused(), Some(true));
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn toolbar_color_picker_supports_full_trigger_keyboard_and_typing(cx: &mut TestAppContext) {
        let (handle, editor) = open(cx, "alpha");
        cx.simulate_window_resize(handle, size(px(1440.), px(800.)));
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.press("end", cx);
            window.click_at("text-color", point(px(2.), px(2.)), cx);
            assert!(editor.read(cx).text_color.read(cx).is_open());
            window.press("escape", cx);
            let focus = editor.read(cx).text_color.focus_handle(cx);
            for _ in 0..40 {
                if focus.is_focused(window) {
                    break;
                }
                window.focus_next(cx);
                window.render_frame(cx);
            }
            assert!(focus.is_focused(window));
            window.press("enter", cx);
            assert!(editor.read(cx).text_color.read(cx).is_open());
            window.click(("featured-color", 0usize), cx);
        })
        .unwrap();
        cx.update_window(handle, |_, window, cx| {
            window.input("Z", cx);
            assert_eq!(editor.read(cx).text(), "alphaZ");
            assert!(editor.read(cx).source().contains("color:#"));
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn toolbar_color_pickers_are_disabled_in_code_blocks(cx: &mut TestAppContext) {
        let source = "```rust\nlet value = 1;\n```";
        let (handle, editor) = open(cx, source);
        cx.simulate_window_resize(handle, size(px(1440.), px(800.)));
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            for id in ["text-color", "text-highlight"] {
                assert_eq!(window.find(id).disabled(), Some(true));
                window.click(id, cx);
                assert!(window.try_find("clear-color").is_none());
            }
            assert_eq!(editor.read(cx).source(), source);
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn selection_paints_above_text_background(cx: &mut TestAppContext) {
        let (handle, editor) = open(cx, "Hello notebook!");
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.press(primary("cmd-a"), cx);
            editor.update(cx, |view, cx| {
                view.run(
                    &RunCommand::new("style:background-color:#fef08a"),
                    window,
                    cx,
                )
            });
            window.press("home", cx);
            for _ in 0..5 {
                window.press("shift-right", cx);
            }
            window.render_frame(cx);
            assert_eq!(editor.read(cx).state.range(), 0..5);
            let quads = window.painted_quads();
            let background: Background = rgb(0xfef08a).into();
            let selection: Background = cx.theme().selection.into();
            let text_bg = quads
                .iter()
                .find(|quad| quad.background == background)
                .expect("text background");
            let selected = quads
                .iter()
                .find(|quad| quad.background == selection)
                .expect("selection background");
            assert!(selected.order > text_bg.order);
            assert!(selected.bounds.size.width < text_bg.bounds.size.width);
        })
        .unwrap();
    }
    #[gpui_kit::test]
    fn narrow_toolbar_scroll_reaches_trailing_commands(cx: &mut TestAppContext) {
        let (handle, editor) = open(cx, "alpha");
        cx.simulate_window_resize(handle, size(px(480.), px(600.)));
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let viewport = window.find("document-toolbar-scroll").bounds();
            assert!(window.try_find("insert-content").is_none());
            let before = window.find("find-text").bounds();
            assert!(before.right() > viewport.right());
            window.scroll(
                "document-toolbar-scroll",
                ScrollDelta::Pixels(point(px(-2000.), px(0.))),
                cx,
            );
            let after = window.find("find-text").bounds();
            assert!(after.left() >= viewport.left() && after.right() <= viewport.right());
            assert!(after.left() < before.left());
            window.click("find-text", cx);
            assert!(editor.read(cx).is_search_visible());
            assert_eq!(window.find("find-query").focused(), Some(true));
            window.press("escape", cx);
            assert!(!editor.read(cx).is_search_visible());
            assert_eq!(window.find("document-content").focused(), Some(true));
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn toolbar_arrow_navigation_preserves_editor_menu_context(cx: &mut TestAppContext) {
        let (handle, editor) = open(cx, "alpha");
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(window.find("document-toolbar").role(), Some(Role::Toolbar));
            for _ in 0..40 {
                if window.find("font-family").focused() == Some(true) {
                    break;
                }
                window.focus_next(cx);
                window.render_frame(cx);
            }
            assert_eq!(window.find("font-family").focused(), Some(true));
            window.press("right", cx);
            assert_eq!(window.find("block-style").focused(), Some(true));
            window.press("right", cx);
            assert_eq!(window.find("font-size").focused(), Some(true));
            window.press("left", cx);
            assert_eq!(window.find("block-style").focused(), Some(true));
            window.press("enter", cx);
            window.press("escape", cx);
            assert_eq!(window.find("document-content").focused(), Some(true));
            assert_eq!(editor.read(cx).source(), "alpha");
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn pixel_font_size_matches_body_size_and_follows_zoom(cx: &mut TestAppContext) {
        let (handle, editor) = open(cx, "alpha");
        let text_width = |cx: &App| {
            let view = editor.read(cx);
            let geometry = view.geometry.borrow();
            let leaf = &geometry.leaves[&view.keys[0]];
            leaf.position_for_index(5).x - leaf.position_for_index(0).x
        };
        let before = cx
            .update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                let before = text_width(cx);
                window.click("document-content", cx);
                window.press(primary("cmd-a"), cx);
                assert_eq!(editor.read(cx).state.range(), 0..5);
                window.click("font-size", cx);
                let item = window.within("popup-menu").find_by_label("16");
                window
                    .within("popup-menu")
                    .click(item.path().last().unwrap().clone(), cx);
                before
            })
            .unwrap();
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(window.find("document-content").focused(), Some(true));
            assert!(editor.read(cx).source().contains("font-size:16px"));
            assert!((text_width(cx) - before).abs() < px(0.1));

            let mut preferences = anynote_core::workspace::Preferences::default();
            preferences.body_font_size = 22.;
            editor.update(cx, |view, cx| view.apply_preferences(&preferences, cx));
            window.render_frame(cx);
            assert!((text_width(cx) - before).abs() < px(0.1));

            gpui_kit::component::Theme::update(cx, |theme| theme.font_size = px(20.));
            window.render_frame(cx);
            assert!((text_width(cx) - before * 1.25).abs() < px(0.1));
            assert!(editor.read(cx).source().contains("font-size:16px"));
            window.remove_window();
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn toolbar_styles_reflow_geometry_and_replace_through_controls(cx: &mut TestAppContext) {
        let (handle, editor) = open(cx, "alpha alpha");
        cx.simulate_window_resize(handle, size(px(1440.), px(600.)));
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let before = {
                let view = editor.read(cx);
                let geometry = view.geometry.borrow();
                let leaf = &geometry.leaves[&view.keys[0]];
                leaf.position_for_index(5).x - leaf.position_for_index(0).x
            };
            editor.update(cx, |view, cx| {
                let result = view.state.select(0, 5);
                view.changed(result, window, cx);
            });
            window.render_frame(cx);
            window.click("underline", cx);
            editor.update(cx, |view, cx| {
                view.run(&RunCommand::new("style:font-size:24px"), window, cx);
                view.run(
                    &RunCommand::new("style:font-family:JetBrains Mono"),
                    window,
                    cx,
                );
            });
            window.render_frame(cx);
            {
                let view = editor.read(cx);
                assert!(view.error.is_none(), "{:?}", view.error);
                assert_eq!(view.state.range(), 0..5);
                let geometry = view.geometry.borrow();
                let leaf = &geometry.leaves[&view.keys[0]];
                assert!(leaf.position_for_index(5).x - leaf.position_for_index(0).x > before * 1.5);
                assert_eq!(view.hit(leaf.position_for_index(3), window), Some(3));
                assert!(
                    leaf.caret_bounds_at(3, px(1.)).size.height
                        > leaf.caret_bounds_at(8, px(1.)).size.height
                );
            }
            let left = editor.read(cx).geometry.borrow().leaves[&editor.read(cx).keys[0]]
                .position_for_index(0)
                .x;
            editor.update(cx, |view, cx| {
                view.run(&RunCommand::new("style:text-align:center"), window, cx)
            });
            window.render_frame(cx);
            {
                let view = editor.read(cx);
                let geometry = view.geometry.borrow();
                let leaf = &geometry.leaves[&view.keys[0]];
                assert!(leaf.position_for_index(0).x > left);
                assert_eq!(view.hit(leaf.position_for_index(3), window), Some(3));
            }
            window.click("find-text", cx);
            editor.update(cx, |view, cx| {
                assert_eq!(view.search.read(cx).value().as_str(), "alpha");
                view.replacement
                    .update(cx, |state, cx| state.set_value("Beta", window, cx));
            });
            window.render_frame(cx);
            window.click("replace-all", cx);
            assert_eq!(editor.read(cx).text(), "Beta Beta");
            window.click("close-find", cx);
            window.press(primary("cmd-z"), cx);
            assert_eq!(editor.read(cx).text(), "alpha alpha");
            assert!(editor.read(cx).source().contains("font-size:24px"));
            window.remove_window();
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn appearance_reflows_content_without_editing_the_document(cx: &mut TestAppContext) {
        let source = "# 标题\n\n正文 hello 🦀";
        let (handle, editor) = open(cx, source);
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let revision = editor.read(cx).view_revision;
            let mut preferences = anynote_core::workspace::Preferences::default();
            preferences.body_font_size = 22.;
            preferences.wide_body = true;
            editor.update(cx, |editor, cx| editor.apply_preferences(&preferences, cx));
            window.render_frame(cx);
            let view = editor.read(cx);
            assert!(view.view_revision > revision);
            assert_eq!(view.body_width(), rems(64.));
            assert_eq!(view.source(), source);
            assert_eq!(view.undo_steps(), 0);
            assert!(!view.geometry.borrow().leaves.is_empty());
            assert!(view.caret_bounds(window).is_some());
            window.remove_window();
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn pending_task_stays_inside_the_card_until_committed_or_exited(cx: &mut TestAppContext) {
        use gpui_kit::test::TestQueryExt;
        let source = "- [ ] 111111\n- [ ] 222";
        let (handle, editor) = open(cx, source);
        cx.update_window(handle, |_, window, cx| {
            editor.update(cx, |view, cx| {
                let end = view.state.projection.text.len();
                let result = view.state.select(end, end);
                view.changed(result, window, cx);
                view.focus.focus(window, cx);
            });
            window.press("enter", cx);
            window.render_frame(cx);
            let keys = editor.read(cx).keys.clone();
            let previous = window.try_find(("task-card", keys[1])).unwrap().bounds();
            let pending = window.try_find(("task-card", keys[2])).unwrap().bounds();
            assert_eq!(previous.left(), pending.left());
            assert_eq!(previous.right(), pending.right());
            assert!((previous.bottom() - pending.top()).abs() < px(0.01));
            assert!(window.try_find(("task-progress", keys[2])).is_none());
            assert!(window.try_find_by_label("已完成 0 / 2").is_some());
            assert_eq!(editor.read(cx).source(), source);

            window.input("3", cx);
            window.render_frame(cx);
            assert!(window.try_find_by_label("已完成 0 / 3").is_some());
            window.press(primary("cmd-z"), cx);
            window.render_frame(cx);
            assert_eq!(editor.read(cx).source(), source);

            window.press("enter", cx);
            window.press("enter", cx);
            window.render_frame(cx);
            let key = *editor.read(cx).keys.last().unwrap();
            assert!(window.try_find(("pending-task", key)).is_none());
            assert!(window.try_find(("task-card", key)).is_none());
            assert!(window.try_find_by_label("已完成 0 / 2").is_some());
            window.remove_window();
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn task_card_completion_tracks_checkbox_and_undo(cx: &mut TestAppContext) {
        use gpui_kit::test::TestQueryExt;
        let (handle, editor) = open(cx, "- [x] 第一项\n- [ ] 第二项\n- [ ] 第三项");
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find_by_label("已完成 1 / 3").is_some());
            let key = {
                let view = editor.read(cx);
                let ix = view
                    .state
                    .projection
                    .leaves
                    .iter()
                    .position(|leaf| leaf.task.as_ref().is_some_and(|(_, checked)| !checked))
                    .unwrap();
                view.keys[ix]
            };
            window.click(("task", key), cx);
            window.render_frame(cx);
            assert!(
                window.try_find_by_label("已完成 2 / 3").is_some(),
                "{}",
                editor.read(cx).source()
            );
            editor.update(cx, |view, cx| view.focus.focus(window, cx));
            window.press(primary("cmd-z"), cx);
            window.render_frame(cx);
            assert!(window.try_find_by_label("已完成 1 / 3").is_some());
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn task_card_selection_delete_cancel_and_text_editing(cx: &mut TestAppContext) {
        for delete_key in ["backspace", "delete"] {
            let source = "before\n\n- [ ] 第一项\n- [x] 第二项\n\nafter";
            let (handle, editor) = open(cx, source);
            cx.update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                let key = editor.read(cx).keys[1];
                let second = editor.read(cx).keys[2];
                click_block_handle(window, ("select-tasks", key), cx);
                assert_eq!(window.find(("task-card", key)).selected(), Some(true));
                assert_eq!(window.find(("task-card", second)).selected(), Some(true));
                assert!(editor.read(cx).focus.is_focused(window));
                window.press(delete_key, cx);
                assert!(
                    editor
                        .read(cx)
                        .state
                        .projection
                        .leaves
                        .iter()
                        .all(|leaf| leaf.task.is_none())
                );
                assert!(editor.read(cx).source().starts_with("before"));
                assert!(editor.read(cx).source().ends_with("after"));
                assert_eq!(editor.read(cx).undo_steps(), 1);
                window.press(primary("cmd-z"), cx);
                assert_eq!(editor.read(cx).source(), source);

                let key = editor.read(cx).keys[1];
                click_block_handle(window, ("select-tasks", key), cx);
                window.press("escape", cx);
                assert_eq!(window.find(("task-card", key)).selected(), Some(false));
                window.press("escape", cx);
                assert!(editor.read(cx).state.selected_tasks.is_some());
                window.click(("leaf", key), cx);
                assert!(editor.read(cx).state.selected_tasks.is_none());
                window.input("x", cx);
                assert!(
                    editor
                        .read(cx)
                        .state
                        .projection
                        .leaves
                        .iter()
                        .any(|leaf| leaf.task.is_some() && leaf.text.contains('x'))
                );
                assert!(editor.read(cx).error.is_none());
                window.remove_window();
            })
            .unwrap();
        }
    }
    #[gpui_kit::test]
    fn caret_is_centered_in_the_rendered_text_line(cx: &mut TestAppContext) {
        let (handle, editor) = open(cx, "哈哈哈\n\n# 标题\n\nEnglish");
        cx.update_window(handle, |_, window, cx| {
            for rem in [14., 18., 24.] {
                window.set_rem_size(px(rem));
                for ix in 0..3 {
                    editor.update(cx, |view, cx| {
                        let at = view.state.projection.leaves[ix].logical.end;
                        let result = view.state.select(at, at);
                        view.changed(result, window, cx);
                    });
                    window.render_frame(cx);
                    let view = editor.read(cx);
                    let frame = view.geometry.borrow();
                    let line = &frame.leaves[&view.keys[ix]];
                    let caret = view.caret_bounds(window).unwrap();
                    assert!((caret.center().y - line.bounds().center().y).abs() < px(0.01));
                    assert_eq!(view.hit(caret.center(), window), Some(view.state.head));
                }
            }
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn chinese_italic_toolbar_and_shortcut_share_history(cx: &mut TestAppContext) {
        let (handle, editor) = open(cx, "哈哈哈");
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.press(primary("cmd-a"), cx);
            window.click("italic", cx);
            assert_eq!(editor.read(cx).text(), "哈哈哈");
            assert!(
                editor.read(cx).state.projection.leaves[0].runs[0]
                    .marks()
                    .has(anynote_editor::inline::Mark::Emphasis)
            );
            window.press(
                if cfg!(target_os = "macos") {
                    "cmd-i"
                } else {
                    "ctrl-i"
                },
                cx,
            );
            assert_eq!(editor.read(cx).text(), "哈哈哈");
            assert!(
                !editor.read(cx).state.projection.leaves[0].runs[0]
                    .marks()
                    .has(anynote_editor::inline::Mark::Emphasis)
            );
            window.press(primary("cmd-z"), cx);
            assert_eq!(editor.read(cx).text(), "哈哈哈");
            assert!(
                editor.read(cx).state.projection.leaves[0].runs[0]
                    .marks()
                    .has(anynote_editor::inline::Mark::Emphasis)
            );
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn formatting_icons_share_commands_and_history(cx: &mut TestAppContext) {
        let (handle, editor) = open(cx, "alpha");
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(window.find("undo").disabled(), Some(true));
            assert_eq!(window.find("redo").disabled(), Some(true));
            assert_eq!(window.find("inlineCode").label(), Some("行内代码"));
            editor.update(cx, |view, cx| {
                let result = view.state.select(0, 5);
                view.changed(result, window, cx);
            });
            window.render_frame(cx);
            window.click("inlineCode", cx);
            assert_eq!(editor.read(cx).source(), "`alpha`");
            window.render_frame(cx);
            window.click("undo", cx);
            assert_eq!(editor.read(cx).source(), "alpha");
            assert!(
                !editor
                    .read(cx)
                    .state
                    .marks
                    .has(anynote_editor::inline::Mark::Code)
            );
            window.click("redo", cx);
            assert_eq!(editor.read(cx).source(), "`alpha`");
            assert!(
                editor
                    .read(cx)
                    .state
                    .marks
                    .has(anynote_editor::inline::Mark::Code)
            );
            window.click("undo", cx);
            editor.update(cx, |view, cx| {
                let result = view.state.select(0, 5);
                view.changed(result, window, cx);
            });
            window.render_frame(cx);
            window.click("selection-strike", cx);
            assert_eq!(editor.read(cx).text().trim(), "alpha");
            assert!(
                editor.read(cx).state.projection.leaves[0]
                    .runs
                    .iter()
                    .all(|run| run.marks().has(anynote_editor::inline::Mark::Strike))
            );
            window.click("undo", cx);
            editor.update(cx, |view, cx| {
                let result = view.state.select(0, 5);
                view.changed(result, window, cx);
            });
            window.render_frame(cx);
            window.click("selection-inlineCode", cx);
            assert_eq!(editor.read(cx).source(), "`alpha`");
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn list_toolbar_formats_and_undoes_without_leaving_the_document(cx: &mut TestAppContext) {
        let (handle, editor) = open(cx, "alpha");
        cx.update_window(handle, |_, window, cx| {
            for (id, prefix) in [("bullet", "- "), ("ordered", "1. "), ("task", "- [ ] ")] {
                window.render_frame(cx);
                window.click(id, cx);
                window.render_frame(cx);
                assert!(editor.read(cx).source().starts_with(prefix));
                assert_eq!(editor.read(cx).text().trim(), "alpha");
                assert_eq!(window.find("document-content").focused(), Some(true));
                window.press(primary("cmd-z"), cx);
                assert_eq!(editor.read(cx).source(), "alpha");
            }
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn list_icons_reuse_tab_indentation_and_undo(cx: &mut TestAppContext) {
        let original = "- first\n- second";
        let (handle, editor) = open(cx, original);
        cx.update_window(handle, |_, window, cx| {
            editor.update(cx, |view, cx| {
                let at = view.text().find("first").unwrap();
                let result = view.state.select(at, at);
                view.changed(result, window, cx);
            });
            window.render_frame(cx);
            assert_eq!(window.find("indent").disabled(), Some(true));
            editor.update(cx, |view, cx| {
                let at = view.text().find("second").unwrap();
                let result = view.state.select(at, at);
                view.changed(result, window, cx);
            });
            window.render_frame(cx);
            window.click("indent", cx);
            assert_eq!(
                editor
                    .read(cx)
                    .state
                    .projection
                    .leaves
                    .iter()
                    .find(|leaf| leaf.text == "second")
                    .unwrap()
                    .indent,
                2
            );
            window.click("undo", cx);
            assert_eq!(editor.read(cx).source(), original);
            window.click("redo", cx);
            editor.update(cx, |view, cx| {
                let at = view.text().find("second").unwrap();
                let result = view.state.select(at, at);
                view.changed(result, window, cx);
            });
            window.render_frame(cx);
            window.click("outdent", cx);
            assert_eq!(
                editor
                    .read(cx)
                    .state
                    .projection
                    .leaves
                    .iter()
                    .find(|leaf| leaf.text == "second")
                    .unwrap()
                    .indent,
                1
            );
            assert!(editor.read(cx).text().ends_with("first\nsecond"));
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn atom_endpoint_preedit_has_native_geometry_and_cancels(cx: &mut TestAppContext) {
        let source = "before\n\n<div>opaque</div>\n\n- alpha\n\nafter";
        let (handle, editor) = open(cx, source);
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            editor.update(cx, |view, cx| {
                let start = view.text().find('\u{fffc}').unwrap();
                let end = view.text().find("alpha").unwrap() + 2;
                let result = view.state.select(end, start);
                view.changed(result, window, cx);
                view.replace_and_mark_text_in_range(None, "中文🦀", None, window, cx);
                assert!(view.is_composing());
            });
            window.render_frame(cx);
            editor.update(cx, |view, cx| {
                let marked = view.marked_text_range(window, cx).unwrap();
                let bounds = view
                    .bounds_for_range(marked.clone(), Bounds::default(), window, cx)
                    .unwrap();
                assert!(bounds.size.height > px(0.));
                assert!(view.caret_bounds(window).is_some());
                assert_eq!(view.source(), source);
                let result = view.state.cancel_composition();
                view.changed(result, window, cx);
            });
            window.render_frame(cx);
            assert_eq!(editor.read(cx).source(), source);
            assert_eq!(editor.read(cx).undo_steps(), 0);
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn range_selection_highlights_structured_blocks_and_preserves_clipboard(
        cx: &mut TestAppContext,
    ) {
        for block in [
            "```rust\nalpha\n```",
            "```\n```",
            "| alpha | beta |\n|---|---|\n| gamma | delta |",
            "| |\n|---|",
            "> alpha\n>\n> beta",
            "- [ ] alpha\n- [x] beta",
        ] {
            for mode in [
                gpui_kit::component::ThemeMode::Light,
                gpui_kit::component::ThemeMode::Dark,
            ] {
                let source = format!("before\n\n{block}\n\nafter");
                let (handle, editor) = open(cx, &source);
                cx.update_window(handle, |_, window, cx| {
                    gpui_kit::component::Theme::change(mode, Some(window), cx);
                    window.render_frame(cx);
                    let block_targets = |cx: &App| {
                        editor
                            .read(cx)
                            .state
                            .projection
                            .rows
                            .iter()
                            .filter_map(|row| {
                                let ix = row.leaves.start;
                                let view = editor.read(cx);
                                let leaf = &view.state.projection.leaves[ix];
                                let name = if matches!(leaf.kind, NodeKind::Code { .. }) {
                                    "code-header"
                                } else if row.table.is_some() {
                                    "table-scroll"
                                } else if leaf.task.is_some() {
                                    "task-card"
                                } else if leaf.quote {
                                    "row"
                                } else {
                                    return None;
                                };
                                Some((name, view.keys[ix]))
                            })
                            .collect::<Vec<_>>()
                    };
                    let targets = block_targets(cx);
                    assert!(!targets.is_empty());
                    let endpoints = |window: &Window, cx: &App| {
                        let view = editor.read(cx);
                        let geometry = view.geometry.borrow();
                        let first = geometry.leaves[&view.keys[0]]
                            .caret_bounds_at(6, px(1.))
                            .center();
                        let last = geometry.leaves[view.keys.last().unwrap()]
                            .caret_bounds_at(0, px(1.))
                            .center();
                        assert!(view.geometry_valid(window));
                        (first, last)
                    };
                    let (first, last) = endpoints(window, cx);
                    window.drag(first, last, cx);
                    for target in &targets {
                        assert_eq!(window.find(*target).selected(), Some(true), "{block}");
                        let bounds = window.find(*target).bounds().scale(window.scale_factor());
                        assert!(
                            window.painted_quads().iter().any(|quad| {
                                quad.background == Background::from(cx.theme().selection)
                                    && quad.bounds.intersects(&bounds)
                                    && quad.bounds.size.width > bounds.size.width / 2.
                            }),
                            "missing block selection background: {target:?}"
                        );
                    }
                    window.press(primary("cmd-c"), cx);
                    let clipboard = cx.read_from_clipboard().unwrap();
                    let metadata: serde_json::Value =
                        serde_json::from_str(clipboard.metadata().unwrap()).unwrap();
                    let copied =
                        DocumentSession::new(metadata["anynote.markdown"].as_str().unwrap().into());
                    let expected = DocumentSession::new(block.into());
                    assert_eq!(
                        copied.projection.text.trim(),
                        expected.projection.text.trim()
                    );
                    window.press("backspace", cx);
                    assert_eq!(editor.read(cx).text(), "beforeafter");
                    window.press(primary("cmd-z"), cx);
                    assert_eq!(editor.read(cx).source(), source);
                    let targets = block_targets(cx);
                    window.press("left", cx);
                    for target in &targets {
                        assert_eq!(window.find(*target).selected(), Some(false));
                    }
                    window.press(primary("cmd-a"), cx);
                    for target in &targets {
                        assert_eq!(window.find(*target).selected(), Some(true));
                    }
                    window.press("left", cx);
                    for _ in 0..6 {
                        window.press("right", cx);
                    }
                    let end = editor.read(cx).text().rfind("after").unwrap();
                    let steps = editor.read(cx).text()[6..end].chars().count();
                    for _ in 0..steps {
                        window.press("shift-right", cx);
                    }
                    for target in &targets {
                        assert_eq!(window.find(*target).selected(), Some(true));
                    }
                    if block.contains("alpha") {
                        window.press("left", cx);
                        window.press("shift-right", cx);
                        window.press("shift-right", cx);
                        for target in &targets {
                            assert_eq!(window.find(*target).selected(), Some(false));
                        }
                    }
                    let (first, last) = endpoints(window, cx);
                    window.drag(last, first, cx);
                    for target in &targets {
                        assert_eq!(window.find(*target).selected(), Some(true));
                    }
                    assert!(editor.read(cx).error.is_none());
                })
                .unwrap();
            }
        }
    }

    #[gpui_kit::test]
    fn backspace_from_blank_below_blocks_uses_keyboard_and_can_undo(cx: &mut TestAppContext) {
        for block in [
            "```rust\nalpha\n```",
            "| alpha |\n|---|",
            "> alpha",
            "- [ ] alpha\n- [x] beta",
        ] {
            let (handle, editor) = open(cx, &format!("{block}\n\n"));
            cx.update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                if block.starts_with("- [") {
                    let key = *editor.read(cx).keys.last().unwrap();
                    window.click(("leaf", key), cx);
                    window.press("end", cx);
                    window.press("enter", cx);
                    window.press("enter", cx);
                } else {
                    let key = *editor.read(cx).keys.last().unwrap();
                    window.click(("leaf", key), cx);
                }
                let source = editor.read(cx).source().to_owned();
                assert!(
                    editor.read(cx).state.projection.leaves[editor
                        .read(cx)
                        .state
                        .projection
                        .at(editor.read(cx).state.head)
                        .0]
                        .text
                        .is_empty()
                );
                window.press("backspace", cx);
                assert_eq!(editor.read(cx).text().trim(), "");
                window.press(primary("cmd-z"), cx);
                assert_eq!(editor.read(cx).source(), source);
                assert!(editor.read(cx).error.is_none());
            })
            .unwrap();
        }
    }

    #[gpui_kit::test]
    fn code_block_selection_delete_cancel_and_text_editing(cx: &mut TestAppContext) {
        for code in ["```rust\nhello\n```", "```\n```"] {
            for delete_key in ["backspace", "delete"] {
                let source = format!("before\n\n{code}\n\nafter");
                let (handle, editor) = open(cx, &source);
                cx.update_window(handle, |_, window, cx| {
                    window.render_frame(cx);
                    let key = editor.read(cx).keys[1];
                    click_block_handle(window, ("select-code", key), cx);
                    assert_eq!(window.find(("code-header", key)).selected(), Some(true));
                    assert!(editor.read(cx).focus.is_focused(window));
                    window.press(delete_key, cx);
                    assert!(
                        editor
                            .read(cx)
                            .state
                            .projection
                            .leaves
                            .iter()
                            .all(|leaf| !matches!(leaf.kind, NodeKind::Code { .. }))
                    );
                    assert!(editor.read(cx).source().starts_with("before"));
                    assert!(editor.read(cx).source().ends_with("after"));
                    assert_eq!(editor.read(cx).undo_steps(), 1);
                    window.press(primary("cmd-z"), cx);
                    assert_eq!(editor.read(cx).source(), source);

                    let key = editor.read(cx).keys[1];
                    click_block_handle(window, ("select-code", key), cx);
                    window.press("escape", cx);
                    assert_eq!(window.find(("code-header", key)).selected(), Some(false));
                    window.press("escape", cx);
                    assert!(editor.read(cx).state.selected_code.is_some());
                    window.click(("leaf", key), cx);
                    assert!(editor.read(cx).state.selected_code.is_none());
                    window.input("x", cx);
                    assert!(
                        editor
                            .read(cx)
                            .state
                            .projection
                            .leaves
                            .iter()
                            .any(|leaf| matches!(leaf.kind, NodeKind::Code { .. })
                                && leaf.text.contains('x'))
                    );
                    assert!(editor.read(cx).error.is_none());
                })
                .unwrap();
            }
        }
    }

    #[gpui_kit::test]
    fn copy_code_uses_current_block_without_changing_history(cx: &mut TestAppContext) {
        let source = "```rust\nfirst\n```\n\n```\nsecond\n```";
        let (window, editor) = open(cx, source);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let key = editor.read(cx).keys[1];
            window.click(("copy-code", key), cx);
            assert_eq!(cx.read_from_clipboard().unwrap().text().unwrap(), "second");
            assert_eq!(editor.read(cx).source(), source);
            assert_eq!(editor.read(cx).undo_steps(), 0);
            editor.update(cx, |view, cx| {
                let range = view.state.projection.leaves[1].logical.clone();
                view.state.select(range.start, range.end).unwrap();
                let result = view.state.replace("更新🦀");
                view.changed(result, window, cx);
            });
            window.render_frame(cx);
            let key = editor.read(cx).keys[1];
            let selection = editor.read(cx).selection();
            window.click(("copy-code", key), cx);
            assert_eq!(cx.read_from_clipboard().unwrap().text().unwrap(), "更新🦀");
            assert_eq!(editor.read(cx).undo_steps(), 1);
            assert_eq!(editor.read(cx).selection(), selection);
            assert!(editor.read(cx).focus.is_focused(window));
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn code_scroll_keeps_document_fixed_and_reveals_keyboard_caret(cx: &mut TestAppContext) {
        let code = (0..60).map(|ix| format!("line {ix}\n")).collect::<String>();
        let source = format!("```rust\n{code}```\n\nlast");
        let (window, editor) = open(cx, &source);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let key = editor.read(cx).keys[0];
            let top = editor.read(cx).layout.logical_scroll_top();
            window.scroll(
                ("code-scroll", key),
                ScrollDelta::Pixels(point(px(0.), px(-180.))),
                cx,
            );
            assert_eq!(editor.read(cx).layout.logical_scroll_top(), top);
            assert!(editor.read(cx).code_scroll[&key].offset().y < px(-100.));
            editor.update(cx, |view, cx| {
                let end = view.state.projection.leaves[0].logical.end;
                let result = view.state.select(end, end);
                view.changed(result, window, cx);
            });
            window.render_frame(cx);
            window.simulate_next_frame(cx);
            window.render_frame(cx);
            let view = editor.read(cx);
            let caret = view.caret_bounds(window).unwrap();
            assert!(view.code_scroll[&key].bounds().contains(&caret.center()));
            assert_eq!(view.layout.logical_scroll_top(), top);
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn table_selection_delete_cancel_and_cell_editing(cx: &mut TestAppContext) {
        for (key, mode) in [
            ("backspace", gpui_kit::component::ThemeMode::Light),
            ("delete", gpui_kit::component::ThemeMode::Dark),
        ] {
            let source = "before\n\n| a | b |\n|---|---|\n| c | d |\n\nafter";
            let (handle, editor) = open(cx, source);
            cx.update_window(handle, |_, window, cx| {
                gpui_kit::component::Theme::change(mode, Some(window), cx);
                window.render_frame(cx);
                let first = editor
                    .read(cx)
                    .state
                    .projection
                    .leaves
                    .iter()
                    .position(|leaf| leaf.kind == NodeKind::Cell)
                    .unwrap();
                let key_id = editor.read(cx).keys[first];
                click_block_handle(window, ("select-table", key_id), cx);
                assert_eq!(window.find(("table-scroll", key_id)).selected(), Some(true));
                let bounds = window
                    .find(("table-scroll", key_id))
                    .bounds()
                    .scale(window.scale_factor());
                assert!(window.painted_quads().iter().any(|quad| {
                    quad.background == Background::from(cx.theme().selection)
                        && quad.bounds == bounds
                }));
                assert!(editor.read(cx).focus.is_focused(window));
                window.press(key, cx);
                assert!(
                    editor
                        .read(cx)
                        .state
                        .projection
                        .rows
                        .iter()
                        .all(|row| row.table.is_none())
                );
                assert!(editor.read(cx).source().starts_with("before"));
                assert!(editor.read(cx).source().ends_with("after"));
                assert_eq!(editor.read(cx).undo_steps(), 1);
                window.press(primary("cmd-z"), cx);
                assert_eq!(editor.read(cx).source(), source);

                let key_id = editor.read(cx).keys[first];
                click_block_handle(window, ("select-table", key_id), cx);
                window.press("escape", cx);
                assert!(editor.read(cx).state.selected_table.is_none());
                window.press("escape", cx);
                assert!(editor.read(cx).state.selected_table.is_some());
                window.click(("leaf", key_id), cx);
                assert!(editor.read(cx).state.selected_table.is_none());
                window.press("end", cx);
                window.press("backspace", cx);
                assert!(
                    editor
                        .read(cx)
                        .state
                        .projection
                        .rows
                        .iter()
                        .any(|row| row.table.is_some())
                );
                assert!(editor.read(cx).error.is_none());
            })
            .unwrap();
        }
    }

    #[gpui_kit::test]
    fn table_horizontal_scroll_is_shared_and_does_not_move_document(cx: &mut TestAppContext) {
        for delta in [
            ScrollDelta::Lines(point(0., -9.)),
            ScrollDelta::Pixels(point(px(0.), px(-240.))),
            ScrollDelta::Pixels(point(px(-240.), px(0.))),
        ] {
            let tail = "\n\nparagraph".repeat(50);
            let source = format!(
                "| a | b | c | d | e | f |\n|---|---|---|---|---|---|\n| g | h | i | j | k | l |{tail}"
            );
            let (window, editor) = open(cx, &source);
            cx.update_window(window, |_, window, cx| {
                window.render_frame(cx);
                let keys = editor.read(cx).keys.clone();
                let top = editor.read(cx).layout.logical_scroll_top();
                let before = editor.read(cx).geometry.borrow().leaves[&keys[0]]
                    .bounds()
                    .left();
                window.dispatch_event(
                    gpui_kit::PlatformInput::Scroll(gpui_kit::ScrollEvent {
                        position: window.find(("table-scroll", keys[0])).bounds().center(),
                        delta,
                        modifiers: gpui_kit::Modifiers {
                            shift: true,
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
                    cx,
                );
                window.render_frame(cx);
                let view = editor.read(cx);
                assert_eq!(view.layout.logical_scroll_top(), top);
                assert!(view.table_scroll.values().next().unwrap().offset().x < px(-100.));
                let geometry = view.geometry.borrow();
                let header = geometry.leaves[&keys[0]].bounds().left();
                let body = geometry.leaves[&keys[6]].bounds().left();
                assert!(header < before - px(100.));
                assert!((header - body).abs() < px(1.));
            })
            .unwrap();
        }
    }

    #[gpui_kit::test]
    fn table_wheel_without_shift_scrolls_document_only(cx: &mut TestAppContext) {
        for delta in [
            ScrollDelta::Lines(point(0., -3.)),
            ScrollDelta::Pixels(point(px(0.), px(-60.))),
            ScrollDelta::Pixels(point(px(-3.), px(-60.))),
        ] {
            let tail = "\n\nparagraph".repeat(50);
            let source = format!(
                "| a | b | c | d | e | f |\n|---|---|---|---|---|---|\n| g | h | i | j | k | l |{tail}"
            );
            let (handle, editor) = open(cx, &source);
            cx.update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                let key = editor.read(cx).keys[0];
                let top = editor.read(cx).layout.logical_scroll_top();
                window.scroll(("table-scroll", key), delta, cx);
                let view = editor.read(cx);
                assert_eq!(
                    view.table_scroll.values().next().unwrap().offset().x,
                    px(0.)
                );
                assert_ne!(view.layout.logical_scroll_top(), top);
            })
            .unwrap();
        }
    }

    #[gpui_kit::test]
    fn stationary_edge_drag_scrolls_across_frames_and_stops_outside_on_release(
        cx: &mut TestAppContext,
    ) {
        let source = (0..100)
            .map(|ix| format!("paragraph {ix}\n\n"))
            .collect::<String>();
        let (window, editor) = open(cx, &source);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let bounds = editor.read(cx).geometry.borrow().bounds;
            let start = editor.read(cx).geometry.borrow().leaves[&editor.read(cx).keys[0]]
                .bounds()
                .center();
            window.dispatch_event(
                MouseMoveEvent {
                    position: start,
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
            window.render_frame(cx);
            window.dispatch_event(
                MouseDownEvent {
                    position: start,
                    button: MouseButton::Left,
                    click_count: 1,
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
            assert!(editor.read(cx).dragging_selection);
            window.render_frame(cx);
            let edge = point(start.x, bounds.bottom() + px(5.));
            window.dispatch_event(
                MouseMoveEvent {
                    position: edge,
                    pressed_button: Some(MouseButton::Left),
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
            window.render_frame(cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, window, cx| {
            // Drive separate frames without moving the pointer again.
            for _ in 0..8 {
                window.render_frame(cx);
                window.simulate_next_frame(cx);
            }
            let view = editor.read(cx);
            assert_ne!(view.layout.logical_scroll_top(), ListOffset::default());
            assert!(view.selection().end > 20);
            let edge = view.drag_position.unwrap();
            window.dispatch_event(
                MouseUpEvent {
                    position: edge,
                    button: MouseButton::Left,
                    click_count: 1,
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
            assert!(!editor.read(cx).dragging_selection);
            assert!(editor.read(cx).drag_position.is_none());
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn aligned_pricing_table_clipboard_renders_and_roundtrips(cx: &mut TestAppContext) {
        let source = include_str!("../../../../tests/fixtures/markdown/pricing-table.md");
        let (handle, editor) = open(cx, "before");
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.press(primary("cmd-a"), cx);
            cx.write_to_clipboard(ClipboardItem::new_string(source.into()));
            window.press(primary("cmd-v"), cx);
            let view = editor.read(cx);
            assert!(view.error.is_none(), "{:?}", view.error);
            assert_eq!(view.undo_steps(), 1);
            assert!(!view.text().contains('\u{fffc}'));
            let rows = view
                .state
                .projection
                .rows
                .iter()
                .filter(|row| row.table.is_some());
            assert_eq!(rows.count(), 5);
            for value in ["$67,400", "$6,740", "$84,250", "$337,000"] {
                assert!(view.text().contains(value));
            }
            let saved = view.source().to_owned();
            assert!(saved.contains("| --- | ---: | ---: |"));
            let reopened = DocumentSession::new(saved.clone());
            assert_eq!(reopened.projection.text, view.text());
            window.press(primary("cmd-a"), cx);
            window.press(primary("cmd-c"), cx);
            window.press(primary("cmd-v"), cx);
            assert_eq!(editor.read(cx).source(), saved);
            window.press(primary("cmd-z"), cx);
            assert_eq!(editor.read(cx).source(), "before");
            window.press(primary("cmd-shift-z"), cx);
            assert_eq!(editor.read(cx).source(), saved);
            window.press(
                if cfg!(target_os = "macos") {
                    "cmd-home"
                } else {
                    "ctrl-home"
                },
                cx,
            );
        })
        .unwrap();
        for width in [1200., 480.] {
            cx.simulate_window_resize(handle, size(px(width), px(1600.)));
            cx.update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                let view = editor.read(cx);
                let frame = view.geometry.borrow();
                let mut cells = 0;
                let table_rows = view
                    .state
                    .projection
                    .rows
                    .iter()
                    .filter(|row| row.table.is_some())
                    .map(|row| {
                        window
                            .find(("table-scroll", view.keys[row.leaves.start]))
                            .bounds()
                    })
                    .collect::<Vec<_>>();
                for rows in table_rows.windows(2) {
                    assert!(
                        (rows[0].bottom() - rows[1].top()).abs() < px(1.),
                        "table rows must be contiguous: {rows:?}"
                    );
                }
                for (ix, leaf) in view.state.projection.leaves.iter().enumerate() {
                    if leaf.kind != NodeKind::Cell {
                        continue;
                    }
                    let geometry = &frame.leaves[&view.keys[ix]];
                    assert!(geometry.bounds().size.height > px(0.));
                    if leaf.text.starts_with('$') {
                        assert_eq!(view.paragraph_style(ix).1, TextAlign::Right);
                        let end = geometry.position_for_index(leaf.text.len());
                        assert!(
                            (end.x - geometry.bounds().right()).abs() < px(1.),
                            "{}: end={end:?}, bounds={:?}",
                            leaf.text,
                            geometry.bounds()
                        );
                        let start = geometry.position_for_index(0);
                        assert!(start.x > geometry.bounds().left());
                        assert_eq!(
                            geometry.index_for_position(point(
                                start.x,
                                start.y + geometry.line_height() / 2.
                            )),
                            0
                        );
                    }
                    cells += 1;
                }
                assert_eq!(cells, 15);
            })
            .unwrap();
        }
    }

    #[gpui_kit::test]
    fn aligned_table_wrapped_cells_keep_carets_on_text(cx: &mut TestAppContext) {
        let source = "| center | right |\n| :---: | ---: |\n| the quick brown fox jumps over the lazy dog | the quick brown fox jumps over the lazy dog |\n| | |";
        let (handle, editor) = open(cx, source);
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let view = editor.read(cx);
            let frame = view.geometry.borrow();
            for (ix, leaf) in view.state.projection.leaves.iter().enumerate() {
                if leaf.kind != NodeKind::Cell {
                    continue;
                }
                let geometry = &frame.leaves[&view.keys[ix]];
                for byte in 0..=leaf.text.len() {
                    let caret = geometry.position_for_index(byte);
                    let hit = geometry
                        .index_for_position(point(caret.x, caret.y + geometry.line_height() / 2.));
                    assert_eq!(
                        geometry.position_for_index(hit),
                        caret,
                        "{}: byte={byte}, hit={hit}",
                        leaf.text
                    );
                }
                if leaf.text.starts_with("the quick") {
                    assert!(geometry.bounds().size.height > geometry.line_height());
                    let start = geometry.position_for_index(0);
                    let end = (0..=leaf.text.len())
                        .map(|byte| geometry.position_for_index(byte))
                        .take_while(|caret| caret.y == start.y)
                        .last()
                        .unwrap();
                    let bounds = geometry.bounds();
                    match leaf.alignment {
                        markdown::mdast::AlignKind::Center => {
                            assert!(((start.x + end.x) / 2. - bounds.center().x).abs() < px(1.))
                        }
                        markdown::mdast::AlignKind::Right => {
                            assert!((end.x - bounds.right()).abs() < px(1.))
                        }
                        _ => unreachable!(),
                    }
                }
            }
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn external_clipboard_paste_parses_markdown_and_undoes_once(cx: &mut TestAppContext) {
        let (handle, editor) = open(cx, "before\n\nafter");
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.press(primary("cmd-a"), cx);
            cx.write_to_clipboard(ClipboardItem::new_string(
                "# 标题\n\n**粗体** and *斜体*\n\n- 列表\n\n> 引用\n\n```rust\nlet value = 1;\n```\n\n| 名称 |\n| --- |\n| 内容 |".into(),
            ));
            window.press(primary("cmd-v"), cx);
            let view = editor.read(cx);
            assert!(view.error.is_none(), "{:?}", view.error);
            assert_eq!(view.undo_steps(), 1);
            assert!(view.text().contains("标题\n粗体 and 斜体"));
            assert!(view.text().contains("列表"));
            assert!(view.text().contains("引用"));
            assert!(view.state.projection.leaves.iter().any(|leaf| leaf.kind == NodeKind::Heading(1)));
            assert!(view.state.projection.leaves.iter().any(|leaf| matches!(leaf.kind, NodeKind::Code { .. })));
            assert!(view.state.projection.leaves.iter().any(|leaf| leaf.kind == NodeKind::Cell));
            assert!(view.state.projection.leaves.iter().flat_map(|leaf| &leaf.runs).any(|run| {
                run.text() == "粗体" && run.marks().has(anynote_editor::inline::Mark::Strong)
            }));
            let saved = view.source().to_owned();
            assert_eq!(DocumentSession::new(saved.clone()).projection.text, view.text());
            window.press(primary("cmd-z"), cx);
            assert_eq!(editor.read(cx).source(), "before\n\nafter");
            window.press(primary("cmd-shift-z"), cx);
            assert_eq!(editor.read(cx).source(), saved);
        }).unwrap();
    }

    #[gpui_kit::test]
    fn copy_paste_keeps_visible_selection_in_place(cx: &mut TestAppContext) {
        let source = (0..80)
            .map(|i| format!("Paragraph {i}: selected content"))
            .collect::<Vec<_>>()
            .join("\n\n");
        let (handle, editor) = open(cx, &source);
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            editor.update(cx, |view, cx| {
                let start = view.text().find("Paragraph 20").unwrap();
                let result = view.state.select(start, start + "Paragraph".len());
                view.changed(result, window, cx);
                view.layout.scroll_to(ListOffset {
                    item_ix: 17,
                    offset_in_item: px(10.),
                });
            });
            window.render_frame(cx);
            let before = editor.read(cx).layout.logical_scroll_top();
            let text = editor.read(cx).text().to_owned();
            assert!(editor.read(cx).caret_bounds(window).is_some());
            window.press(primary("cmd-c"), cx);
            assert_eq!(editor.read(cx).layout.logical_scroll_top(), before);
            window.press(primary("cmd-v"), cx);
            window.render_frame(cx);
            assert_eq!(editor.read(cx).text(), text);
            assert_eq!(editor.read(cx).layout.logical_scroll_top(), before);
            cx.write_to_clipboard(ClipboardItem::new_string("more content ".repeat(1000)));
            window.press(primary("cmd-v"), cx);
            window.simulate_next_frame(cx);
            window.render_frame(cx);
            let view = editor.read(cx);
            let caret = view.caret_bounds(window).unwrap();
            assert!(view.geometry.borrow().bounds.contains(&caret.center()));
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn copy_paste_in_tall_paragraph_preserves_scroll_offset(cx: &mut TestAppContext) {
        let (handle, editor) = open(cx, &"selected content ".repeat(500));
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            editor.update(cx, |view, cx| {
                let result = view.state.select(3000, 3008);
                view.changed(result, window, cx);
            });
            window.render_frame(cx);
            editor.update(cx, |view, _| {
                let caret = view.caret_bounds(window).unwrap();
                let top = view.geometry.borrow().bounds.top();
                view.layout.scroll_to(ListOffset {
                    item_ix: 0,
                    offset_in_item: caret.top() - top - px(100.),
                });
            });
            window.render_frame(cx);
            let before = editor.read(cx).layout.logical_scroll_top();
            assert!(before.offset_in_item > px(100.));
            let text = editor.read(cx).text().to_owned();
            window.press(primary("cmd-c"), cx);
            window.press(primary("cmd-v"), cx);
            window.render_frame(cx);
            assert_eq!(editor.read(cx).text(), text);
            assert_eq!(editor.read(cx).layout.logical_scroll_top(), before);
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn clipboard_paste_preserves_rich_metadata(cx: &mut TestAppContext) {
        let (handle, editor) = open(cx, "");
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            cx.write_to_clipboard(ClipboardItem::new_string_with_json_metadata(
                "literal".into(),
                serde_json::json!({"anynote.markdown": "**literal**"}),
            ));
            window.press(primary("cmd-v"), cx);
            assert_eq!(editor.read(cx).text(), "literal");
            assert!(
                editor.read(cx).state.projection.leaves[0].runs[0]
                    .marks()
                    .has(anynote_editor::inline::Mark::Strong)
            );
            window.press(primary("cmd-z"), cx);
            cx.write_to_clipboard(ClipboardItem::new_string("**external**".into()));
            window.press(primary("cmd-v"), cx);
            assert_eq!(editor.read(cx).text(), "external");
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn clipboard_paste_in_code_preserves_literals(cx: &mut TestAppContext) {
        let (handle, editor) = open(cx, "```markdown\nold\n```");
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.press(primary("cmd-a"), cx);
            cx.write_to_clipboard(ClipboardItem::new_string("# literal\n**text**".into()));
            window.press(primary("cmd-v"), cx);
            assert_eq!(editor.read(cx).text(), "# literal\n**text**");
            assert!(matches!(
                editor.read(cx).state.projection.leaves[0].kind,
                NodeKind::Code { .. }
            ));
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn native_input_rich_geometry_clipboard_unicode_and_undo(cx: &mut TestAppContext) {
        let (window, editor) = open(cx, "");
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.input("中文 e\u{301} 🦀", cx);
            assert_eq!(editor.read(cx).text(), "中文 e\u{301} 🦀");
            window.press("backspace", cx);
            assert_eq!(editor.read(cx).text(), "中文 e\u{301} ");
            window.press(primary("cmd-a"), cx);
            window.press(primary("cmd-c"), cx);
            assert_eq!(
                cx.read_from_clipboard().unwrap().text().unwrap(),
                "中文 e\u{301} "
            );
            window.input("替换", cx);
            assert_eq!(editor.read(cx).text(), "替换");
            window.press(primary("cmd-z"), cx);
            assert_eq!(editor.read(cx).text(), "中文 e\u{301} ");
            window.render_frame(cx);
            editor.update(cx, |view, cx| {
                let caret = view.caret_bounds(window).unwrap();
                assert!(caret.size.height > px(0.));
                let hit = view
                    .hit(caret.origin + point(px(0.), caret.size.height / 2.), window)
                    .unwrap();
                assert_eq!(hit, view.state.head);
                let range = view.selected_text_range(false, window, cx).unwrap().range;
                assert_eq!(range.end, view.text().encode_utf16().count());
            });
        })
        .unwrap();
    }
    #[gpui_kit::test]
    fn editor_host_lists_tables_atoms_and_native_composition(cx: &mut TestAppContext) {
        let (window, editor) = open(
            cx,
            "# 标题\n\n- item\n  - nested\n\n| a | b |\n|---|---|\n| c | d |\n\n:::anynote{type=\"future\"}\n{}\n:::",
        );
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            editor.update(cx, |view, cx| {
                assert!(view.geometry.borrow().leaves.len() >= 7);
                let at = view.text().find("nested").unwrap();
                view.state.select(at, at).unwrap();
                view.replace_and_mark_text_in_range(None, "中文🦀", Some(4..4), window, cx);
                assert!(!view.source().contains("中文"));
                assert_eq!(view.marked_text_range(window, cx).unwrap().len(), 4);
            });
            window.render_frame(cx);
            editor.update(cx, |view, cx| {
                assert!(
                    view.bounds_for_range(
                        view.marked_text_range(window, cx).unwrap(),
                        Bounds::default(),
                        window,
                        cx
                    )
                    .is_some()
                );
                view.replace_text_in_range(None, "中文🦀", window, cx);
                assert!(view.text().contains("中文🦀nested"));
                assert_eq!(view.undo_steps(), 1);
            });
            window.press(primary("cmd-z"), cx);
            assert!(!editor.read(cx).text().contains("中文"));
        })
        .unwrap();
    }
    #[gpui_kit::test]
    fn native_cross_structure_preedit_updates_hit_mapping_and_cancel(cx: &mut TestAppContext) {
        let source = "before\n\n- **alpha**\n  - nested\n\n> omega\n\n| a | b |\n|---|---|\n| cat | dog |\n\ntail";
        let (window, editor) = open(cx, source);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            editor.update(cx, |view, cx| {
                let start = view.text().find("alpha").unwrap() + 2;
                let end = view.text().find("omega").unwrap() + 3;
                view.state.select(end, start).unwrap();
                view.replace_and_mark_text_in_range(None, "中🦀", Some(1..3), window, cx);
                assert!(view.error.is_none(), "{:?}", view.error);
                assert_eq!(view.source(), source);
                assert_eq!(view.undo_steps(), 0);
                assert!(
                    !view
                        .selected_text_range(false, window, cx)
                        .unwrap()
                        .reversed
                );
            });
            window.render_frame(cx);
            editor.update(cx, |view, cx| {
                let mut adjusted = None;
                let text = view
                    .text_for_range(0..usize::MAX, &mut adjusted, window, cx)
                    .unwrap();
                assert_eq!(text, "before\nal中🦀\n\nga\na\nb\ncat\ndog\ntail");
                let at = text.find("tail").unwrap();
                let offset = text[..at].encode_utf16().count();
                let bounds = view
                    .bounds_for_range(offset..offset, Bounds::default(), window, cx)
                    .unwrap();
                assert_eq!(
                    view.character_index_for_point(bounds.origin, window, cx),
                    Some(offset)
                );
                let marked = view.marked_text_range(window, cx).unwrap();
                view.replace_and_mark_text_in_range(
                    Some(marked.start + 1..marked.end),
                    "文",
                    Some(1..1),
                    window,
                    cx,
                );
                assert_eq!(view.state.editor.composition().unwrap().text(), "中文");
                assert!(view.state.display_selection().is_empty());
            });
            window.render_frame(cx);
            editor.update(cx, |view, _| {
                let caret = view.caret_bounds(window).unwrap();
                let selected = view.state.display_selection();
                assert_eq!(view.hit(caret.origin, window), Some(selected.end));
            });
            window.press("escape", cx);
            window.render_frame(cx);
            assert_eq!(editor.read(cx).source(), source);
            assert_eq!(editor.read(cx).state.display_text(), editor.read(cx).text());
            assert!(editor.read(cx).composition_rows.is_none());
            editor.update(cx, |view, cx| {
                let start = view.text().find("cat").unwrap() + 1;
                let end = view.text().find("dog").unwrap() + 2;
                view.state.select(start, end).unwrap();
                view.replace_and_mark_text_in_range(None, "完成", None, window, cx);
                assert!(view.error.is_none(), "{:?}", view.error);
            });
            window.render_frame(cx);
            editor.update(cx, |view, cx| {
                assert!(view.caret_bounds(window).is_some());
                view.unmark_text(window, cx);
                assert_eq!(view.undo_steps(), 1);
                assert!(view.text().contains("c完成\ng"));
            });
            window.press(primary("cmd-z"), cx);
            assert_eq!(editor.read(cx).source(), source);
        })
        .unwrap();
    }
    #[gpui_kit::test]
    fn native_document_replay_slash_task_table_and_search_virtualization(cx: &mut TestAppContext) {
        let (window, editor) = open(cx, "");
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.input("## ", cx);
            window.input("连续编辑标题", cx);
            window.press("enter", cx);
            window.input("正文第一段", cx);
            window.press("enter", cx);
            window.input("/task", cx);
            window.press("enter", cx);
            window.input("待办事项", cx);
            let task_key = {
                let view = editor.read(cx);
                let ix = view.state.projection.at(view.state.head).0;
                view.keys[ix]
            };
            window.click(("task", task_key), cx);
            // The checkbox retains its own focus; resume the continuous input surface.
            editor.update(cx, |view, cx| view.focus.focus(window, cx));
            window.press("end", cx);
            window.press("enter", cx);
            window.press("enter", cx);
            window.input("/table", cx);
            window.press("enter", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("table-cell-3-2", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("row", cx);
            assert!(editor.read(cx).source().contains("[x]"));
            assert_eq!(
                editor
                    .read(cx)
                    .state
                    .projection
                    .rows
                    .iter()
                    .filter(|r| r.table.is_some())
                    .count(),
                4
            );
            assert!(!editor.read(cx).text().contains("/task"));
            assert!(!editor.read(cx).text().contains("/table"));
        })
        .unwrap();
    }
    #[gpui_kit::test]
    fn offscreen_search_reflows_at_zoom_and_only_lays_out_visible_rows(cx: &mut TestAppContext) {
        let source = (0..1200)
            .map(|ix| format!("paragraph {ix} 中文 emoji 🦀"))
            .collect::<Vec<_>>()
            .join("\n\n");
        let (window, editor) = open(cx, &source);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(editor.read(cx).geometry.borrow().leaves.len() < 40);
            editor.update(cx, |view, cx| {
                assert!(view.find_text("paragraph 1199", window, cx))
            });
            window.render_frame(cx);
            let view = editor.read(cx);
            let ix = view.state.projection.at(view.state.head).0;
            assert!(view.geometry.borrow().leaves.contains_key(&view.keys[ix]));
            assert!(view.geometry.borrow().leaves.len() < 40);
            for size in [12., 24.] {
                gpui_kit::component::Theme::update(cx, |theme| theme.font_size = px(size));
                window.render_frame(cx);
                assert_eq!(editor.read(cx).geometry.borrow().rem, px(size));
                assert!(editor.read(cx).caret_bounds(window).is_some());
            }
        })
        .unwrap();
    }
    fn snapshot(body: &str) -> anynote_core::document_session::DocumentSnapshot {
        use anynote_core::document_session::*;
        DocumentSnapshot::new(
            DocumentId::new(uuid::Uuid::new_v4(), uuid::Uuid::new_v4()),
            1,
            uuid::Uuid::new_v4(),
            DocumentContent::new("Note".into(), body.into()),
        )
    }
    #[gpui_kit::test]
    fn switching_waits_for_original_ack_and_rejects_late_response(cx: &mut TestAppContext) {
        use anynote_core::document_session::*;
        let (window, editor) = open(cx, "original");
        cx.update_window(window, |_, window, cx| {
            editor.update(cx, |e, cx| {
                e.switch_document(snapshot("original"), window, cx);
                e.state.source_edit(0..8, "draft").unwrap();
                let generation = e.state.editor.document().generation();
                let save = e.state.save.as_mut().unwrap();
                save.observe(generation, std::time::Instant::now());
                let pending = save
                    .prepare("draft", false, true, std::time::Instant::now())
                    .unwrap();
                e.saving = true;
                let next = snapshot("other note");
                let next_id = next.id().clone();
                e.switch_document(next, window, cx);
                assert_eq!(e.source(), "draft");
                assert!(e.switching.is_some());
                let ack = SaveDocument::new(
                    pending.epoch(),
                    generation,
                    DocumentSnapshot::new(
                        pending.snapshot().id().clone(),
                        2,
                        uuid::Uuid::new_v4(),
                        pending.snapshot().content().clone(),
                    ),
                );
                assert!(e.state.save.as_mut().unwrap().acknowledge(&ack));
                e.saving = false;
                e.flush(window, cx);
                assert_eq!(e.source(), "other note");
                assert_eq!(e.state.save.as_ref().unwrap().base().id(), &next_id);
                assert!(!e.state.save.as_mut().unwrap().acknowledge(&ack));
                assert_eq!(e.undo_steps(), 0);
            })
        })
        .unwrap();
    }
    #[gpui_kit::test]
    fn close_waits_for_ime_and_preserves_draft_when_backend_unavailable(cx: &mut TestAppContext) {
        let (window, editor) = open(cx, "start");
        cx.update_window(window, |_, window, cx| {
            editor.update(cx, |e, cx| {
                e.switch_document(snapshot("start"), window, cx);
                e.state
                    .begin_or_update_composition(Some(0..5), "中文", 6..6)
                    .unwrap();
                e.request_close(window, cx);
                assert!(e.closing);
                assert_eq!(e.source(), "start");
                assert!(e.is_composing());
                assert_eq!(
                    e.state.save.as_ref().unwrap().status,
                    session::SaveStatus::WaitingForInput
                );
                e.state.commit_composition(None).unwrap();
                e.flush(window, cx);
                assert_eq!(e.text(), "中文");
                assert!(e.state.save.as_ref().unwrap().dirty());
                assert!(e.state.save.as_ref().unwrap().retry_needed());
            })
        })
        .unwrap();
        assert!(cx.update_window(window, |_, _, _| ()).is_ok());
    }
}

#[core::prelude::v1::test]
fn atom_endpoints_preserve_only_unselected_atoms_and_one_history() {
    let atom = ":::anynote{type=\"future.node\" version=\"9\"}\n{\"unknown\":true}\n:::";
    let source = format!("before\n\n{atom}\n\n- **alpha**\n\n{atom}\n\nafter");
    for (from_atom, atom_offset, retain) in
        [(true, 0, 1), (true, 3, 2), (false, 0, 2), (false, 3, 1)]
    {
        for compose in [false, true] {
            let mut state = DocumentSession::new(source.clone());
            let first = state.projection.text.find('\u{fffc}').unwrap();
            let last = state.projection.text.rfind('\u{fffc}').unwrap();
            let word = state.projection.text.find("alpha").unwrap();
            let (a, b) = if from_atom {
                (first + atom_offset, word + 2)
            } else {
                (word + 2, last + atom_offset)
            };
            state.select(b, a).unwrap();
            if compose {
                state
                    .begin_or_update_composition(None, "中文🦀", 10..10)
                    .unwrap();
                assert_eq!(state.editor.document().source(), source);
                assert_eq!(state.editor.undo_steps(), 0);
                state.cancel_composition().unwrap();
                assert_eq!((state.anchor, state.head), (b, a));
                state
                    .begin_or_update_composition(None, "中文🦀", 10..10)
                    .unwrap();
                state.commit_composition(None).unwrap();
            } else {
                state.replace("中文🦀").unwrap();
            }
            assert_eq!(
                state.editor.document().source().matches(atom).count(),
                retain
            );
            assert!(state.projection.text.contains("中文🦀"));
            assert!(state.projection.text.starts_with("before"));
            assert!(state.projection.text.ends_with("after"));
            assert_eq!(state.editor.undo_steps(), 1);
            let edited = state.editor.document().source().to_owned();
            state.command("undo").unwrap();
            assert_eq!(state.editor.document().source(), source);
            assert_eq!((state.anchor, state.head), (b, a));
            state.command("redo").unwrap();
            assert_eq!(state.editor.document().source(), edited);
        }
    }
}

#[core::prelude::v1::test]
fn atom_single_range_and_boundary_composition() {
    let source = "before\n\n<div>opaque</div>\n\nafter";
    for (a, b, retained) in [(0, 0, true), (3, 3, true), (0, 3, false)] {
        let mut state = DocumentSession::new(source.into());
        let at = state.projection.text.find('\u{fffc}').unwrap();
        state.select(at + a, at + b).unwrap();
        state.begin_or_update_composition(None, "新", 3..3).unwrap();
        state.commit_composition(None).unwrap();
        assert_eq!(
            state
                .editor
                .document()
                .source()
                .contains("<div>opaque</div>"),
            retained
        );
        assert!(state.projection.text.contains('新'));
        assert_eq!(state.editor.undo_steps(), 1);
        state.command("undo").unwrap();
        assert_eq!(state.editor.document().source(), source);
    }
}

#[core::prelude::v1::test]
fn blank_boundary_cross_structure_composition_and_rich_paste() {
    for trailing in [false, true] {
        for compose in [false, true] {
            let source = "\n\n- **alpha**\n\n> beta\n\n";
            let mut state = DocumentSession::new(source.into());
            if trailing {
                state
                    .editor
                    .set_selection(anynote_editor::selection::Selection::caret(
                        state.editor.document().generation(),
                        source.len(),
                    ))
                    .unwrap();
                state.refresh();
            }
            let blank = state
                .projection
                .leaves
                .iter()
                .find(|leaf| leaf.id.block.is_none())
                .unwrap()
                .logical
                .start;
            let middle = state
                .projection
                .text
                .find(if trailing { "alpha" } else { "beta" })
                .unwrap()
                + 2;
            let (a, b) = (blank.min(middle), blank.max(middle));
            state.select(b, a).unwrap();
            if compose {
                state.begin_or_update_composition(None, "新", 3..3).unwrap();
                state.cancel_composition().unwrap();
                assert_eq!((state.anchor, state.head), (b, a));
                state.begin_or_update_composition(None, "新", 3..3).unwrap();
                state.commit_composition(None).unwrap();
            } else {
                state.paste("**新**\n\n- rich", true).unwrap();
                assert!(state.projection.leaves.iter().any(|leaf| {
                    leaf.runs.iter().any(|run| {
                        run.text().contains('新')
                            && run.marks().has(anynote_editor::inline::Mark::Strong)
                    })
                }));
                assert!(state.projection.text.contains("rich"));
            }
            assert_eq!(state.editor.undo_steps(), 1);
            state.command("undo").unwrap();
            assert_eq!(state.editor.document().source(), source);
            assert_eq!((state.anchor, state.head), (b, a));
        }
    }
}

#[core::prelude::v1::test]
fn cross_structure_rich_copy_paste_preserves_marks_atoms_and_table_privacy() {
    let source =
        "before\n\n- **alpha**\n  - nested\n\n<div>opaque</div>\n\n> *quoted tail*\n\nafter";
    let mut state = DocumentSession::new(source.into());
    let a = state.projection.text.find("alpha").unwrap() + 2;
    let b = state.projection.text.find("quoted").unwrap() + 3;
    state.select(b, a).unwrap();
    let copied = state.selected_markdown().unwrap();
    let fragment = DocumentSession::new(copied.clone());
    assert!(
        fragment
            .projection
            .leaves
            .iter()
            .any(|leaf| leaf
                .runs
                .iter()
                .any(|run| run.text() == "pha"
                    && run.marks().has(anynote_editor::inline::Mark::Strong))),
        "{copied}"
    );
    assert!(
        fragment.projection.leaves.iter().any(|leaf| leaf
            .runs
            .iter()
            .any(|run| run.text() == "quo"
                && run.marks().has(anynote_editor::inline::Mark::Emphasis))),
        "{copied}"
    );
    assert!(copied.contains("<div>opaque</div>"));
    assert!(!copied.contains("before") && !copied.contains("after") && !copied.contains("tail"));
    state.paste(&copied, true).unwrap();
    assert_eq!(state.editor.undo_steps(), 1);
    assert!(
        state
            .editor
            .document()
            .source()
            .contains("<div>opaque</div>")
    );
    state.command("undo").unwrap();
    assert_eq!(state.editor.document().source(), source);

    let mut table = DocumentSession::new(
        "before\n\n| secret | header |\n|---|---|\n| **cat** | dog |\n| eel | fox |\n\nafter"
            .into(),
    );
    let a = table.projection.text.find("cat").unwrap() + 1;
    let b = table.projection.text.find("fox").unwrap() + 1;
    table.select(a, b).unwrap();
    let copied = table.selected_markdown().unwrap();
    let copied_state = DocumentSession::new(copied.clone());
    let cells: Vec<_> = copied_state
        .projection
        .leaves
        .iter()
        .filter(|l| l.kind == NodeKind::Cell)
        .map(|l| l.text.as_str())
        .collect();
    assert_eq!(cells, ["", "", "at", "dog", "eel", "f"], "{copied}");
    assert!(!copied.contains("secret") && !copied.contains("header"));
}

#[core::prelude::v1::test]
fn rich_text_across_cells_preserves_marks_rectangle_and_atomic_failure() {
    let source = "before\n\n| a | b |\n|---|---|\n| cat | dog |\n| eel | fox |\n\nafter";
    let mut state = DocumentSession::new(source.into());
    let a = state.projection.text.find("cat").unwrap() + 1;
    let b = state.projection.text.find("fox").unwrap() + 1;
    state.select(a, b).unwrap();
    state.paste("**新**", true).unwrap();
    let cells: Vec<_> = state
        .projection
        .leaves
        .iter()
        .filter(|leaf| leaf.kind == NodeKind::Cell)
        .collect();
    assert_eq!(
        cells
            .iter()
            .map(|leaf| leaf.text.as_str())
            .collect::<Vec<_>>(),
        ["a", "b", "c新", "", "", "ox"]
    );
    assert!(
        cells[2]
            .runs
            .iter()
            .any(|run| run.text() == "新" && run.marks().has(anynote_editor::inline::Mark::Strong))
    );
    assert_eq!(state.editor.undo_steps(), 1);
    state.command("undo").unwrap();
    assert_eq!(state.editor.document().source(), source);
    let selection = state.editor.selection();
    assert!(state.paste("<div>opaque</div>", true).is_err());
    assert_eq!(state.editor.document().source(), source);
    assert_eq!(state.editor.selection(), selection);
    assert_eq!(state.editor.redo_steps(), 1);
}

#[core::prelude::v1::test]
fn rich_table_fragment_pastes_into_cells_with_one_history_entry() {
    let mut state =
        DocumentSession::new("before\n\n| a | b |\n|---|---|\n| cat | dog |\n\nafter".into());
    let original = state.editor.document().source().to_owned();
    let a = state.projection.text.find("cat").unwrap() + 1;
    let b = state.projection.text.find("dog").unwrap() + 1;
    state.select(a, b).unwrap();
    state
        .paste("| **new** | *other* |\n|---|---|\n| third | fourth |", true)
        .unwrap();
    let cells: Vec<_> = state
        .projection
        .leaves
        .iter()
        .filter(|leaf| leaf.kind == NodeKind::Cell)
        .collect();
    assert_eq!(
        cells
            .iter()
            .map(|leaf| leaf.text.as_str())
            .collect::<Vec<_>>(),
        ["a", "b", "cnew", "other", "third", "fourthog"]
    );
    assert!(cells[2].runs.iter().any(|run| run.text() == "new" && run.marks().has(anynote_editor::inline::Mark::Strong)));
    assert!(cells[3].runs.iter().any(
        |run| run.text() == "other" && run.marks().has(anynote_editor::inline::Mark::Emphasis)
    ));
    assert_eq!(state.editor.undo_steps(), 1);
    state.command("undo").unwrap();
    assert_eq!(state.editor.document().source(), original);
    state.command("redo").unwrap();
    assert!(state.projection.text.contains("fourth"));
}

#[core::prelude::v1::test]
fn mixed_endpoint_replay_preserves_source_and_reverse_selection() {
    let source = "\n\n# heading\n\n- **alpha**\n  - nested\n\n<div>opaque</div>\n\n> quoted\n\n```text\ncode\n```\n\n| a | b |\n|---|---|\n| cat | dog |\n\n---\n\ntrailer\n\n";
    let base = DocumentSession::new(source.into());
    for first in 0..base.projection.leaves.len() {
        for last in first + 1..base.projection.leaves.len() {
            let a = &base.projection.leaves[first];
            let b = &base.projection.leaves[last];
            for start in [a.logical.start, a.logical.end] {
                for end in [b.logical.start, b.logical.end] {
                    let mut state = DocumentSession::new(source.into());
                    state.select(end, start).unwrap();
                    let original_selection = state.editor.selection();
                    let selected_text = state.projection.text[state.range()].to_owned();
                    state
                        .begin_or_update_composition(None, "新🦀", 7..7)
                        .unwrap_or_else(|error| panic!("{first}..{last}, {start}..{end}: {error}"));
                    assert_eq!(state.editor.document().source(), source);
                    state.commit_composition(None).unwrap();
                    assert_eq!(state.editor.undo_steps(), 1);
                    let edited = state.editor.document().source().to_owned();
                    state.command("undo").unwrap();
                    assert_eq!(state.editor.document().source(), source);
                    assert_eq!(
                        state.editor.selection().anchor(),
                        original_selection.anchor()
                    );
                    assert_eq!(state.editor.selection().head(), original_selection.head());
                    assert!(state.anchor >= state.head);
                    assert_eq!(&state.projection.text[state.range()], selected_text);
                    state.command("redo").unwrap();
                    assert_eq!(state.editor.document().source(), edited);
                }
            }
        }
    }
}
