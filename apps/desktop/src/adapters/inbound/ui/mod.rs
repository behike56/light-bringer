mod alignment;
mod canvas;
mod display_settings;
mod files;
mod form;

use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::Arc,
};

use gpui_kit::{
    component::{
        ActiveTheme, Disableable, Selectable, Sizable,
        button::{Button, ButtonVariants},
        input::{Copy, Cut, Paste, Redo, SelectAll, Undo},
        label::Label,
        menu::{DropdownMenu, PopupMenuItem},
        scroll::ScrollableElement,
    },
    prelude::FluentBuilder,
    *,
};
use uuid::Uuid;

use crate::{
    application::ProjectFiles,
    core::{
        alignment::AlignmentChange,
        canvas_view::CanvasView,
        edit::{EditError, GraphItem as Selection},
        graph::{ContextPosition, Graph, Position, ProjectMode, card_label},
        port::project::Session,
    },
};

use self::{
    canvas::{ContextConnection, Viewport},
    display_settings::DisplaySettings,
    files::{Command, SaveFailure},
    form::Form,
};

gpui_kit::actions!(
    light_bringer,
    [
        NewProject,
        OpenProject,
        SaveProject,
        SaveProjectAs,
        ImportJson,
        ExportJson,
        CloseProject,
        Quit,
        CloseWindow
    ]
);

struct Editor {
    focus: FocusHandle,
    canvas_focus: FocusHandle,
    inspector_focus: FocusHandle,
    sidebar_visible: bool,
    context_sidebar: bool,
    inspector_visible: bool,
    project_files: Arc<ProjectFiles>,
    project: Option<Session>,
    graph: Graph,
    form: Option<Form>,
    multi_selection: BTreeSet<Uuid>,
    viewport: Viewport,
    context_connection: Option<ContextConnection>,
    display_settings: DisplaySettings,
    display_settings_path: Option<PathBuf>,
    alignment_change: Option<AlignmentChange>,
    saved_positions: BTreeMap<Uuid, Position>,
    saved_context_positions: BTreeMap<Uuid, ContextPosition>,
    saved_canvas_view: CanvasView,
    positions_dirty: bool,
    content_dirty: bool,
    busy: bool,
    status: Option<String>,
    error: Option<String>,
    save_failure: Option<SaveFailure>,
}

pub fn run(project_files: Arc<ProjectFiles>) {
    let app = application();

    // Finder can deliver file URLs before the first window exists.
    let (sender, requests) = async_channel::unbounded();
    app.on_open_urls(move |urls| {
        let _ = sender.try_send(urls);
    });
    app.with_assets(assets::Assets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx| {
            init(cx);
            cx.bind_keys([
                KeyBinding::new("cmd-n", NewProject, None),
                KeyBinding::new("cmd-o", OpenProject, None),
                KeyBinding::new("cmd-s", SaveProject, None),
                KeyBinding::new("cmd-shift-s", SaveProjectAs, None),
                KeyBinding::new("cmd-w", CloseWindow, None),
                KeyBinding::new("cmd-q", Quit, None),
            ]);
            cx.set_menus([
                Menu::new("Light Bringer").items([MenuItem::action("Light Bringer を終了", Quit)]),
                Menu::new("ファイル").items([
                    MenuItem::action("新規プロジェクト…", NewProject),
                    MenuItem::action("開く…", OpenProject),
                    MenuItem::action("保存", SaveProject),
                    MenuItem::action("別名で保存…", SaveProjectAs),
                    MenuItem::separator(),
                    MenuItem::action("JSON を取り込む…", ImportJson),
                    MenuItem::action("JSON を書き出す…", ExportJson),
                    MenuItem::separator(),
                    MenuItem::action("プロジェクトを閉じる", CloseProject),
                    MenuItem::action("ウィンドウを閉じる", CloseWindow),
                ]),
                Menu::new("編集").items([
                    MenuItem::os_action("取り消す", Undo, OsAction::Undo),
                    MenuItem::os_action("やり直す", Redo, OsAction::Redo),
                    MenuItem::separator(),
                    MenuItem::os_action("切り取り", Cut, OsAction::Cut),
                    MenuItem::os_action("コピー", Copy, OsAction::Copy),
                    MenuItem::os_action("ペースト", Paste, OsAction::Paste),
                    MenuItem::os_action("すべて選択", SelectAll, OsAction::SelectAll),
                ]),
            ]);

            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1240.), px(780.)),
                    cx,
                ))),
                window_min_size: Some(size(px(920.), px(590.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("Light Bringer".into()),
                    ..Default::default()
                }),
                ..Default::default()
            };
            match open_window(options, cx, |window, cx| {
                let focus = cx.focus_handle();
                focus.focus(window, cx);
                cx.new(|cx| Editor::new(focus, DisplaySettings::path(), project_files, cx))
            }) {
                Ok((handle, editor)) => {
                    let editor = editor.downgrade();
                    let target = editor.clone();
                    cx.spawn(async move |cx| {
                        while let Ok(urls) = requests.recv().await {
                            let result = handle.update(cx, |_, window, cx| {
                                target.update(cx, |editor, cx| {
                                    editor.open_from_finder(&urls, window, cx)
                                })
                            });
                            if !matches!(result, Ok(Ok(()))) {
                                break;
                            }
                        }
                    })
                    .detach();
                    handle
                        .update(cx, |_, window, cx| {
                            window.on_window_should_close(cx, move |window, cx| {
                                let editor = editor.clone();
                                window.defer(cx, move |window, cx| {
                                    editor
                                        .update(cx, |editor, cx| {
                                            editor.command(Command::Close, window, cx)
                                        })
                                        .ok();
                                });
                                false
                            });
                        })
                        .ok();
                    cx.activate(true);
                }
                Err(error) => {
                    eprintln!("Light Bringer のウィンドウを開けません: {error:#}");
                    cx.quit();
                }
            }
        });
}

