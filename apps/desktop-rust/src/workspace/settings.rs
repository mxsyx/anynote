use super::*;
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    FocusableExt, Icon, IndexPath,
    dialog::DialogEntrance,
    form::{Field, Form},
    input::NumberInput,
    select::{Select, SelectEvent, SelectState},
    separator::Separator,
    switch::Switch,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Page {
    General,
    Appearance,
    Shortcuts,
    About,
}

impl Page {
    const ALL: [(Self, &'static str, &'static str, IconName); 4] = [
        (Self::General, "general", "通用", IconName::Settings2),
        (Self::Appearance, "appearance", "外观", IconName::Sun),
        (Self::Shortcuts, "shortcuts", "快捷键", IconName::Keyboard),
        (Self::About, "about", "关于", IconName::Info),
    ];
    fn title(self) -> &'static str {
        Self::ALL.iter().find(|(page, ..)| *page == self).unwrap().2
    }
}

#[derive(Clone, Copy)]
enum Choice {
    Zoom,
    UiFont,
    BodyFont,
    Startup,
}

struct SettingsView {
    owner: WeakEntity<Workspace>,
    focus: FocusHandle,
    page: Page,
    nav_focus: [FocusHandle; Page::ALL.len()],
    zoom: Entity<SelectState<Vec<String>>>,
    ui_font: Entity<SelectState<Vec<String>>>,
    body_font: Entity<SelectState<Vec<String>>>,
    body_font_size: Entity<InputState>,
    startup: Entity<SelectState<Vec<String>>>,
    shortcut_focus: [FocusHandle; shortcuts::ALL.len()],
    recording: Option<usize>,
    shortcut_error: Option<String>,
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
        fonts.insert(0, "默认".into());
        for font in [&prefs.ui_font, &prefs.body_font] {
            if !font.is_empty() && !fonts.contains(font) {
                fonts.push(font.clone());
            }
        }
        let font_label = |font: &str| {
            if font.is_empty() {
                "默认".to_owned()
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
            focus: cx.focus_handle(),
            page,
            nav_focus: std::array::from_fn(|_| cx.focus_handle()),
            zoom: Self::select(zooms, &zoom_value, window, cx),
            ui_font: Self::select(fonts.clone(), &font_label(&prefs.ui_font), window, cx),
            body_font: Self::select(fonts, &font_label(&prefs.body_font), window, cx),
            body_font_size: cx.new(|cx| {
                InputState::new(window, cx)
                    .default_value(format!("{:.0}", prefs.body_font_size))
                    .min(12.)
                    .max(24.)
                    .step(1.)
            }),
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
            shortcut_focus: std::array::from_fn(|_| cx.focus_handle()),
            recording: None,
            shortcut_error: None,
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
                            prefs.ui_font = if value == "默认" {
                                String::new()
                            } else {
                                value.clone()
                            }
                        }
                        Choice::BodyFont => {
                            prefs.body_font = if value == "默认" {
                                String::new()
                            } else {
                                value.clone()
                            }
                        }
                        Choice::Startup => prefs.restore_last_book = value == "上次使用的笔记本",
                    });
                    this.focus.focus(window, cx);
                },
            ));
        }
        this.subscriptions.push(cx.subscribe_in(
            &this.body_font_size,
            window,
            |this, state, event, window, cx| match event {
                InputEvent::Change => {
                    let value = state
                        .read(cx)
                        .value()
                        .parse::<u8>()
                        .ok()
                        .filter(|value| (12..=24).contains(value));
                    if let Some(value) = value.map(f32::from)
                        && this
                            .owner
                            .upgrade()
                            .is_some_and(|owner| owner.read(cx).preferences.body_font_size != value)
                    {
                        this.change(window, cx, |prefs| prefs.body_font_size = value);
                    }
                }
                InputEvent::Blur | InputEvent::PressEnter { .. } => {
                    this.commit_body_font_size(window, cx);
                }
                _ => {}
            },
        ));
        let listener = cx.listener(Self::record_shortcut);
        this.subscriptions.push(cx.intercept_keystrokes(listener));
        if let Some(owner) = this.owner.upgrade() {
            this.subscriptions
                .push(cx.observe(&owner, |_, _, cx| cx.notify()));
        }
        this
    }

    fn record_shortcut(
        &mut self,
        event: &KeystrokeEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self.recording else { return };
        if !self.shortcut_focus[ix].is_focused(window) {
            return;
        }
        cx.stop_propagation();
        window.prevent_default();
        if event.keystroke.key == "escape" {
            self.recording = None;
            self.shortcut_error = None;
            cx.notify();
            return;
        }
        let shortcut = &shortcuts::ALL[ix];
        let Some(owner) = self.owner.upgrade() else {
            return;
        };
        let validation =
            shortcuts::validate(shortcut, &event.keystroke, &owner.read(cx).preferences, cx);
        match validation {
            Ok(key) => {
                let _ = self.owner.update(cx, |owner, cx| {
                    if key == shortcut.default_key() {
                        owner.preferences.shortcuts.remove(shortcut.id);
                    } else {
                        owner.preferences.shortcuts.insert(shortcut.id.into(), key);
                    }
                    shortcuts::apply(&owner.preferences, cx);
                    owner.persist_preferences(window, cx);
                    cx.notify();
                });
                self.recording = None;
                self.shortcut_error = None;
            }
            Err(error) => self.shortcut_error = Some(error),
        }
        cx.notify();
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

    fn commit_body_font_size(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(owner) = self.owner.upgrade() else {
            return;
        };
        let current = owner.read(cx).preferences.body_font_size;
        let value = self
            .body_font_size
            .read(cx)
            .value()
            .parse::<f32>()
            .ok()
            .filter(|value| value.is_finite())
            .map(|value| value.round().clamp(12., 24.))
            .unwrap_or(current);
        self.body_font_size.update(cx, |input, cx| {
            input.set_value(format!("{value:.0}"), window, cx);
        });
        if value != current {
            self.change(window, cx, |prefs| prefs.body_font_size = value);
        }
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_body_font_size(window, cx);
        let _ = self.owner.update(cx, |owner, cx| {
            owner.settings_open = false;
            cx.notify();
        });
        window.close_dialog(cx);
    }

    fn row(window: &Window, label: &'static str, control: impl IntoElement) -> Form {
        let compact = window.viewport_size().width < window.rem_size() * 44.;
        Form::horizontal()
            .label_width(window.rem_size() * if compact { 7. } else { 9. })
            .child(
                Field::new()
                    .label(label)
                    .items_center()
                    .min_h_9()
                    .child(div().flex().min_w_0().justify_end().child(control)),
            )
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
                .accessibility_label(label),
        )
    }

    fn divider() -> impl IntoElement {
        Separator::horizontal().my_2()
    }
    fn section(label: &'static str, cx: &App) -> impl IntoElement {
        div()
            .text_xs()
            .font_weight(FontWeight::MEDIUM)
            .text_color(cx.theme().muted_foreground)
            .child(label)
    }

    fn appearance(
        &self,
        prefs: &Preferences,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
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
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(Self::section("主题", cx))
            .child(themes)
            .child(Self::row(
                window,
                "界面缩放",
                Self::select_control("settings-zoom", "界面缩放", &self.zoom),
            ))
            .child(Self::row(
                window,
                "界面字体",
                Self::select_control("settings-ui-font", "界面字体", &self.ui_font),
            ))
            .child(Self::divider())
            .child(Self::section("阅读", cx))
            .child(Self::row(
                window,
                "正文字体",
                Self::select_control("settings-body-font", "正文字体", &self.body_font),
            ))
            .child(Self::row(
                window,
                "正文字号",
                div()
                    .id("settings-font-size")
                    .test_support()
                    .w(rems(11.))
                    .child(
                        NumberInput::new(&self.body_font_size)
                            .accessibility_label("正文字号")
                            .suffix(div().text_xs().child("px")),
                    ),
            ))
            .child(Self::row(
                window,
                "正文宽度",
                gpui_kit::component::button::ButtonGroup::new("settings-body-width")
                    .outline()
                    .child(
                        Button::new("settings-width-standard")
                            .focus_ring(false)
                            .label("标准")
                            .selected(!prefs.wide_body),
                    )
                    .child(
                        Button::new("settings-width-wide")
                            .focus_ring(false)
                            .label("宽")
                            .selected(prefs.wide_body),
                    )
                    .on_click(cx.listener(|this, selected: &Vec<usize>, w, cx| {
                        this.change(w, cx, |p| p.wide_body = selected.first() == Some(&1))
                    })),
            ))
            .child(Self::divider())
            .child(Self::row(
                window,
                "减少动态效果",
                Switch::new("settings-reduce-motion")
                    .focus_ring(false)
                    .checked(prefs.reduce_motion)
                    .accessibility_label("减少动态效果")
                    .on_change(cx.listener(|this, checked, w, cx| {
                        this.change(w, cx, |p| p.reduce_motion = *checked)
                    })),
            ))
            .into_any_element()
    }

    fn panel(&self, prefs: &Preferences, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        match self.page {
            Page::Appearance => self.appearance(prefs, window, cx),
            Page::General => div()
                .flex()
                .flex_col()
                .gap_4()
                .child(Self::section("启动", cx))
                .child(Self::row(
                    window,
                    "启动时打开",
                    Self::select_control("settings-startup", "启动时打开", &self.startup),
                ))
                .child(Self::divider())
                .child(Self::row(
                    window,
                    "语言",
                    div()
                        .text_color(cx.theme().muted_foreground)
                        .child("简体中文"),
                ))
                .into_any_element(),
            Page::Shortcuts => div()
                .flex()
                .flex_col()
                .gap_2()
                .children(shortcuts::ALL.iter().enumerate().map(|(ix, shortcut)| {
                    let recording = self.recording == Some(ix);
                    let key = shortcuts::display(shortcut.key(prefs, cx), cx);
                    let button = Button::new(SharedString::from(format!(
                        "settings-shortcut-{}",
                        shortcut.id
                    )))
                    .ghost()
                    .w_full()
                    .h_auto()
                    .min_h_9()
                    .py_2()
                    .track_focus(&self.shortcut_focus[ix])
                    .selected(recording)
                    .accessibility_label(format!(
                        "{}：{}",
                        shortcut.label,
                        if recording {
                            "请按快捷键，Esc 取消"
                        } else {
                            &key
                        }
                    ))
                    .child(
                        div()
                            .flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(div().flex_1().min_w_0().child(shortcut.label))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(shortcut.scope_label()),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .text_right()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(if recording {
                                        "请按快捷键，Esc 取消".to_owned()
                                    } else {
                                        key
                                    }),
                            ),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.recording = Some(ix);
                        this.shortcut_error = None;
                        this.shortcut_focus[ix].focus(window, cx);
                        cx.notify();
                    }));
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(button)
                        .when(recording, |view| {
                            view.when_some(self.shortcut_error.clone(), |view, error| {
                                view.child(
                                    div()
                                        .id("settings-shortcut-error")
                                        .test_support()
                                        .role(Role::Alert)
                                        .aria_label(error.clone())
                                        .px_2()
                                        .text_xs()
                                        .text_color(cx.theme().danger)
                                        .child(error),
                                )
                            })
                        })
                }))
                .child(Self::divider())
                .child(Self::section("正文导航（固定）", cx))
                .children(shortcuts::NAVIGATION.iter().map(|(label, mac, other)| {
                    let keys = shortcuts::navigation_keys(mac, other)
                        .split(" / ")
                        .map(|key| shortcuts::display(key.to_owned(), cx))
                        .collect::<Vec<_>>()
                        .join(" / ");
                    Self::row(
                        window,
                        label,
                        div().text_color(cx.theme().muted_foreground).child(keys),
                    )
                }))
                .into_any_element(),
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
                        this.commit_body_font_size(window, cx);
                        this.nav_focus[index].focus(window, cx);
                        this.page = page;
                        this.recording = None;
                        this.shortcut_error = None;
                        cx.notify();
                    })),
            );
        }
        let panel = self.panel(&prefs, window, cx);
        div()
            .id("app-settings")
            .test_support()
            .track_focus(&self.focus)
            .on_click(cx.listener(|this, _, window, cx| {
                if [&this.zoom, &this.ui_font, &this.body_font, &this.startup]
                    .into_iter()
                    .any(|state| state.read(cx).focus_handle(cx).is_focused(window))
                {
                    this.focus.focus(window, cx);
                }
            }))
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
