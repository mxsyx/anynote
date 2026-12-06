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
        label: "新建笔记",
        key: "primary-n",
        command: None,
    },
    Shortcut {
        id: "note.search",
        label: "搜索笔记",
        key: "primary-k",
        command: None,
    },
    Shortcut {
        id: "document.save",
        label: "保存",
        key: "primary-s",
        command: Some("save"),
    },
    Shortcut {
        id: "document.undo",
        label: "撤销",
        key: "primary-z",
        command: Some("undo"),
    },
    Shortcut {
        id: "document.bold",
        label: "加粗",
        key: "primary-b",
        command: Some("bold"),
    },
    Shortcut {
        id: "document.italic",
        label: "斜体",
        key: "primary-i",
        command: Some("italic"),
    },
    Shortcut {
        id: "app.settings",
        label: "设置",
        key: "primary-,",
        command: None,
    },
    Shortcut {
        id: "document.redo",
        label: "重做",
        key: "primary-shift-z",
        command: Some("redo"),
    },
    Shortcut {
        id: "document.underline",
        label: "下划线",
        key: "primary-u",
        command: Some("underline"),
    },
    Shortcut {
        id: "document.find",
        label: "查找正文",
        key: "primary-f",
        command: Some("find"),
    },
    Shortcut {
        id: "document.replace",
        label: "查找替换",
        key: "ctrl-h",
        command: Some("find"),
    },
    Shortcut {
        id: "document.find.next",
        label: "查找下一个",
        key: "f3",
        command: Some("findNext"),
    },
    Shortcut {
        id: "document.find.previous",
        label: "查找上一个",
        key: "shift-f3",
        command: Some("findPrevious"),
    },
    #[cfg(target_os = "macos")]
    Shortcut {
        id: "document.find.next.alternate",
        label: "查找下一个（备用）",
        key: "cmd-g",
        command: Some("findNext"),
    },
    #[cfg(target_os = "macos")]
    Shortcut {
        id: "document.find.previous.alternate",
        label: "查找上一个（备用）",
        key: "cmd-shift-g",
        command: Some("findPrevious"),
    },
    Shortcut {
        id: "note.search.alternate",
        label: "搜索笔记（备用）",
        key: "primary-p",
        command: None,
    },
    Shortcut {
        id: "note.import",
        label: "导入文件",
        key: "primary-shift-o",
        command: None,
    },
    Shortcut {
        id: "note.import.alternate",
        label: "导入文件（工作区）",
        key: "primary-o",
        command: None,
    },
    Shortcut {
        id: "note.refresh",
        label: "刷新",
        key: "primary-r",
        command: None,
    },
    Shortcut {
        id: "folder.new",
        label: "新建目录",
        key: "primary-shift-n",
        command: None,
    },
    Shortcut {
        id: "note.rename",
        label: "重命名",
        key: "f2",
        command: None,
    },
    Shortcut {
        id: "note.trash",
        label: "移入回收站",
        key: "delete",
        command: None,
    },
    Shortcut {
        id: "workspace.focus.next",
        label: "下一区域",
        key: "f6",
        command: None,
    },
    Shortcut {
        id: "workspace.focus.previous",
        label: "上一区域",
        key: "shift-f6",
        command: None,
    },
    Shortcut {
        id: "document.strike",
        label: "删除线",
        key: "primary-shift-x",
        command: Some("strike"),
    },
    Shortcut {
        id: "document.inlineCode",
        label: "行内代码",
        key: "primary-e",
        command: Some("inlineCode"),
    },
    Shortcut {
        id: "document.link",
        label: "链接",
        key: "primary-shift-k",
        command: Some("link"),
    },
    Shortcut {
        id: "document.h1",
        label: "一级标题",
        key: "primary-alt-1",
        command: Some("h1"),
    },
    Shortcut {
        id: "document.h2",
        label: "二级标题",
        key: "primary-alt-2",
        command: Some("h2"),
    },
    Shortcut {
        id: "document.h3",
        label: "三级标题",
        key: "primary-alt-3",
        command: Some("h3"),
    },
    Shortcut {
        id: "document.h4",
        label: "四级标题",
        key: "primary-alt-4",
        command: Some("h4"),
    },
    Shortcut {
        id: "document.h5",
        label: "五级标题",
        key: "primary-alt-5",
        command: Some("h5"),
    },
    Shortcut {
        id: "document.h6",
        label: "六级标题",
        key: "primary-alt-6",
        command: Some("h6"),
    },
    Shortcut {
        id: "document.paragraph",
        label: "正文段落",
        key: "primary-alt-0",
        command: Some("paragraph"),
    },
    Shortcut {
        id: "document.ordered",
        label: "有序列表",
        key: "primary-shift-7",
        command: Some("ordered"),
    },
    Shortcut {
        id: "document.bullet",
        label: "无序列表",
        key: "primary-shift-8",
        command: Some("bullet"),
    },
    Shortcut {
        id: "document.task",
        label: "任务列表",
        key: "primary-shift-9",
        command: Some("task"),
    },
    Shortcut {
        id: "workspace.sidebar",
        label: "显示 / 隐藏侧栏",
        key: "primary-\\",
        command: None,
    },
    Shortcut {
        id: "workspace.outline",
        label: "显示 / 隐藏大纲",
        key: "primary-alt-l",
        command: None,
    },
    Shortcut {
        id: "workspace.focus",
        label: "专注模式",
        key: "primary-shift-f",
        command: None,
    },
    Shortcut {
        id: "workspace.notebooks",
        label: "切换笔记本",
        key: "primary-shift-p",
        command: None,
    },
    Shortcut {
        id: "workspace.book.new",
        label: "新建笔记本",
        key: "primary-alt-n",
        command: None,
    },
    Shortcut {
        id: "workspace.book.open",
        label: "打开笔记本",
        key: "primary-alt-o",
        command: None,
    },
    Shortcut {
        id: "workspace.trash",
        label: "打开回收站",
        key: "primary-alt-t",
        command: None,
    },
    Shortcut {
        id: "app.backup",
        label: "备份与恢复",
        key: "primary-shift-b",
        command: None,
    },
    Shortcut {
        id: "app.zoom.in",
        label: "放大界面",
        key: "primary-=",
        command: None,
    },
    Shortcut {
        id: "app.zoom.out",
        label: "缩小界面",
        key: "primary--",
        command: None,
    },
    Shortcut {
        id: "app.zoom.reset",
        label: "重置界面缩放",
        key: "primary-0",
        command: None,
    },
    Shortcut {
        id: "app.window.close",
        label: "关闭窗口",
        key: "primary-w",
        command: None,
    },
    Shortcut {
        id: "app.quit",
        label: "退出",
        key: "primary-q",
        command: None,
    },
];

