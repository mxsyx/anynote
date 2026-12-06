# AnyNote patches

Source: crates.io `gpui-component` 0.9.0 (Apache-2.0).

Buttons only draw focus decoration in keyboard input mode, using GPUI's
existing `Window::last_input_was_keyboard`. Pointer activation and menu focus
restoration retain their focus handles without leaving a keyboard focus border.
This applies to application buttons and library-owned dialog/menu triggers.
Text input focus styling is unchanged.

Regression coverage: `apps/desktop-rust/tests/focus_ui.rs`.
