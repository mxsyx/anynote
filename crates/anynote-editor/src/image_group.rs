//! Image groups remain a single opaque document block and one history operation.
use crate::{
    image::{self, ImageBlock},
    model::{BlockId, Document},
    source::SourceError,
    transaction::{EditKind, Patch, Transaction},
};
use anynote_core::protocol::markdown::parse_blocks;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ImageGroupLayout {
    Grid { rows: u16, columns: u16 },
}

impl ImageGroupLayout {
    pub fn fits(self, count: usize) -> bool {
        match self {
            Self::Grid { rows, columns } => {
                (1..=32).contains(&rows)
                    && (1..=32).contains(&columns)
                    && usize::from(rows) * usize::from(columns) >= count
                    && count >= 2
            }
        }
    }
}

pub struct ImageGroup {
    layout: ImageGroupLayout,
    images: Vec<ImageBlock>,
}

impl ImageGroup {
    pub fn layout(&self) -> ImageGroupLayout {
        self.layout
    }
    pub fn images(&self) -> &[ImageBlock] {
        &self.images
    }
}

pub fn parse(source: &str) -> Option<ImageGroup> {
    let blocks = parse_blocks(source);
    if blocks.len() != 1 {
        return None;
    }
    let directive = blocks[0].directive()?;
    if directive.attrs().get("type")? != "core.image.group"
        || directive.attrs().get("version")? != "1"
        || directive.attrs().get("id")?.is_empty()
    {
        return None;
    }
    let data = directive.data()?;
    let layout: ImageGroupLayout = serde_json::from_value(data.get("layout")?.clone()).ok()?;
    let items = data.get("images")?.as_array()?;
    if !layout.fits(items.len()) {
        return None;
    }
    let images = items
        .iter()
        .map(image::parse_data)
        .collect::<Option<Vec<_>>>()?;
    Some(ImageGroup { layout, images })
}

pub fn group(
    document: &Document,
    selected: &[BlockId],
    layout: ImageGroupLayout,
    millis: u64,
) -> Result<Transaction, SourceError> {
    let blocks = document
        .blocks()
        .iter()
        .filter(|block| selected.contains(&block.id()))
        .collect::<Vec<_>>();
    if blocks.len() != selected.len() || !layout.fits(blocks.len()) {
        return Err(SourceError::InvalidRange);
    }
    let mut images = Vec::with_capacity(blocks.len());
    for block in &blocks {
        let source = &document.source()[block.span()];
        let image = image::parse(source).ok_or(SourceError::InvalidDirective)?;
        let parts = parse_blocks(source);
        let data = parts[0]
            .directive()
            .and_then(|d| d.data())
            .cloned()
            .unwrap_or_else(|| {
                let mut data = json!({"resourceId": image.resource, "alt": image.alt});
                if let Some(title) = image.title {
                    data["title"] = json!(title);
                }
                data
            });
        images.push(data);
    }
    let id = images[0]["resourceId"]
        .as_str()
        .ok_or(SourceError::InvalidDirective)?;
    let nl = if document.source().contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let data = json!({"layout": layout, "images": images});
    let replacement = format!(
        ":::anynote{{type=\"core.image.group\" version=\"1\" id=\"{id}\"}}{nl}{data}{nl}:::"
    );
    let mut patches: Vec<Patch> = Vec::new();
    for (ix, block) in blocks.iter().enumerate() {
        let mut span = block.span();
        span.end = span.start
            + document.source()[span.clone()]
                .trim_end_matches(['\r', '\n'])
                .len();
        if ix > 0 {
            let previous = document
                .blocks()
                .iter()
                .take_while(|other| other.id() != block.id())
                .last();
            if let Some(previous) = previous.filter(|previous| selected.contains(&previous.id()))
                && document.source()[previous.span().end..span.start]
                    .trim()
                    .is_empty()
            {
                span.start = previous.span().start
                    + document.source()[previous.span()]
                        .trim_end_matches(['\r', '\n'])
                        .len();
            }
        }
        let mut inserted = if ix == 0 {
            replacement.clone()
        } else {
            String::new()
        };
        // Transactions require separated ranges; adjacent selected images share one patch.
        if let Some(previous) = patches.pop_if(|previous| previous.range().end == span.start) {
            span.start = previous.range().start;
            inserted.insert_str(0, previous.inserted());
        }
        patches.push(Patch::new(span.clone(), &document.source()[span], inserted));
    }
    Ok(Transaction::new(
        document.generation(),
        patches,
        EditKind::Format,
        millis,
    ))
}

pub fn set_layout(
    document: &Document,
    id: BlockId,
    layout: ImageGroupLayout,
    millis: u64,
) -> Result<Transaction, SourceError> {
    let block = document.block(id).ok_or(SourceError::Stale)?;
    let source = &document.source()[block.span()];
    let group = parse(source).ok_or(SourceError::InvalidDirective)?;
    if !layout.fits(group.images.len()) {
        return Err(SourceError::InvalidRange);
    }
    let parts = parse_blocks(source);
    let directive = parts[0].directive().ok_or(SourceError::InvalidDirective)?;
    let mut data: Value = directive
        .data()
        .ok_or(SourceError::InvalidDirective)?
        .clone();
    data["layout"] = json!(layout);
    let span = directive.payload_span();
    let old = &source[span.clone()];
    let trailing = &old[old.trim_end_matches([' ', '\t', '\r', '\n']).len()..];
    Ok(Transaction::new(
        document.generation(),
        vec![Patch::new(
            block.span().start + span.start..block.span().start + span.end,
            old,
            format!("{data}{trailing}"),
        )],
        EditKind::Format,
        millis,
    ))
}

pub fn split(document: &Document, id: BlockId, millis: u64) -> Result<Transaction, SourceError> {
    let block = document.block(id).ok_or(SourceError::Stale)?;
    let source = &document.source()[block.span()];
    parse(source).ok_or(SourceError::InvalidDirective)?;
    let parts = parse_blocks(source);
    let data = parts[0]
        .directive()
        .and_then(|d| d.data())
        .ok_or(SourceError::InvalidDirective)?;
    let images = data["images"]
        .as_array()
        .ok_or(SourceError::InvalidDirective)?;
    let nl = if document.source().contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut replacements = Vec::with_capacity(images.len());
    for image in images {
        let mut data = image
            .as_object()
            .ok_or(SourceError::InvalidDirective)?
            .clone();
        data.remove("width");
        data.insert("fullWidth".into(), json!(true));
        let data = Value::Object(data);
        let resource = data["resourceId"]
            .as_str()
            .ok_or(SourceError::InvalidDirective)?;
        replacements.push(format!(
            ":::anynote{{type=\"core.image\" version=\"1\" id=\"{resource}\"}}{nl}{}{nl}:::",
            data
        ));
    }
    let trailing = &source[source.trim_end_matches(['\r', '\n']).len()..];
    Ok(Transaction::new(
        document.generation(),
        vec![Patch::new(
            block.span(),
            source,
            replacements.join(&format!("{nl}{nl}")) + trailing,
        )],
        EditKind::Format,
        millis,
    ))
}
