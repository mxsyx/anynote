use crate::model::Document;
use anynote_core::protocol::rich::{Content, MarkdownNode};
use std::ops::Range;

#[derive(Clone, Debug)]
pub struct Formula {
    source: Range<usize>,
    latex: String,
    display: bool,
}

impl Formula {
    pub fn source(&self) -> Range<usize> {
        self.source.clone()
    }
    pub fn latex(&self) -> &str {
        &self.latex
    }
    pub fn is_display(&self) -> bool {
        self.display
    }
}

pub fn formulas(document: &Document) -> Vec<Formula> {
    let mut result = Vec::new();
    for block in document.blocks() {
        if let Content::Markdown { node, source_base } = block.parsed().content() {
            collect(node, *source_base, &mut result);
        }
    }
    result
}

fn collect(node: &MarkdownNode, base: usize, result: &mut Vec<Formula>) {
    let value = match node {
        MarkdownNode::Math(math) => Some((&math.value, true)),
        MarkdownNode::InlineMath(math) => Some((&math.value, false)),
        _ => None,
    };
    if let Some((latex, display)) = value
        && let Some(position) = node.position()
    {
        result.push(Formula {
            source: base + position.start.offset..base + position.end.offset,
            latex: latex.clone(),
            display,
        });
    }
    for child in node.children().into_iter().flatten() {
        collect(child, base, result);
    }
}

pub fn inline_source(latex: &str) -> String {
    let longest = latex.split(|ch| ch != '$').map(str::len).max().unwrap_or(0);
    let fence = "$".repeat(longest + 1);
    format!("{fence}{latex}{fence}")
}

pub fn block_source(latex: &str, newline: &str) -> String {
    let longest = latex
        .lines()
        .map(|line| line.trim().bytes().take_while(|b| *b == b'$').count())
        .max()
        .unwrap_or(0);
    let fence = "$".repeat(2.max(longest + 1));
    format!(
        "{fence}{newline}{}{newline}{fence}",
        latex.replace("\r\n", "\n").replace('\n', newline)
    )
}
