use super::tree_edit::Placement;
use super::*;
use gpui_kit::assets::IconName;
use gpui_kit::base::ElementExt;
use gpui_kit::component::menu::{ContextMenuExt, DropdownMenu, PopupMenu, PopupMenuItem};
use gpui_kit::component::{
    FocusableExt, Icon,
    empty::{Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyTitle},
};
use std::{cell::Cell, rc::Rc};

#[derive(Clone, Copy)]
struct NoteRowAppearance {
    selected: bool,
    expanded: bool,
    depth: usize,
}

impl NoteRowAppearance {
    fn render(&self, node: &Entry, title: AnyElement, cx: &App) -> Div {
        div()
            .w_full()
            .h_8()
            .min_w_0()
            .rounded(cx.theme().radius)
            .border_1()
            .border_color(gpui_kit::transparent_black())
            .bg(cx.theme().sidebar)
            .text_color(cx.theme().sidebar_foreground)
            .font_family(cx.theme().font_family.clone())
            .font_weight(FontWeight::NORMAL)
            .text_xs()
            .gap_2()
            .flex()
            .items_center()
            .px_2()
            .pl(rems(0.5 + self.depth as f32 * 0.75))
            .when(self.selected, |view| {
                view.bg(cx.theme().accent)
                    .text_color(cx.theme().accent_foreground)
                    .font_weight(FontWeight::MEDIUM)
                    .when(cx.theme().is_dark(), |view| {
                        view.border_color(cx.theme().border)
                    })
            })
            .child(div().w_3().flex_shrink_0().when(node.folder, |view| {
                view.child(
                    Icon::new(if self.expanded {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    })
                    .size_3p5(),
                )
            }))
            .child(
                Icon::new(if node.folder {
                    if self.expanded {
                        IconName::FolderOpen
                    } else {
                        IconName::Folder
                    }
                } else {
                    IconName::FileText
                })
                .size(rems(if node.folder { 1. } else { 14. / 16. })),
            )
            .child(title)
            .when(self.selected && !node.folder, |view| {
                view.child(
                    div()
                        .size_1p5()
                        .flex_shrink_0()
                        .rounded_full()
                        .bg(cx.theme().accent_foreground),
                )
            })
    }
}

#[derive(Clone)]
struct DragNode {
    entry: Entry,
    appearance: NoteRowAppearance,
    width: Pixels,
}

impl Render for DragNode {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.appearance
            .render(
                &self.entry,
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(self.entry.title.clone())
                    .into_any_element(),
                cx,
            )
            .w(self.width)
            .when(!self.appearance.selected, |view| {
                view.bg(cx.theme().list_hover)
            })
    }
}

impl Workspace {
    fn notebook_menu_item(label: impl Into<SharedString>) -> PopupMenuItem {
        let label = label.into();
        PopupMenuItem::element(move |_, _| {
            div()
                .id(label.clone())
                .test_support()
                .aria_label(label.clone())
                .flex()
                .flex_1()
                .h_8()
                .items_center()
                .child(label.clone())
        })
    }

    fn notebook_switcher(&self, cx: &mut Context<Self>) -> AnyElement {
        let owner = cx.weak_entity();
        let books = self.books.clone();
        let active = self.book;
        let notebook_focus = self.notebook_focus.clone();
        let current = books.iter().find(|book| Some(book.id) == active);
        let title = current
            .map(|book| book.title.clone())
            .unwrap_or_else(|| anynote_core::tr!("workspace.notebook").into());
        Button::new("workspace-notebooks")
            .track_focus(&self.notebook_focus)
            .ghost()
            .h_8()
            .text_sm()
            .child(super::notebook_dialog::notebook_icon(
                current.map_or("", |book| book.icon.as_str()),
                current.map_or("", |book| book.color.as_str()),
                cx,
            ))
            .accessibility_label(anynote_core::tr!(
                "workspace.switch_notebook_298",
                title = title
            ))
            .tooltip_with_action(
                anynote_core::tr!("workspace.switch_notebook"),
                &SwitchNotebook,
                Some("AnyNoteWorkspace"),
            )
            .w_full()
            .min_w_0()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_left()
                    .truncate()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .dropdown_caret(true)
            .disabled(self.busy)
            .dropdown_menu(move |mut menu, window, cx| {
                menu = menu
                    .action_context(notebook_focus.clone())
                    .min_w(window.rem_size() * 14.)
                    .max_w(window.rem_size() * 24.)
                    .check_side(gpui_kit::component::Side::Right);
                for book in &books {
                    let owner = owner.clone();
                    let id = book.id;
                    let label = if book.unavailable {
                        anynote_core::tr!("workspace.unavailable", book.title)
                    } else if book.external {
                        anynote_core::tr!("workspace.external", book.title)
                    } else {
                        book.title.clone()
                    };
                    menu = menu.item(
                        Self::notebook_menu_item(label)
                            .checked(Some(id) == active)
                            .disabled(book.unavailable)
                            .on_click(move |_, window, cx| {
                                let _ =
                                    owner.update(cx, |this, cx| this.switch_book(id, window, cx));
                            }),
                    );
                }
                menu = menu
                    .separator()
                    .item(
                        Self::notebook_menu_item(anynote_core::tr!("workspace.new_notebook"))
                            .icon(IconName::Plus)
                            .action(Box::new(NewBook)),
                    )
                    .item(
                        Self::notebook_menu_item(anynote_core::tr!("workspace.open_notebook"))
                            .icon(IconName::FolderOpen)
                            .action(Box::new(OpenBook)),
                    );
                if active.is_some() {
                    let rename = owner.clone();
                    menu = menu.separator().item(
                        Self::notebook_menu_item(anynote_core::tr!("workspace.notebook_settings"))
                            .icon(IconName::Settings)
                            .on_click(move |_, window, cx| {
                                let _ = rename.update(cx, |this, cx| this.edit_book(window, cx));
                            }),
                    );
                    let delete = owner.clone();
                    menu = menu.separator().item(
                        Self::notebook_menu_item(anynote_core::tr!(
                            "workspace.delete_notebook_301"
                        ))
                        .icon(
                            gpui_kit::component::Icon::new(IconName::Trash)
                                .text_color(cx.theme().danger),
                        )
                        .disabled(
                            books
                                .iter()
                                .find(|book| Some(book.id) == active)
                                .is_none_or(|book| book.unavailable),
                        )
                        .on_click(move |_, window, cx| {
                            let _ =
                                delete.update(cx, |this, cx| this.delete_book_dialog(window, cx));
                        }),
                    );
                }
                for book in books.iter().filter(|book| book.external) {
                    let detach = owner.clone();
                    let id = book.id;
                    menu = menu.item(
                        Self::notebook_menu_item(anynote_core::tr!(
                            "workspace.unregister",
                            book.title
                        ))
                        .on_click(move |_, window, cx| {
                            let _ = detach.update(cx, |this, cx| {
                                this.mutate(WorkspaceCommand::Detach { book: id }, window, cx);
                            });
                        }),
                    );
                }
                menu
            })
            .into_any_element()
    }

