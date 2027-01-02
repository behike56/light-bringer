use std::{
    fmt,
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::{Context as _, Result};
use gpui_kit::*;

use crate::{
    application::ProjectFiles,
    core::{
        canvas_view::CanvasView,
        edit::EditError,
        graph::{Graph, ProjectMode},
        port::project::{OpenedProject, SaveProblem, Session, has_extension},
    },
};

use super::Editor;

#[derive(Clone, PartialEq, Eq)]
pub(super) enum Command {
    New,
    Open(Option<PathBuf>),
    Import,
    Export,
    Save,
    SaveAs,
    CloseProject,
    Close,
    Quit,
}

impl Command {
    fn leaves_project(&self) -> bool {
        matches!(
            self,
            Self::New
                | Self::Open(_)
                | Self::Import
                | Self::CloseProject
                | Self::Close
                | Self::Quit
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SaveOperation {
    Overwrite,
    SaveAs,
}

impl fmt::Display for SaveOperation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Overwrite => "プロジェクトの保存に失敗しました",
            Self::SaveAs => "プロジェクトの別名保存に失敗しました",
        })
    }
}

pub(super) struct SaveFailure {
    operation: SaveOperation,
    problem: Option<SaveProblem>,
    pub(super) detail: String,
    pub(super) expanded: bool,
}

impl SaveFailure {
    pub(super) fn status(&self) -> &'static str {
        match (self.operation, self.problem) {
            (_, Some(SaveProblem::Unconfirmed)) => "保存を確認できません",
            (SaveOperation::SaveAs, _) => "別名で保存できませんでした",
            (SaveOperation::Overwrite, _) => "保存できませんでした",
        }
    }

    pub(super) fn message(&self) -> &'static str {
        match (self.operation, self.problem) {
            (SaveOperation::SaveAs, Some(SaveProblem::Unconfirmed)) => {
                "選んだ保存先にファイルを作成しましたが、保存を確認できません。別の保存先を選べます。"
            }
            (SaveOperation::SaveAs, _) => "編集中の内容は残っています。保存先を選び直せます。",
            (_, Some(SaveProblem::ExternalChange)) => {
                "ファイルに外部変更があったため、上書きを中止しました。編集中の内容は残っています。"
            }
            (_, Some(SaveProblem::OriginalUnverified)) => {
                "元のファイルを確認できないため、上書きを中止しました。編集中の内容は残っています。"
            }
            (_, Some(SaveProblem::Unconfirmed)) => {
                "ファイルを置き換えましたが、保存を確認できません。編集中の内容は残っています。"
            }
            (_, None) => "編集中の内容は残っています。保存を再試行できます。",
        }
    }

    pub(super) fn recovery(&self) -> (&'static str, Command) {
        match (self.operation, self.problem) {
            (SaveOperation::SaveAs, _) => ("保存先を選び直す", Command::SaveAs),
            (_, Some(SaveProblem::ExternalChange | SaveProblem::OriginalUnverified)) => {
                ("別名で保存", Command::SaveAs)
            }
            _ => ("保存を再試行", Command::Save),
        }
    }

    pub(super) fn is_overwrite(&self) -> bool {
        self.operation == SaveOperation::Overwrite
    }
}

enum Outcome {
    Stay,
    SavedAs(OpenedProject),
    Exported,
    Opened(OpenedProject),
    ProjectClosed,
    Close,
    Quit,
}

fn finder_project(urls: &[String]) -> Result<PathBuf> {
    let [url] = urls else {
        anyhow::bail!("プロジェクトは1件ずつ開いてください");
    };
    let url = url::Url::parse(url)?;
    anyhow::ensure!(url.scheme() == "file", "ファイル URL を指定してください");
    let path = url
        .to_file_path()
        .map_err(|_| anyhow::anyhow!("ローカルファイルを選んでください"))?;
    anyhow::ensure!(
        has_extension(&path, "lbproj"),
        "Finder では .lbproj を選んでください"
    );
    Ok(path)
}

impl Editor {
    pub(super) fn open_from_finder(
        &mut self,
        urls: &[String],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            self.show_error("処理が終わってからもう一度開いてください", cx);
            return;
        }
        match finder_project(urls) {
            Ok(path) => self.command(Command::Open(Some(path)), window, cx),
            Err(error) => self.show_error(error.to_string(), cx),
        }
    }

    pub(super) fn command(
        &mut self,
        command: Command,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy
            || command == Command::Save && !self.can_save(cx)
            || matches!(
                command,
                Command::SaveAs | Command::Export | Command::CloseProject
            ) && self.project.is_none()
        {
            return;
        }

        self.busy = true;
        self.error = None;
        self.viewport.cancel_drag();
        self.context_connection = None;
        let confirmation = (command.leaves_project() && self.has_changes(cx)).then(|| {
            window.prompt(
                PromptLevel::Warning,
                "未保存の変更があります",
                Some("プロジェクトへの変更を保存しますか？"),
                &[
                    PromptButton::Ok("保存".into()),
                    PromptButton::Other("破棄".into()),
                    PromptButton::Cancel("キャンセル".into()),
                ],
                cx,
            )
        });

        let project = self.project.clone();
        let files = self.project_files.clone();
        cx.notify();
        cx.spawn_in(window, async move |editor, cx| {
            let result = async {
                if let Some(confirmation) = confirmation {
                    match confirmation.await {
                        Ok(0) => save(&editor, cx).await?,
                        Ok(1) => {}
                        _ => return Ok(Outcome::Stay),
                    }
                }
                run_command(command, project, files, &editor, cx).await
            }
            .await;

            cx.update(|window, cx| {
                editor
                    .update(cx, |editor, cx| {
                        editor.busy = false;
                        match result {
                            Ok(Outcome::Stay) => {}
                            Ok(Outcome::ProjectClosed) => {
                                editor.project = None;
                                editor.graph = Graph::default();
                                editor.form = None;
                                editor.context_sidebar = false;
                                editor.multi_selection.clear();
                                editor.viewport = Default::default();
                                editor.alignment_change = None;
                                editor.saved_positions.clear();
                                editor.saved_context_positions.clear();
                                editor.saved_canvas_view = CanvasView::default();
                                editor.positions_dirty = false;
                                editor.content_dirty = false;
                                editor.status = None;
                                editor.error = None;
                                editor.save_failure = None;
                                window.set_window_title("Light Bringer");
                                editor.focus.focus(window, cx);
                            }
                            Ok(Outcome::Close) => window.remove_window(),
                            Ok(Outcome::Quit) => cx.quit(),
                            Ok(Outcome::SavedAs((project, graph, view))) => {
                                editor.mark_saved(&graph, view);
                                editor.status = Some("別名で保存しました".to_owned());
                                editor.set_project(project, window);
                            }
                            Ok(Outcome::Exported) => {
                                editor.status =
                                    Some("保存済みのグラフを JSON に書き出しました".to_owned());
                            }
                            Ok(Outcome::Opened((project, mut graph, view))) => {
                                editor.saved_positions.clone_from(graph.positions());
                                editor
                                    .saved_context_positions
                                    .clone_from(&graph.context_map().positions);
                                graph.place_unpositioned();
                                editor.graph = graph;
                                editor.refresh_positions_dirty();
                                editor.content_dirty = false;
                                editor.form = None;
                                editor.context_sidebar = false;
                                editor.multi_selection.clear();
                                editor.alignment_change = None;
                                editor.viewport.restore(view);
                                editor.saved_canvas_view = view;
                                editor.status = None;
                                editor.set_project(project, window);
                                editor.focus.focus(window, cx);
                            }
                            Err(error) => {
                                if let Some(&operation) = error.downcast_ref::<SaveOperation>() {
                                    editor.save_failure = Some(SaveFailure {
                                        operation,
                                        problem: error.downcast_ref::<SaveProblem>().copied(),
                                        detail: format!("{error:#}"),
                                        expanded: false,
                                    });
                                } else if let Some(error) = error.downcast_ref::<EditError>() {
                                    editor.show_form_error(error, window, cx);
                                } else {
                                    editor.show_error(format!("{error:#}"), cx);
                                }
                            }
                        }
                        cx.notify();
                    })
                    .ok();
            })
            .ok();
        })
        .detach();
    }

    fn set_project(&mut self, project: Session, window: &mut Window) {
        let name = project
            .path()
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        window.set_window_title(&format!("{name} — Light Bringer"));
        self.project = Some(project);
        self.save_failure = None;
    }
}