impl Editor {
    #[cfg(test)]
    fn new_for_test(focus: FocusHandle, display_settings_path: Option<PathBuf>, cx: &App) -> Self {
        Self::new(
            focus,
            display_settings_path,
            crate::bootstrap::project_files(),
            cx,
        )
    }

    fn new(
        focus: FocusHandle,
        display_settings_path: Option<PathBuf>,
        project_files: Arc<ProjectFiles>,
        cx: &App,
    ) -> Self {
        let (display_settings, error) = match display_settings_path
            .as_deref()
            .map(DisplaySettings::load)
            .transpose()
        {
            Ok(settings) => (settings.unwrap_or_default(), None),
            Err(error) => (
                DisplaySettings::default(),
                Some(format!(
                    "表示設定を読み込めません。背景はドットで表示します。{error:#}"
                )),
            ),
        };
        Self {
            focus,
            canvas_focus: cx.focus_handle(),
            inspector_focus: cx.focus_handle(),
            sidebar_visible: true,
            context_sidebar: false,
            inspector_visible: true,
            project_files,
            project: None,
            graph: Graph::default(),
            form: None,
            multi_selection: BTreeSet::new(),
            viewport: Viewport::default(),
            context_connection: None,
            display_settings,
            display_settings_path,
            alignment_change: None,
            saved_positions: BTreeMap::new(),
            saved_context_positions: BTreeMap::new(),
            saved_canvas_view: CanvasView::default(),
            positions_dirty: false,
            content_dirty: false,
            busy: false,
            status: None,
            error,
            save_failure: None,
        }
    }

    fn selection(&self) -> Option<Selection> {
        self.form.as_ref().map(|form| form.selection)
    }

    fn single_card(&self) -> Option<Uuid> {
        match self.selection() {
            Some(Selection::Node(id)) if self.graph.positions().contains_key(&id) => Some(id),
            _ => None,
        }
    }

