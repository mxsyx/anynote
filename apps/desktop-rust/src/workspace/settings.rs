use super::*;
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    FocusableExt, Icon, IndexPath,
    dialog::DialogEntrance,
    select::{Select, SelectEvent, SelectState},
    switch::Switch,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Page {
    General,
    Appearance,
    Editor,
    Shortcuts,
    Backup,
    About,
}

impl Page {
    const ALL: [(Self, &'static str, &'static str, IconName); 6] = [
        (Self::General, "general", "通用", IconName::Settings2),
        (Self::Appearance, "appearance", "外观", IconName::Sun),
        (Self::Editor, "editor", "编辑器", IconName::FileText),
        (Self::Shortcuts, "shortcuts", "快捷键", IconName::Keyboard),
        (Self::Backup, "backup", "备份与恢复", IconName::Cloud),
        (Self::About, "about", "关于", IconName::Info),
    ];
    fn title(self) -> &'static str {
        Self::ALL.iter().find(|(page, ..)| *page == self).unwrap().2
    }
}

const SHORTCUTS: [(&str, &str); 7] = [
    ("新建笔记", "N"),
    ("搜索笔记", "K"),
    ("保存", "S"),
    ("撤销", "Z"),
    ("加粗", "B"),
    ("斜体", "I"),
    ("设置", ","),
];

#[derive(Clone, Copy)]
enum Choice {
    Zoom,
    UiFont,
    BodyFont,
    Startup,
}

struct SettingsView {
    owner: WeakEntity<Workspace>,
    page: Page,
    nav_focus: [FocusHandle; 6],
    zoom: Entity<SelectState<Vec<String>>>,
    ui_font: Entity<SelectState<Vec<String>>>,
    body_font: Entity<SelectState<Vec<String>>>,
    startup: Entity<SelectState<Vec<String>>>,
    shortcut_query: Entity<InputState>,
    navigation_error: Option<String>,
    subscriptions: Vec<Subscription>,
}

impl Workspace {
    pub(super) fn settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings(Page::Appearance, window, cx);
    }

    pub(super) fn open_settings(
        &mut self,
        page: Page,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.settings_open {
            return;
        }
        if !self.preferences_loaded && self.client(cx).is_some() {
            self.status = "正在加载设置，请稍后重试".into();
            cx.notify();
            return;
        }
        self.settings_open = true;
        let owner = cx.weak_entity();
        let prefs = self.preferences.clone();
        let view = cx.new(|cx| SettingsView::new(owner.clone(), page, &prefs, window, cx));
        window.open_dialog(cx, move |dialog, window, _| {
            let owner = owner.clone();
            dialog
                .centered()
                .width(window.rem_size() * 55.)
                .p_0()
                .gap_0()
                .close_button(false)
                .overlay_closable(false)
                .entrance(DialogEntrance::None)
                .on_close(move |_, _, cx| {
                    let _ = owner.update(cx, |this, cx| {
                        this.settings_open = false;
                        cx.notify();
                    });
                })
                .content({
                    let view = view.clone();
                    move |content, _, _| content.p_0().gap_0().child(view.clone())
                })
        });
    }
}

