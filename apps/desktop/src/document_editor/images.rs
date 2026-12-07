use super::*;
use crate::{
    backend_session::BackendSession,
    image::{ImagePreview, codec},
};
use anynote_core::{
    backend::Command,
    image::{ImageCommand, ImageScope},
};
use gpui_kit::component::{
    menu::{ContextMenuExt, PopupMenuItem},
    resizable::{HandleEdge, resize_handle},
};
use sha2::{Digest, Sha256};
use std::{
    cell::Cell,
    collections::{HashSet, VecDeque},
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

const PREVIEW_CACHE_BYTES: usize = 64 * 1024 * 1024;
const PREVIEW_CACHE_ENTRIES: usize = 128;

// Keep pointer previews out of the document until release so one gesture is one undo step.
struct ImageResize {
    block: anynote_editor::model::BlockId,
    generation: u64,
    start: Point<Pixels>,
    initial_width: f32,
    max_width: f32,
    width: u32,
}

pub(super) enum PreviewSize {
    Natural(Option<u32>),
    FullWidth,
    Cell,
}

#[derive(Default)]
pub(super) struct Images {
    pub selected: Option<anynote_editor::model::BlockId>,
    pub selected_blocks: HashSet<anynote_editor::model::BlockId>,
    pub grid: Option<super::image_groups::ImageGridEditor>,
    resize: Option<ImageResize>,
    cache: HashMap<Uuid, Entity<ImagePreview>>,
    recent: VecDeque<Uuid>,
    dimensions: HashMap<Uuid, (ImageScope, (u32, u32))>,
    observations: HashMap<Uuid, Subscription>,
    queued: HashSet<Uuid>,
    pub previews: HashSet<Uuid>,
    operation: Option<Task<()>>,
    transferring: bool,
    copying: bool,
    paste_after_copy: bool,
    primary_width: Option<u32>,
    task: Option<Task<()>>,
    pub importing: bool,
    pub staged: StagedImages,
    cancel: Arc<AtomicBool>,
    transfer_cancel: Arc<AtomicBool>,
}
impl Images {
    fn touch(&mut self, resource: Uuid) {
        self.recent.retain(|id| *id != resource);
        self.recent.push_back(resource);
    }

    fn make_preview_room(&mut self, window: &mut Window, cx: &mut App) {
        let mut bytes = self
            .cache
            .values()
            .map(|image| image.read(cx).preview_bytes())
            .sum::<usize>();
        // Reserve a full 640px preview while decoding. Visible images stay pinned.
        while bytes + 640 * 640 * 4 > PREVIEW_CACHE_BYTES
            || self.cache.len() >= PREVIEW_CACHE_ENTRIES
        {
            let Some(index) = self
                .recent
                .iter()
                .position(|id| !self.previews.contains(id))
            else {
                break;
            };
            let resource = self.recent.remove(index).unwrap();
            if let Some(image) = self.cache.remove(&resource) {
                let preview = image.read(cx);
                bytes -= preview.preview_bytes();
                if let Some(dimensions) = preview.dimensions() {
                    self.dimensions
                        .insert(resource, (preview.scope().clone(), dimensions));
                }
                self.observations.remove(&resource);
                image.update(cx, |preview, cx| preview.close(window, cx));
            }
        }
    }
}
impl DocumentEditor {
    pub(super) fn reset_images(&mut self, window: &mut Window, cx: &mut App) {
        if let Some(pdf) = self.pdf.take() {
            pdf.update(cx, |v, cx| v.close(cx));
        }
        self.images.cancel.store(true, Ordering::Relaxed);
        self.images.transfer_cancel.store(true, Ordering::Relaxed);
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
        let epoch = self.state.save.as_ref().unwrap().epoch();
        let generation = self.state.editor.document().generation();
        let head = self.state.head;
        let anchor = self.state.anchor;
        let slash_start = self.slash_start.take();
        self.slash = None;
        self.slash_first = None;
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(anynote_core::tr!("document_editor.insert_images").into()),
        });
        self.images.task = Some(cx.spawn_in(window, async move |this, cx| {
            let result = prompt.await;
            let _ = this.update_in(cx, |this, window, cx| match result {
                Ok(Ok(Some(paths))) => {
                    let current = this.state.save.as_ref().is_some_and(|save| save.epoch() == epoch)
                        && this.state.editor.document().generation() == generation
                        && this.state.head == head
                        && this.state.anchor == anchor;
                    if !current {
                        this.error = Some(anynote_core::tr!("document_editor.the_insertion_point_changed_insert_the_images_again").into());
                        cx.notify();
                        return;
                    }
                    if let Some(start) = slash_start
                        && let Err(error) = this.state.select(start, head)
                    {
                        this.changed(Err(error), window, cx);
                        return;
                    }
                    this.import_images(paths.into_iter().map(ImageInput::File).collect(), window, cx);
                    this.focus.focus(window, cx);
                }
                Ok(Ok(None)) => {
                    this.update_slash(window, cx);
                    this.slash = None;
                    this.focus.focus(window, cx);
                    cx.notify();
                }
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
            self.import_images(inputs, window, cx);
            true
        }
    }
    pub(super) fn import_images(
        &mut self,
        inputs: Vec<ImageInput>,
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
        let (epoch, generation) = (save.epoch(), self.state.editor.document().generation());
        let staged_count = self.images.staged.len();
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
            .sum::<usize>();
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
                    .map(|(name, bytes, hash)| (Uuid::new_v4(), name, bytes, hash))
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
    fn image_dimensions(&self, resource: Uuid, cx: &App) -> Option<(u32, u32)> {
        let scope = self.scope(resource)?;
        self.images
            .cache
            .get(&resource)
            .filter(|view| view.read(cx).scope() == &scope)
            .and_then(|view| view.read(cx).dimensions())
            .or_else(|| {
                self.images
                    .dimensions
                    .get(&resource)
                    .filter(|(cached_scope, _)| cached_scope == &scope)
                    .map(|(_, dimensions)| *dimensions)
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
        let selected = self.images.selected_blocks.contains(&block);
        let width = self
            .images
            .resize
            .as_ref()
            .filter(|drag| drag.block == block)
            .map(|drag| drag.width)
            .or(parsed.width);
        let natural_width = self
            .image_dimensions(resource, cx)
            .map_or(320, |(width, _)| width);
        let full_width = parsed.full_width
            && !self
                .images
                .resize
                .as_ref()
                .is_some_and(|drag| drag.block == block);
        let size = if full_width {
            PreviewSize::FullWidth
        } else {
            PreviewSize::Natural(width)
        };
        let (image, _) =
            self.render_resource_preview_sized(resource, parsed.alt.clone(), size, window, cx)?;
        let image_bounds = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let available_bounds = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let image = div()
            .id(("select-image", key))
            .test_support()
            .role(Role::Image)
            .aria_label(parsed.alt)
            .aria_selected(selected)
            .relative()
            .when(full_width, |image| image.w_full())
            .when(!full_width, |image| {
                image.w(px(width.unwrap_or(natural_width) as f32))
            })
            .max_w_full()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.select_images(block, event.modifiers, window, cx);
                    cx.stop_propagation();
                }),
            )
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
                .inset_0()
                .size_full(),
            )
            .when(
                selected && self.images.selected_blocks.len() == 1,
                |image| {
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
                                            (
                                                image_bounds.get().size.width,
                                                available.get().size.width,
                                            ),
                                            window,
                                            cx,
                                        );
                                        cx.stop_propagation();
                                    }
                                }),
                            ),
                    )
                },
            )
            .context_menu({
                let owner = cx.weak_entity();
                let available = available_bounds.clone();
                move |menu, window, cx| {
                    Self::image_menu(
                        menu,
                        owner.clone(),
                        Some(block),
                        resource,
                        available.get().size.width,
                        window,
                        cx,
                    )
                }
            });
        Some(
            div()
                .id(("image-block", key))
                .flex()
                .flex_col()
                .gap_2()
                .px(super::content_padding(window))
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
                            .inset_0()
                            .size_full(),
                        )
                        .child(image),
                )
                .into_any_element(),
        )
    }

    fn image_menu(
        menu: PopupMenu,
        owner: WeakEntity<Self>,
        block: Option<anynote_editor::model::BlockId>,
        resource: Uuid,
        available_width: Pixels,
        window: &mut Window,
        cx: &mut Context<PopupMenu>,
    ) -> PopupMenu {
        let busy = owner
            .update(cx, |this, cx| {
                if let Some(block) =
                    block.filter(|block| !this.images.selected_blocks.contains(block))
                {
                    this.select_image(block, window, cx);
                }
                this.images.transferring
            })
            .unwrap_or(true);
        let fit_owner = owner.clone();
        let menu = Self::image_group_menu(menu, owner.clone(), window, cx);
        let width = available_width.as_f32().floor().clamp(32., 4096.) as u32;
        menu.item(
            PopupMenuItem::new(anynote_core::tr!("document_editor.fit_image_width")).on_click(
                move |_, window, cx| {
                    let _ = fit_owner.update(cx, |this, cx| {
                        if let Some(block) = block {
                            this.apply_image_width(block, Some(width), window, cx);
                        } else {
                            this.images.primary_width = Some(width);
                            cx.notify();
                        }
                        this.focus.focus(window, cx);
                    });
                },
            ),
        )
        .item(
            PopupMenuItem::new(anynote_core::tr!("document_editor.download_image"))
                .disabled(busy)
                .on_click(move |_, window, cx| {
                    let _ = owner.update(cx, |this, cx| {
                        this.transfer_image(resource, true, window, cx)
                    });
                }),
        )
    }

    pub(super) fn render_primary_image(
        &mut self,
        resource: Uuid,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let title = self
            .state
            .save
            .as_ref()
            .unwrap()
            .base()
            .content()
            .title()
            .to_owned();
        let available = Rc::new(Cell::new(Pixels::ZERO));
        let measured = available.clone();
        let owner = cx.weak_entity();
        div()
            .p_6()
            .child(
                div()
                    .id("primary-image")
                    .relative()
                    .w_full()
                    .children(
                        self.render_resource_preview(
                            resource,
                            title,
                            self.images.primary_width,
                            window,
                            cx,
                        )
                        .map(|(image, _)| image),
                    )
                    .child(
                        canvas(
                            move |bounds, _, _| measured.set(bounds.size.width),
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0()
                        .size_full(),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| {
                            this.focus.focus(window, cx);
                            cx.stop_propagation();
                        }),
                    )
                    .context_menu(move |menu, window, cx| {
                        Self::image_menu(
                            menu,
                            owner.clone(),
                            None,
                            resource,
                            available.get(),
                            window,
                            cx,
                        )
                    }),
            )
            .into_any_element()
    }

    pub(super) fn select_image(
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
        self.images.selected_blocks.insert(block);
        self.focus.focus(window, cx);
    }

    pub(super) fn copy_selected_image(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.images.selected_blocks.len() > 1 {
            return false;
        }
        let Some(resource) = self
            .images
            .selected
            .and_then(|id| self.state.editor.document().block(id))
            .and_then(|block| anynote_editor::image::parse(&self.source()[block.span()]))
            .and_then(|image| Uuid::parse_str(&image.resource).ok())
            .or_else(|| {
                self.state
                    .save
                    .as_ref()
                    .and_then(|save| save.base().primary_image())
            })
        else {
            return false;
        };
        self.transfer_image(resource, false, window, cx);
        true
    }

    pub(super) fn defer_image_paste(&mut self) -> bool {
        if self.images.copying {
            self.images.paste_after_copy = true;
            true
        } else {
            false
        }
    }

    fn transfer_image(
        &mut self,
        resource: Uuid,
        download: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.images.transferring || self.is_composing() {
            return;
        }
        let Some(scope) = self.scope(resource) else {
            return;
        };
        let Some(client) = cx
            .try_global::<BackendSession>()
            .map(|session| session.client().clone())
        else {
            return;
        };
        let staged = self
            .images
            .staged
            .get(&resource)
            .map(|(_, bytes)| bytes.clone());
        self.images.transfer_cancel = Arc::new(AtomicBool::new(false));
        let cancel = self.images.transfer_cancel.clone();
        self.images.transferring = true;
        self.images.copying = !download;
        self.images.operation = Some(cx.spawn_in(window, async move |this, cx| {
            let result = async {
                let bytes = if let Some(bytes) = staged {
                    bytes
                } else {
                    Arc::new(
                        crate::image::service::read(&client, &scope, &cancel)
                            .await?
                            .1,
                    )
                };
                let source = bytes.clone();
                let metadata = cx
                    .background_spawn(async move { codec::inspect(&source) })
                    .await?;
                let format = match metadata.mime.as_str() {
                    "image/jpeg" => ImageFormat::Jpeg,
                    "image/webp" => ImageFormat::Webp,
                    "image/svg+xml" => ImageFormat::Svg,
                    "image/gif" => ImageFormat::Gif,
                    "image/bmp" => ImageFormat::Bmp,
                    "image/tiff" => ImageFormat::Tiff,
                    "image/x-icon" | "image/vnd.microsoft.icon" => ImageFormat::Ico,
                    _ => ImageFormat::Png,
                };
                if download {
                    let name = format!("image.{}", format.extension());
                    let prompt = this
                        .update(cx, |_, cx| {
                            cx.prompt_for_new_path(std::path::Path::new("."), Some(&name))
                        })
                        .map_err(|error| error.to_string())?;
                    let path = prompt
                        .await
                        .map_err(|_| {
                            anynote_core::tr!("pdf.could_not_open_export_dialog").to_string()
                        })?
                        .map_err(|_| {
                            anynote_core::tr!("pdf.could_not_select_export_location").to_string()
                        })?;
                    if let Some(path) = path {
                        cx.background_spawn(async move {
                            crate::asset_writer::export(&path, &bytes, &cancel)
                        })
                        .await?;
                    }
                } else {
                    this.update(cx, |_, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(
                            format,
                            (*bytes).clone(),
                        )))
                    })
                    .map_err(|error| error.to_string())?;
                }
                Ok::<_, String>(())
            }
            .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.images.transferring = false;
                this.images.copying = false;
                let paste = std::mem::take(&mut this.images.paste_after_copy);
                match result {
                    Ok(()) if paste => {
                        if let Some(item) = cx.read_from_clipboard() {
                            this.paste_item(item, window, cx);
                        }
                    }
                    Err(error) => this.error = Some(error),
                    _ => {}
                }
                cx.notify();
            });
        }));
    }

    pub(super) fn clear_image_selection(&mut self, cx: &mut Context<Self>) {
        if self.images.resize.take().is_some() {
            self.layout.remeasure();
        }
        let grid_selected = self.images.grid.take().is_some();
        if self.images.selected.take().is_some() || grid_selected {
            self.layout.remeasure();
            self.images.selected_blocks.clear();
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
            self.images.selected_blocks.extend(self.images.selected);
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
        self.render_resource_preview_sized(resource, alt, PreviewSize::Natural(width), window, cx)
    }

    pub(super) fn render_resource_preview_sized(
        &mut self,
        resource: Uuid,
        alt: String,
        size: PreviewSize,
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
        self.images.previews.insert(resource);
        if cache.is_some() {
            self.images.touch(resource);
        }
        if cache.is_none() && saved && self.images.queued.insert(resource) {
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
                    this.images.make_preview_room(window, cx);
                    let image = cx.new(|cx| ImagePreview::new(scope, client, alt, window, cx));
                    let subscription = cx.observe_in(&image, window, |this, _, _, cx| {
                        this.layout.remeasure();
                        cx.notify();
                    });
                    this.images.observations.insert(resource, subscription);
                    this.images.cache.insert(resource, image);
                    this.images.touch(resource);
                    cx.notify();
                });
            });
        }
        let (natural_width, natural_height) =
            self.image_dimensions(resource, cx).unwrap_or((320, 200));
        // Persisted image width is document geometry, independent of chrome spacing.
        let image = div().relative();
        let image = match size {
            PreviewSize::Cell => image.size_full(),
            PreviewSize::FullWidth => image
                .w_full()
                .aspect_ratio(natural_width as f32 / natural_height as f32),
            PreviewSize::Natural(width) => image
                .w(px(width.unwrap_or(natural_width) as f32))
                .max_w_full()
                .aspect_ratio(natural_width as f32 / natural_height as f32),
        };
        let image = if let Some(view) = cache {
            image.child(view)
        } else if saved {
            image.child(crate::image::loading_placeholder())
        } else {
            image.child(anynote_core::tr!("document_editor.image_awaiting_save"))
        };
        Some((image.into_any_element(), saved))
    }
    pub(super) fn images_saved(
        &mut self,
        previous: &anynote_core::document_session::DocumentSnapshot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
        // A document revision can change without changing its image bytes.
        let unchanged = |scope: &ImageScope| {
            scope.document == *previous.id()
                && scope.document == *base.id()
                && scope.revision == previous.head()
                && previous
                    .resources()
                    .get(&scope.resource)
                    .is_some_and(|hash| base.resources().get(&scope.resource) == Some(hash))
        };
        self.images.cache.retain(|_, image| {
            let keep = unchanged(image.read(cx).scope());
            image.update(cx, |preview, cx| {
                if keep {
                    preview.advance_revision(base.head());
                } else {
                    preview.close(window, cx);
                }
            });
            keep
        });
        self.images
            .observations
            .retain(|id, _| self.images.cache.contains_key(id));
        self.images
            .recent
            .retain(|id| self.images.cache.contains_key(id));
        self.images.dimensions.retain(|_, (scope, _)| {
            if unchanged(scope) {
                scope.revision = base.head();
                true
            } else {
                false
            }
        });
    }
}

