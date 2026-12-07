use super::projection::{Leaf, LeafId, Projection};
use anynote_core::protocol::text_style::StyleProperty;
use anynote_editor::{
    history::HistoryBudget,
    inline::{Format, InlineContent, Mark, Marks},
    model::{BlockId, Document},
    selection::{Affinity, Position, Selection, TextRange, TextUnit, deletion_range},
    structure::{CellAddress, ListStyle, NodeKind, Structure},
    transaction::{EditKind, Editor, Patch, Transaction},
};
use std::{borrow::Cow, ops::Range, time::Instant};
use unicode_segmentation::UnicodeSegmentation;

pub(super) type Result<T> = std::result::Result<T, String>;
pub(super) fn error(value: impl std::fmt::Debug) -> String {
    anynote_core::tr!("document_editor.could_not_complete_edit", value = value)
}

pub(super) struct Composition {
    pub token: u64,
    pub range: Range<usize>,
    pub leaf: usize,
    pub last_leaf: usize,
    pub local_start: usize,
    pub local_end: usize,
}

pub(super) struct DocumentSession {
    pub save: Option<super::session::SaveController>,
    pub editor: Editor,
    pub projection: Projection,
    pub anchor: usize,
    pub head: usize,
    pub marks: Marks,
    pub composition: Option<Composition>,
    pub pending_task: Option<bool>,
    pub selected_table: Option<(BlockId, Vec<usize>)>,
    pub selected_code: Option<LeafId>,
    pub selected_quote: Option<(BlockId, Vec<usize>)>,
    pub selected_tasks: Option<Range<usize>>,
    pending_after: Option<LeafId>,
    started: Instant,
}
impl DocumentSession {
    pub fn new(source: String) -> Self {
        let editor = Editor::new(Document::new(source), HistoryBudget::default());
        let projection = Projection::new(editor.document(), 0, 0);
        let mut session = Self {
            save: None,
            editor,
            projection,
            anchor: 0,
            head: 0,
            marks: Marks::default(),
            composition: None,
            pending_task: None,
            selected_table: None,
            selected_code: None,
            selected_quote: None,
            selected_tasks: None,
            pending_after: None,
            started: Instant::now(),
        };
        session.sync_marks();
        session
    }
    pub fn millis(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }
    pub fn range(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }
    pub fn selection_covers(&self, leaves: Range<usize>) -> bool {
        let selection = self.display_selection();
        let start = self.projection.leaves[leaves.start].logical.start;
        let end = self.projection.leaves[leaves.end - 1].logical.end;
        !selection.is_empty()
            && self.composition.is_none()
            && selection.start <= start
            && selection.end >= end
            && (start != end || selection.end > end)
    }

    pub fn code_selected(&self, ix: usize) -> bool {
        let leaf = &self.projection.leaves[ix];
        matches!(leaf.kind, NodeKind::Code { .. })
            && (self.selected_code.as_ref() == Some(&leaf.id) || self.selection_covers(ix..ix + 1))
    }
    pub fn task_group(&self, ix: usize) -> Option<(Option<BlockId>, usize)> {
        let leaf = self.projection.leaves.get(ix)?;
        if leaf.task.is_some() {
            return Some((leaf.id.block, leaf.indent));
        }
        if self.pending_task.is_some() && ix == self.projection.at(self.head).0 {
            // An unwritten task belongs to the list it will be inserted into.
            let block = self.pending_after.as_ref().unwrap_or(&leaf.id).block;
            return Some((block, leaf.indent));
        }
        None
    }
    pub fn select(&mut self, anchor: usize, head: usize) -> Result<()> {
        let text = &self.projection.text;
        if !text.is_char_boundary(anchor) || !text.is_char_boundary(head) {
            return Err(anynote_core::tr!("document_editor.invalid_text_position").into());
        }
        self.editor
            .set_selection(Selection::new(
                self.editor.document().generation(),
                Position::new(self.projection.source_at(anchor), Affinity::Before),
                Position::new(self.projection.source_at(head), Affinity::After),
            ))
            .map_err(error)?;
        let cancel_pending =
            self.pending_task.is_some() && (anchor != self.anchor || head != self.head);
        self.anchor = anchor;
        self.head = head;
        self.selected_table = None;
        self.selected_code = None;
        self.selected_quote = None;
        self.selected_tasks = None;
        if cancel_pending {
            self.pending_task = None;
            self.pending_after = None;
            self.refresh();
        }
        self.sync_marks();
        Ok(())
    }
    pub fn select_table(&mut self, block: BlockId, path: &[usize]) -> Result<()> {
        let mut rows = self.projection.rows.iter().filter(|row| {
            row.table
                .as_ref()
                .is_some_and(|(id, p, ..)| *id == block && p == path)
        });
        let first = rows.next().ok_or(anynote_core::tr!(
            "document_editor.select_a_table_cell_first"
        ))?;
        let last = rows.next_back().unwrap_or(first);
        let start = self.projection.leaves[first.leaves.start].logical.start;
        let end = self.projection.leaves[last.leaves.end - 1].logical.end;
        self.select(start, end)?;
        self.selected_table = Some((block, path.to_vec()));
        Ok(())
    }
    pub fn select_code(&mut self, ix: usize) -> Result<()> {
        let leaf = &self.projection.leaves[ix];
        if !matches!(leaf.kind, NodeKind::Code { .. }) {
            return Err(anynote_core::tr!("document_editor.the_block_changed").into());
        }
        let id = leaf.id.clone();
        let range = leaf.logical.clone();
        self.select(range.start, range.end)?;
        self.selected_code = Some(id);
        Ok(())
    }

    pub fn select_tasks(&mut self, ix: usize) -> Result<()> {
        let group = self
            .task_group(ix)
            .ok_or(anynote_core::tr!("document_editor.the_block_changed"))?;
        let first = (0..=ix)
            .rev()
            .take_while(|ix| self.task_group(*ix) == Some(group))
            .last()
            .unwrap();
        let mut last = (ix..self.projection.leaves.len())
            .take_while(|ix| self.task_group(*ix) == Some(group))
            .last()
            .unwrap();
        if first != last && self.projection.leaves[last].task.is_none() {
            last -= 1;
        }
        if let Some((path, _)) = &self.projection.leaves[last].task {
            // Removing a task also removes its children; include them in the visible selection.
            last = (last..self.projection.leaves.len())
                .take_while(|ix| {
                    let leaf = &self.projection.leaves[*ix];
                    leaf.id.block == group.0 && leaf.id.path.starts_with(path)
                })
                .last()
                .unwrap();
        }
        let start = self.projection.leaves[first].logical.start;
        let end = self.projection.leaves[last].logical.end;
        self.select(start, end)?;
        self.selected_tasks = Some(first..(last + 1).min(self.projection.leaves.len()));
        Ok(())
    }