impl SettingsView {
    fn new(
        owner: WeakEntity<Workspace>,
        page: Page,
        prefs: &Preferences,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut fonts = cx.text_system().all_font_names();
        fonts.retain(|name| {
            !name.starts_with('.') && name.len() <= 256 && !name.chars().any(char::is_control)
        });
        fonts.sort();
        fonts.dedup();
        fonts.insert(0, "系统默认".into());
        for font in [&prefs.ui_font, &prefs.body_font] {
            if !font.is_empty() && !fonts.contains(font) {
                fonts.push(font.clone());
            }
        }
        let font_label = |font: &str| {
            if font.is_empty() {
                "系统默认".to_owned()
            } else {
                font.to_owned()
            }
        };
        let zoom_value = format!("{}%", (prefs.font_size / 16. * 100.).round() as i32);
        let mut zooms = [75, 90, 100, 110, 125, 150, 175, 200]
            .into_iter()
            .map(|v| format!("{v}%"))
            .collect::<Vec<_>>();
        if !zooms.contains(&zoom_value) {
            zooms.push(zoom_value.clone());
        }
        let mut this = Self {
            owner,
            page,
            nav_focus: std::array::from_fn(|_| cx.focus_handle()),
            zoom: Self::select(zooms, &zoom_value, window, cx),
            ui_font: Self::select(fonts.clone(), &font_label(&prefs.ui_font), window, cx),
            body_font: Self::select(fonts, &font_label(&prefs.body_font), window, cx),
            startup: Self::select(
                vec!["上次使用的笔记本".into(), "第一个可用笔记本".into()],
                if prefs.restore_last_book {
                    "上次使用的笔记本"
                } else {
                    "第一个可用笔记本"
                },
                window,
                cx,
            ),
            shortcut_query: cx.new(|cx| InputState::new(window, cx).placeholder("查找快捷键…")),
            navigation_error: None,
            subscriptions: vec![],
        };
        for (state, choice) in [
            (this.zoom.clone(), Choice::Zoom),
            (this.ui_font.clone(), Choice::UiFont),
            (this.body_font.clone(), Choice::BodyFont),
            (this.startup.clone(), Choice::Startup),
        ] {
            this.subscriptions.push(cx.subscribe_in(
                &state,
                window,
                move |this, _, event, window, cx| {
                    let SelectEvent::Confirm(Some(value)) = event else {
                        return;
                    };
                    this.change(window, cx, |prefs| match choice {
                        Choice::Zoom => {
                            if let Ok(value) = value.trim_end_matches('%').parse::<f32>() {
                                prefs.font_size = value * 16. / 100.;
                            }
                        }
                        Choice::UiFont => {
                            prefs.ui_font = if value == "系统默认" {
                                String::new()
                            } else {
                                value.clone()
                            }
                        }
                        Choice::BodyFont => {
                            prefs.body_font = if value == "系统默认" {
                                String::new()
                            } else {
                                value.clone()
                            }
                        }
                        Choice::Startup => prefs.restore_last_book = value == "上次使用的笔记本",
                    });
                },
            ));
        }
        this.subscriptions
            .push(cx.observe(&this.shortcut_query, |_, _, cx| cx.notify()));
        if let Some(owner) = this.owner.upgrade() {
            this.subscriptions
                .push(cx.observe(&owner, |_, _, cx| cx.notify()));
        }
        this
    }

    fn select(
        items: Vec<String>,
        selected: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<SelectState<Vec<String>>> {
        let index = items
            .iter()
            .position(|item| item == selected)
            .map(IndexPath::new);
        cx.new(|cx| SelectState::new(items, index, window, cx))
    }

    fn change(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Preferences),
    ) {
        let _ = self.owner.update(cx, |owner, cx| {
            change(&mut owner.preferences);
            owner.apply_theme(window, cx);
            owner.persist_preferences(window, cx);
        });
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let _ = self.owner.update(cx, |owner, cx| {
            owner.settings_open = false;
            cx.notify();
        });
        window.close_dialog(cx);
    }

    fn row(label: &'static str, control: impl IntoElement) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .min_h_9()
            .child(div().flex_1().min_w_0().child(label))
            .child(control)
    }

    fn select_control(
        id: &'static str,
        label: &'static str,
        state: &Entity<SelectState<Vec<String>>>,
    ) -> impl IntoElement {
        div().w(rems(11.)).child(
            Select::new(state)
                .focus_ring(false)
                .id(id)
                .small()
                .accessibility_label(label)
                .menu_width(rems(18.)),
        )
    }

    fn divider(cx: &App) -> impl IntoElement {
        div().my_2().border_t_1().border_color(cx.theme().border)
    }
    fn section(label: &'static str, cx: &App) -> impl IntoElement {
        div()
            .text_xs()
            .font_weight(FontWeight::MEDIUM)
            .text_color(cx.theme().muted_foreground)
            .child(label)
    }