pub(super) const NAVIGATION: &[(&str, &str, &str)] = &[
    (
        "按词向左 / 向右",
        "alt-left / alt-right",
        "ctrl-left / ctrl-right",
    ),
    (
        "按词扩展选区",
        "alt-shift-left / alt-shift-right",
        "ctrl-shift-left / ctrl-shift-right",
    ),
    (
        "跳转文首 / 文尾",
        "cmd-up / cmd-down",
        "ctrl-home / ctrl-end",
    ),
    (
        "选择至文首 / 文尾",
        "cmd-shift-up / cmd-shift-down",
        "ctrl-shift-home / ctrl-shift-end",
    ),
    ("跳转行首 / 行尾", "cmd-left / cmd-right", "home / end"),
    (
        "选择至行首 / 行尾",
        "cmd-shift-left / cmd-shift-right",
        "shift-home / shift-end",
    ),
    (
        "按词向前 / 向后删除",
        "alt-backspace / alt-delete",
        "ctrl-backspace / ctrl-delete",
    ),
    ("向上 / 向下翻页", "pageup / pagedown", "pageup / pagedown"),
    (
        "翻页扩展选区",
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
            Some("AnyNoteDocument" | "AnyNoteWorkspace || AnyNoteDocument") => "正文",
            Some("Tree") => "目录",
            Some("AnyNoteWorkspace") => "工作区",
            _ => "应用",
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
        return Err("请使用 Ctrl、Command、Alt 组合键或功能键".into());
    }
    let value = key.unparse(cx.platform_info().os);
    let parsed = Keystroke::parse_with_os(&value, cx.platform_info().os)
        .map_err(|_| "无法识别此快捷键".to_owned())?;
    let keymap = cx.key_bindings();
    let keymap = keymap.borrow();
    for other in ALL {
        if other.id != shortcut.id
            && other
                .binding(&other.key(prefs, cx), other.action(), cx)
                .match_keystrokes(&[&parsed])
                .is_some()
        {
            return Err(format!("此快捷键已用于“{}”", other.label));
        }
    }
    if NAVIGATION.iter().any(|(_, mac, other)| {
        navigation_keys(mac, other).split(" / ").any(|stroke| {
            Keystroke::parse_with_os(stroke, cx.platform_info().os)
                .is_ok_and(|stroke| stroke == parsed)
        })
    }) {
        return Err("此快捷键用于正文导航，请更换组合键".into());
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
