use super::*;
use anynote_editor::math::{Formula, block_source, inline_source};
use gpui_kit::base::text::{
    InlineElement, InlineRenderContext, MarkdownExtensions, MarkdownNode, MarkdownParseContext,
    MarkdownPlugin, markdown_ast,
};
use gpui_kit::component::input::{Textarea, TextareaState};
use std::{
    ops::Range,
    sync::{Arc, OnceLock},
};

type MathKey = (String, bool);
type GraphicResult = std::result::Result<Arc<Graphic>, String>;

#[derive(Default)]
pub(super) struct MathState {
    generation: Option<u64>,
    formulas: Vec<Formula>,
    graphics: HashMap<MathKey, GraphicResult>,
    task: Option<Task<()>>,
}

pub(super) struct FormulaEditor {
    pub(super) input: Entity<TextareaState>,
    range: Range<usize>,
    generation: u64,
    display: bool,
    inserting: bool,
    table: bool,
    prefix: String,
    newline: String,
    error: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::typeset;

    #[test]
    fn renders_fractions_matrices_and_aligned_equations() {
        for (latex, display) in [
            (r"E = mc^2", false),
            (r"\frac{-b \pm \sqrt{b^2 - 4ac}}{2a}", true),
            (r"\begin{pmatrix}a & b \\ c & d\end{pmatrix}", true),
            (r"\begin{aligned}a &= b+c \\ d &= e+f\end{aligned}", true),
            (r"\int_0^1 x^2\,dx = \frac{1}{3}", true),
        ] {
            let graphic = typeset(latex, display).unwrap_or_else(|e| panic!("{latex}: {e}"));
            assert!(graphic.width > 0. && graphic.height > 0.);
            assert!(graphic.baseline >= 0. && graphic.baseline <= graphic.height);
            let tree = resvg::usvg::Tree::from_data(&graphic.svg, &resvg::usvg::Options::default())
                .unwrap();
            let mut pixels = resvg::tiny_skia::Pixmap::new(800, 200).unwrap();
            resvg::render(
                &tree,
                resvg::tiny_skia::Transform::identity(),
                &mut pixels.as_mut(),
            );
            assert!(pixels.pixels().iter().any(|pixel| pixel.alpha() > 0));
        }
        assert!(typeset(r"\frac{", false).is_err());
        assert!(typeset("", false).is_err());
        assert!(typeset(&"x".repeat(8193), false).is_err());
    }
}

#[cfg(all(test, feature = "ui-tests"))]
mod ui {
    use super::*;
    use core::prelude::v1::test;
    use gpui_kit::test::{TestEventExt, TestQueryExt, TestWindowExt};

    #[gpui_kit::test]
    fn inserts_math_from_typed_fence_and_copies_latex(cx: &mut TestAppContext) {
        let (handle, editor) = cx.update(|cx| {
            gpui_kit::init(cx);
            install_actions(cx);
            gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
                cx.new(|cx| DocumentEditor::new(String::new(), window, cx))
            })
            .unwrap()
        });
        cx.update_window(handle, |_, window, cx| {
            window.input("$$", cx);
            window.press("enter", cx);
            let point = window.find_by_label("LaTeX").bounds().center();
            window.pointer_down(point, MouseButton::Left, cx);
            window.pointer_up(point, MouseButton::Left, cx);
            window.input(r"\frac{1}{2}", cx);
            window.click("apply-math", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, window, cx| {
            assert_eq!(editor.read(cx).math.formulas.len(), 1);
            assert!(editor.read(cx).math.formulas[0].is_display());
            window.press("secondary-a", cx);
            window.press("secondary-c", cx);
            assert!(
                cx.read_from_clipboard()
                    .unwrap()
                    .text()
                    .unwrap()
                    .contains("$$\n\\frac{1}{2}\n$$")
            );
            window.press("secondary-z", cx);
            assert_eq!(editor.read(cx).text(), "$$");
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn inline_formula_before_bold_text_has_a_rendered_edit_target(cx: &mut TestAppContext) {
        let (handle, _) = cx.update(|cx| {
            gpui_kit::init(cx);
            install_actions(cx);
            gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
                cx.new(|cx| DocumentEditor::new("$x$**bold**".into(), window, cx))
            })
            .unwrap()
        });
        cx.run_until_parked();
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.click(("math-formula", 0usize), cx);
            window.render_frame(cx);
            assert!(window.try_find_by_label("LaTeX").is_some());
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn math_click_edit_validation_cancel_and_undo(cx: &mut TestAppContext) {
        let original = "Before $x^2$ after\n\n$$\n\\frac{1}{2}\n$$";
        let (handle, editor) = cx.update(|cx| {
            gpui_kit::init(cx);
            install_actions(cx);
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                        Default::default(),
                        size(px(900.), px(700.)),
                    ))),
                    ..Default::default()
                },
                cx,
                |window, cx| cx.new(|cx| DocumentEditor::new(original.into(), window, cx)),
            )
            .unwrap()
        });
        cx.run_until_parked();
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.click(("math-formula", 7usize), cx);
            window.render_frame(cx);
            let point = window.find_by_label("LaTeX").bounds().center();
            window.pointer_down(point, MouseButton::Left, cx);
            window.pointer_up(point, MouseButton::Left, cx);
            window.press("secondary-a", cx);
            window.input(r"\frac{", cx);
            window.click("apply-math", cx);
            assert!(window.try_find("math-error").is_some());
            assert_eq!(editor.read(cx).source(), original);
            let point = window.find_by_label("LaTeX").bounds().center();
            window.pointer_down(point, MouseButton::Left, cx);
            window.pointer_up(point, MouseButton::Left, cx);
            window.press("secondary-a", cx);
            window.input(r"\sqrt{x}", cx);
            window.click("apply-math", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, window, cx| {
            assert!(editor.read(cx).source().contains(r"$\sqrt{x}$"));
            assert_eq!(editor.read(cx).undo_steps(), 1);
            window.press("secondary-z", cx);
            assert_eq!(editor.read(cx).source(), original);
            window.click(("math-formula", 7usize), cx);
            window.render_frame(cx);
            window.press("escape", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, window, cx| {
            assert_eq!(editor.read(cx).source(), original);
            assert!(editor.read(cx).focus.is_focused(window));
        })
        .unwrap();
    }
}