    fn appearance(&self, prefs: &Preferences, cx: &mut Context<Self>) -> AnyElement {
        let mut themes = div().flex().gap_3().w_full();
        for (value, label) in [("system", "跟随系统"), ("light", "浅色"), ("dark", "深色")]
        {
            let selected = prefs.theme == value;
            let dark = value == "dark" || (value == "system" && cx.theme().mode.is_dark());
            let preview_background = if dark == cx.theme().mode.is_dark() {
                cx.theme().background
            } else {
                cx.theme().foreground
            };
            themes = themes.child(
                Button::new(SharedString::from(format!("settings-theme-{value}")))
                    .focus_ring(false)
                    .ghost()
                    .flex_1()
                    .min_w_0()
                    .h_auto()
                    .p_2()
                    .selected(selected)
                    .accessibility_label(label)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .w_full()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .w_full()
                                    .h_12()
                                    .rounded(cx.theme().radius)
                                    .overflow_hidden()
                                    .child(div().w_1_3().h_full().p_2().bg(cx.theme().muted).child(
                                        div().h_1().w_full().bg(cx.theme().muted_foreground),
                                    ))
                                    .child(
                                        div()
                                            .flex_1()
                                            .h_full()
                                            .p_2()
                                            .bg(preview_background)
                                            .child(div().h_1().w_8().bg(cx.theme().primary)),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .gap_1()
                                    .text_xs()
                                    .child(label)
                                    .when(selected, |v| {
                                        v.child(Icon::new(IconName::Check).xsmall())
                                    }),
                            ),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.change(window, cx, |prefs| prefs.theme = value.into())
                    })),
            );
        }
        let size = prefs.body_font_size;
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(Self::section("主题", cx))
            .child(themes)
            .child(Self::row(
                "界面缩放",
                Self::select_control("settings-zoom", "界面缩放", &self.zoom),
            ))
            .child(Self::row(
                "界面字体",
                Self::select_control("settings-ui-font", "界面字体", &self.ui_font),
            ))
            .child(Self::divider(cx))
            .child(Self::section("阅读", cx))
            .child(Self::row(
                "正文字体",
                Self::select_control("settings-body-font", "正文字体", &self.body_font),
            ))
            .child(Self::row(
                "正文字号",
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("settings-font-decrease")
                            .focus_ring(false)
                            .small()
                            .ghost()
                            .icon(IconName::Minus)
                            .accessibility_label("减小正文字号")
                            .disabled(size <= 12.)
                            .on_click(cx.listener(|this, _, w, cx| {
                                this.change(w, cx, |p| {
                                    p.body_font_size = (p.body_font_size - 1.).max(12.)
                                })
                            })),
                    )
                    .child(
                        div()
                            .id("settings-font-size")
                            .test_support()
                            .text_sm()
                            .child(format!("{size:.0}")),
                    )
                    .child(
                        Button::new("settings-font-increase")
                            .focus_ring(false)
                            .small()
                            .ghost()
                            .icon(IconName::Plus)
                            .accessibility_label("增大正文字号")
                            .disabled(size >= 24.)
                            .on_click(cx.listener(|this, _, w, cx| {
                                this.change(w, cx, |p| {
                                    p.body_font_size = (p.body_font_size + 1.).min(24.)
                                })
                            })),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("px"),
                    ),
            ))
            .child(Self::row(
                "正文宽度",
                gpui_kit::component::button::ButtonGroup::new("settings-body-width")
                    .compact()
                    .outline()
                    .child(
                        Button::new("settings-width-standard")
                            .focus_ring(false)
                            .small()
                            .label("标准")
                            .selected(!prefs.wide_body),
                    )
                    .child(
                        Button::new("settings-width-wide")
                            .focus_ring(false)
                            .small()
                            .label("宽")
                            .selected(prefs.wide_body),
                    )
                    .on_click(cx.listener(|this, selected: &Vec<usize>, w, cx| {
                        this.change(w, cx, |p| p.wide_body = selected.first() == Some(&1))
                    })),
            ))
            .child(Self::divider(cx))
            .child(Self::row(
                "减少动态效果",
                Switch::new("settings-reduce-motion")
                    .focus_ring(false)
                    .small()
                    .checked(prefs.reduce_motion)
                    .accessibility_label("减少动态效果")
                    .on_change(cx.listener(|this, checked, w, cx| {
                        this.change(w, cx, |p| p.reduce_motion = *checked)
                    })),
            ))
            .into_any_element()
    }

    fn panel(&self, prefs: &Preferences, cx: &mut Context<Self>) -> AnyElement {
        match self.page {
            Page::Appearance => self.appearance(prefs, cx),
            Page::General => div()
                .flex()
                .flex_col()
                .gap_4()
                .child(Self::section("启动", cx))
                .child(Self::row(
                    "启动时打开",
                    Self::select_control("settings-startup", "启动时打开", &self.startup),
                ))
                .child(Self::divider(cx))
                .child(Self::row(
                    "语言",
                    div()
                        .text_color(cx.theme().muted_foreground)
                        .child("简体中文"),
                ))
                .into_any_element(),
            Page::Editor => div()
                .flex()
                .flex_col()
                .gap_4()
                .child(Self::row(
                    "拼写检查",
                    Switch::new("settings-spellcheck")
                        .focus_ring(false)
                        .disabled(true)
                        .accessibility_label("拼写检查（暂不支持）"),
                ))
                .child(Self::row(
                    "显示字数",
                    Switch::new("settings-word-count")
                        .focus_ring(false)
                        .checked(prefs.show_word_count)
                        .accessibility_label("显示字数")
                        .on_change(cx.listener(|this, checked, w, cx| {
                            this.change(w, cx, |p| p.show_word_count = *checked)
                        })),
                ))
                .child(Self::row(
                    "Markdown 快捷输入",
                    Switch::new("settings-markdown")
                        .focus_ring(false)
                        .disabled(true)
                        .accessibility_label("Markdown 快捷输入（暂不支持）"),
                ))
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child("当前编辑器暂不支持拼写检查和 Markdown 快捷输入"),
                )
                .into_any_element(),
            Page::Shortcuts => {
                let query = self.shortcut_query.read(cx).value().to_lowercase();
                let command = if cfg!(target_os = "macos") {
                    "⌘ "
                } else {
                    "Ctrl+"
                };
                let rows = SHORTCUTS
                    .iter()
                    .filter(|(label, key)| {
                        format!("{label} {command}{key}")
                            .to_lowercase()
                            .contains(&query)
                    })
                    .collect::<Vec<_>>();
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        Input::new(&self.shortcut_query)
                            .focus_ring(false)
                            .aria_label("查找快捷键")
                            .small(),
                    )
                    .when(rows.is_empty(), |v| v.child("未找到快捷键"))
                    .children(rows.into_iter().map(|(label, key)| {
                        Self::row(
                            label,
                            div()
                                .text_color(cx.theme().muted_foreground)
                                .child(format!("{command}{key}")),
                        )
                    }))
                    .into_any_element()
            }
            Page::Backup => {
                let mut content = div().flex().flex_col().gap_4();
                for (id, label, page) in [
                    ("local", "本地备份", crate::management::Page::Local),
                    ("cloud", "云端备份", crate::management::Page::Cloud),
                    ("restore", "恢复笔记本", crate::management::Page::Restore),
                ] {
                    content = content.child(Self::row(
                        label,
                        Button::new(SharedString::from(format!("settings-open-{id}")))
                            .focus_ring(false)
                            .small()
                            .outline()
                            .label("打开…")
                            .accessibility_label(format!("打开{label}"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                match crate::management::open_page(page, cx) {
                                    Ok(()) => this.close(window, cx),
                                    Err(error) => {
                                        this.navigation_error =
                                            Some(format!("无法打开管理窗口：{error}"));
                                        cx.notify();
                                    }
                                }
                            })),
                    ));
                }
                content
                    .when_some(self.navigation_error.clone(), |view, error| {
                        view.child(div().text_xs().text_color(cx.theme().danger).child(error))
                    })
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("备份不等于多设备同步"),
                    )
                    .into_any_element()
            }
            Page::About => div()
                .flex()
                .flex_col()
                .gap_4()
                .child(
                    div()
                        .text_2xl()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Anynote"),
                )
                .child(format!("版本 {}", env!("CARGO_PKG_VERSION")))
                .child(Self::section("许可证", cx))
                .child(div().text_sm().child(include_str!("../../../../LICENSE")))
                .into_any_element(),
        }
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (prefs, error, saving) = self
            .owner
            .upgrade()
            .map(|owner| {
                let owner = owner.read(cx);
                (
                    owner.preferences.clone(),
                    owner.preferences_error.clone(),
                    owner.preferences_saving,
                )
            })
            .unwrap_or_default();
        let compact = window.viewport_size().width < window.rem_size() * 44.;
        let mut nav = div()
            .id("settings-navigation")
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .w(rems(if compact { 3.5 } else { 11.5 }))
            .flex_shrink_0()
            .h_full()
            .overflow_y_scrollbar()
            .bg(cx.theme().sidebar)
            .border_r_1()
            .border_color(cx.theme().border);
        for (index, (page, id, label, icon)) in Page::ALL.into_iter().enumerate() {
            nav = nav.child(
                Button::new(SharedString::from(format!("settings-nav-{id}")))
                    .ghost()
                    .focus_ring(false)
                    .w_full()
                    .justify_start()
                    .track_focus(&self.nav_focus[index])
                    .icon(icon)
                    .accessibility_label(label)
                    .when(!compact, |button| {
                        button.child(div().flex_1().min_w_0().text_left().child(label))
                    })
                    .when(compact, |button| button.tooltip(label))
                    .selected(self.page == page)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.nav_focus[index].focus(window, cx);
                        this.page = page;
                        cx.notify();
                    })),
            );
        }
        let panel = self.panel(&prefs, cx);
        div()
            .id("app-settings")
            .test_support()
            .flex()
            .flex_col()
            .w_full()
            .h((window.rem_size() * 43.75)
                .min(window.viewport_size().height - window.rem_size() * 2.))
            .min_h_0()
            .text_sm()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(rems(3.5))
                    .flex_shrink_0()
                    .px_6()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("设置"),
                    )
                    .child(
                        Button::new("settings-close")
                            .focus_ring(false)
                            .ghost()
                            .small()
                            .icon(IconName::Close)
                            .accessibility_label("关闭设置")
                            .on_click(cx.listener(|this, _, w, cx| this.close(w, cx))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_stretch()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(nav)
                    .child(
                        div()
                            .id("settings-scroll")
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .overflow_y_scrollbar()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_5()
                                    .p_6()
                                    .child(
                                        div()
                                            .id("settings-page-title")
                                            .test_support()
                                            .text_xl()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(self.page.title()),
                                    )
                                    .child(panel),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .min_h(rems(3.5))
                    .flex_shrink_0()
                    .px_6()
                    .py_3()
                    .gap_3()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .child(div().flex_1().min_w_0().when_some(error, |v, error| {
                        v.child(div().text_xs().text_color(cx.theme().danger).child(error))
                            .child(
                                Button::new("settings-retry")
                                    .focus_ring(false)
                                    .small()
                                    .label("重试保存")
                                    .disabled(saving)
                                    .on_click(cx.listener(|this, _, w, cx| {
                                        let _ = this.owner.update(cx, |owner, cx| {
                                            owner.persist_preferences(w, cx)
                                        });
                                    })),
                            )
                    }))
                    .child(
                        Button::new("settings-done")
                            .focus_ring(false)
                            .primary()
                            .label("完成")
                            .on_click(cx.listener(|this, _, w, cx| this.close(w, cx))),
                    ),
            )
    }
}
