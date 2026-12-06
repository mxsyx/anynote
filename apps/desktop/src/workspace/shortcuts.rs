use super::{NewNote, SearchNotes, Settings};
use anynote_core::workspace::Preferences;
use gpui_kit::{Action, App, Global, KeyBinding, KeyBindingContextPredicate, Keystroke, NoAction};

pub(crate) struct Shortcut {
    pub(super) id: &'static str,
    pub(super) label: &'static str,
    key: &'static str,
    command: Option<&'static str>,
}

pub(super) const ALL: &[Shortcut] = &[
    Shortcut {
        id: "note.new",
        label: "shell.new_note",
        key: "primary-n",
        command: None,
    },
    Shortcut {
        id: "note.search",
        label: "workspace.search_notes",
        key: "primary-k",
        command: None,
    },
    Shortcut {
        id: "document.save",
        label: "document_editor.save",
        key: "primary-s",
        command: Some("save"),
    },
    Shortcut {
        id: "document.undo",
        label: "document_editor.undo",
        key: "primary-z",
        command: Some("undo"),
    },
    Shortcut {
        id: "document.bold",
        label: "document_editor.bold",
        key: "primary-b",
        command: Some("bold"),
    },
    Shortcut {
        id: "document.italic",
        label: "document_editor.italic",
        key: "primary-i",
        command: Some("italic"),
    },
    Shortcut {
        id: "app.settings",
        label: "workspace.settings",
        key: "primary-,",
        command: None,
    },
    Shortcut {
        id: "document.redo",
        label: "document_editor.redo",
        key: "primary-shift-z",
        command: Some("redo"),
    },
    Shortcut {
        id: "document.underline",
        label: "document_editor.underline",
        key: "primary-u",
        command: Some("underline"),
    },
    Shortcut {
        id: "document.find",
        label: "document_editor.find_in_note",
        key: "primary-f",
        command: Some("find"),
    },
    Shortcut {
        id: "document.replace",
        label: "document_editor.find_and_replace",
        key: "ctrl-h",
        command: Some("find"),
    },
    Shortcut {
        id: "document.find.next",
        label: "document_editor.next_match",
        key: "f3",
        command: Some("findNext"),
    },
    Shortcut {
        id: "document.find.previous",
        label: "document_editor.previous_match",
        key: "shift-f3",
        command: Some("findPrevious"),
    },
    #[cfg(target_os = "macos")]
    Shortcut {
        id: "document.find.next.alternate",
        label: "workspace.next_match_alternate",
        key: "cmd-g",
        command: Some("findNext"),
    },
    #[cfg(target_os = "macos")]
    Shortcut {
        id: "document.find.previous.alternate",
        label: "workspace.previous_match_alternate",
        key: "cmd-shift-g",
        command: Some("findPrevious"),
    },
    Shortcut {
        id: "note.search.alternate",
        label: "workspace.search_notes_alternate",
        key: "primary-p",
        command: None,
    },
    Shortcut {
        id: "note.import",
        label: "workspace.import_files",
        key: "primary-shift-o",
        command: None,
    },
    Shortcut {
        id: "note.import.alternate",
        label: "workspace.import_files_workspace",
        key: "primary-o",
        command: None,
    },
    Shortcut {
        id: "note.refresh",
        label: "workspace.refresh",
        key: "primary-r",
        command: None,
    },
    Shortcut {
        id: "folder.new",
        label: "workspace.new_folder",
        key: "primary-shift-n",
        command: None,
    },
    Shortcut {
        id: "note.rename",
        label: "workspace.rename",
        key: "f2",
        command: None,
    },
    Shortcut {
        id: "note.trash",
        label: "workspace.move_to_trash",
        key: "delete",
        command: None,
    },
    Shortcut {
        id: "workspace.focus.next",
        label: "workspace.next_region",
        key: "f6",
        command: None,
    },
    Shortcut {
        id: "workspace.focus.previous",
        label: "workspace.previous_region",
        key: "shift-f6",
        command: None,
    },
    Shortcut {
        id: "document.strike",
        label: "document_editor.strikethrough",
        key: "primary-shift-x",
        command: Some("strike"),
    },
    Shortcut {
        id: "document.inlineCode",
        label: "document_editor.inline_code",
        key: "primary-e",
        command: Some("inlineCode"),
    },
    Shortcut {
        id: "document.link",
        label: "document_editor.link",
        key: "primary-shift-k",
        command: Some("link"),
    },
    Shortcut {
        id: "document.h1",
        label: "document_editor.heading_1",
        key: "primary-alt-1",
        command: Some("h1"),
    },
    Shortcut {
        id: "document.h2",
        label: "document_editor.heading_2",
        key: "primary-alt-2",
        command: Some("h2"),
    },
    Shortcut {
        id: "document.h3",
        label: "document_editor.heading_3",
        key: "primary-alt-3",
        command: Some("h3"),
    },
    Shortcut {
        id: "document.h4",
        label: "document_editor.heading_4",
        key: "primary-alt-4",
        command: Some("h4"),
    },
    Shortcut {
        id: "document.h5",
        label: "document_editor.heading_5",
        key: "primary-alt-5",
        command: Some("h5"),
    },
    Shortcut {
        id: "document.h6",
        label: "document_editor.heading_6",
        key: "primary-alt-6",
        command: Some("h6"),
    },
    Shortcut {
        id: "document.paragraph",
        label: "workspace.body_paragraph",
        key: "primary-alt-0",
        command: Some("paragraph"),
    },
    Shortcut {
        id: "document.ordered",
        label: "document_editor.numbered_list",
        key: "primary-shift-7",
        command: Some("ordered"),
    },
    Shortcut {
        id: "document.bullet",
        label: "document_editor.bulleted_list",
        key: "primary-shift-8",
        command: Some("bullet"),
    },
    Shortcut {
        id: "document.task",
        label: "document_editor.task_list",
        key: "primary-shift-9",
        command: Some("task"),
    },
    Shortcut {
        id: "workspace.sidebar",
        label: "workspace.toggle_sidebar",
        key: "primary-\\",
        command: None,
    },
    Shortcut {
        id: "workspace.outline",
        label: "workspace.toggle_outline",
        key: "primary-alt-l",
        command: None,
    },
    Shortcut {
        id: "workspace.focus",
        label: "workspace.focus_mode",
        key: "primary-shift-f",
        command: None,
    },
    Shortcut {
        id: "workspace.notebooks",
        label: "workspace.switch_notebook",
        key: "primary-shift-p",
        command: None,
    },
    Shortcut {
        id: "workspace.book.new",
        label: "workspace.new_notebook",
        key: "primary-alt-n",
        command: None,
    },
    Shortcut {
        id: "workspace.book.open",
        label: "workspace.open_notebook",
        key: "primary-alt-o",
        command: None,
    },
    Shortcut {
        id: "workspace.trash",
        label: "workspace.open_trash",
        key: "primary-alt-t",
        command: None,
    },
    Shortcut {
        id: "app.backup",
        label: "workspace.backup_and_restore",
        key: "primary-shift-b",
        command: None,
    },
    Shortcut {
        id: "app.zoom.in",
        label: "workspace.zoom_in_interface",
        key: "primary-=",
        command: None,
    },
    Shortcut {
        id: "app.zoom.out",
        label: "workspace.zoom_out_interface",
        key: "primary--",
        command: None,
    },
    Shortcut {
        id: "app.zoom.reset",
        label: "workspace.reset_interface_zoom",
        key: "primary-0",
        command: None,
    },
    Shortcut {
        id: "app.window.close",
        label: "workspace.close_window",
        key: "primary-w",
        command: None,
    },
    Shortcut {
        id: "app.quit",
        label: "workspace.quit",
        key: "primary-q",
        command: None,
    },
];

