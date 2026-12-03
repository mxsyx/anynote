#![cfg(target_os = "macos")]
use gpui::{Font, FontRun, FontWeight, PlatformTextSystem, RenderGlyphParams, font, point, px};
use gpui_apple::AppleTextSystem;

fn raster(system: &AppleTextSystem, requested: &Font, scale: f32) -> (gpui::FontId, Vec<u8>) {
    let font_id = system.font_id(requested).unwrap();
    let line = system.layout_line("中", px(32.), &[FontRun { len: 3, font_id }]);
    let run = &line.runs[0];
    let params = RenderGlyphParams {
        font_id: run.font_id,
        glyph_id: run.glyphs[0].id,
        font_size: px(32.),
        subpixel_variant: point(0, 0),
        scale_factor: scale,
        is_emoji: false,
        subpixel_rendering: false,
        dilation: 0,
    };
    let bounds = system.glyph_raster_bounds(&params).unwrap();
    let (size, bytes) = system.rasterize_glyph(&params, bounds).unwrap();
    assert!(bytes.iter().any(|v| *v > 0));
    // Anti-aliasing padding must surround the sheared outline on both sides.
    let width = size.width.0 as usize;
    if let Ok(dir) = std::env::var("ANYNOTE_FONT_PROBE_DIR") {
        let mut pgm = format!("P5\n{} {}\n255\n", width, size.height.0).into_bytes();
        pgm.extend(bytes.iter().map(|b| 255 - b));
        std::fs::write(
            std::path::Path::new(&dir).join(format!(
                "{}-{}-{}-{scale}.pgm",
                requested.family, requested.weight.0, requested.style
            )),
            pgm,
        )
        .unwrap();
    }
    for row in bytes.chunks_exact(width) {
        assert_eq!(
            row[0], 0,
            "left {requested:?} scale={scale} bounds={bounds:?}"
        );
        assert_eq!(
            row[width - 1],
            0,
            "right {requested:?} scale={scale} bounds={bounds:?}"
        );
    }
    (run.font_id, bytes)
}

#[test]
fn cjk_italics_have_distinct_pixels_and_cache_identity() {
    let system = AppleTextSystem::new();
    for weight in [FontWeight::NORMAL, FontWeight::BOLD] {
        let mut normal = font("PingFang SC");
        normal.weight = weight;
        let italic = normal.clone().italic();
        for scale in [1., 2.] {
            let upright = raster(&system, &normal, scale);
            let slanted = raster(&system, &italic, scale);
            assert_ne!(upright.0, slanted.0);
            assert_ne!(upright.1, slanted.1);
            assert_eq!(raster(&system, &normal, scale), upright);
            assert_eq!(raster(&system, &italic, scale), slanted);
        }
    }
}

#[test]
fn mixed_fallback_italics_preserve_advances_and_upright_neighbors() {
    let system = AppleTextSystem::new();
    let normal = system.font_id(&font("Helvetica")).unwrap();
    let italic = system.font_id(&font("Helvetica").italic()).unwrap();
    let plain = system.layout_line(
        "中中中",
        px(32.),
        &[FontRun {
            len: 9,
            font_id: normal,
        }],
    );
    let mixed = system.layout_line(
        "中中中",
        px(32.),
        &[
            FontRun {
                len: 3,
                font_id: normal,
            },
            FontRun {
                len: 3,
                font_id: italic,
            },
            FontRun {
                len: 3,
                font_id: normal,
            },
        ],
    );
    assert!((plain.width - mixed.width).abs() < px(0.01));
    assert_eq!(mixed.runs.len(), 3);
    assert_eq!(mixed.runs[0].font_id, mixed.runs[2].font_id);
    assert_ne!(mixed.runs[0].font_id, mixed.runs[1].font_id);
    let latin = system.layout_line(
        "ABC",
        px(32.),
        &[FontRun {
            len: 3,
            font_id: italic,
        }],
    );
    assert_eq!(
        latin.runs[0].font_id, italic,
        "native italics must not be sheared twice"
    );
    let emoji_plain = system.layout_line(
        "🦀",
        px(32.),
        &[FontRun {
            len: 4,
            font_id: normal,
        }],
    );
    let emoji_italic = system.layout_line(
        "🦀",
        px(32.),
        &[FontRun {
            len: 4,
            font_id: italic,
        }],
    );
    assert_eq!(emoji_plain.runs[0].font_id, emoji_italic.runs[0].font_id);
}
