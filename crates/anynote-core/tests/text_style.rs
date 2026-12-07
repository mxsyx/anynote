use anynote_core::protocol::text_style::{StyleProperty, TextStyle};

#[test]
fn font_sizes_roundtrip_as_pixels() {
    for size in [8, 12, 16, 24, 72, 96] {
        let tag = format!("<span style=\"font-size:{size}px\">");
        let style = TextStyle::from_opening_tag(&tag).unwrap();
        assert_eq!(style.get("font-size"), Some(&StyleProperty::Size(size)));
        assert_eq!(style.opening_tag(), Some(tag));
    }
    for value in [
        "7px", "97px", "256px", "-16px", "NaNpx", "16", "16em", "16pt",
    ] {
        assert_eq!(StyleProperty::parse("font-size", value), None, "{value}");
    }
}