    pub fn select_quote(&mut self, ix: usize) -> Result<()> {
        let leaf = &self.projection.leaves[ix];
        let (block, path) = leaf
            .id
            .block
            .zip(leaf.quote_path.clone())
            .ok_or(anynote_core::tr!("document_editor.the_block_changed"))?;
        let mut leaves = self
            .projection
            .leaves
            .iter()
            .filter(|leaf| leaf.id.block == Some(block) && leaf.id.path.starts_with(&path));
        let first = leaves.next().unwrap();
        let last = leaves.next_back().unwrap_or(first);
        self.select(first.logical.start, last.logical.end)?;
        self.selected_quote = Some((block, path));
        Ok(())
    }

    fn sync_marks(&mut self) {
        let (ix, at) = self.projection.at(self.head);
        let mut offset = 0;
        self.marks = self.projection.leaves[ix]
            .runs
            .iter()
            .find_map(|r| {
                offset += r.text().len();
                (at <= offset).then(|| r.marks().clone())
            })
            .unwrap_or_default();
    }
    pub fn refresh(&mut self) {
        self.selected_table = None;
        self.selected_code = None;
        self.selected_quote = None;
        self.selected_tasks = None;
        self.projection = Projection::new(
            self.editor.document(),
            self.editor.selection().anchor().offset(),
            self.editor.selection().head().offset(),
        );
        self.anchor = self
            .projection
            .logical_at(self.editor.selection().anchor().offset());
        self.head = self
            .projection
            .logical_at(self.editor.selection().head().offset());
    }
    pub fn apply(&mut self, transaction: Transaction) -> Result<()> {
        self.editor.apply(transaction).map_err(error)?;
        self.refresh();
        Ok(())
    }
    fn structure<'a>(&'a self, leaf: &Leaf) -> Result<Structure<'a>> {
        match leaf.id.block {
            Some(id) => Structure::for_block(self.editor.document(), id),
            None => Structure::at_caret(
                self.editor.document(),
                Selection::caret(self.editor.document().generation(), leaf.span.start),
            ),
        }
        .map_err(error)
    }
    fn prepare_replace(&self, ix: usize, range: Range<usize>, text: &str) -> Result<Transaction> {
        let leaf = &self.projection.leaves[ix];
        if let Some(checked) = self.pending_task {
            return if let Some(after) = &self.pending_after {
                Structure::for_block(
                    self.editor.document(),
                    after
                        .block
                        .ok_or(anynote_core::tr!("document_editor.task_block_not_found"))?,
                )
                .map_err(error)?
                .insert_task_after(
                    &after.path[..after.path.len() - 1],
                    text,
                    self.marks.clone(),
                    checked,
                    self.millis(),
                )
            } else {
                self.structure(leaf)?.insert_task_text(
                    &leaf.id.path,
                    text,
                    self.marks.clone(),
                    checked,
                    self.millis(),
                )
            }
            .map_err(error);
        }
        if matches!(leaf.kind, NodeKind::Atom | NodeKind::Rule) {
            let id = leaf
                .id
                .block
                .ok_or(anynote_core::tr!("document_editor.atomic_block_not_found"))?;
            return Structure::for_blocks(self.editor.document(), id, id)
                .map_err(error)?
                .replace_between(
                    (&leaf.id.path, range.start),
                    (&leaf.id.path, range.end),
                    text,
                    self.marks.clone(),
                    self.millis(),
                )
                .map_err(error);
        }

        if matches!(leaf.kind, NodeKind::Code { .. }) {
            return self
                .structure(leaf)?
                .replace_code(&leaf.id.path, range, text, self.millis())
                .map_err(error);
        }
        if let Some(id) = leaf.id.block
            && let Ok(contents) = InlineContent::for_block(self.editor.document(), id)
            && let Some(content) = contents.into_iter().find(|c| {
                let s = c.span();
                leaf.span.start <= s.start && s.end <= leaf.span.end
            })
        {
            return content
                .replace(
                    range,
                    TextUnit::Utf8,
                    text,
                    self.marks.clone(),
                    self.millis(),
                )
                .map_err(error);
        }
        self.structure(leaf)?
            .replace_text(
                &leaf.id.path,
                range,
                TextUnit::Utf8,
                text,
                self.marks.clone(),
                self.millis(),
            )
            .map_err(error)
    }
    pub fn replace(&mut self, text: &str) -> Result<()> {
        if text.is_empty()
            && let Some((block, path)) = &self.selected_quote
        {
            let transaction = Structure::for_block(self.editor.document(), *block)
                .map_err(error)?
                .delete_quote(path, self.millis())
                .map_err(error)?;
            return self.apply(transaction);
        }
        if text.is_empty()
            && let Some(range) = &self.selected_tasks
        {
            let mut tasks = self.projection.leaves[range.clone()]
                .iter()
                .filter(|leaf| leaf.task.is_some());
            if let Some(first) = tasks.next() {
                let path = &first.task.as_ref().unwrap().0;
                let last = tasks
                    .rfind(|leaf| {
                        leaf.task.as_ref().is_some_and(|(candidate, _)| {
                            candidate.len() == path.len()
                                && candidate[..candidate.len() - 1] == path[..path.len() - 1]
                        })
                    })
                    .unwrap_or(first);
                let transaction = self
                    .structure(first)?
                    .delete_tasks(
                        &first.task.as_ref().unwrap().0,
                        &last.task.as_ref().unwrap().0,
                        self.millis(),
                    )
                    .map_err(error)?;
                self.pending_task = None;
                self.pending_after = None;
                return self.apply(transaction);
            }
        }
        if text.is_empty()
            && let Some(id) = &self.selected_code
        {
            let leaf = self
                .projection
                .leaves
                .iter()
                .find(|leaf| &leaf.id == id)
                .ok_or(anynote_core::tr!("document_editor.the_block_changed"))?;
            let transaction = self
                .structure(leaf)?
                .delete_code(&id.path, self.millis())
                .map_err(error)?;
            return self.apply(transaction);
        }
        if text.is_empty()
            && let Some((block, path)) = &self.selected_table
        {
            let transaction = Structure::for_block(self.editor.document(), *block)
                .map_err(error)?
                .delete_table(path, self.millis())
                .map_err(error)?;
            return self.apply(transaction);
        }
        if self.pending_task.is_some() {
            if !text.is_empty() {
                let (ix, at) = self.projection.at(self.head);
                let tx = self.prepare_replace(ix, at..at, text)?;
                self.editor.apply(tx).map_err(error)?;
            }
            self.pending_task = None;
            self.pending_after = None;
            self.refresh();
            return Ok(());
        }
        let range = self.range();
        let (first, start) = self.projection.at(range.start);
        let (last, end) = self.projection.at(range.end);
        if first != last {
            let transaction = self.prepare_replace_across(first, start, last, end, text)?;
            return self.apply(transaction);
        }
        let leaf = &self.projection.leaves[first];
        if text == "$"
            && range.is_empty()
            && matches!(
                leaf.kind,
                NodeKind::Paragraph | NodeKind::Heading(_) | NodeKind::Cell
            )
            && !self.marks.has(Mark::Code)
            && let Some(open) = leaf.text[..start].rfind('$')
        {
            let latex = &leaf.text[open + 1..start];
            if !latex.is_empty()
                && latex.trim() == latex
                && !latex.contains(['\n', '\r', '\u{fffc}'])
                && !leaf.text[..open].ends_with(['\\', '$'])
            {
                let source = leaf.source_at(open)..leaf.source_at(start);
                let mut replacement = anynote_editor::math::inline_source(latex);
                if leaf.kind == NodeKind::Cell {
                    replacement = replacement.replace('|', "\\|");
                }
                return self.source_edit(source, &replacement);
            }
        }
        if text == " " && range.is_empty() && leaf.kind == NodeKind::Paragraph {
            let prefix = format!("{} ", &leaf.text[..end]);
            if matches!(
                prefix.as_str(),
                "# " | "## "
                    | "### "
                    | "#### "
                    | "##### "
                    | "###### "
                    | "> "
                    | "- "
                    | "* "
                    | "1. "
                    | "[] "
                    | "[ ] "
            ) {
                if matches!(prefix.as_str(), "[] " | "[ ] ") && end == leaf.text.len() {
                    let tx = self.prepare_replace(first, 0..end, "")?;
                    self.apply(tx)?;
                    self.pending_task = Some(false);
                    return Ok(());
                }
                let tx = self
                    .structure(leaf)?
                    .input_rule(&leaf.id.path, &prefix, self.millis())
                    .map_err(error)?;
                return self.apply(tx);
            }
        }
        let transaction = self.prepare_replace(first, start..end, text)?;
        self.apply(transaction.with_kind(EditKind::RichTyping))
    }
    fn prepare_replace_across(
        &self,
        first: usize,
        start: usize,
        last: usize,
        end: usize,
        text: &str,
    ) -> Result<Transaction> {
        let a = &self.projection.leaves[first];
        let b = &self.projection.leaves[last];
        let doc = self.editor.document();
        let whole_document =
            a.logical.start + start == 0 && b.logical.start + end == self.projection.text.len();
        // Blank paragraphs have no parsed blocks to use as structural endpoints.
        if whole_document
            || self.projection.leaves[first..=last]
                .iter()
                .all(|leaf| leaf.id.block.is_none())
        {
            let range = if whole_document {
                0..doc.source().len()
            } else {
                a.source_at(start)..b.source_at(end)
            };
            let blank = Document::new(String::new());
            let mut temporary = Editor::new(blank, HistoryBudget::default());
            let transaction = Structure::at_caret(temporary.document(), temporary.selection())
                .map_err(error)?
                .paste_plain(&[0], 0..0, TextUnit::Utf8, text, self.millis())
                .map_err(error)?;
            temporary.apply(transaction).map_err(error)?;
            let source = temporary.document().source().to_owned();
            let tx = Transaction::new(
                doc.generation(),
                vec![Patch::new(
                    range.clone(),
                    &doc.source()[range.clone()],
                    source.clone(),
                )],
                EditKind::Paste,
                self.millis(),
            )
            .with_selection(Selection::caret(
                doc.generation(),
                range.start + source.len(),
            ));
            return Ok(tx);
        }
        if a.id.path == [0]
            && b.id.path == [0]
            && matches!(a.kind, NodeKind::Paragraph | NodeKind::Heading(_))
            && matches!(b.kind, NodeKind::Paragraph | NodeKind::Heading(_))
            && let (Some(first), Some(last)) = (a.id.block, b.id.block)
        {
            let tx = Structure::for_blocks(doc, first, last)
                .map_err(error)?
                .replace_between_blocks(start, end, text, self.marks.clone(), self.millis())
                .map_err(error)?;
            return Ok(tx);
        }
        let (structure, start_path, end_path) = self.range_structure(first, last)?;
        structure
            .replace_between(
                (&start_path, start),
                (&end_path, end),
                text,
                self.marks.clone(),
                self.millis(),
            )
            .map_err(error)
    }
    fn range_structure(
        &self,
        first: usize,
        last: usize,
    ) -> Result<(Structure<'_>, Vec<usize>, Vec<usize>)> {
        let leaves = &self.projection.leaves[first..=last];
        let first_block = leaves
            .iter()
            .find_map(|leaf| leaf.id.block)
            .ok_or(anynote_core::tr!("document_editor.start_block_not_found"))?;
        let last_block = leaves
            .iter()
            .rev()
            .find_map(|leaf| leaf.id.block)
            .ok_or(anynote_core::tr!("document_editor.end_block_not_found"))?;
        let mut structure = Structure::for_blocks(self.editor.document(), first_block, last_block)
            .map_err(error)?;
        let a = &leaves[0];
        let b = leaves.last().unwrap();
        let mut start_path = a.id.path.clone();
        let mut end_path = b.id.path.clone();
        let trailing = structure.root().children().len() - 1;
        if a.id.block.is_none() {
            structure = structure
                .with_blank_boundary(a.span.start, true)
                .map_err(error)?;
        }
        start_path[0] = 0;
        end_path[0] = trailing + usize::from(a.id.block.is_none());
        if b.id.block.is_none() {
            end_path[0] = structure.root().children().len();
            structure = structure
                .with_blank_boundary(b.span.end, false)
                .map_err(error)?;
        }
        Ok((structure, start_path, end_path))
    }
    pub fn paste(&mut self, text: &str, rich_clipboard: bool) -> Result<()> {
        if self.pending_task.is_some() {
            return self.replace(text);
        }
        let range = self.range();
        let (ix, start) = self.projection.at(range.start);
        let (last, end) = self.projection.at(range.end);
        let leaf = &self.projection.leaves[ix];
        if ix != last || matches!(leaf.kind, NodeKind::Atom | NodeKind::Rule) {
            if self.projection.leaves[ix..=last]
                .iter()
                .all(|leaf| leaf.id.block.is_none())
            {
                let tx = anynote_editor::structure::paste_blocks(
                    self.editor.document(),
                    self.editor.selection(),
                    text,
                    self.millis(),
                )
                .map_err(error)?;
                return self.apply(tx);
            }
            let (structure, start_path, end_path) = self.range_structure(ix, last)?;
            let tx = structure
                .paste_between((&start_path, start), (&end_path, end), text, self.millis())
                .map_err(error)?;
            return self.apply(tx);
        }
        if !rich_clipboard && leaf.kind == NodeKind::Cell && text.contains('\t') {
            let path = &leaf.id.path[..leaf.id.path.len() - 2];
            let cell = CellAddress::new(
                leaf.id.path[leaf.id.path.len() - 2],
                *leaf.id.path.last().unwrap(),
            );
            let cells = text
                .replace("\r\n", "\n")
                .trim_end_matches('\n')
                .split('\n')
                .map(|r| r.split('\t').map(str::to_owned).collect())
                .collect::<Vec<_>>();
            let tx = self
                .structure(leaf)?
                .paste_cells(path, cell, &cells, self.millis())
                .map_err(error)?;
            return self.apply(tx);
        }
        if matches!(leaf.kind, NodeKind::Code { .. }) {
            return self.replace(text);
        }
        let structure = self.structure(leaf)?;
        let tx = structure
            .paste(
                &leaf.id.path,
                start..end,
                TextUnit::Utf8,
                text,
                self.millis(),
            )
            .map_err(error)?;
        self.apply(tx)
    }
    pub fn delete(&mut self, backward: bool) -> Result<()> {
        if self.selected_table.is_some()
            || self.selected_quote.is_some()
            || self.selected_code.is_some()
            || self.selected_tasks.is_some()
            || !self.range().is_empty()
        {
            return self.replace("");
        }
        let (ix, at) = self.projection.at(self.head);
        let leaf = &self.projection.leaves[ix];
        if backward && at == 0 && ix > 0 {
            if leaf.kind == NodeKind::Paragraph
                && leaf.text.is_empty()
                && leaf.task.is_none()
                && leaf.marker.is_none()
                && self.pending_task.is_none()
                && let Some(transaction) = self.delete_previous_block(ix)?
            {
                return self.apply(transaction);
            }
            let previous = &self.projection.leaves[ix - 1];
            if leaf.id.block == previous.id.block && leaf.id.path.len() > 1 {
                let path = if leaf.id.path.last() == Some(&0) {
                    &leaf.id.path[..leaf.id.path.len() - 1]
                } else {
                    &leaf.id.path
                };
                let tx = self
                    .structure(leaf)?
                    .join(path, self.millis())
                    .map_err(error)?;
                return self.apply(tx);
            }
            let start = if matches!(previous.kind, NodeKind::Atom | NodeKind::Rule) {
                previous.logical.start
            } else {
                previous.logical.end
            };
            let range = start..leaf.logical.start;
            self.select(range.start, range.end)?;
            return self.replace("");
        }
        let range = deletion_range(&self.projection.text, self.head, backward).map_err(error)?;
        self.select(range.start, range.end)?;
        self.replace("")
    }

    fn delete_previous_block(&self, ix: usize) -> Result<Option<Transaction>> {
        let current = &self.projection.leaves[ix];
        let previous = &self.projection.leaves[ix - 1];
        if previous.id.block.is_none()
            || (matches!(previous.kind, NodeKind::Atom | NodeKind::Rule)
                && !previous.quote
                && previous.task.is_none())
        {
            return Ok(None);
        }
        let structure = self.structure(previous)?;
        for depth in 1..=previous.id.path.len() {
            let path = &previous.id.path[..depth];
            // A blank inside a container must not delete that enclosing container.
            if current.id.block == previous.id.block && current.id.path.starts_with(path) {
                continue;
            }
            let Some(node) = structure.root().node(path) else {
                continue;
            };
            let transaction = match node.kind() {
                NodeKind::Code { .. } => structure.delete_code(path, self.millis()),
                NodeKind::Table => structure.delete_table(path, self.millis()),
                NodeKind::Quote => structure.delete_quote(path, self.millis()),
                NodeKind::Item { checked: Some(_) } => {
                    let (&last, parent) = path.split_last().unwrap();
                    let siblings = structure.root().node(parent).unwrap().children();
                    let first = (0..=last)
                        .rev()
                        .take_while(|ix| {
                            matches!(siblings[*ix].kind(), NodeKind::Item { checked: Some(_) })
                        })
                        .last()
                        .unwrap();
                    structure.delete_tasks(&[parent, &[first]].concat(), path, self.millis())
                }
                _ => continue,
            };
            return transaction.map(Some).map_err(error);
        }
        Ok(None)
    }
    pub fn delete_word(&mut self, backward: bool) -> Result<()> {
        if self.selected_table.is_some()
            || self.selected_quote.is_some()
            || self.selected_code.is_some()
            || self.selected_tasks.is_some()
        {
            return self.replace("");
        }
        if self.range().is_empty() {
            self.move_horizontal(backward, true, true)?;
        }
        if self.range().is_empty() {
            return Ok(());
        }
        self.replace("")
    }
    pub fn enter(&mut self) -> Result<()> {
        if self.pending_task.take().is_some() {
            if let Some(after) = self.pending_after.take() {
                let offset = self
                    .editor
                    .document()
                    .block(after.block.unwrap())
                    .ok_or(anynote_core::tr!("document_editor.the_block_changed"))?
                    .span()
                    .end;
                let generation = self.editor.document().generation();
                return self.apply(
                    Transaction::new(
                        generation,
                        vec![Patch::new(offset..offset, "", "\n\n")],
                        EditKind::Format,
                        self.millis(),
                    )
                    .with_selection(Selection::caret(generation, offset + 2)),
                );
            }
            return Ok(());
        }
        if !self.range().is_empty() {
            self.replace("")?;
        }
        let (ix, at) = self.projection.at(self.head);
        let leaf = &self.projection.leaves[ix];
        if leaf.kind == NodeKind::Paragraph
            && at == leaf.text.len()
            && anynote_editor::structure::code_fence_language(&leaf.text).is_some()
        {
            let tx = self
                .structure(leaf)?
                .input_rule(&leaf.id.path, &leaf.text, self.millis())
                .map_err(error)?;
            return self.apply(tx);
        }
        if matches!(leaf.kind, NodeKind::Code { .. } | NodeKind::Cell) {
            return self.replace("\n");
        }
        if leaf.task.is_some() && at == leaf.text.len() {
            self.pending_after = Some(leaf.id.clone());
            self.pending_task = Some(false);
            let offset = leaf.span.end;
            self.editor
                .set_selection(Selection::caret(
                    self.editor.document().generation(),
                    offset,
                ))
                .map_err(error)?;
            let next = self.projection.insert_blank_after(ix);
            self.anchor = next;
            self.head = next;
            return Ok(());
        }
        if matches!(leaf.kind, NodeKind::Atom | NodeKind::Rule) {
            let offset = if at == 0 {
                leaf.span.start
            } else {
                leaf.span.end
            };
            let tx = Transaction::new(
                self.editor.document().generation(),
                vec![Patch::new(offset..offset, "", "\n\n")],
                EditKind::Typing,
                self.millis(),
            )
            .with_selection(Selection::caret(
                self.editor.document().generation(),
                if at == 0 { offset } else { offset + 2 },
            ));
            return self.apply(tx);
        }
        let tx = self
            .structure(leaf)?
            .split(&leaf.id.path, at, TextUnit::Utf8, self.millis())
            .map_err(error)?;
        self.apply(tx)
    }
    pub fn tab(&mut self, backward: bool) -> Result<()> {
        let (ix, _) = self.projection.at(self.head);
        let leaf = &self.projection.leaves[ix];
        let structure = self.structure(leaf)?;
        if leaf.kind == NodeKind::Cell {
            let path = &leaf.id.path[..leaf.id.path.len() - 2];
            let row = leaf.id.path[leaf.id.path.len() - 2];
            let col = *leaf.id.path.last().unwrap();
            if backward && row == 0 && col == 0 {
                if ix > 0 {
                    let at = self.projection.leaves[ix - 1].logical.end;
                    return self.select(at, at);
                }
                return Ok(());
            }
            let cell = CellAddress::new(row, col);
            let tx = structure
                .tab(path, cell, backward, self.millis())
                .map_err(error)?;
            self.apply(tx)?;
            // Empty ragged cells can share a source span. Preserve the logical cell
            // address for navigation even before an edit materializes that cell.
            let next = if backward {
                ix.saturating_sub(1)
            } else {
                ix + 1
            };
            if let Some(leaf) = self.projection.leaves.get(next) {
                let at = leaf.logical.start;
                self.select(at, at)?;
            }
            return Ok(());
        }
        if leaf.id.path.len() >= 3 {
            let item = &leaf.id.path[..leaf.id.path.len() - 1];
            let tx = if backward {
                structure.outdent(item, self.millis())
            } else {
                structure.indent(item, self.millis())
            }
            .map_err(error)?;
            self.apply(tx)
        } else {
            self.replace("\t")
        }
    }
    pub fn command(&mut self, name: &str) -> Result<()> {
        self.command_with_table_size(name, (3, 2))
    }

    pub fn insert_table(&mut self, rows: usize, columns: usize) -> Result<()> {
        self.command_with_table_size("table", (rows, columns))
    }

    pub fn set_code_language(&mut self, ix: usize, language: Option<String>) -> Result<()> {
        if self.composition.is_some() {
            return Err(anynote_core::tr!("document_editor.finish_the_current_input_first").into());
        }
        let leaf = &self.projection.leaves[ix];
        let NodeKind::Code { language: current } = &leaf.kind else {
            return Ok(());
        };
        if *current == language {
            return Ok(());
        }
        let (anchor, head) = (self.anchor, self.head);
        let tx = self
            .structure(leaf)?
            .set_text_kind(&leaf.id.path, NodeKind::Code { language }, self.millis())
            .map_err(error)?;
        self.apply(tx)?;
        self.select(anchor, head)
    }

    fn command_with_table_size(&mut self, name: &str, table_size: (usize, usize)) -> Result<()> {
        if self.composition.is_some() {
            return Err(anynote_core::tr!("document_editor.finish_the_current_input_first").into());
        }
        if matches!(name, "undo" | "redo") && self.pending_task.take().is_some() {
            self.pending_after = None;
            self.refresh();
            return Ok(());
        }
        if let Some(style) = name.strip_prefix("style:") {
            let (property, value) = style
                .split_once(':')
                .ok_or(anynote_core::tr!("document_editor.invalid_format"))?;
            let value = if value == "default" {
                None
            } else {
                Some(
                    StyleProperty::parse(property, value)
                        .ok_or(anynote_core::tr!("document_editor.invalid_format"))?,
                )
            };
            return self.set_style(property, value);
        }
        match name {
            "underline" => {
                let enabled = self.marks.style().get("text-decoration").is_none();
                return self.set_style(
                    "text-decoration",
                    enabled.then_some(StyleProperty::Underline),
                );
            }
            "clearFormat" => {
                self.editor
                    .set_selection(self.editor.selection())
                    .map_err(error)?;
                if !self.range().is_empty() {
                    self.format(Format::Clear)?;
                }
                self.marks = self.marks.cleared();
                return Ok(());
            }
            "undo" => {
                self.editor.undo().map_err(error)?;
                self.refresh();
                self.sync_marks();
                return Ok(());
            }
            "redo" => {
                self.editor.redo().map_err(error)?;
                self.refresh();
                self.sync_marks();
                return Ok(());
            }
            "bold" | "italic" | "strike" | "inlineCode" => {
                let mark = match name {
                    "bold" => Mark::Strong,
                    "italic" => Mark::Emphasis,
                    "strike" => Mark::Strike,
                    _ => Mark::Code,
                };
                let enabled = !self.marks.has(mark);
                if self.range().is_empty() {
                    self.editor
                        .set_selection(self.editor.selection())
                        .map_err(error)?;
                } else {
                    self.format(Format::Mark(mark, enabled))?;
                }
                self.marks = self.marks.clone().with_mark(mark, enabled);
                return Ok(());
            }
            "break" => return self.replace("\n"),
            "indent" | "outdent" => {
                let leaf = &self.projection.leaves[self.projection.at(self.head).0];
                if leaf.marker.is_none() {
                    let indent = match leaf
                        .runs
                        .first()
                        .map(|r| r.marks())
                        .unwrap_or(&self.marks)
                        .style()
                        .get("margin-left")
                    {
                        Some(StyleProperty::Indent(value)) => *value,
                        _ => 0,
                    };
                    let next = if name == "outdent" {
                        indent.saturating_sub(1)
                    } else {
                        (indent + 1).min(8)
                    };
                    return self.set_style(
                        "margin-left",
                        (next > 0).then_some(StyleProperty::Indent(next)),
                    );
                }
                return self.tab(name == "outdent");
            }
            _ => {}
        }
        let (ix, start) = self.projection.at(self.range().start);
        let (last, end) = self.projection.at(self.range().end);
        if ix != last {
            return Err(
                anynote_core::tr!("document_editor.select_a_paragraph_or_table_cell").into(),
            );
        }
        let leaf = &self.projection.leaves[ix];
        if name == "task" && leaf.kind == NodeKind::Paragraph && leaf.text.is_empty() {
            self.pending_task = Some(false);
            return Ok(());
        }
        let structure = self.structure(leaf)?;
        let path = &leaf.id.path;
        let tx = match name {
            "paragraph" => structure.set_text_kind(path, NodeKind::Paragraph, self.millis()),
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => structure.set_text_kind(
                path,
                NodeKind::Heading(name.as_bytes()[1] - b'0'),
                self.millis(),
            ),
            "code" => {
                structure.set_text_kind(path, NodeKind::Code { language: None }, self.millis())
            }
            "bullet" => structure.set_list(path, ListStyle::Bullet, self.millis()),
            "ordered" => structure.set_list(path, ListStyle::Ordered, self.millis()),
            "task" => structure.set_list(path, ListStyle::Task, self.millis()),
            "quote" => {
                let quote_path = if leaf.quote {
                    (1..path.len())
                        .rev()
                        .find(|length| {
                            structure
                                .root()
                                .node(&path[..*length])
                                .is_some_and(|node| node.kind() == &NodeKind::Quote)
                        })
                        .map(|length| &path[..length])
                        .ok_or(anynote_core::tr!("document_editor.quote_block_not_found"))?
                } else {
                    path
                };
                structure.set_quote(quote_path, !leaf.quote, self.millis())
            }
            "table" => {
                structure.insert_table(path, start..end, TextUnit::Utf8, table_size, self.millis())
            }
            "row" | "column" | "deleteRow" | "deleteColumn" => {
                if leaf.kind != NodeKind::Cell {
                    return Err(
                        anynote_core::tr!("document_editor.select_a_table_cell_first").into(),
                    );
                }
                let table = &path[..path.len() - 2];
                let row = path[path.len() - 2];
                let col = path[path.len() - 1];
                match name {
                    "row" => structure.insert_row(table, row + 1, self.millis()),
                    "column" => structure.insert_column(table, col + 1, self.millis()),
                    "deleteRow" => structure.delete_row(table, row, self.millis()),
                    _ => structure.delete_column(table, col, self.millis()),
                }
            }
            "rule" => structure.paste(
                path,
                start..end,
                TextUnit::Utf8,
                "\n\n---\n\n",
                self.millis(),
            ),
            _ => return Err(anynote_core::tr!("document_editor.unknown_editing_command").into()),
        }
        .map_err(error)?;
        self.apply(tx)?;
        if name == "table"
            && let Some(leaf) = self
                .projection
                .leaves
                .iter()
                .rev()
                .find(|l| l.kind == NodeKind::Cell && l.logical.start <= self.head)
        {
            let block = leaf.id.block;
            let at = self
                .projection
                .leaves
                .iter()
                .find(|l| l.id.block == block && l.kind == NodeKind::Cell)
                .unwrap()
                .logical
                .start;
            self.select(at, at)?;
        }
        Ok(())
    }

    pub fn set_style(&mut self, name: &str, property: Option<StyleProperty>) -> Result<()> {
        let leaf = &self.projection.leaves[self.projection.at(self.head).0];
        if self.range().is_empty() {
            if !matches!(
                leaf.kind,
                NodeKind::Paragraph | NodeKind::Heading(_) | NodeKind::Cell
            ) {
                return Err(anynote_core::tr!("document_editor.select_editable_text").into());
            }
            self.editor
                .set_selection(self.editor.selection())
                .map_err(error)?;
        }
        let paragraph = matches!(name, "text-align" | "line-height" | "margin-left");
        if paragraph {
            let selection = self.range();
            let first = self.projection.at(selection.start).0;
            let last = self
                .projection
                .at(if selection.is_empty() {
                    selection.end
                } else {
                    self.projection.text[..selection.end]
                        .char_indices()
                        .next_back()
                        .map_or(selection.end, |(at, _)| at)
                })
                .0;
            let range = self.projection.leaves[first].logical.start
                ..self.projection.leaves[last].logical.end;
            if !range.is_empty() {
                self.format_range(Format::Style(name.into(), property.clone()), range)?;
            }
        } else if !self.range().is_empty() {
            self.format(Format::Style(name.into(), property.clone()))?;
        }
        self.marks = self.marks.clone().with_style(name, property);
        Ok(())
    }

    pub fn replace_matches(&mut self, query: &str, replacement: &str, all: bool) -> Result<usize> {
        if query.is_empty() || self.composition.is_some() {
            return Ok(0);
        }
        if !all {
            let range = self.range();
            if &self.projection.text[range] != query {
                return Ok(0);
            }
            self.replace(replacement)?;
            return Ok(1);
        }
        let mut transactions = Vec::new();
        let mut count = 0;
        let mut first = None;
        let mut blocks = Vec::new();
        for leaf in &self.projection.leaves {
            if matches!(leaf.kind, NodeKind::Atom | NodeKind::Rule) {
                continue;
            }
            let matches: Vec<_> = leaf.text.match_indices(query).collect();
            if matches.is_empty() {
                continue;
            }
            count += matches.len();
            first.get_or_insert(leaf.logical.start + matches[0].0);
            if let Some(id) = leaf.id.block
                && blocks.last() != Some(&id)
            {
                blocks.push(id);
            }
        }
        for id in blocks {
            if let Some(tx) = Structure::for_block(self.editor.document(), id)
                .map_err(error)?
                .replace_all(query, replacement, self.millis())
                .map_err(error)?
            {
                transactions.push(tx);
            }
        }
        let Some(first) = first else {
            return Ok(0);
        };
        let generation = self.editor.document().generation();
        let tx = Transaction::combine(generation, transactions, EditKind::Source, self.millis())
            .map_err(error)?;
        let preview = Document::new(tx.source_after(self.editor.document()).map_err(error)?);
        let projection = Projection::new(&preview, 0, 0);
        self.apply(tx.with_selection(Selection::caret(
            generation,
            projection.source_at(first + replacement.len()),
        )))?;
        self.sync_marks();
        Ok(count)
    }

    pub fn format(&mut self, format: Format) -> Result<()> {
        self.format_range(format, self.range())
    }

    fn format_range(&mut self, format: Format, range: Range<usize>) -> Result<()> {
        let mut transactions = Vec::new();
        let mut block = None;
        let mut contents = Vec::new();
        for leaf in &self.projection.leaves {
            let start = range.start.max(leaf.logical.start);
            let end = range.end.min(leaf.logical.end);
            if start >= end
                || !matches!(
                    leaf.kind,
                    NodeKind::Paragraph | NodeKind::Heading(_) | NodeKind::Cell
                )
            {
                continue;
            }
            let Some(id) = leaf.id.block else { continue };
            if block != Some(id) {
                contents = InlineContent::for_block(self.editor.document(), id).map_err(error)?;
                block = Some(id);
            }
            let content = contents
                .iter()
                .find(|c| c.span().start >= leaf.span.start && c.span().end <= leaf.span.end)
                .ok_or(anynote_core::tr!("document_editor.select_editable_text"))?;
            transactions.push(
                content
                    .format(
                        start - leaf.logical.start..end - leaf.logical.start,
                        TextUnit::Utf8,
                        format.clone(),
                        self.millis(),
                    )
                    .map_err(error)?,
            );
        }
        if transactions.is_empty() {
            return Err(anynote_core::tr!("document_editor.select_editable_text").into());
        }
        let (anchor, head) = (self.anchor, self.head);
        let tx = Transaction::combine(
            self.editor.document().generation(),
            transactions,
            EditKind::Format,
            self.millis(),
        )
        .map_err(error)?;
        let preview = Document::new(tx.source_after(self.editor.document()).map_err(error)?);
        let projection = Projection::new(&preview, 0, 0);
        self.apply(tx.with_selection(Selection::new(
            self.editor.document().generation(),
            Position::new(projection.source_at(anchor), Affinity::Before),
            Position::new(projection.source_at(head), Affinity::After),
        )))
    }
    pub fn toggle_task(&mut self, ix: usize, checked: bool) -> Result<()> {
        let leaf = &self.projection.leaves[ix];
        let (path, _) = leaf
            .task
            .as_ref()
            .ok_or(anynote_core::tr!("document_editor.task_item_not_found"))?;
        let tx = self
            .structure(leaf)?
            .set_checked(path, checked, self.millis())
            .map_err(error)?;
        self.apply(tx)
    }
    pub fn move_horizontal(&mut self, backward: bool, extend: bool, word: bool) -> Result<()> {
        let text = &self.projection.text;
        let next = if !extend && !self.range().is_empty() {
            if backward {
                self.range().start
            } else {
                self.range().end
            }
        } else if word {
            let positions = text
                .unicode_word_indices()
                .flat_map(|(ix, w)| [ix, ix + w.len()])
                .collect::<Vec<_>>();
            if backward {
                positions
                    .into_iter()
                    .filter(|p| *p < self.head)
                    .max()
                    .unwrap_or(0)
            } else {
                positions
                    .into_iter()
                    .find(|p| *p > self.head)
                    .unwrap_or(text.len())
            }
        } else {
            let r = deletion_range(text, self.head, backward).map_err(error)?;
            if backward { r.start } else { r.end }
        };
        self.select(if extend { self.anchor } else { next }, next)
    }
    pub fn begin_or_update_composition(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Range<usize>,
    ) -> Result<()> {
        anynote_editor::selection::byte_range(text, selected.clone(), TextUnit::Utf8)
            .map_err(error)?;
        if self.composition.is_none() {
            let range = range.unwrap_or_else(|| self.range());
            anynote_editor::selection::byte_range(
                &self.projection.text,
                range.clone(),
                TextUnit::Utf8,
            )
            .map_err(error)?;
            let (ix, start) = self.projection.at(range.start);
            let (last, end) = self.projection.at(range.end);
            if ix != last {
                self.prepare_replace_across(ix, start, last, end, text)?;
            } else {
                self.prepare_replace(ix, start..end, text)?;
            }
            if range != self.range() {
                self.select(range.start, range.end)?;
            }
            let token = self
                .editor
                .begin_composition(
                    self.editor.document().generation(),
                    self.editor.selection().range(),
                    TextUnit::Utf8,
                )
                .map_err(error)?;
            self.composition = Some(Composition {
                token,
                range,
                leaf: ix,
                last_leaf: last,
                local_start: start,
                local_end: end,
            });
        }
        let composition = self.composition.as_ref().unwrap();
        self.editor
            .update_composition(composition.token, text.into(), selected, TextUnit::Utf8)
            .map_err(error)
    }
    pub fn commit_composition(&mut self, text: Option<&str>) -> Result<()> {
        let c = self
            .composition
            .as_ref()
            .ok_or(anynote_core::tr!("document_editor.no_active_composition"))?;
        let text = text.unwrap_or_else(|| self.editor.composition().unwrap().text());
        let tx = if c.leaf == c.last_leaf {
            self.prepare_replace(c.leaf, c.local_start..c.local_end, text)?
        } else {
            self.prepare_replace_across(c.leaf, c.local_start, c.last_leaf, c.local_end, text)?
        };
        self.editor
            .commit_composition_transaction(c.token, tx)
            .map_err(error)?;
        self.composition = None;
        self.pending_task = None;
        self.pending_after = None;
        self.refresh();
        Ok(())
    }
    pub fn cancel_composition(&mut self) -> Result<()> {
        if let Some(c) = &self.composition {
            self.editor.cancel_composition(c.token).map_err(error)?;
        }
        self.composition = None;
        Ok(())
    }
    pub fn display_text(&self) -> String {
        if self.composition.is_none() {
            return self.projection.text.clone();
        }
        let mut text = String::new();
        for ix in 0..self.projection.leaves.len() {
            if ix > 0 {
                text.push('\n');
            }
            text.push_str(&self.display_leaf_text(ix));
        }
        text
    }
    pub fn composing_leaf(&self, ix: usize) -> bool {
        self.composition
            .as_ref()
            .is_some_and(|c| (c.leaf..=c.last_leaf).contains(&ix))
    }
    pub fn display_leaf_text(&self, ix: usize) -> Cow<'_, str> {
        let text = &self.projection.leaves[ix].text;
        let Some(c) = self
            .composition
            .as_ref()
            .filter(|_| self.composing_leaf(ix))
        else {
            return Cow::Borrowed(text);
        };
        if ix == c.leaf {
            let mut text = text[..c.local_start].to_owned();
            text.push_str(self.editor.composition().unwrap().text());
            if ix == c.last_leaf {
                text.push_str(&self.projection.leaves[ix].text[c.local_end..]);
            }
            Cow::Owned(text)
        } else if ix == c.last_leaf {
            Cow::Borrowed(&text[c.local_end..])
        } else {
            Cow::Borrowed("")
        }
    }
    pub fn display_leaf_start(&self, ix: usize) -> usize {
        let start = self.projection.leaves[ix].logical.start;
        let Some(c) = self.composition.as_ref().filter(|c| ix > c.leaf) else {
            return start;
        };
        let inserted = self.editor.composition().unwrap().text().len();
        // Keep the frozen containers (including table cells) until commit. Their
        // separators belong to surrounding text, never to the IME marked range.
        if ix <= c.last_leaf {
            c.range.start + inserted + ix - c.leaf
        } else {
            start - c.range.len() + c.last_leaf - c.leaf + inserted
        }
    }
    pub fn display_at(&self, offset: usize) -> (usize, usize) {
        if self.composition.is_none() {
            return self.projection.at(offset);
        }
        for ix in 0..self.projection.leaves.len() {
            let start = self.display_leaf_start(ix);
            let length = self.display_leaf_text(ix).len();
            if offset <= start + length || ix + 1 == self.projection.leaves.len() {
                return (ix, offset.saturating_sub(start).min(length));
            }
        }
        unreachable!("projection always contains a leaf")
    }
    pub fn display_selection(&self) -> Range<usize> {
        if let Some(c) = &self.composition {
            let selection = self.editor.composition().unwrap().selection();
            c.range.start + selection.start..c.range.start + selection.end
        } else {
            self.range()
        }
    }
    pub fn display_head(&self) -> usize {
        if self.composition.is_some() {
            self.display_selection().end
        } else {
            self.head
        }
    }
    pub fn selected_markdown(&self) -> Option<String> {
        let range = self.range();
        if range == (0..self.projection.text.len()) {
            return Some(self.editor.document().source().into());
        }
        let (ix, start) = self.projection.at(range.start);
        let (last, end) = self.projection.at(range.end);
        if ix != last {
            let (structure, start_path, end_path) = self.range_structure(ix, last).ok()?;
            return structure
                .copy_between((&start_path, start), (&end_path, end))
                .ok();
        }
        let leaf = &self.projection.leaves[ix];
        let id = leaf.id.block?;
        if matches!(leaf.kind, NodeKind::Atom | NodeKind::Rule)
            && start == 0
            && end == leaf.text.len()
        {
            return Some(self.editor.document().source()[leaf.span.clone()].into());
        }
        InlineContent::for_block(self.editor.document(), id)
            .ok()?
            .into_iter()
            .find(|c| c.span().start >= leaf.span.start && c.span().end <= leaf.span.end)?
            .copy_markdown(start..end, TextUnit::Utf8)
            .ok()
    }

    pub fn source_edit(&mut self, range: Range<usize>, replacement: &str) -> Result<()> {
        self.pending_task = None;
        self.pending_after = None;
        self.editor
            .replace(
                TextRange::new(self.editor.document().generation(), range, TextUnit::Utf8),
                replacement,
                EditKind::Source,
                self.millis(),
            )
            .map_err(error)?;
        self.refresh();
        Ok(())
    }
    pub fn utf16_range(&self, range: Range<usize>) -> Result<Range<usize>> {
        native_byte_range(&self.display_text(), range)
    }
}

// Native platforms may request a UTF-16 range through the middle of a surrogate
// pair. Round nonempty ranges outward; keep a caret at the preceding scalar.
pub(super) fn native_byte_range(text: &str, range: Range<usize>) -> Result<Range<usize>> {
    if range.start > range.end {
        return Err(anynote_core::tr!("document_editor.invalid_input_range").into());
    }
    let mut units = 0;
    let mut start = 0;
    let mut end = 0;
    for (byte, ch) in text.char_indices() {
        if units <= range.start {
            start = byte;
        }
        if units < range.end {
            end = byte + ch.len_utf8();
        }
        units += ch.len_utf16();
    }
    if range.start >= units {
        start = text.len();
    }
    Ok(if range.is_empty() {
        start..start
    } else {
        start..end
    })
}