fn capture_snapshot(
    editor: &WeakEntity<Editor>,
    cx: &mut AsyncWindowContext,
) -> Result<(Session, Graph, CanvasView)> {
    cx.update(|window, cx| {
        editor.update(cx, |editor, cx| -> Result<_> {
            editor.apply_form(window, cx)?;
            let project = editor
                .project
                .clone()
                .context("プロジェクトを開いてください")?;
            Ok((project, editor.graph.clone(), editor.viewport.view()))
        })
    })??
}

async fn save(editor: &WeakEntity<Editor>, cx: &mut AsyncWindowContext) -> Result<()> {
    let (project, graph, view) = capture_snapshot(editor, cx)?;
    let saved_graph = cx
        .background_executor()
        .spawn(async move {
            project
                .save(&graph, view)
                .context(SaveOperation::Overwrite)?;
            Ok::<_, anyhow::Error>(graph)
        })
        .await?;
    editor.update(cx, |editor, cx| {
        editor.mark_saved(&saved_graph, view);
        editor.status = Some("保存しました".to_owned());
        cx.notify();
    })?;
    Ok(())
}

async fn run_command(
    command: Command,
    project: Option<Session>,
    files: Arc<ProjectFiles>,
    editor: &WeakEntity<Editor>,
    cx: &mut AsyncWindowContext,
) -> Result<Outcome> {
    let directory = project
        .as_ref()
        .and_then(|project| project.path().parent().map(Path::to_path_buf))
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("/"));
    match command {
        Command::New => {
            let answer = cx.update(|window, cx| {
                window.prompt(
                    PromptLevel::Info,
                    "プロジェクトのモードを選択",
                    None,
                    &[
                        PromptButton::Ok(ProjectMode::Free.label().into()),
                        PromptButton::Other(ProjectMode::Ddd.label().into()),
                        PromptButton::Cancel("キャンセル".into()),
                    ],
                    cx,
                )
            })?;
            let mode = match answer.await {
                Ok(0) => ProjectMode::Free,
                Ok(1) => ProjectMode::Ddd,
                _ => return Ok(Outcome::Stay),
            };
            let Some(path) =
                choose_project_destination(&directory, "新規プロジェクト.lbproj", cx).await?
            else {
                return Ok(Outcome::Stay);
            };
            let view = CanvasView::default();
            create_project(files, path, Graph::new(mode), view, cx)
                .await
                .map(Outcome::Opened)
        }
        Command::Open(path) => {
            let path = match path {
                Some(path) => path,
                None => {
                    let Some(path) =
                        choose_file("プロジェクトを開く（.lbproj / .sqlite）", cx).await?
                    else {
                        return Ok(Outcome::Stay);
                    };
                    path
                }
            };
            cx.background_executor()
                .spawn(async move { files.open(&path, project).map(Outcome::Opened) })
                .await
        }
        Command::Import => {
            let Some(input) = choose_file("取り込む JSON を選択", cx).await? else {
                return Ok(Outcome::Stay);
            };
            let graph = {
                let files = files.clone();
                cx.background_executor()
                    .spawn(async move { files.import(&input) })
                    .await?
            };
            let Some(path) =
                choose_project_destination(&directory, "取り込んだプロジェクト.lbproj", cx).await?
            else {
                return Ok(Outcome::Stay);
            };
            let view = CanvasView::default();
            create_project(files, path, graph, view, cx)
                .await
                .map(Outcome::Opened)
        }
        Command::Export => {
            let project = project.context("プロジェクトを開いてください")?;
            let name = project
                .path()
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy();
            let Some(path) = choose_destination(&directory, &format!("{name}.json"), cx).await?
            else {
                return Ok(Outcome::Stay);
            };
            cx.background_executor()
                .spawn(async move {
                    files.export_saved(&path, project.as_ref())?;
                    Ok(Outcome::Exported)
                })
                .await
        }
        Command::Save => {
            save(editor, cx).await?;
            Ok(Outcome::Stay)
        }
        Command::SaveAs => {
            let project = project.context("プロジェクトを開いてください")?;
            let name = project
                .path()
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy();
            let suggested = format!("{name} のコピー.lbproj");
            let Some(path) = choose_project_destination(&directory, &suggested, cx)
                .await
                .context(SaveOperation::SaveAs)?
            else {
                return Ok(Outcome::Stay);
            };
            let (_, graph, view) = capture_snapshot(editor, cx)?;
            create_project(files, path, graph, view, cx)
                .await
                .context(SaveOperation::SaveAs)
                .map(Outcome::SavedAs)
        }
        Command::CloseProject => Ok(Outcome::ProjectClosed),
        Command::Close => Ok(Outcome::Close),
        Command::Quit => Ok(Outcome::Quit),
    }
}

async fn create_project(
    files: Arc<ProjectFiles>,
    path: PathBuf,
    graph: Graph,
    view: CanvasView,
    cx: &mut AsyncWindowContext,
) -> Result<OpenedProject> {
    cx.background_executor()
        .spawn(async move { files.create(&path, graph, view) })
        .await
}

async fn choose_project_destination(
    directory: &Path,
    suggested: &str,
    cx: &mut AsyncWindowContext,
) -> Result<Option<PathBuf>> {
    Ok(choose_destination(directory, suggested, cx)
        .await?
        .map(|mut path| {
            if !has_extension(&path, "lbproj") {
                let mut name = path.as_os_str().to_owned();
                name.push(".lbproj");
                path = PathBuf::from(name);
            }
            path
        }))
}

async fn choose_file(title: &str, cx: &mut AsyncWindowContext) -> Result<Option<PathBuf>> {
    let receiver = cx.update(|_, cx| {
        cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(title.to_owned().into()),
        })
    })?;
    Ok(receiver
        .await
        .context("ファイル選択が中断されました")??
        .and_then(|paths| paths.into_iter().next()))
}

async fn choose_destination(
    directory: &Path,
    suggested: &str,
    cx: &mut AsyncWindowContext,
) -> Result<Option<PathBuf>> {
    let receiver = cx.update(|_, cx| cx.prompt_for_new_path(directory, Some(suggested)))?;
    receiver.await.context("保存先の選択が中断されました")?
}

