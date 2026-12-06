# AnyNote text run typography

Based on gpui-base 0.9.0 (Apache-2.0, upstream license retained).

`TextMark` adds optional foreground, font family and font-size scale overrides. The existing inline renderer, measurement and editor geometry consume the same `InlineHighlight`; font changes must not diverge from caret or selection geometry. Mixed font sizes use the existing inline flow. The flow honors inherited center/right alignment and uses a font-scaled line strut for larger non-code runs; only code marks receive code boxes. `LeafGeometry::caret_bounds_at` uses the font metrics at the caret, including mixed-size fragments. Default left-aligned rendering and global themes are unchanged.

Retain this patch until the public editor host supports these overrides upstream. Validate mixed run typography, wrapping, hit testing and selection when upgrading Kit. Native document serialization remains owned by anynote-core/anynote-editor.