#[cfg(all(test, feature = "ui-tests"))]
mod cache_tests {
    use super::*;
    use anynote_core::document_session::{DocumentContent, DocumentId, DocumentSnapshot};
    use core::prelude::v1::test;

    #[gpui_kit::test]
    fn save_preserves_only_unchanged_image_dimensions(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let [unchanged, changed, removed, stale, foreign] = std::array::from_fn(|_| Uuid::new_v4());
        let previous = DocumentSnapshot::new(
            DocumentId::new(Uuid::new_v4(), Uuid::new_v4()),
            1,
            Uuid::new_v4(),
            DocumentContent::new("Images".into(), String::new()),
        )
        .with_resources(
            [unchanged, changed, removed, stale, foreign]
                .into_iter()
                .map(|id| (id, "a".repeat(64)))
                .collect(),
        );
        let next = DocumentSnapshot::new(
            previous.id().clone(),
            2,
            Uuid::new_v4(),
            previous.content().clone(),
        )
        .with_resources(
            [unchanged, changed, stale, foreign]
                .into_iter()
                .map(|id| (id, if id == changed { "b" } else { "a" }.repeat(64)))
                .collect(),
        );
        let (window, editor) = cx.update(|cx| {
            gpui_kit::open_window(WindowOptions::default(), cx, |w, cx| {
                cx.new(|cx| DocumentEditor::from_snapshot(previous.clone(), w, cx))
            })
            .unwrap()
        });
        cx.update_window(window, |_, w, cx| {
            editor.update(cx, |editor, cx| {
                for resource in [unchanged, changed, removed, stale, foreign] {
                    let mut scope = editor.scope(resource).unwrap();
                    if resource == stale {
                        scope.revision = Uuid::new_v4();
                    }
                    if resource == foreign {
                        scope.document = DocumentId::new(Uuid::new_v4(), Uuid::new_v4());
                    }
                    editor
                        .images
                        .dimensions
                        .insert(resource, (scope, (640, 120)));
                }
                editor
                    .state
                    .save
                    .as_mut()
                    .unwrap()
                    .accept_builtin(next.clone(), 0);
                editor.images_saved(&previous, w, cx);
                assert_eq!(editor.images.dimensions.len(), 1);
                assert_eq!(editor.image_dimensions(unchanged, cx), Some((640, 120)));
                assert_eq!(editor.images.dimensions[&unchanged].0.revision, next.head());
                for resource in [changed, removed, stale, foreign] {
                    assert_eq!(editor.image_dimensions(resource, cx), None);
                }
            });
            w.remove_window();
        })
        .unwrap();
    }
}