#[cfg(test)]
mod tests {
    use std::{fs, time::Duration};

    use gpui_kit::{
        AnyWindowHandle, AppContext, Bounds, Entity, TestAppContext, VisualTestContext,
        WindowBounds, WindowOptions, point, px, size,
        test::{TestAppContextExt, TestWindowExt},
    };

    use crate::{
        adapters::inbound::ui::{CloseProject, Editor, choose_editor_menu_item},
        adapters::outbound::{exchange, project::ProjectFile},
        core::{canvas_view::CanvasView, graph::Graph},
        project_tests::legacy_fixture,
    };

    use super::{Command, SaveFailure, SaveOperation, SaveProblem};

    #[test]
    fn offers_safe_recovery_for_an_overwrite_failure() {
        for (problem, status, explanation, label, command) in [
            (
                Some(SaveProblem::ExternalChange),
                "保存できませんでした",
                "外部変更があったため、上書きを中止しました",
                "別名で保存",
                Command::SaveAs,
            ),
            (
                Some(SaveProblem::OriginalUnverified),
                "保存できませんでした",
                "元のファイルを確認できないため、上書きを中止しました",
                "別名で保存",
                Command::SaveAs,
            ),
            (
                Some(SaveProblem::Unconfirmed),
                "保存を確認できません",
                "ファイルを置き換えましたが、保存を確認できません",
                "保存を再試行",
                Command::Save,
            ),
            (
                None,
                "保存できませんでした",
                "保存を再試行できます",
                "保存を再試行",
                Command::Save,
            ),
        ] {
            let failure = SaveFailure {
                operation: SaveOperation::Overwrite,
                problem,
                detail: String::new(),
                expanded: false,
            };

            let (actual_label, actual_command) = failure.recovery();

            assert_eq!(failure.status(), status, "{problem:?}");
            assert!(failure.message().contains(explanation), "{problem:?}");
            assert_eq!(actual_label, label, "{problem:?}");
            assert!(
                actual_command == command,
                "recovery command for {problem:?}"
            );
        }
    }

    #[test]
    fn lets_the_user_choose_a_new_destination_after_save_as_fails() {
        for (problem, status) in [
            (None, "別名で保存できませんでした"),
            (Some(SaveProblem::Unconfirmed), "保存を確認できません"),
        ] {
            let failure = SaveFailure {
                operation: SaveOperation::SaveAs,
                problem,
                detail: String::new(),
                expanded: false,
            };

            let (label, command) = failure.recovery();

            assert_eq!(failure.status(), status, "{problem:?}");
            assert_eq!(label, "保存先を選び直す", "{problem:?}");
            assert!(
                command == Command::SaveAs,
                "recovery command for {problem:?}"
            );
        }
    }

