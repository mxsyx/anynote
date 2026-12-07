use anynote_editor::{
    history::HistoryBudget,
    inline::{Format, InlineContent, Mark, Marks},
    math::formulas,
    model::Document,
    selection::TextUnit,
    transaction::Editor,
};

fn inline(editor: &Editor) -> InlineContent {
    InlineContent::for_block(editor.document(), editor.document().blocks()[0].id())
        .unwrap()
        .remove(0)
}

#[test]
fn math_survives_text_edits_formatting_clipboard_and_history() {
    let source = r"中文 $\frac{a}{b}$ end";
    let mut editor = Editor::new(Document::new(source.into()), HistoryBudget::default());
    assert_eq!(inline(&editor).text(), "中文 \u{fffc} end");
    assert_eq!(formulas(editor.document())[0].latex(), r"\frac{a}{b}");
    let tx = inline(&editor)
        .replace(0..0, TextUnit::Utf8, "前", Marks::default(), 1)
        .unwrap();
    editor.apply(tx).unwrap();
    let content = inline(&editor);
    let len = content.text().len();
    editor
        .apply(
            content
                .format(0..len, TextUnit::Utf8, Format::Mark(Mark::Strong, true), 2)
                .unwrap(),
        )
        .unwrap();
    assert_eq!(formulas(editor.document())[0].latex(), r"\frac{a}{b}");
    let content = inline(&editor);
    let at = content.text().find('\u{fffc}').unwrap();
    assert_eq!(
        content.copy_markdown(at..at + 3, TextUnit::Utf8).unwrap(),
        r"$\frac{a}{b}$"
    );
    editor
        .apply(
            content
                .replace(at..at + 3, TextUnit::Utf8, "", Marks::default(), 3)
                .unwrap(),
        )
        .unwrap();
    assert!(formulas(editor.document()).is_empty());
    editor.undo().unwrap();
    assert_eq!(formulas(editor.document()).len(), 1);
    editor.undo().unwrap();
    editor.undo().unwrap();
    assert_eq!(editor.document().source(), source);
    editor.redo().unwrap();
    assert_eq!(formulas(editor.document()).len(), 1);
}

#[test]
fn delimiters_currency_code_and_nested_blocks_remain_distinct() {
    let source = "Price $5 and $10. `\\frac{x}{y}` `$x$`\n\n```tex\n$x$\n```\n\n> $$\n> \\frac{1}{2}\n> $$\n\n$x^2$";
    let doc = Document::new(source.into());
    let math = formulas(&doc);
    assert_eq!(math.len(), 2);
    assert!(math[0].is_display());
    assert_eq!(math[0].latex(), r"\frac{1}{2}");
    assert_eq!(math[1].latex(), "x^2");
    assert_eq!(&source[math[1].source()], "$x^2$");
    assert!(
        doc.blocks()
            .iter()
            .all(|block| block.parsed().is_editable())
    );
    assert_eq!(doc.source(), source);
}

#[test]
fn block_math_and_adjacent_text_survive_structural_serialization() {
    use anynote_editor::structure::Structure;
    let source = "> $$\n> x^2\n> $$\n>\n> tail";
    let mut editor = Editor::new(Document::new(source.into()), HistoryBudget::default());
    let structure =
        Structure::for_block(editor.document(), editor.document().blocks()[0].id()).unwrap();
    let tx = structure
        .replace_text(&[0, 1], 0..4, TextUnit::Utf8, "next", Marks::default(), 1)
        .unwrap();
    editor.apply(tx).unwrap();
    assert_eq!(formulas(editor.document())[0].latex(), "x^2");
    editor.undo().unwrap();
    assert_eq!(editor.document().source(), source);
}

#[test]
fn math_in_tables_keeps_literal_pipes_and_backslashes() {
    use anynote_editor::structure::Structure;
    let source = "| formula | value |\n| --- | --- |\n| $\\|x\\|$ | two |";
    let mut editor = Editor::new(Document::new(source.into()), HistoryBudget::default());
    let before = formulas(editor.document())[0].latex().to_owned();
    let structure =
        Structure::for_block(editor.document(), editor.document().blocks()[0].id()).unwrap();
    let tx = structure
        .replace_text(
            &[0, 1, 1],
            0..3,
            TextUnit::Utf8,
            "three",
            Marks::default(),
            1,
        )
        .unwrap();
    editor.apply(tx).unwrap();
    assert_eq!(formulas(editor.document())[0].latex(), before);
}

#[test]
fn math_inside_emphasis_does_not_block_neighbor_edits() {
    let mut editor = Editor::new(
        Document::new("**$x$ plus**".into()),
        HistoryBudget::default(),
    );
    let content = inline(&editor);
    let end = content.text().len();
    editor
        .apply(
            content
                .replace(end..end, TextUnit::Utf8, "!", Marks::default(), 1)
                .unwrap(),
        )
        .unwrap();
    assert_eq!(formulas(editor.document())[0].latex(), "x");
    assert_eq!(inline(&editor).text(), "\u{fffc} plus!");
}
