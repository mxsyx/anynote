# AnyNote missing italic face patch

Source: crates.io `gpui-pre-apple` 0.3.11, with the upstream Apache license,
Apple renderer, shader build inputs and build script retained. The production
change is confined to `src/text_system.rs`.

CoreText can replace an italic font with an upright CJK fallback. FontKit also
selects an upright face when the requested family has no italic variant. The
patch retains the requested style through shaping and synthesizes a 12-degree
oblique only for upright, non-emoji faces. Native italic faces are unchanged.
Separate FontIds keep synthesized and upright glyphs apart in the atlas; glyph
advances remain unchanged. Raster bounds and CoreGraphics use the same shear
in their respective coordinate systems.

From the repository root on macOS:

```sh
cargo test --locked --offline -p gpui-pre-apple --test italic_fonts
```

Tests use macOS PingFang SC and Helvetica. They check regular/bold CJK glyph
pixels and cache identity at 1x/2x, raster edge clearance, mixed upright/italic
fallback advances, native Latin italic identity and emoji identity. Set
`ANYNOTE_FONT_PROBE_DIR` to an existing directory under root `tmp/` to retain
PGM glyph images. These are production font shaping/rasterization checks;
they do not establish complete window interaction or other-platform acceptance.

Re-run these tests against upstream when upgrading GPUI before removing the patch.