    fn open_test_editor(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<Editor>) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    point(px(0.), px(0.)),
                    size(px(1240.), px(780.)),
                ))),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, |window, cx| {
                let focus = cx.focus_handle();
                focus.focus(window, cx);
                cx.new(|cx| Editor::new_for_test(focus, None, cx))
            })
            .unwrap()
        })
    }

    fn click(cx: &mut TestAppContext, window: AnyWindowHandle, label: &'static str) {
        cx.update(|cx| {
            window
                .update(cx, |_, window, cx| window.click(label, cx))
                .unwrap()
        });
        cx.run_until_parked();
    }

    fn close_project(cx: &mut TestAppContext, window: AnyWindowHandle) {
        cx.update(|cx| {
            window
                .update(cx, |_, window, cx| {
                    assert!(window.is_action_available(&CloseProject, cx));
                    window.dispatch_action(Box::new(CloseProject), cx);
                })
                .unwrap()
        });
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    async fn restores_the_last_saved_canvas_view_after_reopening(cx: &mut TestAppContext) {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("view.lbproj");
        ProjectFile::create(&path, &Graph::default(), CanvasView::default()).unwrap();
        let (window, editor) = open_test_editor(cx);
        let timeout = Duration::from_secs(4);
        let open = |cx: &mut TestAppContext| {
            click(cx, window, "welcome-open");
            cx.simulate_path_prompt_response(|_| Some(vec![path.clone()]));
        };

        open(cx);
        cx.wait_for(window, timeout, |_, cx| {
            let state = editor.read(cx);
            state.project.is_some() && !state.busy
        })
        .await;

        click(cx, window, "zoom-in");
        let saved_view = cx.update(|cx| {
            let state = editor.read(cx);
            let view = state.viewport.view();
            assert!(view.zoom > 1.0);
            assert_ne!(view.pan_x, 0.0);
            assert_ne!(view.pan_y, 0.0);
            assert!(!state.has_changes(cx));
            assert!(state.can_save(cx));
            view
        });

        click(cx, window, "保存");
        cx.wait_for(window, timeout, |_, cx| !editor.read(cx).busy)
            .await;
        cx.update(|cx| assert!(!editor.read(cx).can_save(cx)));

        click(cx, window, "reset-view");
        cx.update(|cx| {
            let state = editor.read(cx);
            assert_eq!(state.viewport.view(), CanvasView::default());
            assert!(state.can_save(cx));
        });
        close_project(cx, window);
        cx.wait_for(window, timeout, |_, cx| !editor.read(cx).busy)
            .await;
        assert!(!cx.has_pending_prompt());
        cx.update(|cx| assert!(editor.read(cx).project.is_none()));

        open(cx);
        cx.wait_for(window, timeout, |_, cx| {
            let state = editor.read(cx);
            state.project.is_some() && !state.busy
        })
        .await;
        cx.update(|cx| {
            let state = editor.read(cx);
            assert_eq!(state.viewport.view(), saved_view);
            assert!(!state.can_save(cx));
        });
    }

    #[gpui_kit::test]
    async fn edits_contexts_memberships_and_relations_with_the_ddd_sidebar(
        cx: &mut TestAppContext,
    ) {
        use crate::core::graph::{ContextPattern, ContextSize, DomainKind, ProjectMode};
        use gpui_kit::SharedString;

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("context-map.lbproj");
        let (mut graph, order, line) = crate::project_tests::sample().unwrap();
        graph.set_mode(ProjectMode::Ddd);
        ProjectFile::create(&path, &graph, CanvasView::default()).unwrap();
        let (window, editor) = open_test_editor(cx);
        let timeout = Duration::from_secs(4);
        click(cx, window, "welcome-open");
        cx.simulate_path_prompt_response(|_| Some(vec![path.clone()]));
        cx.wait_for(window, timeout, |_, cx| {
            editor.read(cx).project.is_some() && !editor.read(cx).busy
        })
        .await;

        click(cx, window, "context-sidebar");
        let mut contexts = Vec::new();
        for name in ["受注", "在庫"] {
            click(cx, window, "add-context");
            cx.update(|cx| {
                window
                    .update(cx, |_, window, cx| window.input(name, cx))
                    .unwrap()
            });
            cx.update(|cx| {
                window
                    .update(cx, |_, window, cx| {
                        window.within("context-domain").click("input", cx);
                        window.click(DomainKind::Core.label(), cx);
                    })
                    .unwrap()
            });
            cx.wait_for(window, timeout, |window, _| {
                window.find("context-domain").expanded() == Some(false)
            })
            .await;
            click(cx, window, "apply");
            contexts.push(cx.update(|cx| {
                editor
                    .read(cx)
                    .graph
                    .context_map()
                    .contexts
                    .values()
                    .find(|context| context.name == name)
                    .unwrap()
                    .id
            }));
        }

        click(cx, window, "flow-sidebar");
        for (card, context) in [(order, contexts[0]), (line, contexts[1])] {
            cx.update(|cx| {
                window
                    .update(cx, |_, window, cx| {
                        window.click(SharedString::from(format!("node-{card}")), cx);
                        window.within("context-membership").click("input", cx);
                        window.click(SharedString::from(context.to_string()), cx);
                    })
                    .unwrap()
            });
            cx.wait_for(window, timeout, |window, _| {
                window.find("context-membership").expanded() == Some(false)
            })
            .await;
            click(cx, window, "apply");
        }

        click(cx, window, "context-sidebar");
        cx.update(|cx| {
            window
                .update(cx, |_, window, cx| {
                    window.click(SharedString::from(format!("context-{}", contexts[0])), cx);
                })
                .unwrap()
        });
        click(cx, window, "add-context-relation");
        cx.update(|cx| {
            window
                .update(cx, |_, window, cx| {
                    window.within("context-pattern").click("input", cx);
                    window.click(ContextPattern::CustomerSupplier.label(), cx);
                })
                .unwrap()
        });
        cx.wait_for(window, timeout, |window, _| {
            window.find("context-pattern").expanded() == Some(false)
        })
        .await;
        cx.update(|cx| {
            window
                .update(cx, |_, window, cx| {
                    window.within("終点（下流）").click("input", cx);
                    window.click(SharedString::from(contexts[1].to_string()), cx);
                })
                .unwrap()
        });
        cx.wait_for(window, timeout, |window, _| {
            window.find("終点（下流）").expanded() == Some(false)
        })
        .await;
        click(cx, window, "apply");
        cx.update(|cx| {
            window
                .update(cx, |_, window, cx| {
                    let origin = window.find("graph-canvas").bounds().origin;
                    let position = graph.positions()[&order];
                    let body = origin + point(px(position.x as f32), px(position.y as f32 + 48.));
                    window.drag(body, body + point(px(24.), px(18.)), cx);
                    let moved = editor.read(cx).graph.positions()[&order];
                    assert!(moved.x > position.x && moved.y > position.y);
                    assert_eq!(
                        editor.read(cx).graph.positions()[&line],
                        graph.positions()[&line]
                    );

                    let handle = origin + point(px(moved.x as f32 + 90.), px(moved.y as f32 + 51.));
                    window.drag(handle, handle + point(px(80.), px(70.)), cx);
                    assert_eq!(
                        editor.read(cx).graph.context_map().positions[&contexts[0]].size,
                        Some(ContextSize {
                            width: 272.0,
                            height: 209.0
                        })
                    );
                    let enlarged_handle = handle + point(px(80.), px(70.));
                    window.drag(
                        enlarged_handle,
                        enlarged_handle - point(px(120.), px(110.)),
                        cx,
                    );
                    let state = editor.read(cx);
                    assert_eq!(
                        state.graph.context_map().positions[&contexts[0]].size,
                        Some(ContextSize {
                            width: 192.0,
                            height: 139.0
                        })
                    );
                    assert_eq!(state.graph.positions()[&order], moved);
                    assert_eq!(state.graph.positions()[&line], graph.positions()[&line]);
                })
                .unwrap();
        });
        click(cx, window, "保存");
        cx.wait_for(window, timeout, |_, cx| !editor.read(cx).busy)
            .await;
        let graph = crate::adapters::outbound::project::read_container_snapshot(&path)
            .unwrap()
            .1;
        let map = graph.context_map();
        assert_eq!(map.memberships[&order], contexts[0]);
        assert_eq!(map.memberships[&line], contexts[1]);
        assert_eq!(map.contexts[&contexts[0]].domain, Some(DomainKind::Core));
        let relation = map.relations.values().next().unwrap();
        assert_eq!(
            (relation.source_id, relation.target_id),
            (contexts[0], contexts[1])
        );
        assert_eq!(relation.pattern, ContextPattern::CustomerSupplier);
        assert_eq!(relation.label, ContextPattern::CustomerSupplier.label());
    }

    #[gpui_kit::test]
    async fn connects_two_contexts_from_the_canvas_and_saves_the_arrow(cx: &mut TestAppContext) {
        use crate::core::edit::GraphItem as Selection;
        use crate::core::graph::{BoundedContext, ContextPattern, ContextPosition, ProjectMode};
        use uuid::Uuid;

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("context-arrow.lbproj");
        let source = Uuid::new_v4();
        let target = Uuid::new_v4();
        let mut graph = Graph::new(ProjectMode::Ddd);
        for (id, name, x) in [(source, "受注", 24.0), (target, "配送", 256.0)] {
            graph
                .put_context(BoundedContext {
                    id,
                    name: name.into(),
                    domain: None,
                    description: None,
                    source_reference: None,
                })
                .unwrap();
            graph
                .put_context_position(ContextPosition {
                    context_id: id,
                    x,
                    y: 104.0,
                    size: None,
                })
                .unwrap();
        }
        ProjectFile::create(&path, &graph, CanvasView::default()).unwrap();

        let (window, editor) = open_test_editor(cx);
        let timeout = Duration::from_secs(4);
        click(cx, window, "welcome-open");
        cx.simulate_path_prompt_response(|_| Some(vec![path.clone()]));
        cx.wait_for(window, timeout, |_, cx| {
            editor.read(cx).project.is_some() && !editor.read(cx).busy
        })
        .await;

        let canvas_click = |cx: &mut TestAppContext, x, y| {
            cx.update(|cx| {
                window
                    .update(cx, |_, window, cx| {
                        window.click_at("graph-canvas", point(px(x), px(y)), cx);
                    })
                    .unwrap()
            });
            cx.run_until_parked();
        };

        click(cx, window, "connect-contexts");
        canvas_click(cx, 80., 145.);
        canvas_click(cx, 80., 145.);
        cx.update(|cx| {
            let state = editor.read(cx);
            assert!(state.error.as_deref().unwrap().contains("別のコンテキスト"));
            assert!(state.graph.context_map().relations.is_empty());
            window
                .update(cx, |_, window, cx| window.press("escape", cx))
                .unwrap();
        });
        cx.update(|cx| {
            let state = editor.read(cx);
            assert!(state.context_connection.is_none());
            assert!(state.selection() == Some(Selection::Context(source)));
        });

        click(cx, window, "connect-contexts");
        canvas_click(cx, 310., 145.);
        cx.update(|cx| {
            let state = editor.read(cx);
            assert!(state.context_connection.is_none());
            assert!(matches!(
                state.selection(),
                Some(Selection::ContextRelation(_))
            ));
            assert!(state.graph.context_map().relations.is_empty());
        });
        click(cx, window, "apply");
        let relation_id = cx.update(|cx| {
            let state = editor.read(cx);
            let relation = state.graph.context_map().relations.values().next().unwrap();
            assert_eq!((relation.source_id, relation.target_id), (source, target));
            assert_eq!(relation.pattern, ContextPattern::Unspecified);
            relation.id
        });

        canvas_click(cx, 310., 145.);
        canvas_click(cx, 242., 113.);
        cx.update(|cx| {
            assert!(editor.read(cx).selection() == Some(Selection::ContextRelation(relation_id)));
        });
        click(cx, window, "保存");
        cx.wait_for(window, timeout, |_, cx| !editor.read(cx).busy)
            .await;
        let saved = crate::adapters::outbound::project::read_container_snapshot(&path)
            .unwrap()
            .1;
        let relation = &saved.context_map().relations[&relation_id];
        assert_eq!((relation.source_id, relation.target_id), (source, target));
    }

    #[gpui_kit::test]
    async fn resizes_and_moves_an_empty_context_and_saves_its_bounds(cx: &mut TestAppContext) {
        use crate::core::graph::{BoundedContext, ContextPosition, ContextSize, ProjectMode};
        use uuid::Uuid;

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("movable-context.lbproj");
        let context_id = Uuid::new_v4();
        let mut graph = Graph::new(ProjectMode::Ddd);
        graph
            .put_context(BoundedContext {
                id: context_id,
                name: "配送".into(),
                domain: None,
                description: None,
                source_reference: None,
            })
            .unwrap();
        let view = CanvasView {
            pan_x: 28.0,
            pan_y: 14.0,
            zoom: 1.25,
        };
        ProjectFile::create(&path, &graph, view).unwrap();

        let (window, editor) = open_test_editor(cx);
        let timeout = Duration::from_secs(4);
        click(cx, window, "welcome-open");
        cx.simulate_path_prompt_response(|_| Some(vec![path.clone()]));
        cx.wait_for(window, timeout, |_, cx| {
            editor.read(cx).project.is_some() && !editor.read(cx).busy
        })
        .await;
        let moved = ContextPosition {
            context_id,
            x: 136.0,
            y: 108.0,
            size: None,
        };
        let resized_and_moved = ContextPosition {
            context_id,
            x: 156.0,
            y: 130.0,
            size: Some(ContextSize {
                width: 274.0,
                height: 128.0,
            }),
        };
        cx.update(|cx| {
            window
                .update(cx, |_, window, cx| {
                    let origin = window.find("graph-canvas").bounds().origin;
                    let at = |x, y| {
                        origin
                            + point(
                                px((view.pan_x + x * view.zoom) as f32),
                                px((view.pan_y + y * view.zoom) as f32),
                            )
                    };
                    assert!(!editor.read(cx).can_save(cx));
                    window.drag(at(100., 95.), at(220., 155.), cx);
                    assert_eq!(
                        editor.read(cx).graph.context_map().positions[&context_id],
                        moved
                    );

                    window.drag(at(334., 180.), at(404., 230.), cx);
                    window.drag(at(360., 208.), at(380., 230.), cx);

                    let editor = editor.read(cx);
                    assert!(editor.can_save(cx));
                    assert_eq!(
                        editor.graph.context_map().positions[&context_id],
                        resized_and_moved
                    );
                    assert_eq!(editor.viewport.view(), view);
                })
                .unwrap()
        });
        click(cx, window, "保存");
        cx.wait_for(window, timeout, |_, cx| !editor.read(cx).busy)
            .await;
        cx.update(|cx| assert!(!editor.read(cx).can_save(cx)));
        let saved = crate::adapters::outbound::project::read_container_snapshot(&path)
            .unwrap()
            .1;
        assert_eq!(
            saved.context_map().positions[&context_id],
            resized_and_moved
        );
    }

    #[gpui_kit::test]
    async fn toggles_panels_independently_and_keeps_the_detail_draft(cx: &mut TestAppContext) {
        let directory = tempfile::tempdir().unwrap();
        let path = directory
            .path()
            .join(format!("{}.lbproj", "orders-".repeat(26)));
        ProjectFile::create(&path, &Graph::default(), CanvasView::default()).unwrap();
        let (window, editor) = open_test_editor(cx);
        click(cx, window, "welcome-open");
        cx.update(|cx| {
            window
                .update(cx, |_, window, _| {
                    assert_eq!(window.find("editor-status").label(), Some("処理中…"));
                })
                .unwrap();
        });
        cx.simulate_path_prompt_response(|_| Some(vec![path]));
        cx.wait_for(window, Duration::from_secs(4), |_, cx| {
            let state = editor.read(cx);
            state.project.is_some() && !state.busy
        })
        .await;

        cx.simulate_window_resize(window, size(px(920.), px(590.)));
        cx.update(|cx| {
            window
                .update(cx, |_, window, cx| {
                    window.render_frame(cx);
                    let canvas = window.find("graph-canvas").bounds();
                    let header = window.find("editor-header").bounds();
                    let name = window.find("project-name").bounds();
                    let status = window.find("editor-status");
                    assert_eq!(status.label(), Some("保存済み"));
                    let status = status.bounds();
                    let save = window.find("保存").bounds();
                    let file = window.find("file-menu").bounds();
                    assert_eq!(header.size.width, px(920.));
                    assert!(name.right() < status.left() && status.left() - name.right() < px(20.));
                    assert!(status.right() < save.left());
                    assert!(save.right() < file.left() && file.right() < header.right());
                    assert!(file.bottom() <= header.bottom() && header.bottom() <= canvas.top());

                    let sidebar = window.find("toggle-sidebar");
                    assert_eq!(sidebar.label(), Some("ノード"));
                    let sidebar = sidebar.bounds();
                    let mode = window.find("switch-mode").bounds();
                    let detail = window.find("toggle-inspector").bounds();
                    assert!(canvas.bottom() <= sidebar.top());
                    assert!(sidebar.right() < mode.left());
                    assert!(mode.right() < detail.left() && detail.right() < header.right());

                    let background = window.find("canvas-background").bounds();
                    assert!(canvas.top() < background.top() && background.right() < canvas.right());

                    window.click("switch-mode", cx);
                    let popup = window.find("popup-menu").bounds();
                    assert!(popup.bottom() <= mode.top());
                    window.press("escape", cx);
                })
                .unwrap();
        });
        cx.simulate_window_resize(window, size(px(1240.), px(780.)));

        cx.update(|cx| {
            window
                .update(cx, |_, window, cx| {
                    window.render_frame(cx);
                    let expanded_width = window.find("graph-canvas").bounds().size.width;
                    window.click("toggle-inspector", cx);
                    let inspector_closed_width = window.find("graph-canvas").bounds().size.width;
                    assert!(inspector_closed_width > expanded_width);
                    window.click("add-node", cx);
                    window.input("注文", cx);
                    assert!(window.try_find("apply").is_some());
                    assert_eq!(
                        window.find("editor-status").label(),
                        Some("未保存の変更あり")
                    );

                    window.click("toggle-sidebar", cx);
                    assert!(window.try_find("add-node").is_none());
                    assert!(window.try_find("apply").is_some());
                    let sidebar_closed_width = window.find("graph-canvas").bounds().size.width;
                    assert!(sidebar_closed_width > expanded_width);

                    window.click("toggle-inspector", cx);
                    assert!(window.try_find("add-node").is_none());
                    assert!(window.try_find("apply").is_none());
                    assert!(editor.read(cx).has_changes(cx));

                    window.click("toggle-sidebar", cx);
                    assert!(window.try_find("add-node").is_some());
                    assert!(window.try_find("apply").is_none());

                    window.click("toggle-inspector", cx);
                    assert_eq!(
                        window.find("graph-canvas").bounds().size.width,
                        expanded_width
                    );
                    window.click("apply", cx);
                    let graph = &editor.read(cx).graph;
                    assert_eq!(graph.nodes().values().next().unwrap().name, "注文");
                })
                .unwrap();
        });
    }

    #[gpui_kit::test]
    async fn creates_exports_imports_and_reopens_projects_from_the_file_menu(
        cx: &mut TestAppContext,
    ) {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("orders.lbproj");
        let export = directory.path().join("orders.json");
        let imported = directory.path().join("restored.lbproj");
        let (window, editor) = open_test_editor(cx);
        let click = |cx: &mut TestAppContext, label| click(cx, window, label);
        let file_menu = |cx: &mut TestAppContext, label| {
            choose_editor_menu_item(cx, window, "file-menu", label);
        };
        let timeout = Duration::from_secs(4);

        file_menu(cx, "新規プロジェクト…");
        cx.simulate_prompt_answer(crate::core::graph::ProjectMode::Free.label());
        cx.run_until_parked();
        assert!(cx.did_prompt_for_new_path());
        cx.simulate_new_path_selection(|_| Some(path.clone()));
        cx.wait_for(window, timeout, |_, cx| !editor.read(cx).busy)
            .await;

        cx.update(|cx| {
            window
                .update(cx, |_, window, cx| {
                    window.click("add-node", cx);
                    window.input("注文", cx);
                    window.click("保存", cx);
                })
                .unwrap()
        });
        cx.wait_for(window, timeout, |_, cx| !editor.read(cx).busy)
            .await;
        let saved = cx.update(|cx| editor.read(cx).graph.clone());
        assert_eq!(saved.nodes().values().next().unwrap().name, "注文");

        cx.update(|cx| {
            window
                .update(cx, |_, window, cx| {
                    window.click("add-node", cx);
                    window.input("保存前のノード", cx);
                })
                .unwrap()
        });

        file_menu(cx, "JSON 書出…");
        assert!(cx.did_prompt_for_new_path());
        cx.simulate_new_path_selection(|_| Some(export.clone()));
        cx.wait_for(window, timeout, |_, cx| !editor.read(cx).busy)
            .await;
        assert_eq!(exchange::read(&export).unwrap(), saved);

        let broken = directory.path().join("broken.lbproj");
        fs::write(&broken, b"not a project").unwrap();
        file_menu(cx, "開く…");
        cx.simulate_prompt_answer("破棄");
        cx.run_until_parked();
        cx.simulate_path_prompt_response(|_| Some(vec![broken]));
        cx.wait_for(window, timeout, |_, cx| !editor.read(cx).busy)
            .await;
        cx.update(|cx| {
            let state = editor.read(cx);
            assert!(state.has_changes(cx));
            assert_eq!(state.graph, saved);
            assert_eq!(
                state.project.as_ref().unwrap().path(),
                path.canonicalize().unwrap()
            );
            assert!(state.error.as_ref().unwrap().contains("開けません"));
        });

        file_menu(cx, "JSON 取込…");
        assert!(cx.has_pending_prompt());
        cx.simulate_prompt_answer("キャンセル");
        cx.wait_for(window, timeout, |_, cx| !editor.read(cx).busy)
            .await;
        cx.update(|cx| assert!(editor.read(cx).has_changes(cx)));

        file_menu(cx, "JSON 取込…");
        cx.simulate_prompt_answer("破棄");
        cx.run_until_parked();
        assert!(cx.did_prompt_for_paths());
        cx.simulate_path_prompt_response(|_| Some(vec![export.clone()]));
        for _ in 0..10 {
            cx.run_until_parked();
            if cx.did_prompt_for_new_path() {
                break;
            }
        }
        assert!(cx.did_prompt_for_new_path());
        cx.simulate_new_path_selection(|_| Some(imported.clone()));
        cx.wait_for(window, timeout, |_, cx| !editor.read(cx).busy)
            .await;
        cx.update(|cx| {
            let state = editor.read(cx);
            assert!(!state.has_changes(cx));
            assert_eq!(
                state.project.as_ref().unwrap().path(),
                imported.canonicalize().unwrap()
            );
            assert_eq!(state.graph, saved);
        });

        file_menu(cx, "開く…");
        assert!(cx.did_prompt_for_paths());
        cx.simulate_path_prompt_response(|_| Some(vec![path.clone()]));
        cx.wait_for(window, timeout, |_, cx| !editor.read(cx).busy)
            .await;
        cx.update(|cx| {
            let state = editor.read(cx);
            assert_eq!(
                state.project.as_ref().unwrap().path(),
                path.canonicalize().unwrap()
            );
            assert_eq!(state.graph, saved);
        });

        let legacy = directory.path().join("legacy.sqlite");
        legacy_fixture(&legacy, &saved).unwrap();
        let legacy_before = fs::read(&legacy).unwrap();
        file_menu(cx, "開く…");
        cx.simulate_path_prompt_response(|_| Some(vec![legacy.clone()]));
        cx.wait_for(window, timeout, |_, cx| !editor.read(cx).busy)
            .await;
        click(cx, "zoom-in");
        let migrated_view = cx.update(|cx| editor.read(cx).viewport.view());
        cx.update(|cx| {
            window
                .update(cx, |_, window, cx| {
                    window.click("add-node", cx);
                    window.input("移行時の変更", cx);
                })
                .unwrap()
        });

        file_menu(cx, "別名で保存…");
        cx.simulate_new_path_selection(|_| Some(path.clone()));
        cx.wait_for(window, timeout, |_, cx| !editor.read(cx).busy)
            .await;
        cx.update(|cx| {
            let state = editor.read(cx);
            assert!(state.has_changes(cx));
            assert_eq!(
                state.project.as_ref().unwrap().path(),
                legacy.canonicalize().unwrap()
            );
            let failure = state.save_failure.as_ref().unwrap();
            assert!(failure.detail.contains("同名ファイル"));
            assert_eq!(failure.recovery().0, "保存先を選び直す");
        });

        let migrated = directory.path().join("migrated.lbproj");
        file_menu(cx, "別名で保存…");
        cx.simulate_new_path_selection(|_| Some(migrated.with_extension("")));
        cx.wait_for(window, timeout, |_, cx| !editor.read(cx).busy)
            .await;
        cx.update(|cx| {
            let state = editor.read(cx);
            assert!(!state.has_changes(cx));
            let project = state.project.as_ref().unwrap();
            assert_eq!(project.path(), migrated.canonicalize().unwrap());
            assert_eq!(project.saved_graph().unwrap(), state.graph);
            assert_eq!(project.reload().unwrap().1, migrated_view);
            assert!(!state.can_save(cx));
            assert_eq!(state.graph.nodes().len(), 2);
            assert!(
                state
                    .graph
                    .nodes()
                    .values()
                    .any(|node| node.name == "移行時の変更")
            );
        });
        assert_eq!(fs::read(&legacy).unwrap(), legacy_before);

        file_menu(cx, "開く…");
        cx.simulate_path_prompt_response(|_| Some(vec![legacy.clone()]));
        cx.wait_for(window, timeout, |_, cx| !editor.read(cx).busy)
            .await;
        cx.update(|cx| {
            let editor = editor.read(cx);
            assert!(!editor.has_changes(cx));
            assert!(editor.can_save(cx));
        });

        close_project(cx, window);
        cx.wait_for(window, timeout, |_, cx| !editor.read(cx).busy)
            .await;
        assert!(!cx.has_pending_prompt());
        cx.update(|cx| assert!(editor.read(cx).project.is_none()));
        assert_eq!(fs::read(&legacy).unwrap(), legacy_before);
        assert!(ProjectFile::open(&legacy).is_ok());

        click(cx, "welcome-open");
        cx.simulate_path_prompt_response(|_| Some(vec![legacy.clone()]));
        cx.wait_for(window, timeout, |_, cx| !editor.read(cx).busy)
            .await;
        click(cx, "保存");
        cx.wait_for(window, timeout, |_, cx| !editor.read(cx).busy)
            .await;
        cx.update(|cx| assert!(!editor.read(cx).can_save(cx)));
        assert_eq!(
            crate::adapters::outbound::storage::read_snapshot(&legacy).unwrap(),
            (2, saved, CanvasView::default())
        );
    }

    #[gpui_kit::test]
    async fn closes_project_after_confirmation_and_releases_edit_lock(cx: &mut TestAppContext) {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("orders.lbproj");
        ProjectFile::create(&path, &Graph::default(), CanvasView::default()).unwrap();
        let (window, editor) = open_test_editor(cx);
        let timeout = Duration::from_secs(4);
        let open = |cx: &mut TestAppContext| {
            click(cx, window, "welcome-open");
            cx.simulate_path_prompt_response(|_| Some(vec![path.clone()]));
        };
        let assert_close_disabled = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                window
                    .update(cx, |_, window, cx| {
                        assert!(!window.is_action_available(&CloseProject, cx));
                        window.dispatch_action(Box::new(CloseProject), cx);
                    })
                    .unwrap()
            });
        };

        cx.run_until_parked();
        assert_close_disabled(cx);
        open(cx);
        cx.wait_for(window, timeout, |_, cx| !editor.read(cx).busy)
            .await;
        click(cx, window, "add-node");
        let selection = cx.update(|cx| editor.read(cx).selection());
        assert!(selection.is_some());

        close_project(cx, window);
        assert!(cx.has_pending_prompt());
        assert_close_disabled(cx);
        assert!(ProjectFile::open(&path).is_err());
        cx.simulate_prompt_answer("キャンセル");
        cx.wait_for(window, timeout, |_, cx| !editor.read(cx).busy)
            .await;
        assert!(!cx.has_pending_prompt());
        cx.update(|cx| {
            let editor = editor.read(cx);
            assert!(editor.has_changes(cx));
            assert!(editor.selection() == selection);
        });
        assert!(ProjectFile::open(&path).is_err());

        click(cx, window, "toggle-inspector");
        cx.update(|cx| assert!(!editor.read(cx).inspector_visible));
        close_project(cx, window);
        cx.simulate_prompt_answer("保存");
        cx.wait_for(window, timeout, |_, cx| !editor.read(cx).busy)
            .await;
        cx.update(|cx| {
            let state = editor.read(cx);
            assert!(state.inspector_visible);
            assert!(state.save_failure.is_none());
            assert!(state.selection() == selection);
            assert!(state.has_changes(cx));
            window
                .update(cx, |_, window, _| {
                    assert_eq!(
                        window.within("field-ノード名").find("field-error").label(),
                        Some("名前を入力してください")
                    );
                })
                .unwrap();
        });
        cx.update(|cx| {
            window
                .update(cx, |_, window, cx| {
                    window.within("field-ノード名").input("注文", cx)
                })
                .unwrap()
        });

        close_project(cx, window);
        cx.simulate_prompt_answer("保存");
        cx.wait_for(window, timeout, |_, cx| !editor.read(cx).busy)
            .await;
        assert_eq!(
            VisualTestContext::from_window(window, cx)
                .window_title()
                .as_deref(),
            Some("Light Bringer")
        );
        cx.update(|cx| {
            let editor = editor.read(cx);
            assert!(editor.project.is_none());
            assert!(editor.form.is_none());
            assert!(!editor.has_changes(cx));
            assert!(editor.graph.nodes().is_empty());
            assert!(editor.status.is_none());
            assert!(editor.error.is_none());
            let focus = editor.focus.clone();
            window
                .update(cx, |_, window, cx| {
                    assert!(focus.is_focused(window));
                    assert!(!window.is_action_available(&CloseProject, cx));
                })
                .unwrap();
        });
        let (_, saved, _) = ProjectFile::open(&path).unwrap();
        assert_eq!(saved.nodes().values().next().unwrap().name, "注文");

        open(cx);
        cx.wait_for(window, timeout, |_, cx| !editor.read(cx).busy)
            .await;
        cx.update(|cx| assert_eq!(editor.read(cx).graph, saved));
        cx.update(|cx| {
            window
                .update(cx, |_, window, cx| {
                    window.click("add-node", cx);
                    window.input("未保存のノード", cx);
                })
                .unwrap()
        });
        let saved_bytes = fs::read(&path).unwrap();
        fs::rename(&path, directory.path().join("original.lbproj")).unwrap();
        fs::write(&path, &saved_bytes).unwrap();

        close_project(cx, window);
        cx.simulate_prompt_answer("保存");
        cx.wait_for(window, timeout, |_, cx| !editor.read(cx).busy)
            .await;
        cx.update(|cx| {
            let editor = editor.read(cx);
            assert!(
                editor
                    .save_failure
                    .as_ref()
                    .unwrap()
                    .detail
                    .contains("外部変更")
            );
            assert!(editor.has_changes(cx));
            assert_eq!(editor.graph.nodes().len(), 2);
        });
        assert!(ProjectFile::open(&path).is_err());

        let assert_recovery_notice = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                window
                    .update(cx, |_, window, _| {
                        assert_eq!(
                            window.find("editor-status").label(),
                            Some("保存できませんでした")
                        );
                        assert_eq!(window.find("save-recovery").label(), Some("別名で保存"));
                        assert!(
                            window
                                .find("save-failure-details")
                                .label()
                                .unwrap()
                                .contains("外部変更")
                        );
                    })
                    .unwrap();
            });
        };
        click(cx, window, "save-failure-details-toggle");
        assert_recovery_notice(cx);
        click(cx, window, "save-recovery");
        assert!(cx.did_prompt_for_new_path());
        cx.simulate_new_path_selection(|_| None);
        cx.wait_for(window, timeout, |_, cx| !editor.read(cx).busy)
            .await;
        assert_recovery_notice(cx);
        cx.update(|cx| {
            let editor = editor.read(cx);
            assert!(editor.has_changes(cx));
            assert_eq!(editor.graph.nodes().len(), 2);
        });

        let recovered = directory.path().join("recovered.lbproj");
        click(cx, window, "save-recovery");
        cx.simulate_new_path_selection(|_| Some(recovered.clone()));
        cx.wait_for(window, timeout, |_, cx| !editor.read(cx).busy)
            .await;
        cx.update(|cx| {
            let state = editor.read(cx);
            assert!(state.save_failure.is_none());
            assert!(!state.has_changes(cx));
            assert_eq!(
                state.project.as_ref().unwrap().path(),
                recovered.canonicalize().unwrap()
            );
        });

        click(cx, window, "add-node");
        close_project(cx, window);
        cx.simulate_prompt_answer("破棄");
        cx.wait_for(window, timeout, |_, cx| !editor.read(cx).busy)
            .await;
        cx.update(|cx| assert!(editor.read(cx).project.is_none()));
        assert_eq!(fs::read(&path).unwrap(), saved_bytes);
        assert_eq!(ProjectFile::open(&path).unwrap().1, saved);
        let (_, recovered_graph, _) = ProjectFile::open(&recovered).unwrap();
        assert!(
            recovered_graph
                .nodes()
                .values()
                .any(|node| node.name == "未保存のノード")
        );
    }

    #[gpui_kit::test]
    async fn shows_missing_relation_endpoints_beside_their_controls(cx: &mut TestAppContext) {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("relations.lbproj");
        let (graph, order, _) = crate::project_tests::sample().unwrap();
        ProjectFile::create(&path, &graph, CanvasView::default()).unwrap();
        let (window, editor) = open_test_editor(cx);
        cx.run_until_parked();
        click(cx, window, "welcome-open");
        cx.simulate_path_prompt_response(|_| Some(vec![path]));
        let timeout = Duration::from_secs(4);
        cx.wait_for(window, timeout, |_, cx| !editor.read(cx).busy)
            .await;

        click(cx, window, "add-edge");
        cx.update(|cx| {
            window
                .update(cx, |_, window, cx| window.input("注文の関係", cx))
                .unwrap()
        });
        click(cx, window, "apply");
        cx.update(|cx| {
            window
                .update(cx, |_, window, cx| {
                    let mut source = window.within("field-始点");
                    assert_eq!(
                        source.find("field-error").label(),
                        Some("始点ノードを選んでください")
                    );
                    source.click("input", cx);
                    window.click(order.to_string(), cx);
                })
                .unwrap();
        });
        cx.wait_for(window, timeout, |window, _| {
            window.find("始点").expanded() == Some(false)
        })
        .await;
        cx.update(|cx| {
            window
                .update(cx, |_, window, _| {
                    assert!(
                        window
                            .within("field-始点")
                            .try_find("field-error")
                            .is_none()
                    );
                })
                .unwrap();
        });
        click(cx, window, "apply");
        cx.update(|cx| {
            let state = editor.read(cx);
            assert_eq!(state.graph, graph);
            assert!(state.has_changes(cx));
            window
                .update(cx, |_, window, _| {
                    assert_eq!(
                        window.within("field-終点").find("field-error").label(),
                        Some("終点ノードを選んでください")
                    );
                })
                .unwrap();
        });
    }

    #[gpui_kit::test]
    async fn retries_when_the_save_could_not_be_confirmed(cx: &mut TestAppContext) {
        use std::{
            path::Path,
            sync::{
                Arc,
                atomic::{AtomicBool, Ordering},
            },
        };

        use crate::core::port::project::{ProjectSession, SaveProblem};

        struct FailFirstSave {
            project: ProjectFile,
            fail: AtomicBool,
        }

        impl ProjectSession for FailFirstSave {
            fn path(&self) -> &Path {
                self.project.path()
            }

            fn matches_path(&self, path: &Path) -> bool {
                self.project.matches_path(path)
            }

            fn reload(&self) -> anyhow::Result<(Graph, CanvasView)> {
                self.project.reload()
            }

            fn needs_upgrade(&self) -> bool {
                self.project.needs_upgrade()
            }

            fn saved_graph(&self) -> anyhow::Result<Graph> {
                self.project.saved_graph()
            }

            fn save(&self, graph: &Graph, view: CanvasView) -> anyhow::Result<()> {
                if self.fail.swap(false, Ordering::Relaxed) {
                    return Err(SaveProblem::Unconfirmed.into());
                }
                self.project.save(graph, view)
            }
        }

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("retry.lbproj");
        let project = ProjectFile::create(&path, &Graph::default(), CanvasView::default()).unwrap();
        let (window, editor) = open_test_editor(cx);
        cx.update(|cx| {
            window
                .update(cx, |_, window, cx| {
                    editor.update(cx, |editor, cx| {
                        editor.set_project(
                            Arc::new(FailFirstSave {
                                project,
                                fail: AtomicBool::new(true),
                            }),
                            window,
                        );
                        cx.notify();
                    });
                })
                .unwrap();
        });
        cx.run_until_parked();
        click(cx, window, "zoom-in");
        click(cx, window, "保存");
        let timeout = Duration::from_secs(4);
        cx.wait_for(window, timeout, |_, cx| !editor.read(cx).busy)
            .await;
        let view = cx.update(|cx| {
            let state = editor.read(cx);
            assert!(!state.has_changes(cx));
            window
                .update(cx, |_, window, _| {
                    assert_eq!(
                        window.find("editor-status").label(),
                        Some("保存を確認できません")
                    );
                    assert_eq!(window.find("save-recovery").label(), Some("保存を再試行"));
                })
                .unwrap();
            editor.read(cx).viewport.view()
        });

        click(cx, window, "save-recovery");
        cx.wait_for(window, timeout, |_, cx| !editor.read(cx).busy)
            .await;
        cx.update(|cx| {
            let state = editor.read(cx);
            assert!(state.save_failure.is_none());
            assert_eq!(state.project.as_ref().unwrap().reload().unwrap().1, view);
            window
                .update(cx, |_, window, _| {
                    assert_eq!(window.find("editor-status").label(), Some("保存しました"));
                })
                .unwrap();
        });
    }

    #[gpui_kit::test]
    async fn finder_opens_a_project_and_respects_cancel(cx: &mut TestAppContext) {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("注文 #1.lbproj");
        ProjectFile::create(&path, &Graph::default(), CanvasView::default()).unwrap();
        let (window, editor) = open_test_editor(cx);
        let open = |cx: &mut TestAppContext, path: &std::path::Path| {
            let url = url::Url::from_file_path(path).unwrap().to_string();
            cx.update(|cx| {
                window
                    .update(cx, |_, window, cx| {
                        editor.update(cx, |editor, cx| editor.open_from_finder(&[url], window, cx));
                    })
                    .unwrap();
            });
            cx.run_until_parked();
        };
        open(cx, &path);
        cx.wait_for(window, Duration::from_secs(4), |_, cx| {
            !editor.read(cx).busy
        })
        .await;
        cx.update(|cx| {
            assert_eq!(
                editor.read(cx).project.as_ref().unwrap().path(),
                path.canonicalize().unwrap()
            );
            window
                .update(cx, |_, window, cx| {
                    window.click("add-node", cx);
                    window.input("未保存", cx);
                })
                .unwrap();
        });
        open(cx, &directory.path().join("other.lbproj"));
        assert!(cx.has_pending_prompt());
        cx.simulate_prompt_answer("キャンセル");
        cx.run_until_parked();
        cx.update(|cx| {
            let editor = editor.read(cx);
            assert!(editor.has_changes(cx));
            assert!(!editor.busy);
            assert!(editor.error.is_none());
        });
    }

    #[test]
    fn finder_requires_one_local_project() {
        use super::finder_project;
        for url in [
            "https://example.com/x.lbproj",
            "custom:/x.lbproj",
            "file://host/x.lbproj",
            "file:///tmp/x.sqlite",
        ] {
            assert!(finder_project(&[url.into()]).is_err());
        }
        assert!(finder_project(&["file:///a.lbproj".into(), "file:///b.lbproj".into()]).is_err());
    }
}