struct Graphic {
    svg: Vec<u8>,
    width: f32,
    height: f32,
    baseline: f32,
}

fn typeset(latex: &str, display: bool) -> GraphicResult {
    if latex.len() > 8192 || latex.trim().is_empty() {
        return Err("Formula is empty or exceeds 8192 bytes".into());
    }
    static FONT: OnceLock<std::result::Result<latex_rust::MathFont, String>> = OnceLock::new();
    let font = FONT
        .get_or_init(|| latex_rust::MathFont::stix_two_math().map_err(|e| e.to_string()))
        .as_ref()
        .map_err(Clone::clone)?;
    let ast = latex_rust::parse(latex).map_err(|e| e.to_string())?;
    let style = if display {
        latex_rust::MathStyle::Display
    } else {
        latex_rust::MathStyle::Text
    };
    let tree = latex_rust::layout(&ast, font, style).map_err(|e| e.to_string())?;
    let options = latex_rust::SvgOptions::new();
    let image =
        latex_rust::render_svg_with_metrics(&tree, font, &options).map_err(|e| e.to_string())?;
    let em = |dim: &latex_rust::Dim| -> std::result::Result<f32, String> {
        dim.to_svg_string()
            .parse::<f32>()
            .map(|n| n / 12.)
            .map_err(|e| e.to_string())
    };
    let width = em(&image.width_pt)?;
    let height = em(&image.height_pt)?;
    let baseline = em(&image.baseline_pt)?;
    if !width.is_finite()
        || !height.is_finite()
        || width <= 0.
        || height <= 0.
        || width > 256.
        || height > 128.
        || image.svg.len() > 2_000_000
    {
        return Err("Formula exceeds the rendering limit".into());
    }
    Ok(Arc::new(Graphic {
        svg: image.svg.into_bytes(),
        width,
        height,
        baseline,
    }))
}

struct FormulaView {
    formula: Formula,
    graphic: Option<GraphicResult>,
    owner: WeakEntity<DocumentEditor>,
}