    fn sidebar_toggle(&self, cx: &mut Context<Self>) -> Button {
        let label = if self.sidebar_visible {
            anynote_core::tr!("workspace.hide_sidebar")
        } else {
            anynote_core::tr!("workspace.show_sidebar")
        };
        Button::new("workspace-sidebar")
            .track_focus(&self.sidebar_focus)
            .small()
            .size_8()
            .p_0()
            .ghost()
            .child(gpui_kit::component::Icon::new(IconName::PanelLeft).size(rems(14. / 16.)))
            .accessibility_label(label)
            .tooltip_with_action(label, &ToggleSidebar, Some("AnyNoteWorkspace"))
            .on_click(cx.listener(|this, _, window, cx| {
                this.toggle_sidebar(window, cx);
                this.sidebar_focus.focus(window, cx);
            }))
    }

    fn toolbar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let wide = window.viewport_size().width >= window.rem_size() * 60.;
        div()
            .id("workspace-toolbar")
            .test_support()
            .flex()
            .items_center()
            .flex_shrink_0()
            .h_12()
            .px_3()
            .gap_3()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(div().w_48().min_w_0().child(self.notebook_switcher(cx)))
                    .when(self.book.is_some(), |view| {
                        view.child(self.sidebar_toggle(cx))
                    }),
            )
            .child(
                Button::new("workspace-search")
                    .focus_ring(false)
                    .outline()
                    .bg(cx.theme().muted)
                    .min_w_0()
                    .h_8()
                    .when(!wide, |button| button.w_8())
                    .icon(IconName::Search)
                    .when(wide, |button| {
                        button
                            .w_64()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_left()
                                    .truncate()
                                    .text_xs()
                                    .font_weight(FontWeight::NORMAL)
                                    .text_color(cx.theme().muted_foreground)
                                    .child(anynote_core::tr!("workspace.search_notes")),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .when_some(
                                        gpui_kit::component::kbd::Kbd::global_binding_for_action(
                                            &SearchNotes,
                                            window,
                                        ),
                                        |view, key| view.child(key.appearance(false)),
                                    ),
                            )
                    })
                    .accessibility_label(anynote_core::tr!("workspace.search_notes"))
                    .tooltip_with_action(
                        anynote_core::tr!("workspace.search_notes"),
                        &SearchNotes,
                        None,
                    )
                    .selected(self.show_search)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_search(window, cx);
                    })),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .justify_end()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("workspace-theme")
                            .focus_ring(false)
                            .small()
                            .size_8()
                            .p_0()
                            .ghost()
                            .child(
                                Icon::new(if cx.theme().is_dark() {
                                    IconName::Sun
                                } else {
                                    IconName::Moon
                                })
                                .size(rems(14. / 16.)),
                            )
                            .accessibility_label(if cx.theme().is_dark() {
                                anynote_core::tr!("workspace.switch_to_light_mode")
                            } else {
                                anynote_core::tr!("workspace.switch_to_dark_mode")
                            })
                            .tooltip(if cx.theme().is_dark() {
                                anynote_core::tr!("workspace.switch_to_light_mode")
                            } else {
                                anynote_core::tr!("workspace.switch_to_dark_mode")
                            })
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.preferences.theme = if cx.theme().is_dark() {
                                    "light"
                                } else {
                                    "dark"
                                }
                                .into();
                                this.apply_theme(window, cx);
                                this.persist_preferences(window, cx);
                            })),
                    )
                    .child(
                        Button::new("workspace-backup")
                            .track_focus(&self.backup_focus)
                            .small()
                            .size_8()
                            .p_0()
                            .ghost()
                            .child(Icon::new(IconName::Cloud).size(rems(18. / 16.)))
                            .accessibility_label(anynote_core::tr!("workspace.backup_and_restore"))
                            .tooltip_with_action(
                                anynote_core::tr!("workspace.backup_and_restore"),
                                &crate::management::OpenManagement,
                                None,
                            )
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.backup_focus.focus(window, cx);
                                crate::management::open_dialog(window, cx);
                            })),
                    )
                    .child(
                        Button::new("workspace-settings")
                            .focus_ring(false)
                            .small()
                            .size_8()
                            .p_0()
                            .ghost()
                            .child(Icon::new(IconName::Settings).size(rems(18. / 16.)))
                            .accessibility_label(anynote_core::tr!("workspace.settings"))
                            .tooltip_with_action(
                                anynote_core::tr!("workspace.settings"),
                                &Settings,
                                None,
                            )
                            .on_click(cx.listener(|this, _, window, cx| this.settings(window, cx))),
                    ),
            )
    }

    fn notebook_empty(&self, cx: &mut Context<Self>) -> AnyElement {
        Empty::new()
            .size_full()
            .header(
                EmptyHeader::new()
                    .title(EmptyTitle::new().text_xl().child(if self.busy {
                        anynote_core::tr!("workspace.opening_notebook")
                    } else if self.books.is_empty() {
                        anynote_core::tr!("workspace.start_writing")
                    } else {
                        anynote_core::tr!("workspace.notebook_unavailable")
                    }))
                    .description(EmptyDescription::new().child(if self.books.is_empty() {
                        anynote_core::tr!(
                            "workspace.create_a_notebook_or_open_an_existing_notebook_directory"
                        )
                    } else {
                        anynote_core::tr!(
                            "workspace.connect_the_notebook_s_disk_and_refresh_or_open"
                        )
                    })),
            )
            .content(
                EmptyContent::new().child(
                    div()
                        .flex()
                        .flex_wrap()
                        .justify_center()
                        .gap_2()
                        .child(
                            Button::new("workspace-create-book")
                                .focus_ring(false)
                                .label(anynote_core::tr!("workspace.new_notebook"))
                                .disabled(self.busy)
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.create_book(window, cx)),
                                ),
                        )
                        .child(
                            Button::new("workspace-attach")
                                .focus_ring(false)
                                .label(anynote_core::tr!("workspace.open_notebook"))
                                .disabled(self.busy)
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.pick(true, window, cx)),
                                ),
                        ),
                ),
            )
            .into_any_element()
    }
    fn document_actions(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(snapshot) = &self.snapshot else {
            return div().into_any_element();
        };
        if snapshot.primary_pdf().is_none() && snapshot.primary_image().is_none() {
            return div().into_any_element();
        }
        let label = anynote_core::tr!("workspace.open_reader");
        div()
            .flex()
            .items_center()
            .flex_shrink_0()
            .gap_1()
            .child(
                Button::new("workspace-open-reader")
                    .focus_ring(false)
                    .small()
                    .size_8()
                    .p_0()
                    .ghost()
                    .accessibility_label(label)
                    .tooltip(label)
                    .child(crate::assets::toolbar_icon(IconName::BookOpenText))
                    .disabled(self.busy)
                    .on_click(cx.listener(|this, _, window, cx| this.open_reader(window, cx))),
            )
            .into_any_element()
    }

    fn sidebar(&self, cx: &mut Context<Self>) -> AnyElement {
        let owner = cx.weak_entity();
        let mut content = div()
            .flex()
            .flex_col()
            .size_full()
            .gap_2()
            .px_2()
            .pb_2()
            .bg(cx.theme().sidebar)
            .text_color(cx.theme().sidebar_foreground)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .h_10()
                    .flex_shrink_0()
                    .child(
                        div()
                            .flex_1()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(cx.theme().muted_foreground)
                            .child(anynote_core::tr!("workspace.notebook_contents")),
                    )
                    .child(
                        Button::new("workspace-new-folder")
                            .focus_ring(false)
                            .small()
                            .size_8()
                            .p_0()
                            .ghost()
                            .child(Icon::new(IconName::FolderPlus).size(rems(14. / 16.)))
                            .accessibility_label(anynote_core::tr!("workspace.new_folder"))
                            .tooltip_with_action(
                                anynote_core::tr!("workspace.new_folder"),
                                &NewFolder,
                                Some("AnyNoteWorkspace"),
                            )
                            .disabled(self.busy)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.create_folder(window, cx)),
                            ),
                    )
                    .child(
                        Button::new("workspace-import")
                            .small()
                            .size_8()
                            .p_0()
                            .ghost()
                            .child(Icon::new(IconName::Import).size(rems(14. / 16.)))
                            .accessibility_label(anynote_core::tr!("workspace.import.menu"))
                            .tooltip_with_action(
                                anynote_core::tr!("workspace.import.menu"),
                                &ImportFiles,
                                None,
                            )
                            .disabled(self.busy || self.book.is_none())
                            .on_click(
                                cx.listener(|this, _, window, cx| this.pick(false, window, cx)),
                            ),
                    )
                    .child(
                        Button::new("workspace-new-note")
                            .focus_ring(false)
                            .small()
                            .size_8()
                            .p_0()
                            .ghost()
                            .child(Icon::new(IconName::Plus).size(rems(14. / 16.)))
                            .accessibility_label(anynote_core::tr!("shell.new_note"))
                            .tooltip_with_action(
                                anynote_core::tr!("shell.new_note"),
                                &NewNote,
                                None,
                            )
                            .disabled(self.busy)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.create_note(window, cx)),
                            ),
                    ),
            );
        content = content.child(
            div()
                .id("workspace-note-tree")
                .track_focus(&self.tree_region_focus)
                .test_support()
                .flex_1()
                .min_h_0()
                .child(
                    gpui_kit::base::Tree::new(&self.tree)
                        .item(move |_, entry, row_state, _, cx| {
                            let key = entry.item().id.clone();
                            let owner_open = owner.clone();
                            let owner_drop = owner.clone();
                            let owner_drag_move = owner.clone();
                            let owner_indicator = owner.clone();
                            let owner_can_drop = owner.clone();
                            let owner_menu = owner.clone();
                            let node = owner.upgrade().and_then(|view| {
                                view.read(cx)
                                    .nodes
                                    .iter()
                                    .chain(
                                        view.read(cx)
                                            .rename
                                            .as_ref()
                                            .and_then(|rename| rename.pending.as_ref()),
                                    )
                                    .find(|n| n.id.note().to_string() == key.as_ref())
                                    .cloned()
                            });
                            let Some(node) = node else {
                                return div().into_any_element();
                            };
                            let menu_node = node.clone();
                            let menu_key = key.clone();
                            let appearance = NoteRowAppearance {
                                selected: row_state.is_selected(),
                                expanded: entry.is_expanded(),
                                depth: entry.depth(),
                            };
                            let drag = DragNode {
                                entry: node.clone(),
                                appearance,
                                width: px(0.),
                            };
                            let row_width = Rc::new(Cell::new(px(0.)));
                            let drag_width = row_width.clone();
                            let target = node.clone();
                            let hover_target = node.clone();
                            let can_drop_target = node.clone();
                            let input = owner.upgrade().and_then(|view| {
                                view.read(cx)
                                    .rename
                                    .as_ref()
                                    .filter(|rename| rename.id == node.id)
                                    .map(|rename| (rename.input.clone(), rename.saving))
                            });
                            let editing = input.is_some();
                            let title = if let Some((input, saving)) = input {
                                let owner = owner.clone();
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .capture_key_down(move |event, window, cx| {
                                        if event.keystroke.key == "escape" {
                                            let _ = owner.update(cx, |this, cx| {
                                                let composing =
                                                    this.rename.as_ref().is_some_and(|rename| {
                                                        rename.input.update(cx, |input, cx| {
                                                            input
                                                                .marked_text_range(window, cx)
                                                                .is_some()
                                                        })
                                                    });
                                                if !composing {
                                                    this.cancel_rename(true, window, cx);
                                                    cx.stop_propagation();
                                                }
                                            });
                                        }
                                    })
                                    .child(
                                        Input::new(&input)
                                            .id("workspace-rename")
                                            .disabled(saving)
                                            .aria_label(anynote_core::tr!("workspace.rename"))
                                            .small()
                                            .h_6()
                                            .focus_ring(false),
                                    )
                                    .into_any_element()
                            } else {
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .child(node.title.clone())
                                    .into_any_element()
                            };
                            let id = node.id.clone();
                            let indicator_id = id.note();
                            div()
                                .id(SharedString::from(format!("node-{}", id.note())))
                                .test_support()
                                .when(!editing, |view| {
                                    view.on_drag(drag, move |drag, _, _, cx| {
                                        cx.new(|_| DragNode {
                                            width: drag_width.get(),
                                            ..drag.clone()
                                        })
                                    })
                                })
                                .on_drag_move(move |event: &DragMoveEvent<DragNode>, _, cx| {
                                    let _ = owner_drag_move.update(cx, |this, cx| {
                                        let placement = Placement::at(
                                            hover_target.folder,
                                            event.bounds,
                                            event.event.position,
                                        );
                                        let next = (event.bounds.contains(&event.event.position)
                                            && this
                                                .drop_location(
                                                    &event.drag(cx).entry,
                                                    &hover_target,
                                                    placement,
                                                )
                                                .is_some())
                                        .then_some((hover_target.id.note(), placement));
                                        if (next.is_some()
                                            || this.drop_target.is_some_and(|(id, _)| {
                                                id == hover_target.id.note()
                                            }))
                                            && this.drop_target != next
                                        {
                                            this.drop_target = next;
                                            cx.notify();
                                        }
                                    });
                                })
                                .can_drop(move |drag, _, cx| {
                                    let Some(drag) = drag.downcast_ref::<DragNode>() else {
                                        return false;
                                    };
                                    owner_can_drop.upgrade().is_some_and(|owner| {
                                        let this = owner.read(cx);
                                        this.drop_target.is_some_and(|(id, placement)| {
                                            id == can_drop_target.id.note()
                                                && this
                                                    .drop_location(
                                                        &drag.entry,
                                                        &can_drop_target,
                                                        placement,
                                                    )
                                                    .is_some()
                                        })
                                    })
                                })
                                .on_drop(move |drag: &DragNode, window, cx| {
                                    let _ = owner_drop.update(cx, |this, cx| {
                                        this.drop_node(&drag.entry, &target, window, cx)
                                    });
                                })
                                .child(
                                    appearance
                                        .render(&node, title, cx)
                                        .id(SharedString::from(format!("open-{}", id.note())))
                                        .test_support()
                                        .hover(|style| style.bg(cx.theme().list_hover))
                                        .on_prepaint(move |bounds, _, _| {
                                            row_width.set(bounds.size.width);
                                        })
                                        .relative()
                                        .child(
                                            div()
                                                .absolute()
                                                .inset_0()
                                                .rounded(cx.theme().radius)
                                                .drag_over::<DragNode>(move |style, _, _, cx| {
                                                let placement = owner_indicator
                                                    .upgrade()
                                                    .and_then(|owner| owner.read(cx).drop_target)
                                                    .filter(|(target, _)| *target == indicator_id)
                                                    .map(|(_, placement)| placement);
                                                match placement {
                                                    Some(Placement::Before) => style
                                                        .border_t_2()
                                                        .border_color(cx.theme().primary),
                                                    Some(Placement::After) => style
                                                        .border_b_2()
                                                        .border_color(cx.theme().primary),
                                                    Some(Placement::Inside) => style
                                                        .border_1()
                                                        .border_color(cx.theme().primary),
                                                    None => style,
                                                }
                                            }),
                                        )
                                        .on_click(move |_, window, cx| {
                                            if editing {
                                                return;
                                            }
                                            let _ = owner_open.update(cx, |this, cx| {
                                                if let Some(ix) = this.tree.read(cx).index_of(&key)
                                                {
                                                    this.tree.update(cx, |tree, cx| {
                                                        tree.set_selected_index(Some(ix), cx)
                                                    });
                                                }
                                                if !node.folder && !node.deleted {
                                                    this.rename_then_open(id.clone(), window, cx);
                                                }
                                            });
                                        }),
                                )
                                .map(|view| {
                                    if editing {
                                        return view.into_any_element();
                                    }
                                    view.context_menu(move |menu, _, cx| {
                                        let (busy, exporting) = owner_menu
                                            .update(cx, |this, cx| {
                                                if let Some(ix) =
                                                    this.tree.read(cx).index_of(&menu_key)
                                                {
                                                    this.tree.update(cx, |tree, cx| {
                                                        tree.set_selected_index(Some(ix), cx)
                                                    });
                                                }
                                                (this.busy, this.exporting)
                                            })
                                            .unwrap_or((true, true));
                                        Self::node_menu(
                                            menu,
                                            Some(menu_node.clone()),
                                            owner_menu.clone(),
                                            busy,
                                            exporting,
                                        )
                                    })
                                    .into_any_element()
                                })
                                .into_any_element()
                        })
                        .list_style(StyleRefinement::default().flex_grow_1().size_full())
                        .size_full(),
                ),
        );
        content.into_any_element()
    }
    fn node_menu(
        mut menu: PopupMenu,
        selected: Option<Entry>,
        owner: WeakEntity<Self>,
        busy: bool,
        exporting: bool,
    ) -> PopupMenu {
        if let Some(node) = &selected {
            if node.folder && !node.deleted {
                let owner_create = owner.clone();
                let parent = node.id.note();
                menu = menu.item(
                    PopupMenuItem::new(anynote_core::tr!("shell.new_note"))
                        .action(Box::new(NewNote))
                        .on_click(move |_, window, cx| {
                            let _ = owner_create.update(cx, |this, cx| {
                                this.begin_create(Some(parent), false, window, cx)
                            });
                        }),
                );
                let owner_import = owner.clone();
                let folder = node.id.clone();
                menu = menu.item(
                    PopupMenuItem::new(anynote_core::tr!("workspace.import.menu"))
                        .disabled(busy)
                        .action(Box::new(ImportFiles))
                        .on_click(move |_, window, cx| {
                            let _ = owner_import.update(cx, |this, cx| {
                                this.import_into(folder.clone(), window, cx);
                            });
                        }),
                );
            }
            if !node.folder && !node.deleted && node.kind == "markdown" {
                let owner_export = owner.clone();
                let node = node.clone();
                menu = menu.item(
                    PopupMenuItem::new(anynote_core::tr!("workspace.export.menu"))
                        .disabled(busy || exporting)
                        .on_click(move |_, window, cx| {
                            let _ = owner_export.update(cx, |this, cx| {
                                this.export_note(node.clone(), window, cx);
                            });
                        }),
                );
            }
            let owner_rename = owner.clone();
            let rename_id = node.id.clone();
            menu = menu.item(
                PopupMenuItem::new(anynote_core::tr!("workspace.rename"))
                    .action(Box::new(RenameSelected))
                    .on_click(move |_, window, cx| {
                        let _ = owner_rename.update(cx, |this, cx| {
                            this.rename_node(rename_id.clone(), window, cx)
                        });
                    }),
            );
            let id = node.id.clone();
            let restore = node.deleted;
            let owner_trash = owner.clone();
            menu = menu.item(
                PopupMenuItem::new(if restore {
                    anynote_core::tr!("workspace.restore_from_trash")
                } else {
                    anynote_core::tr!("workspace.move_to_trash")
                })
                .when(!restore, |item| item.action(Box::new(TrashSelected)))
                .on_click(move |_, window, cx| {
                    let _ = owner_trash.update(cx, |this, cx| {
                        this.trash_node(id.clone(), restore, window, cx);
                    });
                }),
            );
            let owner_move = owner.clone();
            let node = node.clone();
            menu = menu.item(
                PopupMenuItem::new(anynote_core::tr!("workspace.move_to_notebook")).on_click(
                    move |_, window, cx| {
                        let _ = owner_move.update(cx, |this, cx| {
                            this.transfer_dialog(node.clone(), window, cx)
                        });
                    },
                ),
            );
        }

        menu
    }
    fn transfer_dialog(&mut self, node: Entry, window: &mut Window, cx: &mut Context<Self>) {
        let books = self
            .books
            .iter()
            .filter(|b| b.id != node.id.notebook() && !b.unavailable)
            .cloned()
            .collect::<Vec<_>>();
        let owner = cx.weak_entity();
        let operation = Uuid::new_v4();
        window.open_dialog(cx, move |dialog, _, _| {
            let mut content = div().flex().flex_col().gap_2();
            if books.is_empty() {
                content = content.child(anynote_core::tr!(
                    "workspace.create_or_open_another_notebook_first"
                ));
            }
            for book in &books {
                let owner = owner.clone();
                let node = node.clone();
                let target = book.id;
                content = content.child(
                    Button::new(SharedString::from(book.id.to_string()))
                        .focus_ring(false)
                        .label(book.title.clone())
                        .on_click(move |_, window, cx| {
                            window.close_dialog(cx);
                            let _ = owner.update(cx, |this, cx| {
                                this.mutate(
                                    WorkspaceCommand::Transfer {
                                        id: node.id.clone(),
                                        expected: node.revision,
                                        target,
                                        parent: None,
                                        copy: false,
                                        operation,
                                    },
                                    window,
                                    cx,
                                )
                            });
                        }),
                );
            }
            dialog
                .title(anynote_core::tr!("workspace.move_to_notebook"))
                .child(content)
        });
    }
    fn reading(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let content = self.document_pane(cx);
        let side_panel =
            !self.focus_mode && window.viewport_size().width >= window.rem_size() * 70.;
        let mut search = self.editor.as_ref().and_then(|editor| {
            editor.update(cx, |editor, cx| {
                editor
                    .is_search_visible()
                    .then(|| editor.render_find_replace(cx))
            })
        });
        let controls = self
            .editor
            .as_ref()
            .map(|editor| editor.update(cx, |editor, cx| editor.render_toolbar(cx)));
        div()
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .when(self.snapshot.is_some(), |view| {
                view.child(
                    div()
                        .id("workspace-document-toolbar")
                        .test_support()
                        .flex()
                        .items_center()
                        .min_w_0()
                        .flex_shrink_0()
                        .h_11()
                        .border_b_1()
                        .border_color(cx.theme().border)
                        .bg(cx.theme().background)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .when_some(controls, |view, toolbar| view.child(toolbar)),
                        )
                        .child(
                            Button::new("workspace-focus-mode")
                                .focus_ring(false)
                                .small()
                                .size_8()
                                .p_0()
                                .ghost()
                                .child(crate::assets::toolbar_icon(if self.focus_mode {
                                    IconName::Minimize
                                } else {
                                    IconName::Expand
                                }))
                                .accessibility_label(if self.focus_mode {
                                    anynote_core::tr!("workspace.exit_focus_mode")
                                } else {
                                    anynote_core::tr!("workspace.focus_mode")
                                })
                                .tooltip_with_action(
                                    anynote_core::tr!("workspace.focus_mode"),
                                    &ToggleFocusMode,
                                    Some("AnyNoteWorkspace"),
                                )
                                .selected(self.focus_mode)
                                .toggled(self.focus_mode)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.toggle_focus_mode(window, cx)
                                })),
                        )
                        .child(self.document_actions(cx))
                        .child(
                            Button::new("workspace-inspector-toggle")
                                .focus_ring(false)
                                .small()
                                .size_8()
                                .p_0()
                                .ghost()
                                .child(crate::assets::toolbar_icon(IconName::PanelRight))
                                .accessibility_label(anynote_core::tr!(
                                    "workspace.toggle_outline_panel"
                                ))
                                .tooltip_with_action(
                                    anynote_core::tr!("workspace.toggle_outline"),
                                    &ToggleOutline,
                                    Some("AnyNoteWorkspace"),
                                )
                                .selected(self.inspector_visible)
                                .disabled(
                                    self.focus_mode
                                        || window.viewport_size().width < window.rem_size() * 70.,
                                )
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.toggle_outline(window, cx)
                                })),
                        )
                        .pr_3(),
                )
            })
            .when(!side_panel, |view| {
                view.when_some(search.take(), |view, search| {
                    view.child(
                        div()
                            .px_3()
                            .pt_4()
                            .bg(crate::document_editor::canvas_color(cx))
                            .child(search),
                    )
                })
            })
            .child(
                div()
                    .flex()
                    .items_stretch()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .bg(crate::document_editor::canvas_color(cx))
                    .child(
                        div()
                            .track_focus(&self.document_region_focus)
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .child(content),
                    )
                    .when(
                        self.snapshot.is_some()
                            && side_panel
                            && (self.inspector_visible || search.is_some()),
                        |view| {
                            view.child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_3()
                                    .w(rems(22.))
                                    .flex_shrink_0()
                                    .py_5()
                                    .pr_8()
                                    .min_h_0()
                                    .when_some(search, |view, search| view.child(search))
                                    .when(self.inspector_visible, |view| {
                                        view.child(self.document_inspector(cx))
                                    }),
                            )
                        },
                    ),
            )
            .into_any_element()
    }
    fn document_pane(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(snapshot) = &self.snapshot else {
            let title = self
                .books
                .iter()
                .find(|book| Some(book.id) == self.book)
                .map(|book| book.title.clone())
                .unwrap_or_else(|| anynote_core::tr!("workspace.notebook").into());
            return div()
                .id("notebook-content")
                .size_full()
                .child(
                    Empty::new()
                        .size_full()
                        .header(
                            EmptyHeader::new().title(
                                EmptyTitle::new()
                                    .text_lg()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(title),
                            ),
                        )
                        .content(
                            EmptyContent::new().child(
                                Button::new("notebook-new-note")
                                    .icon(IconName::Plus)
                                    .label(anynote_core::tr!("shell.new_note"))
                                    .disabled(self.busy)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.create_note(window, cx)
                                    })),
                            ),
                        ),
                )
                .into_any_element();
        };
        let owner = cx.weak_entity();
        let pane = div()
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .bg(cx.theme().background)
            .when(self.editor.is_none(), |pane| {
                pane.child(
                    div()
                        .px_6()
                        .py_3()
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(snapshot.content().title().to_owned()),
                )
            });
        if let Some(editor) = &self.editor {
            return pane
                .child(div().flex_1().min_h_0().min_w_0().child(editor.clone()))
                .into_any_element();
        }
        let image_scope = Some((snapshot.id().clone(), snapshot.head()));
        let client = self.client(cx);
        pane.child(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .max_w(rems(if self.preferences.wide_body {
                    64.
                } else {
                    47.5
                }))
                .mx_auto()
                .px_6()
                .py_3()
                .font_family(if self.preferences.body_font.is_empty() {
                    cx.theme().font_family.clone()
                } else {
                    self.preferences.body_font.clone().into()
                })
                .text_size(rems(self.preferences.body_font_size / 16.))
                .child(
                    TextView::new(&self.reader)
                        .markdown_extensions(self.reading_extensions.clone())
                        .image_source(move |uri| {
                            reading::image_source(uri, image_scope.clone(), client.clone())
                        })
                        .scrollable(true)
                        .on_link_click(move |url, _, window, cx| {
                            let _ = owner.update(cx, |this, cx| this.follow_link(url, window, cx));
                        }),
                ),
        )
        .into_any_element()
    }
}
impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("workspace")
            .key_context("AnyNoteWorkspace")
            .track_focus(&self.focus)
            .flex()
            .flex_col()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .on_action(cx.listener(
                |this, action: &crate::document_editor::RunCommand, window, cx| {
                    if action.name() == "find" && this.layout_shortcut_available(window, cx) {
                        if let Some(editor) = this.editor.clone() {
                            editor.update(cx, |editor, cx| editor.open_find_replace(window, cx));
                        }
                    } else {
                        cx.propagate();
                    }
                },
            ))
            .on_action(cx.listener(|this, _: &NewBook, window, cx| {
                if this.layout_shortcut_available(window, cx) {
                    this.create_book(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &NewNote, window, cx| this.create_note(window, cx)))
            .on_action(
                cx.listener(|this, _: &NewFolder, window, cx| this.create_folder(window, cx)),
            )
            .on_action(cx.listener(|this, _: &OpenBook, window, cx| {
                if this.layout_shortcut_available(window, cx) {
                    this.pick(true, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &SearchNotes, window, cx| {
                this.open_search(window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenTrash, window, cx| {
                if this.layout_shortcut_available(window, cx) {
                    this.open_trash(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Settings, window, cx| this.settings(window, cx)))
            .on_action(
                cx.listener(|this, _: &ImportFiles, window, cx| this.pick(false, window, cx)),
            )
            .on_action(cx.listener(|this, _: &Refresh, window, cx| this.refresh(window, cx)))
            .on_action(cx.listener(|this, _: &CloseNote, window, cx| {
                this.close_note(window, cx);
            }))
            .on_action(cx.listener(|this, _: &RenameSelected, window, cx| {
                if this.rename.is_none()
                    && !window.has_active_dialog(cx)
                    && let Some(node) = this.selected(cx)
                {
                    this.rename_node(node.id, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &TrashSelected, window, cx| {
                if this.rename.is_none()
                    && !window.has_active_dialog(cx)
                    && let Some(node) = this.selected(cx)
                {
                    this.trash_node(node.id, false, window, cx);
                }
            }))
            .on_action(
                cx.listener(|this, _: &ToggleSidebar, window, cx| this.toggle_sidebar(window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &ToggleOutline, window, cx| this.toggle_outline(window, cx)),
            )
            .on_action(cx.listener(|this, _: &ToggleFocusMode, window, cx| {
                this.toggle_focus_mode(window, cx)
            }))
            .on_action(cx.listener(|this, _: &SwitchNotebook, window, cx| {
                this.switch_notebook_menu(window, cx)
            }))
            .on_action(cx.listener(|this, _: &FocusNextRegion, window, cx| {
                this.focus_region(false, window, cx)
            }))
            .on_action(cx.listener(|this, _: &FocusPreviousRegion, window, cx| {
                this.focus_region(true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &TreeFirst, _, cx| {
                this.tree.update(cx, |tree, cx| {
                    tree.set_selected_index(Some(0), cx);
                    tree.scroll_to_item(0, ScrollStrategy::Top);
                })
            }))
            .on_action(cx.listener(|this, _: &TreeLast, _, cx| {
                let mut ix = 0;
                while this.tree.read(cx).entry(ix + 1).is_some() {
                    ix += 1;
                }
                this.tree.update(cx, |tree, cx| {
                    tree.set_selected_index(Some(ix), cx);
                    tree.scroll_to_item(ix, ScrollStrategy::Bottom);
                });
            }))
            .on_action(cx.listener(|this, _: &OpenSelected, window, cx| {
                if this.rename.is_some() {
                    return;
                }
                if let Some(node) = this.selected(cx)
                    && !node.folder
                    && !node.deleted
                {
                    this.open_note(node.id, None, window, cx);
                }
            }))
            .on_action(
                cx.listener(|this, _: &crate::shell::CloseWindow, window, cx| {
                    this.close_window(window, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &crate::shell::ZoomIn, window, cx| {
                this.preferences.font_size = (this.preferences.font_size + 2.).min(32.);
                this.apply_theme(window, cx);
                this.persist_preferences(window, cx);
            }))
            .on_action(cx.listener(|this, _: &crate::shell::ZoomOut, window, cx| {
                this.preferences.font_size = (this.preferences.font_size - 2.).max(12.);
                this.apply_theme(window, cx);
                this.persist_preferences(window, cx);
            }))
            .on_action(
                cx.listener(|this, _: &crate::shell::ResetZoom, window, cx| {
                    this.preferences.font_size = 16.;
                    this.apply_theme(window, cx);
                    this.persist_preferences(window, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &crate::shell::ToggleTheme, window, cx| {
                    this.preferences.theme = if cx.theme().is_dark() {
                        "light"
                    } else {
                        "dark"
                    }
                    .into();
                    this.apply_theme(window, cx);
                    this.persist_preferences(window, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &crate::shell::FollowSystemTheme, window, cx| {
                    this.preferences.theme = "system".into();
                    this.apply_theme(window, cx);
                    this.persist_preferences(window, cx);
                }),
            )
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                if let Some(book) = this.book
                    && let Some(path) = paths.paths().first()
                {
                    this.mutate(
                        WorkspaceCommand::Import {
                            book,
                            parent: None,
                            path: path.clone(),
                        },
                        window,
                        cx,
                    );
                }
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" && this.focus_mode {
                    this.focus_mode = false;
                    cx.notify();
                    cx.stop_propagation();
                }
            }))
            .when(!self.focus_mode, |view| {
                view.child(self.toolbar(window, cx))
            })
            .when(!self.status.is_empty() && !self.busy, |view| {
                view.child(
                    div()
                        .id("workspace-status")
                        .test_support()
                        .role(Role::Status)
                        .aria_label(self.status.clone())
                        .flex()
                        .flex_shrink_0()
                        .gap_2()
                        .px_3()
                        .py_1()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(self.status.clone())
                        .when(self.operation.is_some(), |view| {
                            view.child(
                                Button::new("workspace-retry")
                                    .focus_ring(false)
                                    .label(anynote_core::tr!("workspace.retry_operation"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        if let Some(command) = this.operation.clone() {
                                            this.mutate(command, window, cx);
                                        }
                                    })),
                            )
                        }),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .child(if self.book.is_none() {
                        self.notebook_empty(cx)
                    } else if !self.sidebar_visible || self.focus_mode {
                        self.reading(window, cx)
                    } else {
                        gpui_kit::component::resizable::h_resizable("workspace-split")
                            .with_state(&self.sidebar_split)
                            .child(
                                gpui_kit::component::resizable::resizable_panel()
                                    .size(window.rem_size() * self.sidebar_width_rem)
                                    .fixed()
                                    .size_range(
                                        (window.rem_size() * 14.)..(window.rem_size() * 26.),
                                    )
                                    .child(self.sidebar(cx)),
                            )
                            .child(
                                gpui_kit::component::resizable::resizable_panel()
                                    .child(self.reading(window, cx)),
                            )
                            .into_any_element()
                    }),
            )
    }
}

pub(super) fn age(timestamp: i64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64;
    let minutes = now.saturating_sub(timestamp).max(0) / 60_000;
    match minutes {
        0 => anynote_core::tr!("workspace.just_now").into(),
        1..60 => anynote_core::tr!("workspace.min_ago", minutes = minutes),
        60..1440 => anynote_core::tr!("workspace.hr_ago", minutes / 60),
        _ => anynote_core::tr!("workspace.d_ago", minutes / 1440),
    }
}
