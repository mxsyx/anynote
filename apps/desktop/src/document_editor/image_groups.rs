use super::grid_picker::GridPicker;
use super::*;
use anynote_editor::{
    image_group::{self, ImageGroupLayout},
    model::BlockId,
};
use gpui_kit::component::menu::{ContextMenuExt, PopupMenuItem};
use std::collections::HashSet;
use uuid::Uuid;

pub(super) struct ImageGridEditor {
    block: BlockId,
}

#[derive(IntoElement)]
struct GridLayout {
    rows: u16,
    columns: u16,
    children: Vec<AnyElement>,
}

impl RenderOnce for GridLayout {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .id("image-grid")
            .test_support()
            .w_full()
            .grid()
            .grid_rows(self.rows)
            .grid_cols(self.columns)
            .gap_2()
            .aspect_ratio(self.columns as f32 / self.rows as f32)
            .children(self.children)
    }
}

impl DocumentEditor {
    pub(super) fn image_selection_key(
        &mut self,
        key: &str,
        modifiers: Modifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let current = self.state.projection.leaves[self.state.projection.at(self.state.head).0]
            .id
            .block;
        if key == "space"
            && modifiers == Modifiers::default()
            && let Some(block) = current.and_then(|id| self.state.editor.document().block(id))
            && anynote_editor::image::parse(&self.source()[block.span()]).is_some()
        {
            self.select_images(block.id(), modifiers, window, cx);
            return true;
        }
        if modifiers.shift && matches!(key, "up" | "down") && self.images.selected.is_some() {
            let images = self
                .state
                .editor
                .document()
                .blocks()
                .iter()
                .filter(|block| {
                    anynote_editor::image::parse(&self.source()[block.span()]).is_some()
                })
                .map(|block| block.id())
                .collect::<Vec<_>>();
            if let Some(ix) = images.iter().position(|id| Some(*id) == current) {
                let next = if key == "up" {
                    ix.saturating_sub(1)
                } else {
                    (ix + 1).min(images.len() - 1)
                };
                self.select_images(images[next], modifiers, window, cx);
                return true;
            }
        }
        false
    }
    pub(super) fn select_images(
        &mut self,
        block: BlockId,
        modifiers: Modifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_composing() {
            return;
        }
        let anchor = self.images.selected;
        let mut selected = self.images.selected_blocks.clone();
        if modifiers.shift {
            let blocks = self.state.editor.document().blocks();
            let start = blocks.iter().position(|b| Some(b.id()) == anchor);
            let end = blocks.iter().position(|b| b.id() == block);
            if let (Some(start), Some(end)) = (start, end) {
                selected = blocks[start.min(end)..=start.max(end)]
                    .iter()
                    .filter(|b| anynote_editor::image::parse(&self.source()[b.span()]).is_some())
                    .map(|b| b.id())
                    .collect();
            } else {
                selected.insert(block);
            }
        } else if modifiers.platform || modifiers.control {
            if !selected.remove(&block) {
                selected.insert(block);
            }
        } else {
            selected = HashSet::from([block]);
        }
        self.select_image(block, window, cx);
        self.images.selected = if selected.is_empty() {
            None
        } else if modifiers.shift {
            anchor.or(Some(block))
        } else if !selected.contains(&block) {
            self.state
                .editor
                .document()
                .blocks()
                .iter()
                .find(|block| selected.contains(&block.id()))
                .map(|block| block.id())
        } else {
            Some(block)
        };
        self.images.selected_blocks = selected;
        cx.notify();
    }