struct MathPlugin;
impl MarkdownPlugin for MathPlugin {
    fn name(&self) -> &str {
        "anynote.math"
    }
    fn parse(&self, _: &markdown_ast::Node, _: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        None
    }
    fn render_inline(
        &self,
        node: &MarkdownNode,
        context: &InlineRenderContext,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<InlineElement> {
        let view = node.data::<FormulaView>()?;
        let owner = view.owner.clone();
        let source = view.formula.source();
        let mut button = Button::new(("math-formula", source.start))
            .ghost()
            .p_0()
            .h_auto()
            .min_h_0()
            .accessibility_label(format!(
                "{}: {}",
                anynote_core::tr!("document_editor.math.edit"),
                view.formula.latex()
            ))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(move |_, window, cx| {
                let _ = owner.update(cx, |this, cx| {
                    this.edit_formula(Some(source.clone()), false, window, cx)
                });
            });
        let mut baseline = context.font_size();
        match &view.graphic {
            Some(Ok(graphic)) => {
                let available =
                    (window.viewport_size().width - window.rem_size() * 8.).max(window.rem_size());
                let em = context.font_size().min(available / graphic.width);
                baseline = em * graphic.baseline;
                button = button.child(
                    svg()
                        .data(&graphic.svg)
                        .w(em * graphic.width)
                        .h(em * graphic.height)
                        .text_color(context.text_style().color),
                );
            }
            status => {
                button = button.label(view.formula.latex().to_owned());
                if matches!(status, Some(Err(_))) {
                    button = button
                        .text_color(cx.theme().danger)
                        .tooltip(anynote_core::tr!("document_editor.math.invalid"));
                }
            }
        }
        Some(InlineElement::new(button).with_baseline(baseline))
    }
}

pub(super) fn extensions() -> Arc<MarkdownExtensions> {
    static EXTENSIONS: OnceLock<Arc<MarkdownExtensions>> = OnceLock::new();
    EXTENSIONS
        .get_or_init(|| Arc::new(MarkdownExtensions::default().plugin(MathPlugin)))
        .clone()
}

impl DocumentEditor {
    pub(super) fn is_formula(&self, source: Range<usize>) -> bool {
        self.math
            .formulas
            .iter()
            .any(|formula| formula.source() == source)
    }