pub(super) const NAVIGATION: &[(&str, &str, &str)] = &[
    (
        "workspace.move_by_word",
        "alt-left / alt-right",
        "ctrl-left / ctrl-right",
    ),
    (
        "workspace.extend_selection_by_word",
        "alt-shift-left / alt-shift-right",
        "ctrl-shift-left / ctrl-shift-right",
    ),
    (
        "workspace.go_to_document_start_end",
        "cmd-up / cmd-down",
        "ctrl-home / ctrl-end",
    ),
    (
        "workspace.select_to_document_start_end",
        "cmd-shift-up / cmd-shift-down",
        "ctrl-shift-home / ctrl-shift-end",
    ),
    (
        "workspace.go_to_line_start_end",
        "cmd-left / cmd-right",
        "home / end",
    ),
    (
        "workspace.select_to_line_start_end",
        "cmd-shift-left / cmd-shift-right",
        "shift-home / shift-end",
    ),
    (
        "workspace.delete_previous_next_word",
        "alt-backspace / alt-delete",
        "ctrl-backspace / ctrl-delete",
    ),
    (
        "workspace.page_up_down",
        "pageup / pagedown",
        "pageup / pagedown",
    ),
    (
        "workspace.extend_selection_by_page",
        "shift-pageup / shift-pagedown",
        "shift-pageup / shift-pagedown",
    ),
];