    pub(super) fn image_group_menu(
        menu: PopupMenu,
        owner: WeakEntity<Self>,
        window: &mut Window,
        cx: &mut Context<PopupMenu>,
    ) -> PopupMenu {
        let selected = owner
            .read_with(cx, |this, _| {
                this.images
                    .selected_blocks
                    .iter()
                    .copied()
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if selected.len() < 2 {
            return menu;
        }
        menu.submenu(
            anynote_core::tr!("document_editor.image_group.group"),
            window,
            cx,
            move |menu, window, cx| {
                Self::image_grid_menu(menu, owner.clone(), selected.clone(), None, window, cx)
            },
        )
        .separator()
    }

    fn image_grid_menu(
        menu: PopupMenu,
        owner: WeakEntity<Self>,
        selected: Vec<BlockId>,
        existing: Option<BlockId>,
        window: &mut Window,
        cx: &mut Context<PopupMenu>,
    ) -> PopupMenu {
        let Some((generation, rows, columns, count)) = owner
            .read_with(cx, |this, _| {
                let document = this.state.editor.document();
                let group = existing
                    .and_then(|id| document.block(id))
                    .and_then(|block| image_group::parse(&this.source()[block.span()]));
                let count = group
                    .as_ref()
                    .map_or(selected.len(), |group| group.images().len());
                let ImageGroupLayout::Grid { rows, columns } = group.as_ref().map_or(
                    ImageGroupLayout::Grid {
                        rows: count.div_ceil(2) as u16,
                        columns: 2,
                    },
                    |group| group.layout(),
                );
                (
                    document.generation(),
                    rows as usize,
                    columns as usize,
                    count,
                )
            })
            .ok()
        else {
            return menu;
        };
        let picker = cx.new(|cx| {
            GridPicker::new(
                "image-grid",
                anynote_core::tr!("document_editor.image_group.grid"),
                (rows, columns),
                count,
                move |rows, columns, window, cx| {
                    let _ = owner.update(cx, |this, cx| {
                        if this.state.editor.document().generation() == generation {
                            this.apply_image_group(
                                &selected,
                                existing,
                                ImageGroupLayout::Grid {
                                    rows: rows as u16,
                                    columns: columns as u16,
                                },
                                window,
                                cx,
                            );
                            this.focus.focus(window, cx);
                        }
                    });
                },
                cx,
            )
        });
        GridPicker::menu(menu, picker, window, cx)
    }

    pub(super) fn group_images(
        &mut self,
        selected: &[BlockId],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let layout = ImageGroupLayout::Grid {
            rows: selected.len().div_ceil(2) as u16,
            columns: 2,
        };
        self.apply_image_group(selected, None, layout, window, cx);
    }

    fn apply_image_group(
        &mut self,
        selected: &[BlockId],
        existing: Option<BlockId>,
        layout: ImageGroupLayout,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_composing() {
            return;
        }
        let document = self.state.editor.document();
        let start = document
            .blocks()
            .iter()
            .find(|block| existing == Some(block.id()) || selected.contains(&block.id()))
            .map(|block| block.span().start);
        let millis = self.state.millis();
        let result = if let Some(id) = existing {
            image_group::set_layout(document, id, layout, millis)
        } else {
            image_group::group(document, selected, layout, millis)
        }
        .map_err(|_| anynote_core::tr!("document_editor.image_group.invalid").into())
        .and_then(|tx| self.state.apply(tx));
        let done = result.is_ok();
        self.changed(result, window, cx);
        if done
            && let Some(block) = self
                .state
                .editor
                .document()
                .blocks()
                .iter()
                .find(|block| Some(block.span().start) == start)
                .map(|block| block.id())
        {
            self.select_image_grid(block, window, cx);
        }
    }

    fn select_image_grid(&mut self, block: BlockId, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_composing() {
            return;
        }
        if self
            .images
            .grid
            .as_ref()
            .is_some_and(|grid| grid.block == block)
        {
            return;
        }
        let Some(_) = self
            .state
            .editor
            .document()
            .block(block)
            .and_then(|block| image_group::parse(&self.source()[block.span()]))
        else {
            return;
        };
        self.select_image(block, window, cx);
        self.images.selected = None;
        self.images.selected_blocks.clear();
        self.images.grid = Some(ImageGridEditor { block });
        self.layout.remeasure();
        cx.notify();
    }

    fn split_image_grid(&mut self, block: BlockId, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_composing() {
            return;
        }
        let result = image_group::split(self.state.editor.document(), block, self.state.millis())
            .map_err(|_| anynote_core::tr!("document_editor.image_group.invalid").into())
            .and_then(|tx| self.state.apply(tx));
        self.changed(result, window, cx);
        self.focus.focus(window, cx);
    }

    pub(super) fn render_image_group(
        &mut self,
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let leaf = &self.state.projection.leaves[ix];
        let block = leaf.id.block?;
        let group = image_group::parse(&self.source()[leaf.span.clone()])?;
        let key = self.keys[ix];
        let selected = self
            .images
            .grid
            .as_ref()
            .is_some_and(|grid| grid.block == block);
        let mut children = Vec::with_capacity(group.images().len());
        for image in group.images() {
            let resource = Uuid::parse_str(&image.resource).ok()?;
            let preview = self
                .render_resource_preview_sized(
                    resource,
                    image.alt.clone(),
                    images::PreviewSize::Cell,
                    window,
                    cx,
                )?
                .0;
            children.push(
                div()
                    .min_w_0()
                    .min_h_0()
                    .size_full()
                    .overflow_hidden()
                    .child(preview)
                    .into_any_element(),
            );
        }
        let ImageGroupLayout::Grid { rows, columns } = group.layout();
        let content = div()
            .id(("select-image-grid", key))
            .test_support()
            .role(Role::Group)
            .aria_label(anynote_core::tr!("document_editor.image_group.grid"))
            .aria_selected(selected)
            .relative()
            .w_full()
            .child(GridLayout {
                rows,
                columns,
                children,
            })
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, cx| {
                        if selected {
                            window.paint_quad(outline(
                                bounds,
                                cx.theme().primary,
                                BorderStyle::Solid,
                            ));
                        }
                    },
                )
                .absolute()
                .inset_0()
                .size_full(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    this.select_image_grid(block, window, cx);
                    this.focus.focus(window, cx);
                    cx.stop_propagation();
                }),
            );
        let owner = cx.weak_entity();
        Some(
            div()
                .id(("image-group", key))
                .test_support()
                .w_full()
                .px(super::content_padding(window))
                .py_2()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(content)
                .context_menu(move |menu, window, cx| {
                    let _ = owner.update(cx, |this, cx| this.select_image_grid(block, window, cx));
                    let layout_owner = owner.clone();
                    let owner = owner.clone();
                    menu.submenu(
                        anynote_core::tr!("document_editor.image_group.grid"),
                        window,
                        cx,
                        move |menu, window, cx| {
                            Self::image_grid_menu(
                                menu,
                                layout_owner.clone(),
                                vec![],
                                Some(block),
                                window,
                                cx,
                            )
                        },
                    )
                    .separator()
                    .item(
                        PopupMenuItem::new(anynote_core::tr!("document_editor.image_group.split"))
                            .on_click(move |_, window, cx| {
                                let _ = owner.update(cx, |this, cx| {
                                    this.split_image_grid(block, window, cx)
                                });
                            }),
                    )
                })
                .into_any_element(),
        )
    }
}
