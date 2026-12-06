# Interface translations

The app supports `zh-CN` (default) and `en`. The language is stored in
`workspace.preferences.language`; changing it in Settings → General updates
open windows and is saved by the existing preferences queue.

Add the same intent-based key to both JSON catalogs. Keep keys stable when copy
changes. Use `anynote_core::tr!("workspace.settings")` for a static label and
`anynote_core::tr!("workspace.min_ago", minutes = minutes)` for formatted text.
Pass named format arguments explicitly. Translate complete messages, preserving
argument names and format specifiers; each language controls their order.

`build.rs` compiles the resources into static string lookups and formatting
macros. Unknown literal keys fail to compile. The catalog test checks key and
placeholder parity. No catalog files are loaded at runtime.

Retained UI state stores stable values, not translated labels. Desktop locale
changes refresh GPUI components, editor placeholders and settings choices. The
backend loads the saved language at startup and updates it after saving new
preferences. Existing notes, titles and historical task reports remain stored
content; locale switching never rewrites them. The embedded whiteboard receives
the same locale through its authenticated bridge.

Validation:

```sh
cargo test -p anynote-core --test i18n --locked --offline
cargo test -p anynote-desktop --features ui-tests --test i18n_ui --test workspace --locked --offline
```
