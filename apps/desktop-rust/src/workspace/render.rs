use super::*;
use gpui_kit::assets::IconName;
use gpui_kit::component::FocusableExt;
use gpui_kit::component::button::ButtonGroup;
use gpui_kit::component::menu::{ContextMenuExt, DropdownMenu, PopupMenu, PopupMenuItem};
use gpui_kit::component::tooltip::Tooltip;

impl Workspace {
    fn toolbar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let owner = cx.weak_entity();
        let books = self.books.clone();
        let active = self.book;
        let selected_collection = self.collection;
        let sidebar_visible = self.sidebar_visible;
        let selected_node = self.selected(cx);
        let notebook_focus = self.notebook_focus.clone();
        let title = books
            .iter()
            .find(|book| Some(book.id) == active)
            .map(|book| book.title.clone())
            .unwrap_or_else(|| "笔记本".into());
        let wide = window.viewport_size().width >= window.rem_size() * 60.;
        div()
            .id("workspace-toolbar")
            .test_support()
            .flex()
            .items_center()
            .flex_shrink_0()
            .h_10()
            .px_3()
            .gap_3()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                div().flex_1().min_w_0().flex().items_center().child(
                    Button::new("workspace-notebooks")
                        .focus_ring(false)
                        .track_focus(&self.notebook_focus)
                        .small()
                        .ghost()
                        .icon(IconName::BookOpen)
                        .accessibility_label(format!("切换笔记本：{title}"))
                        .max_w_48()
                        .min_w_0()
                        .child(
                            div()
                                .min_w_0()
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
                                .label("切换笔记本");
                            for book in &books {
                                let owner = owner.clone();
                                let id = book.id;
                                let label = if book.unavailable {
                                    format!("{} · 不可用", book.title)
                                } else if book.external {
                                    format!("{} · 外部", book.title)
                                } else {
                                    book.title.clone()
                                };
                                menu = menu.item(
                                    PopupMenuItem::new(label)
                                        .checked(Some(id) == active)
                                        .disabled(book.unavailable)
                                        .on_click(move |_, window, cx| {
                                            let _ = owner.update(cx, |this, cx| {
                                                this.switch_book(id, window, cx)
                                            });
                                        }),
                                );
                            }
                            let create = owner.clone();
                            let open = owner.clone();
                            menu = menu
                                .separator()
                                .item(
                                    PopupMenuItem::new("新建笔记本…")
                                        .icon(IconName::Plus)
                                        .on_click(move |_, window, cx| {
                                            let _ = create.update(cx, |this, cx| {
                                                this.name_dialog("book", window, cx)
                                            });
                                        }),
                                )
                                .item(
                                    PopupMenuItem::new("打开笔记本…")
                                        .icon(IconName::FolderOpen)
                                        .on_click(move |_, window, cx| {
                                            let _ = open
                                                .update(cx, |this, cx| this.pick(true, window, cx));
                                        }),
                                );
                            if active.is_some() {
                                let rename = owner.clone();
                                menu = menu.separator().item(
                                    PopupMenuItem::new("笔记本设置…").on_click(
                                        move |_, window, cx| {
                                            let _ = rename.update(cx, |this, cx| {
                                                this.name_dialog("rename-book", window, cx)
                                            });
                                        },
                                    ),
                                );
                                let delete = owner.clone();
                                menu = menu.item(
                                    PopupMenuItem::new("删除笔记本…")
                                        .icon(IconName::Trash)
                                        .disabled(
                                            books
                                                .iter()
                                                .find(|book| Some(book.id) == active)
                                                .is_none_or(|book| book.unavailable),
                                        )
                                        .on_click(move |_, window, cx| {
                                            let _ = delete.update(cx, |this, cx| {
                                                this.delete_book_dialog(window, cx)
                                            });
                                        }),
                                );
                            }
                            for book in books.iter().filter(|book| book.external) {
                                let detach = owner.clone();
                                let id = book.id;
                                menu = menu.item(
                                    PopupMenuItem::new(format!("取消登记“{}”", book.title))
                                        .on_click(move |_, window, cx| {
                                            let _ = detach.update(cx, |this, cx| {
                                                this.mutate(
                                                    WorkspaceCommand::Detach { book: id },
                                                    window,
                                                    cx,
                                                );
                                            });
                                        }),
                                );
                            }
                            menu = menu.separator().label("浏览");
                            for (collection, label, icon) in [
                                (Collection::Tree, "全部笔记", IconName::Files),
                                (Collection::Recent, "最近", IconName::Clock),
                                (Collection::Favorites, "收藏", IconName::Star),
                                (Collection::Tags, "标签", IconName::Tags),
                                (Collection::Trash, "回收站", IconName::Trash),
                            ] {
                                let owner = owner.clone();
                                menu = menu.item(
                                    PopupMenuItem::new(label)
                                        .icon(icon)
                                        .checked(collection == selected_collection)
                                        .disabled(active.is_none())
                                        .on_click(move |_, window, cx| {
                                            let _ = owner.update(cx, |this, cx| {
                                                this.set_collection(collection, window, cx)
                                            });
                                        }),
                                );
                            }
                            if selected_node.is_some() {
                                let node = selected_node.clone();
                                let owner = owner.clone();
                                menu = menu.separator().submenu(
                                    "所选内容",
                                    window,
                                    cx,
                                    move |menu, _, _| {
                                        Self::node_menu(menu, node.clone(), owner.clone(), false)
                                    },
                                );
                            }
                            let sidebar_owner = owner.clone();
                            menu.separator()
                                .item(
                                    PopupMenuItem::new(if sidebar_visible {
                                        "隐藏侧栏"
                                    } else {
                                        "显示侧栏"
                                    })
                                    .on_click(
                                        move |_, _, cx| {
                                            let _ = sidebar_owner.update(cx, |this, cx| {
                                                this.sidebar_visible = !this.sidebar_visible;
                                                cx.notify();
                                            });
                                        },
                                    ),
                                )
                                .menu("导入文件…", Box::new(ImportFiles))
                                .menu("刷新", Box::new(Refresh))
                        }),
                ),
            )
            .child(
                Button::new("workspace-search")
                    .focus_ring(false)
                    .small()
                    .outline()
                    .bg(cx.theme().muted)
                    .min_w_0()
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
                                    .child("搜索笔记…"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(if cfg!(target_os = "macos") {
                                        "⌘K"
                                    } else {
                                        "Ctrl K"
                                    }),
                            )
                    })
                    .accessibility_label("搜索笔记")
                    .tooltip_with_action("搜索笔记", &SearchNotes, None)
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
                        ButtonGroup::new("workspace-appearance")
                            .compact()
                            .outline()
                            .child(
                                Button::new("workspace-light")
                                    .focus_ring(false)
                                    .small()
                                    .ghost()
                                    .icon(IconName::Sun)
                                    .accessibility_label("浅色模式")
                                    .selected(!cx.theme().is_dark()),
                            )
                            .child(
                                Button::new("workspace-dark")
                                    .focus_ring(false)
                                    .small()
                                    .ghost()
                                    .icon(IconName::Moon)
                                    .accessibility_label("深色模式")
                                    .selected(cx.theme().is_dark()),
                            )
                            .on_click(cx.listener(|this, selected: &Vec<usize>, window, cx| {
                                this.preferences.theme = if selected.first() == Some(&1) {
                                    "dark"
                                } else {
                                    "light"
                                }
                                .into();
                                this.apply_theme(window, cx);
                                this.persist_preferences(window, cx);
                            })),
                    )
                    .when(wide, |view| {
                        view.child(
                            Button::new("workspace-shortcuts")
                                .focus_ring(false)
                                .small()
                                .ghost()
                                .icon(IconName::Keyboard)
                                .accessibility_label("键盘快捷键…")
                                .tooltip("键盘快捷键…")
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.shortcuts(window, cx)),
                                ),
                        )
                    })
                    .child(
                        Button::new("workspace-backup")
                            .focus_ring(false)
                            .small()
                            .ghost()
                            .icon(IconName::Cloud)
                            .accessibility_label("备份与恢复…")
                            .tooltip("备份与恢复…")
                            .on_click(|_, _, cx| {
                                let _ = crate::management::open(cx);
                            }),
                    )
                    .child(
                        Button::new("workspace-settings")
                            .focus_ring(false)
                            .small()
                            .ghost()
                            .icon(IconName::Settings)
                            .accessibility_label("设置…")
                            .tooltip("设置…")
                            .on_click(cx.listener(|this, _, window, cx| this.settings(window, cx))),
                    ),
            )
    }

    fn shortcuts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings(settings::Page::Shortcuts, window, cx);
    }
    fn notebook_empty(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_4()
            .p_6()
            .child(div().text_xl().child(if self.busy {
                "正在打开笔记本…"
            } else if self.books.is_empty() {
                "开始记录"
            } else {
                "笔记本暂时无法访问"
            }))
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(if self.books.is_empty() {
                        "新建笔记本，或打开已有的笔记本目录。"
                    } else {
                        "连接笔记本所在磁盘后刷新，或从顶部打开其他笔记本。"
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        Button::new("workspace-create-book")
                            .focus_ring(false)
                            .label("新建笔记本…")
                            .disabled(self.busy)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.name_dialog("book", window, cx)
                            })),
                    )
                    .child(
                        Button::new("workspace-attach")
                            .focus_ring(false)
                            .label("打开笔记本…")
                            .disabled(self.busy)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.pick(true, window, cx)),
                            ),
                    ),
            )
            .into_any_element()
    }
    fn document_actions(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(snapshot) = &self.snapshot else {
            return div().into_any_element();
        };
        let label = if snapshot.primary_pdf().is_some() || snapshot.primary_image().is_some() {
            "打开阅读器…"
        } else if self.editor.is_some() && !self.reading {
            "预览"
        } else {
            "编辑"
        };
        div()
            .flex()
            .items_center()
            .flex_shrink_0()
            .gap_1()
            .child(
                Button::new("workspace-edit")
                    .focus_ring(false)
                    .small()
                    .ghost()
                    .accessibility_label(label)
                    .tooltip(label)
                    .icon(if label == "编辑" {
                        IconName::FilePen
                    } else {
                        IconName::BookOpenText
                    })
                    .disabled(self.busy || self.revision.is_some())
                    .on_click(cx.listener(|this, _, window, cx| this.edit(window, cx))),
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
            .px_1()
            .pb_3()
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
                            .child("笔记本目录"),
                    )
                    .child(
                        Button::new("workspace-new-folder")
                            .focus_ring(false)
                            .small()
                            .ghost()
                            .icon(IconName::FolderPlus)
                            .accessibility_label("新建目录…")
                            .tooltip("新建目录…")
                            .disabled(self.busy)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.name_dialog("folder", window, cx)
                            })),
                    )
                    .child(
                        Button::new("workspace-new-note")
                            .focus_ring(false)
                            .small()
                            .ghost()
                            .icon(IconName::Plus)
                            .accessibility_label("新建笔记…")
                            .tooltip("新建笔记…")
                            .disabled(self.busy)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.name_dialog("note", window, cx)
                            })),
                    ),
            );
        if self.collection == Collection::Tags {
            let tags = self
                .nodes
                .iter()
                .flat_map(|n| n.tags.iter())
                .collect::<std::collections::BTreeSet<_>>();
            content = content.child(div().flex().flex_wrap().gap_1().children(
                tags.into_iter().map(|tag| {
                    let tag = tag.clone();
                    Button::new(SharedString::from(format!("tag-{tag}")))
                        .focus_ring(false)
                        .small()
                        .label(tag.clone())
                        .selected(self.tag.as_ref() == Some(&tag))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.tag = Some(tag.clone());
                            this.rebuild_tree(cx);
                            cx.notify();
                        }))
                }),
            ));
        }
        content = content.child(
            div().flex_1().min_h_0().child(
                gpui_kit::base::Tree::new(&self.tree)
                    .item(move |_, entry, row_state, _, cx| {
                        let key = entry.item().id.clone();
                        let owner_open = owner.clone();
                        let owner_drop = owner.clone();
                        let owner_menu = owner.clone();
                        let node = owner.upgrade().and_then(|view| {
                            view.read(cx)
                                .nodes
                                .iter()
                                .find(|n| n.id.note().to_string() == key.as_ref())
                                .cloned()
                        });
                        let Some(node) = node else {
                            return div().into_any_element();
                        };
                        let menu_node = node.clone();
                        let menu_key = key.clone();
                        let drag = node.clone();
                        let target = node.clone();
                        let id = node.id.clone();
                        let title = node.title.clone();
                        div()
                            .id(SharedString::from(format!("node-{}", id.note())))
                            .test_support()
                            .on_drag(DragNode(drag), |drag, _, _, cx| cx.new(|_| drag.clone()))
                            .on_drop(move |drag: &DragNode, window, cx| {
                                let _ = owner_drop.update(cx, |this, cx| {
                                    if drag.0.id.notebook() != target.id.notebook() {
                                        return;
                                    }
                                    this.mutate(
                                        WorkspaceCommand::Place {
                                            id: drag.0.id.clone(),
                                            expected: drag.0.revision,
                                            parent: if target.folder {
                                                Some(target.id.note())
                                            } else {
                                                target.parent
                                            },
                                            before: if target.folder {
                                                None
                                            } else {
                                                Some(target.id.note())
                                            },
                                        },
                                        window,
                                        cx,
                                    );
                                });
                            })
                            .child(
                                div()
                                    .id(SharedString::from(format!("open-{}", id.note())))
                                    .test_support()
                                    .tooltip(move |window, cx| {
                                        Tooltip::new(title.clone()).build(window, cx)
                                    })
                                    .w_full()
                                    .h_7()
                                    .min_w_0()
                                    .rounded(cx.theme().radius)
                                    .border_1()
                                    .border_color(gpui_kit::transparent_black())
                                    .text_xs()
                                    .gap_2()
                                    .hover(|style| style.bg(cx.theme().list_hover))
                                    .flex()
                                    .items_center()
                                    .px_2()
                                    .when(row_state.is_selected(), |view| {
                                        view.bg(cx.theme().accent)
                                            .text_color(cx.theme().accent_foreground)
                                            .font_weight(FontWeight::MEDIUM)
                                            .when(cx.theme().is_dark(), |view| {
                                                view.border_color(cx.theme().border)
                                            })
                                    })
                                    .pl(rems(0.5 + entry.depth() as f32 * 0.75))
                                    .child(div().w_3().flex_shrink_0().when(node.folder, |view| {
                                        view.child(
                                            gpui_kit::component::Icon::new(
                                                if entry.is_expanded() {
                                                    IconName::ChevronDown
                                                } else {
                                                    IconName::ChevronRight
                                                },
                                            )
                                            .xsmall(),
                                        )
                                    }))
                                    .child(
                                        gpui_kit::component::Icon::new(if node.folder {
                                            if entry.is_expanded() {
                                                IconName::FolderOpen
                                            } else {
                                                IconName::Folder
                                            }
                                        } else {
                                            IconName::FileText
                                        })
                                        .small(),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .child(node.title.clone()),
                                    )
                                    .when(row_state.is_selected() && !node.folder, |view| {
                                        view.child(
                                            div()
                                                .size_1p5()
                                                .flex_shrink_0()
                                                .rounded_full()
                                                .bg(cx.theme().accent_foreground),
                                        )
                                    })
                                    .on_click(move |_, window, cx| {
                                        let _ = owner_open.update(cx, |this, cx| {
                                            if let Some(ix) = this.tree.read(cx).index_of(&key) {
                                                this.tree.update(cx, |tree, cx| {
                                                    tree.set_selected_index(Some(ix), cx)
                                                });
                                            }
                                            if !node.folder && !node.deleted {
                                                this.open_note(id.clone(), None, window, cx);
                                            }
                                        });
                                    }),
                            )
                            .context_menu(move |menu, _, cx| {
                                let _ = owner_menu.update(cx, |this, cx| {
                                    if let Some(ix) = this.tree.read(cx).index_of(&menu_key) {
                                        this.tree.update(cx, |tree, cx| {
                                            tree.set_selected_index(Some(ix), cx)
                                        });
                                    }
                                });
                                Self::node_menu(
                                    menu,
                                    Some(menu_node.clone()),
                                    owner_menu.clone(),
                                    false,
                                )
                            })
                            .into_any_element()
                    })
                    .list_style(StyleRefinement::default().flex_grow_1().size_full())
                    .size_full(),
            ),
        );
        content.into_any_element()
    }
    fn node_actions(&self, cx: &mut Context<Self>) -> AnyElement {
        let selected = self.selected(cx);
        let owner = cx.weak_entity();
        let has_document = self.snapshot.is_some();
        div()
            .flex()
            .flex_wrap()
            .gap_1()
            .child(
                Button::new("workspace-node-actions")
                    .focus_ring(false)
                    .small()
                    .ghost()
                    .icon(IconName::Ellipsis)
                    .accessibility_label("笔记操作")
                    .tooltip("更多文档选项")
                    .disabled(selected.is_none() || self.busy)
                    .dropdown_menu(move |menu, _, _| {
                        Self::node_menu(menu, selected.clone(), owner.clone(), has_document)
                    }),
            )
            .into_any_element()
    }

    fn node_menu(
        mut menu: PopupMenu,
        selected: Option<Entry>,
        owner: WeakEntity<Self>,
        has_document: bool,
    ) -> PopupMenu {
        if has_document {
            for (label, history) in [("版本历史", true), ("反向链接", false)] {
                let owner = owner.clone();
                menu = menu.item(PopupMenuItem::new(label).on_click(move |_, window, cx| {
                    let _ = owner.update(cx, |this, cx| this.details(history, window, cx));
                }));
            }
            menu = menu.menu("关闭当前笔记", Box::new(CloseNote)).separator();
        }
        if let Some(node) = &selected {
            for (label, kind) in [("重命名…", "rename"), ("编辑标签…", "tags")] {
                let owner = owner.clone();
                menu = menu.item(PopupMenuItem::new(label).on_click(move |_, window, cx| {
                    let _ = owner.update(cx, |this, cx| this.name_dialog(kind, window, cx));
                }));
            }
            let favorite = node.favorite;
            let id = node.id.clone();
            let expected = node.revision;
            let owner_favorite = owner.clone();
            menu = menu.item(
                PopupMenuItem::new(if favorite { "取消收藏" } else { "收藏" }).on_click(
                    move |_, window, cx| {
                        let _ = owner_favorite.update(cx, |this, cx| {
                            this.mutate(
                                WorkspaceCommand::Patch {
                                    id: id.clone(),
                                    expected,
                                    title: None,
                                    tags: None,
                                    favorite: Some(!favorite),
                                },
                                window,
                                cx,
                            )
                        });
                    },
                ),
            );
            let id = node.id.clone();
            let restore = node.deleted;
            let owner_trash = owner.clone();
            menu = menu.item(
                PopupMenuItem::new(if restore {
                    "从回收站恢复"
                } else {
                    "移入回收站"
                })
                .on_click(move |_, window, cx| {
                    let _ = owner_trash.update(cx, |this, cx| {
                        this.mutate(
                            WorkspaceCommand::Trash {
                                id: id.clone(),
                                restore,
                            },
                            window,
                            cx,
                        )
                    });
                }),
            );
            for (label, copy) in [("复制到笔记本…", true), ("移动到笔记本…", false)]
            {
                let owner = owner.clone();
                let node = node.clone();
                menu = menu.item(PopupMenuItem::new(label).on_click(move |_, window, cx| {
                    let _ = owner.update(cx, |this, cx| {
                        this.transfer_dialog(node.clone(), copy, window, cx)
                    });
                }));
            }
            let owner_move = owner.clone();
            let node = node.clone();
            menu = menu.item(
                PopupMenuItem::new("移动 / 排序…").on_click(move |_, window, cx| {
                    let _ = owner_move
                        .update(cx, |this, cx| this.place_dialog(node.clone(), window, cx));
                }),
            );
        }

        menu
    }
    fn transfer_dialog(
        &mut self,
        node: Entry,
        copy: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
                content = content.child("先创建或打开另一个笔记本");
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
                                        copy,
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
                .title(if copy {
                    "复制到笔记本"
                } else {
                    "移动到笔记本"
                })
                .child(content)
        });
    }
    fn place_dialog(&mut self, node: Entry, window: &mut Window, cx: &mut Context<Self>) {
        let nodes = self
            .nodes
            .iter()
            .filter(|n| n.id != node.id)
            .cloned()
            .collect::<Vec<_>>();
        let owner = cx.weak_entity();
        window.open_dialog(cx, move |dialog, _, _| {
            let mut content = div().id("place-targets").max_h_96().overflow_y_scrollbar();
            let root_owner = owner.clone();
            let root = node.clone();
            content = content.child(
                Button::new("place-root")
                    .focus_ring(false)
                    .label("移到根目录末尾")
                    .on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        let _ = root_owner.update(cx, |this, cx| {
                            this.mutate(
                                WorkspaceCommand::Place {
                                    id: root.id.clone(),
                                    expected: root.revision,
                                    parent: None,
                                    before: None,
                                },
                                window,
                                cx,
                            )
                        });
                    }),
            );
            for target in &nodes {
                let owner = owner.clone();
                let node = node.clone();
                let target = target.clone();
                content = content.child(
                    Button::new(SharedString::from(target.id.note().to_string()))
                        .focus_ring(false)
                        .label(format!(
                            "{}{}",
                            if target.folder {
                                "移入目录："
                            } else {
                                "移到前面："
                            },
                            target.title
                        ))
                        .on_click(move |_, window, cx| {
                            window.close_dialog(cx);
                            let _ = owner.update(cx, |this, cx| {
                                this.mutate(
                                    WorkspaceCommand::Place {
                                        id: node.id.clone(),
                                        expected: node.revision,
                                        parent: if target.folder {
                                            Some(target.id.note())
                                        } else {
                                            target.parent
                                        },
                                        before: if target.folder {
                                            None
                                        } else {
                                            Some(target.id.note())
                                        },
                                    },
                                    window,
                                    cx,
                                )
                            });
                        }),
                );
            }
            dialog.title("移动 / 排序").child(content)
        });
    }
    fn reading(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let content = self.document_pane(cx);
        let editing = self.revision.is_none() && !self.reading;
        let controls = if editing {
            self.editor
                .as_ref()
                .map(|editor| editor.update(cx, |editor, cx| editor.render_toolbar(cx)))
        } else {
            None
        };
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
                        .child(self.document_actions(cx))
                        .child(
                            Button::new("workspace-sidebar")
                                .focus_ring(false)
                                .small()
                                .ghost()
                                .icon(IconName::PanelLeft)
                                .accessibility_label("切换侧栏")
                                .tooltip("显示 / 隐藏侧栏")
                                .selected(self.sidebar_visible)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.sidebar_visible = !this.sidebar_visible;
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("workspace-inspector-toggle")
                                .focus_ring(false)
                                .small()
                                .ghost()
                                .icon(IconName::PanelRight)
                                .accessibility_label("切换大纲")
                                .tooltip("显示 / 隐藏大纲")
                                .selected(self.inspector_visible)
                                .disabled(window.viewport_size().width < window.rem_size() * 70.)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.inspector_visible = !this.inspector_visible;
                                    cx.notify();
                                })),
                        )
                        .child(self.node_actions(cx))
                        .pr_3(),
                )
            })
            .child(
                div()
                    .flex()
                    .items_stretch()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .bg(crate::document_editor::canvas_color(cx))
                    .child(div().flex_1().min_w_0().min_h_0().child(content))
                    .when(
                        self.snapshot.is_some()
                            && self.inspector_visible
                            && window.viewport_size().width >= window.rem_size() * 70.,
                        |view| {
                            view.child(
                                div()
                                    .w(rems(22.))
                                    .flex_shrink_0()
                                    .py_5()
                                    .pr_8()
                                    .min_h_0()
                                    .child(self.document_inspector(cx)),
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
                .unwrap_or_else(|| "笔记本".into());
            let mut notes = self
                .visible_nodes()
                .filter(|node| !node.folder && !node.deleted)
                .collect::<Vec<_>>();
            notes.sort_by_key(|node| std::cmp::Reverse(node.updated));
            return div()
                .id("notebook-content")
                .size_full()
                .overflow_y_scrollbar()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_6()
                        .p_6()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .flex_wrap()
                                .gap_3()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .gap_2()
                                        .child(
                                            div()
                                                .text_2xl()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(title),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(cx.theme().muted_foreground)
                                                .child(format!(
                                                    "{} · {} 项内容",
                                                    match self.collection {
                                                        Collection::Tree => "全部笔记",
                                                        Collection::Recent => "最近访问",
                                                        Collection::Favorites => "收藏",
                                                        Collection::Tags => "标签",
                                                        Collection::Trash => "回收站",
                                                    },
                                                    self.visible_nodes().count()
                                                )),
                                        ),
                                )
                                .child(
                                    Button::new("notebook-new-note")
                                        .focus_ring(false)
                                        .icon(IconName::Plus)
                                        .label("新建笔记…")
                                        .disabled(self.busy)
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.name_dialog("note", window, cx)
                                        })),
                                ),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(cx.theme().muted_foreground)
                                .child(if self.collection == Collection::Trash {
                                    "右键点击已删除内容可恢复。"
                                } else if notes.is_empty() {
                                    "当前分类没有笔记，可新建笔记或切换分类。"
                                } else {
                                    "最近更新"
                                }),
                        )
                        .child(div().flex().flex_col().gap_1().children(
                            notes.into_iter().take(12).map(|node| {
                                let id = node.id.clone();
                                Button::new(SharedString::from(format!(
                                    "notebook-note-{}",
                                    id.note()
                                )))
                                .focus_ring(false)
                                .ghost()
                                .w_full()
                                .justify_start()
                                .icon(IconName::FileText)
                                .accessibility_label(node.title.clone())
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .child(node.title.clone()),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(age(node.updated)),
                                )
                                .disabled(self.busy)
                                .on_click(cx.listener(
                                    move |this, _, window, cx| {
                                        this.open_note(id.clone(), None, window, cx)
                                    },
                                ))
                            }),
                        )),
                )
                .into_any_element();
        };
        let owner = cx.weak_entity();
        let mut pane = div()
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .bg(cx.theme().background)
            .when(
                self.reading || self.revision.is_some() || self.editor.is_none(),
                |pane| {
                    pane.child(
                        div()
                            .px_6()
                            .py_3()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(snapshot.content().title().to_owned()),
                    )
                },
            );
        if let Some(revision) = self.revision {
            let id = snapshot.id().clone();
            let expected = snapshot.revision();
            pane = pane.child(
                div()
                    .flex()
                    .gap_2()
                    .p_2()
                    .child("历史版本预览")
                    .child(
                        Button::new("workspace-restore-revision")
                            .focus_ring(false)
                            .label("恢复此版本")
                            .disabled(self.busy)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.mutate(
                                    WorkspaceCommand::RestoreRevision {
                                        id: id.clone(),
                                        expected,
                                        revision,
                                    },
                                    window,
                                    cx,
                                )
                            })),
                    )
                    .child(
                        Button::new("workspace-current-revision")
                            .focus_ring(false)
                            .label("返回当前版本")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.revision = None;
                                if let Some(snapshot) = this.snapshot.clone() {
                                    this.set_reading_text(snapshot.content().body(), cx);
                                }
                                cx.notify();
                            })),
                    ),
            );
        }
        if !self.history.is_empty() {
            pane = pane.child(
                div()
                    .id("workspace-history-list")
                    .max_h_32()
                    .overflow_y_scrollbar()
                    .children(self.history.iter().map(|revision| {
                        let id = revision.id;
                        Button::new(SharedString::from(format!("revision-{id}")))
                            .focus_ring(false)
                            .small()
                            .ghost()
                            .label(format!("{} · {}", age(revision.created), revision.actor))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.preview_revision(id, window, cx)
                            }))
                    }))
                    .when(self.history_next.is_some(), |view| {
                        view.child(
                            Button::new("history-more")
                                .focus_ring(false)
                                .label("更多历史")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.details(true, window, cx)
                                })),
                        )
                    }),
            );
        }
        if !self.backlinks.is_empty() {
            pane = pane.child(
                div()
                    .id("workspace-backlinks-list")
                    .max_h_32()
                    .overflow_y_scrollbar()
                    .children(self.backlinks.iter().map(|entry| {
                        let id = entry.id.clone();
                        Button::new(SharedString::from(format!("backlink-{}", id.note())))
                            .focus_ring(false)
                            .ghost()
                            .label(entry.title.clone())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open_note(id.clone(), None, window, cx)
                            }))
                    })),
            );
        }
        if self.revision.is_none()
            && !self.reading
            && let Some(editor) = &self.editor
        {
            return pane
                .child(div().flex_1().min_h_0().min_w_0().child(editor.clone()))
                .into_any_element();
        }
        let image_scope = Some((
            snapshot.id().clone(),
            self.revision.unwrap_or(snapshot.head()),
        ));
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
            .on_action(
                cx.listener(|this, _: &NewBook, window, cx| this.name_dialog("book", window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &NewNote, window, cx| this.name_dialog("note", window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &NewFolder, window, cx| {
                    this.name_dialog("folder", window, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &OpenBook, window, cx| this.pick(true, window, cx)))
            .on_action(cx.listener(|this, _: &SearchNotes, window, cx| {
                this.open_search(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Settings, window, cx| this.settings(window, cx)))
            .on_action(
                cx.listener(|this, _: &ImportFiles, window, cx| this.pick(false, window, cx)),
            )
            .on_action(cx.listener(|this, _: &Refresh, window, cx| this.refresh(window, cx)))
            .on_action(cx.listener(|this, _: &CloseNote, window, cx| {
                this.close_note(window, cx);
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
            .when(!cfg!(target_os = "macos"), |view| {
                view.child(div().h_8().flex_shrink_0().child(self.menu.clone()))
            })
            .child(self.toolbar(window, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .child(if self.book.is_none() {
                        self.notebook_empty(cx)
                    } else if !self.sidebar_visible {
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
            .child(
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
                    .when(self.status.is_empty() && self.operation.is_none(), |view| {
                        view.h_0().py_0().overflow_hidden()
                    })
                    .when(self.operation.is_some() && !self.busy, |view| {
                        view.child(
                            Button::new("workspace-retry")
                                .focus_ring(false)
                                .label("重试操作")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    if let Some(command) = this.operation.clone() {
                                        this.mutate(command, window, cx);
                                    }
                                })),
                        )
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
        0 => "刚刚".into(),
        1..60 => format!("{minutes} 分钟前"),
        60..1440 => format!("{} 小时前", minutes / 60),
        _ => format!("{} 天前", minutes / 1440),
    }
}