pub(super) fn navigation_keys(mac: &'static str, other: &'static str) -> &'static str {
    if cfg!(target_os = "macos") {
        mac
    } else {
        other
    }
}

pub(crate) fn bind_defaults(cx: &mut App, include: impl Fn(&Shortcut) -> bool) {
    let bindings = ALL
        .iter()
        .filter(|s| include(s))
        .map(|s| s.binding(&s.default_key(), s.action(), cx))
        .collect::<Vec<_>>();
    cx.bind_keys(bindings);
}

impl Shortcut {
    pub fn label(&self) -> &'static str {
        anynote_core::i18n::text(self.label)
    }

    pub(crate) fn id(&self) -> &'static str {
        self.id
    }

    pub fn default_key(&self) -> String {
        let key = if cfg!(target_os = "macos") {
            match self.id {
                "document.replace" => "cmd-alt-f",
                "note.trash" => "cmd-backspace",
                _ => self.key,
            }
        } else {
            self.key
        };
        key.replace(
            "primary",
            if cfg!(target_os = "macos") {
                "cmd"
            } else {
                "ctrl"
            },
        )
    }

    pub fn context(&self) -> Option<&'static str> {
        if self.command == Some("find") {
            return Some("AnyNoteWorkspace || AnyNoteDocument");
        }
        if self.command.is_some() {
            return Some("AnyNoteDocument");
        }
        match self.id {
            "note.rename" | "note.trash" => Some("Tree"),
            id if id.starts_with("workspace.") => Some("AnyNoteWorkspace"),
            "folder.new" | "note.import.alternate" => Some("AnyNoteWorkspace"),
            _ => None,
        }
    }

    pub fn scope_label(&self) -> &'static str {
        match self.context() {
            Some("AnyNoteDocument" | "AnyNoteWorkspace || AnyNoteDocument") => {
                anynote_core::tr!("document_editor.body")
            }
            Some("Tree") => anynote_core::tr!("workspace.outline"),
            Some("AnyNoteWorkspace") => anynote_core::tr!("workspace.workspace"),
            _ => anynote_core::tr!("workspace.application"),
        }
    }

    pub fn key(&self, prefs: &Preferences, cx: &App) -> String {
        prefs
            .shortcuts
            .get(self.id)
            .filter(|key| {
                Keystroke::parse_with_os(key, cx.platform_info().os).is_ok_and(|key| {
                    valid_stroke(&key) || key.unparse(cx.platform_info().os) == self.default_key()
                })
            })
            .cloned()
            .unwrap_or_else(|| self.default_key())
    }

    fn action(&self) -> Box<dyn Action> {
        match self.command {
            Some(command) => Box::new(crate::document_editor::RunCommand::new(command)),
            None => match self.id {
                "note.new" => Box::new(NewNote),
                "note.search" | "note.search.alternate" => Box::new(SearchNotes),
                "note.import" | "note.import.alternate" => Box::new(super::ImportFiles),
                "note.refresh" => Box::new(super::Refresh),
                "folder.new" => Box::new(super::NewFolder),
                "note.rename" => Box::new(super::RenameSelected),
                "note.trash" => Box::new(super::TrashSelected),
                "workspace.focus.next" => Box::new(super::FocusNextRegion),
                "workspace.focus.previous" => Box::new(super::FocusPreviousRegion),
                "workspace.sidebar" => Box::new(super::ToggleSidebar),
                "workspace.outline" => Box::new(super::ToggleOutline),
                "workspace.focus" => Box::new(super::ToggleFocusMode),
                "workspace.notebooks" => Box::new(super::SwitchNotebook),
                "workspace.book.new" => Box::new(super::NewBook),
                "workspace.book.open" => Box::new(super::OpenBook),
                "workspace.trash" => Box::new(super::OpenTrash),
                "app.backup" => Box::new(crate::management::OpenManagement),
                "app.zoom.in" => Box::new(crate::shell::ZoomIn),
                "app.zoom.out" => Box::new(crate::shell::ZoomOut),
                "app.zoom.reset" => Box::new(crate::shell::ResetZoom),
                "app.window.close" => Box::new(crate::shell::CloseWindow),
                "app.quit" => Box::new(crate::shell::Quit),
                "app.settings" => Box::new(Settings),
                _ => unreachable!("unknown shortcut"),
            },
        }
    }

    fn binding(&self, key: &str, action: Box<dyn Action>, cx: &App) -> KeyBinding {
        let context = self
            .context()
            .map(|context| KeyBindingContextPredicate::parse(context).unwrap().into());
        KeyBinding::load(key, action, context, false, None, cx).expect("validated shortcut")
    }
}