    fn selected_cards(&self) -> impl Iterator<Item = Uuid> + '_ {
        self.single_card()
            .into_iter()
            .chain(self.multi_selection.iter().copied())
    }

    fn selected_card_count(&self) -> usize {
        self.multi_selection.len() + usize::from(self.single_card().is_some())
    }

    fn is_selected(&self, item: Selection) -> bool {
        self.selection() == Some(item)
            || matches!(item, Selection::Node(id) if self.multi_selection.contains(&id))
    }

    fn has_changes(&self, cx: &App) -> bool {
        self.content_dirty
            || self.positions_dirty
            || self.form.as_ref().is_some_and(|form| form.dirty(cx))
    }

    fn refresh_positions_dirty(&mut self) {
        self.positions_dirty = self.graph.positions() != &self.saved_positions
            || self.graph.context_map().positions != self.saved_context_positions;
    }

    fn mark_saved(&mut self, graph: &Graph, view: CanvasView) {
        self.saved_positions.clone_from(graph.positions());
        self.saved_context_positions
            .clone_from(&graph.context_map().positions);
        self.saved_canvas_view = view;
        self.refresh_positions_dirty();
        self.content_dirty = false;
        self.save_failure = None;
    }

    fn can_save(&self, cx: &App) -> bool {
        self.project.as_ref().is_some_and(|project| {
            self.has_changes(cx)
                || self.viewport.view() != self.saved_canvas_view
                || project.needs_upgrade()
                || self
                    .save_failure
                    .as_ref()
                    .is_some_and(SaveFailure::is_overwrite)
        })
    }

    fn select(
        &mut self,
        selection: Option<Selection>,
        new: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.change_selection(selection, BTreeSet::new(), new, None, window, cx)
    }

    fn select_cards(
        &mut self,
        cards: BTreeSet<Uuid>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if cards.len() <= 1 {
            self.select(
                cards.first().copied().map(Selection::Node),
                false,
                window,
                cx,
            )
        } else {
            self.change_selection(None, cards, false, None, window, cx)
        }
    }

    fn toggle_card(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let mut cards: BTreeSet<_> = self.selected_cards().collect();
        if !cards.remove(&id) {
            cards.insert(id);
        }
        self.select_cards(cards, window, cx)
    }

    fn change_selection(
        &mut self,
        selection: Option<Selection>,
        cards: BTreeSet<Uuid>,
        new: bool,
        target: Option<Uuid>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.busy {
            return false;
        }
        if self.selection() == selection && self.multi_selection == cards {
            return true;
        }
        if new {
            self.inspector_visible = true;
        }
        if self.form.as_ref().is_some_and(|form| form.dirty(cx)) {
            self.show_error("詳細フォームの入力を反映するか、取り消してください", cx);
            return false;
        }
        let source = match self.selection() {
            Some(Selection::Node(id)) if new && matches!(selection, Some(Selection::Edge(_))) => {
                Some(id)
            }
            Some(Selection::Context(id))
                if new && matches!(selection, Some(Selection::ContextRelation(_))) =>
            {
                Some(id)
            }
            _ => None,
        };
        self.form =
            selection.map(|item| Form::new(item, &self.graph, [source, target], window, cx));
        self.context_connection = None;
        self.multi_selection = cards;
        if new && let Some(form) = &self.form {
            form.focus(window, cx);
        }
        self.error = None;
        cx.notify();
        true
    }

    fn apply_form(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Result<(), EditError> {
        if let Some(form) = &mut self.form
            && form.dirty(cx)
        {
            form.apply(&mut self.graph, window, cx)?;
            self.content_dirty = true;
            self.refresh_positions_dirty();
            self.status = None;
        }
        self.error = None;
        cx.notify();
        Ok(())
    }

    fn show_form_error(&mut self, error: &EditError, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(form) = &mut self.form {
            self.inspector_visible = true;
            self.error = None;
            form.show_validation(error, window, cx);
            cx.notify();
        }
    }

    fn revert_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.form = self
            .form
            .as_ref()
            .filter(|form| form.exists())
            .map(|form| Form::new(form.selection, &self.graph, [None; 2], window, cx));
        self.error = None;
        cx.notify();
    }

    fn switch_mode(&mut self, mode: ProjectMode, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.project.is_none() || self.graph.mode() == mode {
            return;
        }
        if self.form.as_ref().is_some_and(|form| form.dirty(cx)) {
            self.show_error(
                "モードを切り替えるには、詳細フォームの入力を反映するか、取り消してください",
                cx,
            );
            return;
        }
        self.viewport.cancel_drag();
        self.context_connection = None;
        self.graph.set_mode(mode);
        self.form = self
            .selection()
            .filter(|item| {
                mode == ProjectMode::Ddd
                    || !matches!(item, Selection::Context(_) | Selection::ContextRelation(_))
            })
            .map(|item| Form::new(item, &self.graph, [None; 2], window, cx));
        self.content_dirty = true;
        self.status = None;
        self.error = None;
        cx.notify();
    }

    fn delete_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(selection) = self.selection().filter(|_| !self.busy) else {
            return;
        };
        let (title, detail) = match selection {
            Selection::Node(id) => (
                "ノードを削除しますか？",
                format!(
                    "「{}」と関連する関係 {} 件を削除します。",
                    self.graph.nodes()[&id].name,
                    self.graph.related_edge_count(id)
                ),
            ),
            Selection::Edge(id) => (
                "関係を削除しますか？",
                format!("「{}」を削除します。", self.graph.edges()[&id].label),
            ),
            Selection::Context(id) => (
                "コンテキストを削除しますか？",
                format!(
                    "「{}」とコンテキスト間の関連を削除します。所属カードは未所属になります。",
                    self.graph.context_map().contexts[&id].name
                ),
            ),
            Selection::ContextRelation(id) => (
                "コンテキスト関係を削除しますか？",
                format!(
                    "「{}」を削除します。",
                    self.graph.context_map().relations[&id].label
                ),
            ),
        };
        let answer = window.prompt(
            PromptLevel::Warning,
            title,
            Some(&detail),
            &[
                PromptButton::Cancel("キャンセル".into()),
                PromptButton::Other("削除".into()),
            ],
            cx,
        );
        self.busy = true;
        self.viewport.cancel_drag();
        self.context_connection = None;
        cx.notify();
        cx.spawn_in(window, async move |editor, cx| {
            let answer = answer.await;
            editor
                .update(cx, |editor, cx| {
                    editor.busy = false;
                    if matches!(answer, Ok(1)) {
                        match selection {
                            Selection::Node(id) => {
                                editor.graph.remove_node(id);
                                editor.invalidate_alignment(id);
                            }
                            Selection::Edge(id) => editor.graph.remove_edge(id),
                            Selection::Context(id) => editor.graph.remove_context(id),
                            Selection::ContextRelation(id) => {
                                editor.graph.remove_context_relation(id)
                            }
                        }
                        editor.refresh_positions_dirty();
                        editor.form = None;
                        editor.content_dirty = true;
                        editor.status = None;
                        editor.error = None;
                    }
                    cx.notify();
                })
                .ok();
        })
        .detach();
    }

    fn show_error(&mut self, error: impl Into<String>, cx: &mut Context<Self>) {
        self.error = Some(error.into());
        cx.notify();
    }

    fn header(&self, cx: &Context<Self>) -> impl IntoElement {
        let has_project = self.project.is_some();
        let name = self
            .project
            .as_ref()
            .and_then(|p| p.path().file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "プロジェクト未選択".to_owned());
        let status = if self.busy {
            "処理中…".to_owned()
        } else if let Some(failure) = &self.save_failure {
            failure.status().to_owned()
        } else if self.has_changes(cx) {
            self.status.as_ref().map_or_else(
                || "未保存の変更あり".to_owned(),
                |status| format!("{status} · 未保存の変更あり"),
            )
        } else {
            self.status.clone().unwrap_or_else(|| {
                if has_project {
                    "保存済み".to_owned()
                } else {
                    String::new()
                }
            })
        };
        div()
            .id("editor-header")
            .test_support()
            .flex()
            .items_center()
            .gap_2()
            .px_4()
            .py_1()
            .min_h(px(38.))
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .id("project-name")
                            .test_support()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name),
                    )
                    .when(!status.is_empty(), |group| {
                        group.child(
                            div()
                                .id("editor-status")
                                .test_support()
                                .role(Role::Status)
                                .aria_label(status.clone())
                                .flex_shrink_0()
                                .whitespace_nowrap()
                                .text_xs()
                                .text_color(if self.save_failure.is_some() && !self.busy {
                                    cx.theme().danger
                                } else {
                                    cx.theme().muted_foreground
                                })
                                .child(status),
                        )
                    }),
            )
            .child(
                Button::new("保存")
                    .label("保存")
                    .small()
                    .primary()
                    .disabled(self.busy || !self.can_save(cx))
                    .on_click(cx.listener(|editor, _, window, cx| {
                        editor.command(Command::Save, window, cx);
                    })),
            )
            .child(
                Button::new("file-menu")
                    .label("ファイル ▾")
                    .small()
                    .outline()
                    .disabled(self.busy)
                    .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                        menu.menu("新規プロジェクト…", Box::new(NewProject))
                            .menu("開く…", Box::new(OpenProject))
                            .menu_with_enable("別名で保存…", Box::new(SaveProjectAs), has_project)
                            .separator()
                            .menu("JSON 取込…", Box::new(ImportJson))
                            .menu_with_enable("JSON 書出…", Box::new(ExportJson), has_project)
                    }),
            )
    }

    fn save_failure_notice(&self, failure: &SaveFailure, cx: &Context<Self>) -> impl IntoElement {
        let (label, command) = failure.recovery();
        div()
            .id("save-failure-notice")
            .test_support()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .gap_1()
            .px_4()
            .py_2()
            .border_b_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().danger.opacity(0.10))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .id("save-failure-message")
                            .test_support()
                            .role(Role::Alert)
                            .aria_label(failure.message())
                            .flex_1()
                            .text_sm()
                            .child(failure.message()),
                    )
                    .child(
                        Button::new("save-recovery")
                            .label(label)
                            .small()
                            .primary()
                            .disabled(self.busy)
                            .on_click(cx.listener(move |editor, _, window, cx| {
                                editor.command(command.clone(), window, cx);
                            })),
                    )
                    .child(
                        Button::new("save-failure-details-toggle")
                            .label(if failure.expanded {
                                "詳細を隠す"
                            } else {
                                "詳細を表示"
                            })
                            .small()
                            .outline()
                            .on_click(cx.listener(|editor, _, _, cx| {
                                if let Some(failure) = &mut editor.save_failure {
                                    failure.expanded = !failure.expanded;
                                    cx.notify();
                                }
                            })),
                    ),
            )
            .when(failure.expanded, |notice| {
                notice.child(
                    div()
                        .id("save-failure-detail-scroll")
                        .max_h(px(80.))
                        .child(
                            div()
                                .id("save-failure-details")
                                .test_support()
                                .aria_label(failure.detail.clone())
                                .text_xs()
                                .child(failure.detail.clone()),
                        )
                        .overflow_y_scrollbar(),
                )
            })
    }

    fn mode_menu(&self, cx: &Context<Self>) -> impl IntoElement {
        let current = self.graph.mode();
        let editor = cx.entity().downgrade();
        Button::new("switch-mode")
            .label(format!("{} ▾", current.label()))
            .tooltip("プロジェクトのモードを切り替え")
            .small()
            .ghost()
            .disabled(self.busy)
            .dropdown_menu_with_anchor(Anchor::BottomRight, move |menu, _, _| {
                [ProjectMode::Free, ProjectMode::Ddd]
                    .into_iter()
                    .fold(menu, |menu, mode| {
                        let editor = editor.clone();
                        menu.item(
                            PopupMenuItem::new(mode.label())
                                .checked(current == mode)
                                .on_click(move |_, window, cx| {
                                    _ = editor.update(cx, |editor, cx| {
                                        editor.switch_mode(mode, window, cx)
                                    });
                                }),
                        )
                    })
            })
    }

    fn panel_toggle(id: &'static str, label: &'static str, visible: bool) -> Button {
        let action = if visible { "閉じる" } else { "開く" };
        Button::new(id)
            .label(label)
            .small()
            .ghost()
            .selected(visible)
            .toggled(visible)
            .tooltip(format!("{label}を{action}"))
    }

    fn sidebar(&self, cx: &Context<Self>) -> impl IntoElement {
        let ddd = self.graph.mode() == ProjectMode::Ddd;
        div()
            .w(px(238.))
            .flex_shrink_0()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(cx.theme().sidebar)
            .border_r_1()
            .border_color(cx.theme().border)
            .when(ddd, |sidebar| {
                sidebar.child(
                    div().flex().p_2().gap_1().children(
                        [
                            ("flow-sidebar", "フロー", false),
                            ("context-sidebar", "コンテキストマップ", true),
                        ]
                        .map(|(id, label, show_contexts)| {
                            Self::panel_toggle(id, label, self.context_sidebar == show_contexts)
                                .tooltip(label)
                                .disabled(self.busy)
                                .on_click(cx.listener(move |editor, _, _, cx| {
                                    editor.context_sidebar = show_contexts;
                                    cx.notify();
                                }))
                        }),
                    ),
                )
            })
            .child(if ddd && self.context_sidebar {
                self.context_list(cx).into_any_element()
            } else {
                self.flow_list(cx).into_any_element()
            })
    }

    fn context_list(&self, cx: &Context<Self>) -> impl IntoElement {
        let map = self.graph.context_map();
        let mut contexts: Vec<_> = map.contexts.values().collect();
        contexts.sort_by(|a, b| a.name.cmp(&b.name));
        let mut relations: Vec<_> = map.relations.values().collect();
        relations.sort_by(|a, b| a.label.cmp(&b.label));
        let sections = [
            (
                "contexts",
                "コンテキスト",
                contexts.len(),
                Button::new("add-context")
                    .disabled(self.busy)
                    .on_click(cx.listener(|editor, _, window, cx| {
                        editor.select(Some(Selection::Context(Uuid::new_v4())), true, window, cx);
                    })),
                contexts
                    .into_iter()
                    .map(|context| {
                        let cards = map
                            .memberships
                            .values()
                            .filter(|&&id| id == context.id)
                            .count();
                        let domain = context.domain.map_or("未分類", |kind| kind.label());
                        self.list_row(
                            Selection::Context(context.id),
                            &context.name,
                            format!("{domain} · カード {cards}"),
                            cx,
                        )
                        .into_any_element()
                    })
                    .collect::<Vec<_>>(),
            ),
            (
                "context-relations",
                "コンテキスト関係",
                relations.len(),
                Button::new("add-context-relation")
                    .disabled(self.busy || map.contexts.len() < 2)
                    .on_click(cx.listener(|editor, _, window, cx| {
                        editor.select(
                            Some(Selection::ContextRelation(Uuid::new_v4())),
                            true,
                            window,
                            cx,
                        );
                    })),
                relations
                    .into_iter()
                    .map(|relation| {
                        let source = &map.contexts[&relation.source_id].name;
                        let target = &map.contexts[&relation.target_id].name;
                        let connector = if relation.pattern.is_symmetric() {
                            "—"
                        } else {
                            "→"
                        };
                        self.list_row(
                            Selection::ContextRelation(relation.id),
                            &relation.label,
                            format!("{source} {connector} {target}"),
                            cx,
                        )
                        .into_any_element()
                    })
                    .collect(),
            ),
        ];
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .children(sections.map(|(id, label, count, button, rows)| {
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .p_3()
                            .child(
                                Label::new(format!("{label} {count}"))
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(button.label("＋ 追加").small()),
                    )
                    .child(
                        div()
                            .id(id)
                            .p_2()
                            .pt_0()
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .children(rows)
                            .overflow_y_scrollbar(),
                    )
            }))
    }

    fn flow_list(&self, cx: &Context<Self>) -> impl IntoElement {
        let disabled = self.busy;
        let ddd = self.graph.mode() == ProjectMode::Ddd;
        let mut nodes: Vec<_> = self.graph.nodes().values().collect();
        nodes.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
        let mut edges: Vec<_> = self.graph.edges().values().collect();
        edges.sort_by(|a, b| a.label.cmp(&b.label).then_with(|| a.id.cmp(&b.id)));

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .p_3()
                    .child(
                        Label::new(format!(
                            "{} {}",
                            if ddd { "カード" } else { "ノード" },
                            nodes.len()
                        ))
                        .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(
                        Button::new("add-node")
                            .label("＋ 追加")
                            .small()
                            .disabled(disabled)
                            .on_click(cx.listener(|editor, _, window, cx| {
                                editor.select(
                                    Some(Selection::Node(Uuid::new_v4())),
                                    true,
                                    window,
                                    cx,
                                );
                            })),
                    ),
            )
            .child(
                div()
                    .id("node-list")
                    .p_2()
                    .pt_0()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .children(nodes.into_iter().map(|node| {
                        let kind = if ddd {
                            Some(card_label(node.event_storming_kind))
                        } else {
                            node.kind.as_deref()
                        };
                        let secondary = [kind, node.description.as_deref()]
                            .into_iter()
                            .flatten()
                            .filter(|s| !s.is_empty())
                            .collect::<Vec<_>>()
                            .join(" · ");
                        self.list_row(Selection::Node(node.id), &node.name, secondary, cx)
                    }))
                    .overflow_y_scrollbar(),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .p_3()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .child(
                        Label::new(format!("関係 {}", edges.len()))
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(
                        Button::new("add-edge")
                            .label("＋ 追加")
                            .small()
                            .disabled(disabled || self.graph.nodes().is_empty())
                            .on_click(cx.listener(|editor, _, window, cx| {
                                editor.select(
                                    Some(Selection::Edge(Uuid::new_v4())),
                                    true,
                                    window,
                                    cx,
                                );
                            })),
                    ),
            )
            .child(
                div()
                    .id("edge-list")
                    .p_2()
                    .pt_0()
                    .min_h_0()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .children(edges.into_iter().map(|edge| {
                        let source = &self.graph.nodes()[&edge.source_id].name;
                        let target = &self.graph.nodes()[&edge.target_id].name;
                        self.list_row(
                            Selection::Edge(edge.id),
                            &edge.label,
                            format!("{source} → {target}"),
                            cx,
                        )
                    }))
                    .overflow_y_scrollbar(),
            )
    }

    fn list_row(
        &self,
        item: Selection,
        title: &str,
        secondary: String,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let selected = self.is_selected(item);
        let (category, id) = match item {
            Selection::Node(id) => ("node", id),
            Selection::Edge(id) => ("edge", id),
            Selection::Context(id) => ("context", id),
            Selection::ContextRelation(id) => ("context-relation", id),
        };
        let accent = cx.theme().accent;
        div()
            .id(SharedString::from(format!("{category}-{id}")))
            .test_support()
            .flex_shrink_0()
            .rounded_md()
            .px_2()
            .py_1()
            .when(!self.busy, |row| {
                row.cursor_pointer().hover(move |row| row.bg(accent))
            })
            .when(selected, |row| {
                row.bg(accent).text_color(cx.theme().accent_foreground)
            })
            .child(
                div()
                    .truncate()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .child(title.to_owned()),
            )
            .when(!secondary.is_empty(), |row| {
                row.child(
                    div()
                        .truncate()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(secondary),
                )
            })
            .on_click(cx.listener(move |editor, event: &ClickEvent, window, cx| {
                if let Selection::Node(id) = item
                    && event.modifiers().shift
                {
                    editor.toggle_card(id, window, cx);
                } else {
                    editor.select(Some(item), false, window, cx);
                }
            }))
    }

    fn inspector(&self, cx: &Context<Self>) -> impl IntoElement {
        let pane = div()
            .track_focus(&self.inspector_focus)
            .w(px(284.))
            .flex_shrink_0()
            .min_h_0()
            .flex()
            .flex_col()
            .border_l_1()
            .border_color(cx.theme().border)
            .p_4()
            .gap_4();
        if let Some(form) = &self.form {
            let title = match (form.selection, form.exists(), self.graph.mode()) {
                (Selection::Node(_), true, ProjectMode::Ddd) => "カードの詳細",
                (Selection::Node(_), false, ProjectMode::Ddd) => "カードを追加",
                (Selection::Node(_), true, ProjectMode::Free) => "ノードの詳細",
                (Selection::Node(_), false, ProjectMode::Free) => "ノードを追加",
                (Selection::Edge(_), true, _) => "関係の詳細",
                (Selection::Edge(_), false, _) => "関係を追加",
                (Selection::Context(_), true, _) => "コンテキストの詳細",
                (Selection::Context(_), false, _) => "コンテキストを追加",
                (Selection::ContextRelation(_), true, _) => "コンテキスト関係の詳細",
                (Selection::ContextRelation(_), false, _) => "コンテキスト関係を追加",
            };
            let disabled = self.busy || !form.dirty(cx);
            pane.child(Label::new(title).font_weight(FontWeight::SEMIBOLD))
                .child(form.scroll_container(&self.graph, self.busy, cx))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            Button::new("apply")
                                .label("反映")
                                .primary()
                                .small()
                                .disabled(disabled)
                                .on_click(cx.listener(|editor, _, window, cx| {
                                    if !editor.busy
                                        && let Err(error) = editor.apply_form(window, cx)
                                    {
                                        editor.show_form_error(&error, window, cx);
                                    }
                                })),
                        )
                        .child(
                            Button::new("revert")
                                .label("入力を取消")
                                .outline()
                                .small()
                                .disabled(disabled)
                                .on_click(cx.listener(|editor, _, window, cx| {
                                    editor.revert_form(window, cx)
                                })),
                        )
                        .when(form.exists(), |buttons| {
                            buttons.child(div().flex_1()).child(
                                Button::new("delete")
                                    .label("削除")
                                    .danger()
                                    .small()
                                    .disabled(self.busy)
                                    .on_click(cx.listener(|editor, _, window, cx| {
                                        editor.delete_selection(window, cx)
                                    })),
                            )
                        }),
                )
        } else if !self.multi_selection.is_empty() {
            let count = self.multi_selection.len();
            let label = match self.graph.mode() {
                ProjectMode::Ddd => format!("カード {count} 枚を選択中"),
                ProjectMode::Free => format!("ノード {count} 件を選択中"),
            };
            pane.child(Label::new(label).font_weight(FontWeight::SEMIBOLD))
        } else {
            pane.child(Label::new("詳細").font_weight(FontWeight::SEMIBOLD))
                .child(
                    Label::new("ノードまたは関係を選択してください。")
                        .text_sm()
                        .text_color(cx.theme().muted_foreground),
                )
        }
    }

    fn footer(&self, cx: &Context<Self>) -> impl IntoElement {
        div()
            .id("editor-footer")
            .test_support()
            .flex()
            .flex_col()
            .when_some(self.error.clone(), |footer, error| {
                footer.child(
                    div()
                        .id("error")
                        .max_h(px(128.))
                        .px_4()
                        .py_2()
                        .text_sm()
                        .bg(cx.theme().danger.opacity(0.10))
                        .text_color(cx.theme().danger)
                        .child(error)
                        .overflow_y_scrollbar(),
                )
            })
            .when(self.project.is_some(), |footer| {
                footer.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_2()
                        .py_0p5()
                        .min_h(px(30.))
                        .border_t_1()
                        .border_color(cx.theme().border)
                        .bg(cx.theme().sidebar)
                        .child(
                            Self::panel_toggle(
                                "toggle-sidebar",
                                if self.graph.mode() == ProjectMode::Ddd {
                                    "一覧"
                                } else {
                                    "ノード"
                                },
                                self.sidebar_visible,
                            )
                            .on_click(cx.listener(
                                |editor, _, _, cx| {
                                    editor.sidebar_visible = !editor.sidebar_visible;
                                    cx.notify();
                                },
                            )),
                        )
                        .child(div().flex_1())
                        .child(self.mode_menu(cx))
                        .child(
                            Self::panel_toggle("toggle-inspector", "詳細", self.inspector_visible)
                                .on_click(cx.listener(|editor, _, window, cx| {
                                    editor.inspector_visible = !editor.inspector_visible;
                                    if !editor.inspector_visible
                                        && editor.inspector_focus.contains_focused(window, cx)
                                    {
                                        editor.focus.focus(window, cx);
                                    }
                                    cx.notify();
                                })),
                        ),
                )
            })
    }
}

