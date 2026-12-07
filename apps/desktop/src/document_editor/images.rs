use super::*;
use crate::{
    backend_session::BackendSession,
    image::{ImageVersion, ImageView, codec},
};
use anynote_core::{
    backend::Command,
    image::{ImageCommand, ImageScope},
};
use gpui_kit::component::{
    FocusableExt,
    resizable::{HandleEdge, resize_handle},
};
use sha2::{Digest, Sha256};
use std::{
    cell::Cell,
    collections::HashSet,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use uuid::Uuid;

pub(super) enum ImageInput {
    File(PathBuf),
    Bytes(String, Vec<u8>),
}
pub(super) type StagedImages = HashMap<Uuid, (String, Arc<Vec<u8>>)>;

// Keep pointer previews out of the document until release so one gesture is one undo step.
struct ImageResize {
    block: anynote_editor::model::BlockId,
    generation: u64,
    start: Point<Pixels>,
    initial_width: f32,
    max_width: f32,
    width: u32,
}

#[derive(Default)]
pub(super) struct Images {
    pub selected: Option<anynote_editor::model::BlockId>,
    resize: Option<ImageResize>,
    cache: HashMap<Uuid, Entity<ImageView>>,
    observations: HashMap<Uuid, Subscription>,
    queued: HashSet<Uuid>,
    pub previews: HashSet<Uuid>,
    pub active: Option<Entity<ImageView>>,
    subscription: Option<Subscription>,
    task: Option<Task<()>>,
    pub importing: bool,
    pub staged: StagedImages,
    cancel: Arc<AtomicBool>,
}
impl DocumentEditor {
    pub(super) fn reset_images(&mut self, window: &mut Window, cx: &mut App) {
        if let Some(pdf) = self.pdf.take() {
            pdf.update(cx, |v, cx| v.close(cx));
        }
        self.images.cancel.store(true, Ordering::Relaxed);
        if let Some(image) = self.images.active.take() {
            image.update(cx, |v, cx| v.close(window, cx));
        }
        self.images.observations.clear();
        for (_, image) in self.images.cache.drain() {
            image.update(cx, |v, cx| v.close(window, cx));
        }
        if let (Some(save), Some(client)) = (
            &self.state.save,
            cx.try_global::<BackendSession>()
                .map(|s| s.client().clone()),
        ) {
            let _ = client.submit(
                Command::Image(ImageCommand::Release {
                    document: save.base().id().clone(),
                    resources: self.images.staged.keys().copied().collect(),
                }),
                std::time::Duration::from_secs(10),
            );
        }
        self.images = Images::default();
    }
    pub(super) fn choose_images(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.images.importing || self.state.save.is_none() {
            self.error = Some(anynote_core::tr!("document_editor.open_a_saved_note_first").into());
            cx.notify();
            return;
        }
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(anynote_core::tr!("document_editor.insert_images").into()),
        });
        self.images.task = Some(cx.spawn_in(window, async move |this, cx| {
            let result = prompt.await;
            let _ = this.update_in(cx, |this, window, cx| match result {
                Ok(Ok(Some(paths))) => this.import_images(
                    paths.into_iter().map(ImageInput::File).collect(),
                    None,
                    window,
                    cx,
                ),
                Ok(Ok(None)) => {}
                _ => {
                    this.error = Some(
                        anynote_core::tr!("document_editor.could_not_open_image_picker").into(),
                    );
                    cx.notify();
                }
            });
        }));
    }
    pub(super) fn paste_images(
        &mut self,
        item: &ClipboardItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let inputs = item
            .entries()
            .iter()
            .flat_map(|entry| match entry {
                ClipboardEntry::Image(image) => vec![ImageInput::Bytes(
                    format!("clipboard.{}", image.format().extension()),
                    image.bytes().to_vec(),
                )],
                ClipboardEntry::ExternalPaths(paths) => {
                    paths.0.iter().cloned().map(ImageInput::File).collect()
                }
                _ => vec![],
            })
            .collect::<Vec<_>>();
        if inputs.is_empty() {
            false
        } else {
            self.import_images(inputs, None, window, cx);
            true
        }
    }
    pub(super) fn import_images(
        &mut self,
        inputs: Vec<ImageInput>,
        replace: Option<ImageScope>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.images.importing || self.saving || self.is_composing() {
            self.error = Some(
                anynote_core::tr!(
                    "document_editor.wait_for_input_or_saving_to_finish_before_inserting"
                )
                .into(),
            );
            cx.notify();
            return;
        }
        let Some(save) = self.state.save.as_ref() else {
            self.error = Some(anynote_core::tr!("document_editor.open_a_saved_note_first").into());
            cx.notify();
            return;
        };
        if save.retry_needed() {
            self.error =
                Some(anynote_core::tr!("document_editor.resolve_the_save_error_first").into());
            cx.notify();
            return;
        }
        let (epoch, document, generation) = (
            save.epoch(),
            save.base().id().clone(),
            self.state.editor.document().generation(),
        );
        if replace
            .as_ref()
            .is_some_and(|scope| scope.document != document || scope.revision != save.base().head())
        {
            self.error = Some(
                anynote_core::tr!("document_editor.the_image_version_changed_open_it_again").into(),
            );
            cx.notify();
            return;
        }
        let replacing = replace
            .as_ref()
            .and_then(|scope| self.images.staged.get(&scope.resource));
        let staged_count = self.images.staged.len() - usize::from(replacing.is_some());
        if staged_count + inputs.len() > 32 {
            self.error = Some(
                anynote_core::tr!("document_editor.up_to_32_images_can_be_pending_or_retained")
                    .into(),
            );
            cx.notify();
            return;
        }
        let staged_bytes = self
            .images
            .staged
            .values()
            .map(|(_, bytes)| bytes.len())
            .sum::<usize>()
            - replacing.map_or(0, |(_, bytes)| bytes.len());
        let head = self.state.head;
        let anchor = self.state.anchor;
        self.images.importing = true;
        self.images.cancel = Arc::new(AtomicBool::new(false));
        let cancel = self.images.cancel.clone();
        self.images.task = Some(cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    use std::io::Read;
                    if inputs.is_empty() || inputs.len() > 32 {
                        return Err(anynote_core::tr!("document_editor.insert_1_32_images_at_a_time").to_string());
                    }
                    let mut total = staged_bytes;
                    let mut prepared = vec![];
                    for input in inputs {
                        let (name, bytes) = match input {
                            ImageInput::Bytes(name, bytes) => (name, bytes),
                            ImageInput::File(path) => {
                                let file =
                                    std::fs::File::open(&path).map_err(|_| anynote_core::tr!("document_editor.could_not_read_image_file"))?;
                                let meta = file.metadata().map_err(|_| anynote_core::tr!("document_editor.could_not_read_image_details"))?;
                                if !meta.is_file() || meta.len() > codec::MAX_BYTES as u64 {
                                    return Err(anynote_core::tr!("document_editor.the_image_is_empty_is_not_a_file_or").into());
                                }
                                let mut bytes = vec![];
                                file.take(codec::MAX_BYTES as u64 + 1)
                                    .read_to_end(&mut bytes)
                                    .map_err(|_| anynote_core::tr!("document_editor.could_not_read_image"))?;
                                (
                                    path.file_name()
                                        .unwrap_or_default()
                                        .to_string_lossy()
                                        .to_string(),
                                    bytes,
                                )
                            }
                        };
                        total += bytes.len();
                        if total > 100 * 1024 * 1024 {
                            return Err(anynote_core::tr!("document_editor.these_images_exceed_100_mib_in_total").into());
                        }
                        codec::preview(&bytes, 640, &cancel)?;
                        let hash = format!("{:x}", Sha256::digest(&bytes));
                        prepared.push((name, Arc::new(bytes), hash));
                    }
                    Ok(prepared)
                })
                .await;
            let result = result.map(|prepared| {
                prepared
                    .into_iter()
                    .map(|(name, bytes, hash)| {
                        (
                            replace.as_ref().map_or_else(Uuid::new_v4, |s| s.resource),
                            name,
                            bytes,
                            hash,
                        )
                    })
                    .collect::<Vec<_>>()
            });
            let _ = this
                .update_in(cx, |this, window, cx| {
                    this.images.importing = false;
                    let current = this.state.save.as_ref().is_some_and(|s| s.epoch() == epoch)
                        && this.state.editor.document().generation() == generation
                        && this.state.head == head
                        && this.state.anchor == anchor
                        && !this.is_composing();
                    match result {
                        Ok(uploaded) if current => {
                            if replace.is_none() {
                                let body = uploaded
                                    .iter()
                                    .map(|(id, name, _, _)| {
                                        anynote_editor::image::markdown(&id.to_string(), name)
                                            .unwrap()
                                    })
                                    .collect::<Vec<_>>()
                                    .join("\n\n");
                                if let Err(error) = this.state.paste(&body, true) {
                                    this.error = Some(error);
                                    cx.notify();
                                    return false;
                                }
                            }
                            for (resource, name, bytes, hash) in uploaded {
                                this.state
                                    .save
                                    .as_mut()
                                    .unwrap()
                                    .stage_resource(resource, hash);
                                this.images.staged.insert(resource, (name, bytes));
                            }
                            this.changed(Ok(()), window, cx);
                            this.flush(window, cx);
                            true
                        }
                        Ok(_) => {
                            this.error = Some(anynote_core::tr!("document_editor.the_insertion_point_changed_insert_the_images_again").into());
                            cx.notify();
                            false
                        }
                        Err(error) => {
                            this.error = Some(error);
                            cx.notify();
                            false
                        }
                    }
                })
                .unwrap_or(false);
        }));
        cx.notify();
    }
    pub(super) fn render_image_status(&self, cx: &mut Context<Self>) -> AnyElement {
        if !self.images.importing {
            return div().into_any_element();
        }
        div()
            .flex()
            .gap_2()
            .px_4()
            .py_2()
            .child(anynote_core::tr!("document_editor.preparing_images"))
            .child(
                icon_button(
                    "cancel-image-import",
                    IconName::X,
                    anynote_core::tr!("document_editor.cancel_image_import"),
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.images.cancel.store(true, Ordering::Relaxed);
                    this.images.task = None;
                    this.images.importing = false;
                    this.flush(window, cx);
                    cx.notify();
                })),
            )
            .into_any_element()
    }
    fn scope(&self, resource: Uuid) -> Option<ImageScope> {
        let base = self.state.save.as_ref()?.base();
        Some(ImageScope {
            document: base.id().clone(),
            revision: base.head(),
            resource,
        })
    }
    pub(super) fn render_image_block(
        &mut self,
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let leaf = &self.state.projection.leaves[ix];
        let block = leaf.id.block?;
        let parsed = anynote_editor::image::parse(&self.source()[leaf.span.clone()])?;
        let resource = Uuid::parse_str(&parsed.resource).ok()?;
        let key = self.keys[ix];
        let selected = self.images.selected == Some(block);
        let width = self
            .images
            .resize
            .as_ref()
            .filter(|drag| drag.block == block)
            .map(|drag| drag.width)
            .or(parsed.width);
        let natural_width = self
            .images
            .cache
            .get(&resource)
            .and_then(|view| view.read(cx).dimensions())
            .map_or(320, |(width, _)| width);
        let (image, saved) =
            self.render_resource_preview(resource, parsed.alt.clone(), width, window, cx)?;
        let image_bounds = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let available_bounds = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let image = div()
            .id(("select-image", key))
            .test_support()
            .role(Role::Image)
            .aria_label(parsed.alt)
            .aria_selected(selected)
            .relative()
            .w(px(width.unwrap_or(natural_width) as f32))
            .max_w_full()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    this.select_image(block, window, cx);
                    cx.stop_propagation();
                }),
            )
            .when(selected, |image| {
                image.on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.clear_image_selection(cx);
                }))
            })
            .child(image)
            .child(
                canvas(
                    {
                        let bounds = image_bounds.clone();
                        move |measured, _, _| bounds.set(measured)
                    },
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
                .size_full(),
            )
            .when(selected, |image| {
                image.child(
                    resize_handle::<(), Self>(("image-resize-handle", key), Axis::Horizontal)
                        .inside(HandleEdge::Trailing)
                        .aria_label("Resize image")
                        .with_appearance(Rc::new(|_, _, cx| {
                            Some(
                                div()
                                    .h_full()
                                    .flex()
                                    .items_center()
                                    .child(
                                        div()
                                            .w_1()
                                            .h_8()
                                            .max_h_full()
                                            .rounded(cx.theme().radius_full())
                                            .bg(cx.theme().primary)
                                            .ml(rems(-0.125)),
                                    )
                                    .into_any_element(),
                            )
                        }))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener({
                                let available = available_bounds.clone();
                                move |this, event: &MouseDownEvent, window, cx| {
                                    this.start_image_resize(
                                        block,
                                        event.position,
                                        (image_bounds.get().size.width, available.get().size.width),
                                        window,
                                        cx,
                                    );
                                    cx.stop_propagation();
                                }
                            }),
                        ),
                )
            });
        Some(
            div()
                .id(("image-block", key))
                .flex()
                .flex_col()
                .gap_2()
                .px_6()
                .py_2()
                .child(
                    div()
                        .relative()
                        .w_full()
                        .child(
                            canvas(
                                move |bounds, _, _| available_bounds.set(bounds),
                                |_, _, _, _| {},
                            )
                            .absolute()
                            .size_full(),
                        )
                        .child(image),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            icon_button(
                                ("open-image", key),
                                IconName::Expand,
                                anynote_core::tr!("document_editor.view_image"),
                            )
                            .disabled(!saved)
                            .on_click(
                                cx.listener(move |this, _, w, cx| this.open_image(resource, w, cx)),
                            ),
                        )
                        .child(
                            icon_button(
                                ("resize-image", key),
                                IconName::Scaling,
                                anynote_core::tr!("document_editor.display_width"),
                            )
                            .on_click(
                                cx.listener(move |this, _, w, cx| this.resize_image(block, w, cx)),
                            ),
                        )
                        .child(
                            icon_button(
                                ("copy-image-source", key),
                                IconName::Copy,
                                anynote_core::tr!("document_editor.copy_image_source"),
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    if let Some(block) = this.state.editor.document().block(block) {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            this.source()[block.span()].into(),
                                        ));
                                    }
                                },
                            )),
                        ),
                )
                .into_any_element(),
        )
    }

    fn select_image(
        &mut self,
        block: anynote_editor::model::BlockId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_composing() {
            return;
        }
        let Some(leaf) = self
            .state
            .projection
            .leaves
            .iter()
            .find(|leaf| leaf.id.block == Some(block))
        else {
            return;
        };
        let result = self.state.select(leaf.logical.start, leaf.logical.start);
        self.stop_selection_drag();
        let scroll = self.layout.logical_scroll_top();
        self.changed(result, window, cx);
        self.layout.scroll_to(scroll);
        self.reveal_selection = false;
        self.images.selected = Some(block);
        self.focus.focus(window, cx);
    }

    pub(super) fn clear_image_selection(&mut self, cx: &mut Context<Self>) {
        if self.images.resize.take().is_some() {
            self.layout.remeasure();
        }
        if self.images.selected.take().is_some() {
            cx.notify();
        }
    }

    pub(super) fn is_resizing_image(&self) -> bool {
        self.images.resize.is_some()
    }

    fn start_image_resize(
        &mut self,
        block: anynote_editor::model::BlockId,
        start: Point<Pixels>,
        (width, max_width): (Pixels, Pixels),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_composing() || width <= Pixels::ZERO {
            return;
        }
        self.select_image(block, window, cx);
        self.images.resize = Some(ImageResize {
            block,
            generation: self.state.editor.document().generation(),
            start,
            initial_width: width.as_f32(),
            max_width: max_width.as_f32().floor().clamp(32., 4096.),
            width: width.as_f32().round().clamp(32., 4096.) as u32,
        });
    }

    pub(super) fn move_image_resize(
        &mut self,
        event: &MouseMoveEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !event.dragging() {
            self.clear_image_selection(cx);
            return;
        }
        let Some(drag) = self.images.resize.as_mut() else {
            return;
        };
        if drag.generation != self.state.editor.document().generation() {
            self.clear_image_selection(cx);
            return;
        }
        let width = (drag.initial_width + (event.position.x - drag.start.x).as_f32())
            .clamp(32., drag.max_width)
            .round() as u32;
        if width != drag.width {
            drag.width = width;
            self.layout.remeasure();
            cx.notify();
        }
    }

    pub(super) fn finish_image_resize(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = self.images.resize.take() else {
            return;
        };
        self.layout.remeasure();
        if drag.generation == self.state.editor.document().generation()
            && drag.width != drag.initial_width.round() as u32
        {
            self.apply_image_width(drag.block, Some(drag.width), window, cx);
        }
        cx.notify();
    }

    fn apply_image_width(
        &mut self,
        block: anynote_editor::model::BlockId,
        width: Option<u32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let start = self
            .state
            .editor
            .document()
            .block(block)
            .map(|block| block.span().start);
        let result = anynote_editor::image::resize(
            self.state.editor.document(),
            block,
            width,
            self.state.millis(),
        )
        .map_err(|_| {
            anynote_core::tr!("document_editor.width_must_be_an_integer_from_32_to_4096").into()
        })
        .and_then(|tx| self.state.apply(tx));
        let done = result.is_ok();
        let scroll = self.layout.logical_scroll_top();
        self.changed(result, window, cx);
        self.layout.scroll_to(scroll);
        self.reveal_selection = false;
        if done {
            self.images.selected = self
                .state
                .editor
                .document()
                .blocks()
                .iter()
                .find(|block| Some(block.span().start) == start)
                .map(|block| block.id());
        }
        done
    }
    pub(super) fn render_resource_preview(
        &mut self,
        resource: Uuid,
        alt: String,
        width: Option<u32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, bool)> {
        let scope = self.scope(resource)?;
        let saved = self
            .state
            .save
            .as_ref()?
            .base()
            .resources()
            .contains_key(&resource);
        let cache = self
            .images
            .cache
            .get(&resource)
            .filter(|image| image.read(cx).scope() == &scope)
            .cloned();
        let preview = self.images.previews.contains(&resource) || self.images.previews.len() < 8;
        if preview {
            self.images.previews.insert(resource);
        }
        if preview && cache.is_none() && saved && self.images.queued.insert(resource) {
            let owner = cx.weak_entity();
            let alt = alt.clone();
            window.on_next_frame(move |window, cx| {
                let _ = owner.update(cx, |this, cx| {
                    this.images.queued.remove(&resource);
                    if !this.images.previews.contains(&resource)
                        || this.scope(resource).as_ref() != Some(&scope)
                    {
                        return;
                    }
                    let Some(client) = cx
                        .try_global::<BackendSession>()
                        .map(|s| s.client().clone())
                    else {
                        return;
                    };
                    if this.images.cache.len() >= 8
                        && let Some(old) = this
                            .images
                            .cache
                            .keys()
                            .find(|id| !this.images.previews.contains(id))
                            .copied()
                        && let Some(image) = this.images.cache.remove(&old)
                    {
                        this.images.observations.remove(&old);
                        image.update(cx, |v, cx| v.close(window, cx));
                    }
                    let image = cx.new(|cx| ImageView::new(scope, client, true, alt, window, cx));
                    let subscription = cx.observe_in(&image, window, |this, _, _, cx| {
                        this.layout.remeasure();
                        cx.notify();
                    });
                    this.images.observations.insert(resource, subscription);
                    this.images.cache.insert(resource, image);
                    cx.notify();
                });
            });
        }
        let (natural_width, natural_height) = cache
            .as_ref()
            .and_then(|view| view.read(cx).dimensions())
            .unwrap_or((320, 200));
        // Persisted image width is document geometry, independent of chrome spacing.
        let image = div()
            .w(px(width.unwrap_or(natural_width) as f32))
            .max_w_full()
            .aspect_ratio(natural_width as f32 / natural_height as f32);
        let image = if let Some(view) = cache {
            image.child(view)
        } else {
            image.child(if saved && !preview {
                anynote_core::tr!("document_editor.open_image_viewer")
            } else if saved {
                anynote_core::tr!("document_editor.loading_image")
            } else {
                anynote_core::tr!("document_editor.image_awaiting_save")
            })
        };
        Some((image.into_any_element(), saved))
    }
    pub(super) fn open_image(
        &mut self,
        resource: Uuid,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(scope) = self.scope(resource) else {
            return;
        };
        let Some(client) = cx
            .try_global::<BackendSession>()
            .map(|s| s.client().clone())
        else {
            return;
        };
        self.close_image(window, cx);
        let image = cx.new(|cx| {
            ImageView::new(
                scope,
                client,
                false,
                anynote_core::tr!("document_editor.image").into(),
                window,
                cx,
            )
        });
        self.images.subscription = Some(cx.subscribe_in(
            &image,
            window,
            |this, _, version: &ImageVersion, window, cx| {
                this.import_images(
                    vec![ImageInput::Bytes(
                        "rotated.png".into(),
                        (*version.bytes).clone(),
                    )],
                    Some(version.scope.clone()),
                    window,
                    cx,
                );
            },
        ));
        image.focus_handle(cx).focus(window, cx);
        self.images.active = Some(image);
        cx.notify();
    }
    pub(super) fn close_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(image) = self.images.active.take() {
            image.update(cx, |v, cx| v.close(window, cx));
        }
        self.images.subscription = None;
        self.focus.focus(window, cx);
        cx.notify();
    }
    pub(super) fn images_saved(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(base) = self.state.save.as_ref().map(|s| s.base().clone()) else {
            return;
        };
        let released = self
            .images
            .staged
            .keys()
            .filter(|id| base.resources().contains_key(id))
            .copied()
            .collect::<Vec<_>>();
        for id in &released {
            self.images.staged.remove(id);
        }
        self.images.observations.clear();
        for (_, image) in self.images.cache.drain() {
            image.update(cx, |v, cx| v.close(window, cx));
        }
        if let Some(resource) = self
            .images
            .active
            .as_ref()
            .map(|v| v.read(cx).scope().resource)
        {
            self.open_image(resource, window, cx);
        }
    }
    fn resize_image(
        &mut self,
        block: anynote_editor::model::BlockId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_composing() {
            return;
        }
        self.select_image(block, window, cx);
        let generation = self.state.editor.document().generation();
        let width = self
            .state
            .editor
            .document()
            .block(block)
            .and_then(|b| anynote_editor::image::parse(&self.source()[b.span()]))
            .and_then(|i| i.width);
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(width.map(|n| n.to_string()).unwrap_or_default())
                .placeholder(anynote_core::tr!("document_editor.auto"))
        });
        let owner = cx.weak_entity();
        window.open_dialog(cx, move |dialog, _, _| {
            let input = input.clone();
            let owner = owner.clone();
            dialog
                .title(anynote_core::tr!("document_editor.image_display_width"))
                .child(div().child(anynote_core::tr!("document_editor.32_4096_pixels_leave_empty_for_auto")))
                .child(
                    Input::new(&input)
                        .focus_ring(false)
                        .id("image-width-input")
                        .aria_label(anynote_core::tr!("document_editor.image_width")),
                )
                .footer(
                    DialogFooter::new()
                        .child(DialogClose::new().trigger(|b| b.focus_ring(false).label(anynote_core::tr!("shell.cancel"))))
                        .child(
                            DialogAction::new().child(
                                Button::new("apply-image-width")
                                    .focus_ring(false)
                                    .primary()
                                    .label(anynote_core::tr!("shell.apply")),
                            ),
                        ),
                )
                .on_ok(move |_, window, cx| {
                    let value = input.read(cx).value().to_string();
                    owner
                        .update(cx, |this, cx| {
                            let result = (|| {
                                if generation != this.state.editor.document().generation() {
                                    return Err(anynote_core::tr!("document_editor.the_image_block_changed_open_it_again").into());
                                }
                                let width = if value.trim().is_empty() {
                                    None
                                } else {
                                    Some(
                                        value
                                            .trim()
                                            .parse::<u32>()
                                            .map_err(|_| anynote_core::tr!("document_editor.width_must_be_an_integer_from_32_to_4096"))?,
                                    )
                                };
                                Ok(width)
                            })();
                            match result {
                                Ok(width) => this.apply_image_width(block, width, window, cx),
                                Err(error) => {
                                    this.changed(Err(error), window, cx);
                                    false
                                }
                            }
                        })
                        .unwrap_or(true)
                })
        });
    }
}