#[derive(Default)]
struct AppliedShortcuts(Vec<KeyBinding>);
impl Global for AppliedShortcuts {}

fn same_binding(a: &KeyBinding, b: &KeyBinding) -> bool {
    a.keystrokes() == b.keystrokes()
        && a.predicate() == b.predicate()
        && a.action().partial_eq(b.action())
}

pub(super) fn apply(prefs: &Preferences, cx: &mut App) {
    let defaults = ALL
        .iter()
        .map(|s| s.binding(&s.default_key(), s.action(), cx))
        .collect::<Vec<_>>();
    let previous = cx.try_global::<AppliedShortcuts>();
    let retained = cx
        .key_bindings()
        .borrow()
        .bindings()
        .filter(|binding| {
            !defaults.iter().any(|owned| same_binding(binding, owned))
                && !previous.is_some_and(|previous| {
                    previous.0.iter().any(|owned| same_binding(binding, owned))
                })
        })
        .cloned()
        .collect::<Vec<_>>();
    let mut bindings = Vec::new();
    for shortcut in ALL {
        let key = shortcut.key(prefs, cx);
        // Text controls also bind Undo; suppress its old key only inside the document.
        if shortcut.command.is_some() && key != shortcut.default_key() {
            bindings.push(shortcut.binding(&shortcut.default_key(), Box::new(NoAction), cx));
        }
    }
    for shortcut in ALL {
        bindings.push(shortcut.binding(&shortcut.key(prefs, cx), shortcut.action(), cx));
    }
    cx.clear_key_bindings();
    cx.bind_keys(retained);
    cx.bind_keys(bindings.clone());
    cx.set_global(AppliedShortcuts(bindings));
}

fn valid_stroke(key: &Keystroke) -> bool {
    !matches!(
        key.key.as_str(),
        "" | "escape" | "shift" | "control" | "alt" | "platform" | "function"
    ) && (key.modifiers.control
        || key.modifiers.platform
        || key.modifiers.alt
        || key
            .key
            .strip_prefix('f')
            .and_then(|key| key.parse::<u8>().ok())
            .is_some_and(|key| (1..=24).contains(&key)))
}

pub(super) fn validate(
    shortcut: &Shortcut,
    key: &Keystroke,
    prefs: &Preferences,
    cx: &App,
) -> Result<String, String> {
    if !valid_stroke(key) && key.unparse(cx.platform_info().os) != shortcut.default_key() {
        return Err(anynote_core::tr!("workspace.use_ctrl_command_alt_or_a_function_key").into());
    }
    let value = key.unparse(cx.platform_info().os);
    let parsed = Keystroke::parse_with_os(&value, cx.platform_info().os)
        .map_err(|_| anynote_core::tr!("workspace.unrecognized_shortcut").to_owned())?;
    let keymap = cx.key_bindings();
    let keymap = keymap.borrow();
    for other in ALL {
        if other.id != shortcut.id
            && other
                .binding(&other.key(prefs, cx), other.action(), cx)
                .match_keystrokes(&[&parsed])
                .is_some()
        {
            return Err(anynote_core::tr!(
                "workspace.this_shortcut_is_already_used_for",
                other.label()
            ));
        }
    }
    if NAVIGATION.iter().any(|(_, mac, other)| {
        navigation_keys(mac, other).split(" / ").any(|stroke| {
            Keystroke::parse_with_os(stroke, cx.platform_info().os)
                .is_ok_and(|stroke| stroke == parsed)
        })
    }) {
        return Err(anynote_core::tr!(
            "workspace.this_shortcut_is_used_for_text_navigation_choose_another"
        )
        .into());
    }
    if value != shortcut.default_key()
        && keymap.bindings().any(|binding| {
            !binding.action().partial_eq(&*shortcut.action())
                && !binding.action().as_any().is::<NoAction>()
                && binding.match_keystrokes(&[&parsed]).is_some()
        })
    {
        return Err(anynote_core::tr!(
            "workspace.this_shortcut_is_used_by_another_command_choose_another"
        )
        .into());
    }
    Ok(value)
}

pub(super) fn display(key: String, cx: &App) -> String {
    Keystroke::parse_with_os(&key, cx.platform_info().os)
        .map(|key| gpui_kit::component::kbd::Kbd::format(&key))
        .unwrap_or(key)
}
