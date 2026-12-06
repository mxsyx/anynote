use super::{NewNote, SearchNotes, Settings};
use anynote_core::workspace::Preferences;
use gpui_kit::{Action, App, Global, KeyBinding, KeyBindingContextPredicate, Keystroke, NoAction};

pub(super) struct Shortcut {
    pub id: &'static str,
    pub label: &'static str,
    key: &'static str,
    command: Option<&'static str>,
}

pub(super) const ALL: [Shortcut; 7] = [
    Shortcut {
        id: "note.new",
        label: "新建笔记",
        key: "n",
        command: None,
    },
    Shortcut {
        id: "note.search",
        label: "搜索笔记",
        key: "k",
        command: None,
    },
    Shortcut {
        id: "document.save",
        label: "保存",
        key: "s",
        command: Some("save"),
    },
    Shortcut {
        id: "document.undo",
        label: "撤销",
        key: "z",
        command: Some("undo"),
    },
    Shortcut {
        id: "document.bold",
        label: "加粗",
        key: "b",
        command: Some("bold"),
    },
    Shortcut {
        id: "document.italic",
        label: "斜体",
        key: "i",
        command: Some("italic"),
    },
    Shortcut {
        id: "app.settings",
        label: "设置",
        key: ",",
        command: None,
    },
];

impl Shortcut {
    pub fn default_key(&self) -> String {
        format!(
            "{}-{}",
            if cfg!(target_os = "macos") {
                "cmd"
            } else {
                "ctrl"
            },
            self.key
        )
    }

    pub fn key(&self, prefs: &Preferences, cx: &App) -> String {
        prefs
            .shortcuts
            .get(self.id)
            .filter(|key| {
                Keystroke::parse_with_os(key, cx.platform_info().os)
                    .is_ok_and(|key| valid_stroke(&key))
            })
            .cloned()
            .unwrap_or_else(|| self.default_key())
    }

    fn action(&self) -> Box<dyn Action> {
        match self.command {
            Some(command) => Box::new(crate::document_editor::RunCommand::new(command)),
            None => match self.id {
                "note.new" => Box::new(NewNote),
                "note.search" => Box::new(SearchNotes),
                _ => Box::new(Settings),
            },
        }
    }

    fn binding(&self, key: &str, action: Box<dyn Action>, cx: &App) -> KeyBinding {
        let context = self.command.map(|_| {
            KeyBindingContextPredicate::parse("AnyNoteDocument")
                .unwrap()
                .into()
        });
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
    for shortcut in &ALL {
        let key = shortcut.key(prefs, cx);
        // Text controls also bind Undo; suppress its old key only inside the document.
        if shortcut.command.is_some() && key != shortcut.default_key() {
            bindings.push(shortcut.binding(&shortcut.default_key(), Box::new(NoAction), cx));
        }
    }
    for shortcut in &ALL {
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

pub(super) fn validate(shortcut: &Shortcut, key: &Keystroke, cx: &App) -> Result<String, String> {
    if !valid_stroke(key) {
        return Err("请使用 Ctrl、Command、Alt 组合键或功能键".into());
    }
    let value = key.unparse(cx.platform_info().os);
    let parsed = Keystroke::parse_with_os(&value, cx.platform_info().os)
        .map_err(|_| "无法识别此快捷键".to_owned())?;
    let keymap = cx.key_bindings();
    let keymap = keymap.borrow();
    for other in &ALL {
        if other.id != shortcut.id
            && keymap
                .bindings_for_action(&*other.action())
                .any(|binding| binding.match_keystrokes(&[&parsed]).is_some())
        {
            return Err(format!("此快捷键已用于“{}”", other.label));
        }
    }
    if value != shortcut.default_key()
        && keymap.bindings().any(|binding| {
            !binding.action().partial_eq(&*shortcut.action())
                && !binding.action().as_any().is::<NoAction>()
                && binding.match_keystrokes(&[&parsed]).is_some()
        })
    {
        return Err("此快捷键已被其他命令使用，请更换组合键".into());
    }
    Ok(value)
}

pub(super) fn display(key: String, cx: &App) -> String {
    Keystroke::parse_with_os(&key, cx.platform_info().os)
        .map(|key| gpui_kit::component::kbd::Kbd::format(&key))
        .unwrap_or(key)
}
