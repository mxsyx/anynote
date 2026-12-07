use super::codec;
use crate::backend_client::BackendClient;
use anynote_core::image::ImageScope;
use gpui_kit::{
    component::{ActiveTheme, FocusableExt, button::Button, skeleton::Skeleton},
    prelude::*,
    *,
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

pub struct ImagePreview {
    scope: ImageScope,
    client: BackendClient,
    alt: String,
    texture: Option<Arc<RenderImage>>,
    metadata: Option<codec::Metadata>,
    loading: bool,
    error: Option<String>,
    task: Option<Task<()>>,
    cancel: Arc<AtomicBool>,
    release: Option<Subscription>,
}

pub(crate) fn texture(mut pixels: image::RgbaImage) -> Arc<RenderImage> {
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]))
}

pub(crate) fn loading_placeholder() -> impl IntoElement {
    div()
        .id("image-loading")
        .test_support()
        .role(Role::Status)
        .aria_label(anynote_core::tr!("document_editor.loading_image"))
        .absolute()
        .inset_0()
        .size_full()
        .child(Skeleton::new().size_full())
}

impl ImagePreview {
    pub fn new(
        scope: ImageScope,
        client: BackendClient,
        alt: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut preview = Self {
            scope,
            client,
            alt,
            texture: None,
            metadata: None,
            loading: false,
            error: None,
            task: None,
            cancel: Arc::new(AtomicBool::new(false)),
            release: None,
        };
        preview.release = Some(cx.on_release(|this, cx| {
            this.cancel.store(true, Ordering::Relaxed);
            if let Some(texture) = this.texture.take() {
                cx.drop_image(texture, None);
            }
        }));
        preview.load(window, cx);
        preview
    }

    pub fn dimensions(&self) -> Option<(u32, u32)> {
        self.metadata.as_ref().map(|m| (m.width, m.height))
    }

    pub(crate) fn preview_bytes(&self) -> usize {
        self.texture
            .as_ref()
            .and_then(|texture| texture.as_bytes(0))
            .map_or(640 * 640 * 4, |bytes| bytes.len())
    }

    pub fn scope(&self) -> &ImageScope {
        &self.scope
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel.store(true, Ordering::Relaxed);
        self.task = None;
        if let Some(texture) = self.texture.take() {
            cx.drop_image(texture, Some(window));
        }
    }

    fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close(window, cx);
        self.cancel = Arc::new(AtomicBool::new(false));
        self.loading = true;
        self.error = None;
        self.metadata = None;
        let client = self.client.clone();
        let scope = self.scope.clone();
        let cancel = self.cancel.clone();
        self.task = Some(cx.spawn_in(window, async move |this, cx| {
            let result = async {
                let (_, bytes) = super::service::read(&client, &scope, &cancel).await?;
                cx.background_spawn(async move {
                    let preview = codec::preview(&bytes, 640, &cancel)?;
                    Ok::<_, String>((preview.metadata, texture(preview.pixels)))
                })
                .await
            }
            .await;
            let _ = this.update(cx, |this, cx| {
                this.loading = false;
                match result {
                    Ok((metadata, texture)) => {
                        this.metadata = Some(metadata);
                        this.texture = Some(texture);
                    }
                    Err(error) => this.error = Some(error),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }
}

impl Render for ImagePreview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let texture = self.texture.clone();
        div()
            .id("image-canvas")
            .test_support()
            .role(Role::Image)
            .aria_label(self.alt.clone())
            .relative()
            .size_full()
            .overflow_hidden()
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        if let Some(texture) = &texture {
                            let _ = window.paint_image(
                                bounds,
                                bounds,
                                Corners::default(),
                                texture.clone(),
                                0,
                                false,
                            );
                        }
                    },
                )
                .absolute()
                .inset_0()
                .size_full(),
            )
            .when(self.loading, |view| view.child(loading_placeholder()))
            .when_some(self.error.as_ref(), |view, error| {
                view.child(
                    div()
                        .p_2()
                        .text_color(cx.theme().danger)
                        .child(error.clone())
                        .child(
                            Button::new("image-retry")
                                .focus_ring(false)
                                .label(anynote_core::tr!("workspace.retry"))
                                .on_click(cx.listener(|this, _, window, cx| this.load(window, cx))),
                        ),
                )
            })
    }
}