    pub(super) fn math_at_selection(&self) -> Option<Range<usize>> {
        let range = self.state.range();
        let start = self.state.projection.source_at(range.start);
        let end = self.state.projection.source_at(range.end);
        self.math
            .formulas
            .iter()
            .find(|f| {
                let span = f.source();
                span.start <= start && end <= span.end
            })
            .map(Formula::source)
    }
    pub(super) fn refresh_math(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let generation = self.state.editor.document().generation();
        if self.math.generation == Some(generation) {
            return;
        }
        self.math.generation = Some(generation);
        self.math.formulas = anynote_editor::math::formulas(self.state.editor.document());
        let needed: std::collections::HashSet<_> = self
            .math
            .formulas
            .iter()
            .map(|f| (f.latex().to_owned(), f.is_display()))
            .collect();
        self.math.graphics.retain(|key, _| needed.contains(key));
        let pending: Vec<_> = needed
            .into_iter()
            .filter(|key| !self.math.graphics.contains_key(key))
            .collect();
        self.math.task = None;
        if pending.is_empty() {
            return;
        }
        self.math.task = Some(cx.spawn_in(window, async move |this, cx| {
            let results = cx
                .background_spawn(async move {
                    pending
                        .into_iter()
                        .map(|key| {
                            let graphic = typeset(&key.0, key.1);
                            (key, graphic)
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            let _ = this.update_in(cx, |this, _, cx| {
                if this.math.generation != Some(generation) {
                    return;
                }
                this.math.graphics.extend(results);
                let scroll = this.layout.logical_scroll_top();
                this.layout.reset(this.state.projection.rows.len());
                this.layout.scroll_to(scroll);
                this.view_revision += 1;
                this.geometry.borrow_mut().leaves.clear();
                cx.notify();
            });
        }));
    }

    pub(super) fn formula_node(
        &self,
        source: Range<usize>,
        cx: &Context<Self>,
    ) -> Option<InlineNode> {
        let formula = self
            .math
            .formulas
            .iter()
            .find(|f| f.source() == source)?
            .clone();
        let graphic = self
            .math
            .graphics
            .get(&(formula.latex().to_owned(), formula.is_display()))
            .cloned();
        Some(InlineNode::custom(
            MarkdownNode::new(
                "anynote.math",
                FormulaView {
                    formula,
                    graphic,
                    owner: cx.weak_entity(),
                },
            )
            .text("\u{fffc}"),
        ))
    }

    pub(super) fn edit_formula(
        &mut self,
        source: Option<Range<usize>>,
        display: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_composing() {
            return;
        }
        self.dragging_selection = false;
        self.focus.focus(window, cx);
        let existing = source
            .and_then(|source| self.math.formulas.iter().find(|f| f.source() == source))
            .cloned();
        let display = existing.as_ref().map_or(display, Formula::is_display);
        let leaf = &self.state.projection.leaves[self.state.projection.at(self.state.head).0];
        if existing.is_none()
            && !display
            && !matches!(
                leaf.kind,
                NodeKind::Paragraph | NodeKind::Heading(_) | NodeKind::Cell
            )
        {
            self.error = Some(anynote_core::tr!("document_editor.math.inline_context").into());
            cx.notify();
            return;
        }

        let range = if let Some(formula) = &existing {
            formula.source()
        } else if let Some(start) = self.slash_start.take() {
            self.state.projection.source_at(start)..self.state.projection.source_at(self.state.head)
        } else if display {
            let leaf = &self.state.projection.leaves[self.state.projection.at(self.state.head).0];
            let end = leaf
                .id
                .block
                .and_then(|id| self.state.editor.document().block(id))
                .map_or(leaf.span.end, |b| b.span().end);
            end..end
        } else {
            let selected = self.state.range();
            self.state.projection.source_at(selected.start)
                ..self.state.projection.source_at(selected.end)
        };
        let prefix = if existing.as_ref().is_some_and(Formula::is_display) {
            let line = self.source()[..range.start]
                .rfind('\n')
                .map_or(0, |at| at + 1);
            self.source()[line..range.start].to_owned()
        } else {
            String::new()
        };
        let table = self.state.projection.leaves.iter().any(|leaf| {
            leaf.kind == NodeKind::Cell
                && leaf.span.start <= range.start
                && range.end <= leaf.span.end
        });
        let generation = self.state.editor.document().generation();
        let newline =
            anynote_editor::source::newline_at(self.source(), range.start).unwrap_or("\n");
        let input = cx.new(|cx| {
            let mut state = TextareaState::new(window, cx);
            state.set_value(existing.as_ref().map_or("", Formula::latex), window, cx);
            state
        });
        let editor = FormulaEditor {
            input,
            range,
            generation,
            display,
            inserting: existing.is_none(),
            table,
            prefix,
            newline: newline.to_owned(),
            error: None,
        };
        self.show_insertion_popup(insertion::InsertionPopup::Formula(editor), cx);
    }

    pub(super) fn render_formula_editor(
        &self,
        editor: &FormulaEditor,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .id("formula-editor")
            .test_support()
            .w_80()
            .flex()
            .flex_col()
            .gap_2()
            .child(Textarea::new(&editor.input).h_32().aria_label("LaTeX"))
            .when_some(editor.error.clone(), |view, error| {
                view.child(
                    div()
                        .id("math-error")
                        .role(Role::Alert)
                        .test_support()
                        .text_sm()
                        .text_color(cx.theme().danger)
                        .child(error),
                )
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("cancel-math")
                            .label(anynote_core::tr!("shell.cancel"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.close_insertion_popup(window, cx)
                            })),
                    )
                    .child(
                        Button::new("apply-math")
                            .primary()
                            .label(anynote_core::tr!("shell.apply"))
                            .on_click(
                                cx.listener(|this, _, window, cx| this.apply_formula(window, cx)),
                            ),
                    ),
            )
            .into_any_element()
    }

    fn apply_formula(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(insertion::InsertionPopup::Formula(editor)) = &self.insertion_popup else {
            return;
        };
        if editor.input.update(cx, |input, cx| {
            input.marked_text_range(window, cx).is_some()
        }) {
            return;
        }
        let latex = editor.input.read(cx).value().trim().to_owned();
        let result = if self.state.editor.document().generation() != editor.generation {
            Err(anynote_core::tr!("document_editor.math.changed").to_owned())
        } else if !editor.display && latex.contains(['\r', '\n']) {
            Err(anynote_core::tr!("document_editor.math.single_line").to_owned())
        } else {
            typeset(&latex, editor.display)
                .map_err(|_| anynote_core::tr!("document_editor.math.invalid").to_owned())
        };
        let result = result.and_then(|graphic| {
            let mut replacement = if editor.display {
                block_source(&latex, &editor.newline)
            } else {
                inline_source(&latex)
            };
            if editor.table && !editor.display {
                replacement = replacement.replace('|', "\\|");
            }
            if editor.display && !editor.prefix.is_empty() {
                replacement = replacement.replace(
                    &editor.newline,
                    &format!("{}{}", editor.newline, editor.prefix),
                );
            }
            if editor.display && editor.inserting {
                let newline = &editor.newline;
                replacement = format!("{newline}{newline}{replacement}{newline}{newline}");
            }
            self.math
                .graphics
                .insert((latex, editor.display), Ok(graphic));
            self.state.source_edit(editor.range.clone(), &replacement)
        });
        match result {
            Ok(()) => {
                self.insertion_popup = None;
                self.changed(Ok(()), window, cx);
                self.focus.focus(window, cx);
            }
            Err(error) => {
                if let Some(insertion::InsertionPopup::Formula(editor)) = &mut self.insertion_popup
                {
                    editor.error = Some(error);
                }
                cx.notify();
            }
        }
    }
}