impl Render for Editor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = if self.project.is_some() {
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .when(self.sidebar_visible, |body| body.child(self.sidebar(cx)))
                .child(self.canvas(cx))
                .when(self.inspector_visible, |body| {
                    body.child(self.inspector(cx))
                })
        } else {
            div()
                .flex()
                .flex_col()
                .flex_1()
                .items_center()
                .justify_center()
                .gap_3()
                .px_8()
                .bg(cx.theme().sidebar)
                .child(
                    Label::new("Light Bringer")
                        .text_3xl()
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(
                    Label::new("プロジェクトを作成するか、保存済みのファイルを開いてください。")
                        .text_color(cx.theme().muted_foreground),
                )
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            Button::new("welcome-new")
                                .label("新規プロジェクト")
                                .primary()
                                .disabled(self.busy)
                                .on_click(cx.listener(|editor, _, window, cx| {
                                    editor.command(Command::New, window, cx);
                                })),
                        )
                        .child(
                            Button::new("welcome-open")
                                .label("開く")
                                .outline()
                                .disabled(self.busy)
                                .on_click(cx.listener(|editor, _, window, cx| {
                                    editor.command(Command::Open(None), window, cx);
                                })),
                        ),
                )
        };

        div()
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .on_action(cx.listener(|editor, _: &NewProject, window, cx| {
                editor.command(Command::New, window, cx)
            }))
            .on_action(cx.listener(|editor, _: &OpenProject, window, cx| {
                editor.command(Command::Open(None), window, cx)
            }))
            .on_action(cx.listener(|editor, _: &SaveProject, window, cx| {
                editor.command(Command::Save, window, cx)
            }))
            .on_action(cx.listener(|editor, _: &SaveProjectAs, window, cx| {
                editor.command(Command::SaveAs, window, cx)
            }))
            .on_action(cx.listener(|editor, _: &ImportJson, window, cx| {
                editor.command(Command::Import, window, cx)
            }))
            .on_action(cx.listener(|editor, _: &ExportJson, window, cx| {
                editor.command(Command::Export, window, cx)
            }))
            .when(self.project.is_some() && !self.busy, |root| {
                root.on_action(cx.listener(|editor, _: &CloseProject, window, cx| {
                    editor.command(Command::CloseProject, window, cx)
                }))
            })
            .on_action(
                cx.listener(|editor, _: &Quit, window, cx| {
                    editor.command(Command::Quit, window, cx)
                }),
            )
            .on_action(cx.listener(|editor, _: &CloseWindow, window, cx| {
                editor.command(Command::Close, window, cx)
            }))
            .child(self.header(cx))
            .children(
                self.save_failure
                    .as_ref()
                    .map(|failure| self.save_failure_notice(failure, cx)),
            )
            .child(body)
            .child(self.footer(cx))
    }
}

#[cfg(test)]
fn choose_editor_menu_item(
    cx: &mut TestAppContext,
    window: AnyWindowHandle,
    trigger: &'static str,
    label: &str,
) {
    use gpui_kit::test::TestWindowExt;

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| window.click(trigger, cx))
            .unwrap()
    });
    cx.run_until_parked();
    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                let mut menu = window.within("popup-menu");
                let item = menu.find_by_label(label);
                menu.click(item.path().last().unwrap().clone(), cx);
            })
            .unwrap();
    });
    cx.run_until_parked();
}
