use super::*;
use anynote_core::protocol::text_style::{StyleProperty, TextStyle};

impl DocumentEditor {
    pub(super) fn styled_mark(
        &self,
        mut mark: TextMark,
        style: &TextStyle,
        kind: &NodeKind,
    ) -> TextMark {
        let heading_scale = match kind {
            NodeKind::Heading(1) => 1.8,
            NodeKind::Heading(2) => 4. / 3.,
            NodeKind::Heading(3) => 17. / 15.,
            NodeKind::Heading(5) => 14. / 15.,
            NodeKind::Heading(6) => 13. / 15.,
            _ => 1.,
        };
        for property in style.properties() {
            mark = match property {
                StyleProperty::Underline => mark.underline(),
                StyleProperty::Font(font) => mark.with_font_family(font.clone()),
                StyleProperty::Size(size) => mark.with_font_size_scale(
                    f32::from(*size) * 4. / 3. / self.appearance.body_font_size / heading_scale,
                ),
                StyleProperty::Color(color) => mark.with_foreground(rgb(*color).into()),
                StyleProperty::Highlight(color) => mark.highlight(rgb(*color).into()),
                _ => mark,
            };
        }
        mark
    }

    pub(super) fn paragraph_style(&self, ix: usize) -> (f32, TextAlign, f32) {
        let leaf = &self.state.projection.leaves[ix];
        let alignment = match leaf.alignment {
            markdown::mdast::AlignKind::Center => TextAlign::Center,
            markdown::mdast::AlignKind::Right => TextAlign::Right,
            _ => TextAlign::Left,
        };
        let mut result = (1.75, alignment, 0.);
        let style = if leaf.text.is_empty() && ix == self.state.projection.at(self.state.head).0 {
            Some(self.state.marks.style())
        } else {
            leaf.runs.first().map(|r| r.marks().style())
        };
        if let Some(style) = style {
            for property in style.properties() {
                match property {
                    StyleProperty::LineHeight(height) => result.0 = f32::from(*height) / 100.,
                    StyleProperty::Align(align) => {
                        result.1 = match align.as_str() {
                            "center" => TextAlign::Center,
                            "right" => TextAlign::Right,
                            _ => TextAlign::Left,
                        }
                    }
                    StyleProperty::Indent(indent) => result.2 = f32::from(*indent) * 2.,
                    _ => {}
                }
            }
        }
        result
    }
}
