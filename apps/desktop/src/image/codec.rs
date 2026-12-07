//! Byte sniffing and bounded static previews. No UI or file I/O.
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, RgbaImage};
use std::{
    io::Cursor,
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

pub const MAX_BYTES: usize = 50 * 1024 * 1024;
pub const MAX_PIXELS: u64 = 40_000_000;
pub const MAX_EDGE: u32 = 16_384;
// Serial decoding keeps several visible image blocks from multiplying the peak raster budget.
static DECODER: Mutex<()> = Mutex::new(());
static SVG_FONTS: LazyLock<Arc<resvg::usvg::fontdb::Database>> = LazyLock::new(|| {
    let mut fonts = resvg::usvg::fontdb::Database::new();
    fonts.load_font_data(crate::release::FONT.to_vec());
    fonts.load_system_fonts();
    if fonts
        .query(&resvg::usvg::fontdb::Query {
            families: &[resvg::usvg::fontdb::Family::SansSerif],
            ..Default::default()
        })
        .is_none()
    {
        fonts.set_sans_serif_family("Noto Sans");
    }
    Arc::new(fonts)
});

pub type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Debug)]
pub struct Metadata {
    pub width: u32,
    pub height: u32,
    pub mime: String,
}
pub struct Preview {
    pub pixels: RgbaImage,
    pub metadata: Metadata,
}
fn check(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Relaxed) {
        Err(anynote_core::tr!("image.image_operation_cancelled").into())
    } else {
        Ok(())
    }
}
fn dimensions(width: u32, height: u32) -> Result<()> {
    if width == 0
        || height == 0
        || width > MAX_EDGE
        || height > MAX_EDGE
        || u64::from(width) * u64::from(height) > MAX_PIXELS
    {
        Err(anynote_core::tr!("image.image_exceeds_16_384_pixels_per_side_or_40").into())
    } else {
        Ok(())
    }
}
fn sniff(bytes: &[u8]) -> Result<Option<ImageFormat>> {
    if bytes.is_empty() || bytes.len() > MAX_BYTES {
        return Err(anynote_core::tr!("image.image_is_empty_or_exceeds_50_mib").into());
    }
    if let Ok(format) = image::guess_format(bytes)
        && matches!(
            format,
            ImageFormat::Png
                | ImageFormat::Jpeg
                | ImageFormat::WebP
                | ImageFormat::Gif
                | ImageFormat::Bmp
                | ImageFormat::Ico
                | ImageFormat::Tiff
        )
    {
        return Ok(Some(format));
    }
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]);
    if head.contains("<svg") {
        Ok(None)
    } else {
        Err(anynote_core::tr!("image.unsupported_image_format").into())
    }
}
fn svg(bytes: &[u8]) -> Result<resvg::usvg::Tree> {
    if bytes.len() > 4 * 1024 * 1024 {
        return Err(anynote_core::tr!("image.svg_exceeds_the_4_mib_preview_limit").into());
    }
    let source =
        std::str::from_utf8(bytes).map_err(|_| anynote_core::tr!("image.invalid_svg_encoding"))?;
    // DTD and entities are unnecessary for a static preview and can amplify parser work.
    if source.contains("<!DOCTYPE") || source.contains("<!ENTITY") {
        return Err(
            anynote_core::tr!("image.svg_does_not_support_dtd_or_entity_declarations").into(),
        );
    }
    let options = resvg::usvg::Options {
        fontdb: SVG_FONTS.clone(),
        image_href_resolver: resvg::usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..Default::default()
    };
    // usvg has no scripting engine; neither file, URL nor data-image resolution is enabled.
    resvg::usvg::Tree::from_data(bytes, &options)
        .map_err(|_| anynote_core::tr!("image.could_not_parse_svg").into())
}
fn decoder(bytes: &[u8], format: ImageFormat) -> Result<impl ImageDecoder + '_> {
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_EDGE);
    limits.max_image_height = Some(MAX_EDGE);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    reader
        .into_decoder()
        .map_err(|_| anynote_core::tr!("image.could_not_decode_image").into())
}
pub fn inspect(bytes: &[u8]) -> Result<Metadata> {
    match sniff(bytes)? {
        Some(format) => {
            let mut decoder = decoder(bytes, format)?;
            let (mut width, mut height) = decoder.dimensions();
            dimensions(width, height)?;
            if decoder.total_bytes() > 160 * 1024 * 1024 {
                return Err(
                    anynote_core::tr!("image.image_decoding_buffer_exceeds_the_limit").into(),
                );
            }
            let orientation = decoder
                .orientation()
                .map_err(|_| anynote_core::tr!("image.invalid_image_orientation"))?;
            if matches!(
                orientation,
                image::metadata::Orientation::Rotate90
                    | image::metadata::Orientation::Rotate270
                    | image::metadata::Orientation::Rotate90FlipH
                    | image::metadata::Orientation::Rotate270FlipH
            ) {
                std::mem::swap(&mut width, &mut height);
            }
            Ok(Metadata {
                width,
                height,
                mime: format.to_mime_type().into(),
            })
        }
        None => {
            let tree = svg(bytes)?;
            let s = tree.size().to_int_size();
            dimensions(s.width(), s.height())?;
            Ok(Metadata {
                width: s.width(),
                height: s.height(),
                mime: "image/svg+xml".into(),
            })
        }
    }
}
pub fn preview_edge(width: u32, height: u32, requested: u32) -> u32 {
    let natural = width.max(height);
    [640, 1280, 2560, 4096]
        .into_iter()
        .find(|n| *n >= requested)
        .unwrap_or(4096)
        .min(natural)
}
fn decode(bytes: &[u8], edge: u32, cancel: &AtomicBool) -> Result<Preview> {
    check(cancel)?;
    let metadata = inspect(bytes)?;
    let scale = (edge as f64 / metadata.width.max(metadata.height) as f64).min(1.);
    let width = (metadata.width as f64 * scale).round().max(1.) as u32;
    let height = (metadata.height as f64 * scale).round().max(1.) as u32;
    let pixels = if let Some(format) = sniff(bytes)? {
        let mut decoder = decoder(bytes, format)?;
        let orientation = decoder
            .orientation()
            .map_err(|_| anynote_core::tr!("image.invalid_image_orientation"))?;
        let mut decoded = DynamicImage::from_decoder(decoder)
            .map_err(|_| anynote_core::tr!("image.corrupt_image_data"))?;
        check(cancel)?;
        decoded.apply_orientation(orientation);
        if decoded.width() != width || decoded.height() != height {
            decoded.thumbnail_exact(width, height).into_rgba8()
        } else {
            decoded.into_rgba8()
        }
    } else {
        let tree = svg(bytes)?;
        let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height)
            .ok_or(anynote_core::tr!("image.could_not_allocate_svg_preview"))?;
        resvg::render(
            &tree,
            resvg::tiny_skia::Transform::from_scale(
                width as f32 / tree.size().width(),
                height as f32 / tree.size().height(),
            ),
            &mut pixmap.as_mut(),
        );
        let mut pixels = pixmap.take();
        // tiny-skia returns premultiplied RGBA; image/GPUI accept straight alpha here.
        for p in pixels.as_chunks_mut::<4>().0 {
            if p[3] > 0 {
                for c in 0..3 {
                    p[c] = (u16::from(p[c]) * 255 / u16::from(p[3])).min(255) as u8;
                }
            }
        }
        RgbaImage::from_raw(width, height, pixels)
            .ok_or(anynote_core::tr!("image.invalid_svg_preview"))?
    };
    check(cancel)?;
    Ok(Preview { pixels, metadata })
}
pub fn preview(bytes: &[u8], requested: u32, cancel: &AtomicBool) -> Result<Preview> {
    let _guard = DECODER
        .lock()
        .map_err(|_| anynote_core::tr!("image.image_decoder_unavailable"))?;
    check(cancel)?;
    let metadata = inspect(bytes)?;
    decode(
        bytes,
        preview_edge(metadata.width, metadata.height, requested),
        cancel,
    )
}
