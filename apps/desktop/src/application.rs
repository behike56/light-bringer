use std::path::Path;

use anyhow::{Context, Result};

use crate::core::{
    canvas_view::CanvasView,
    graph::Graph,
    port::project::{OpenedProject, ProjectSession, ProjectStore, Session, SnapshotFiles},
};

pub struct ProjectFiles {
    store: Box<dyn ProjectStore>,
    snapshots: Box<dyn SnapshotFiles>,
}

impl ProjectFiles {
    pub fn new(
        store: impl ProjectStore + 'static,
        snapshots: impl SnapshotFiles + 'static,
    ) -> Self {
        Self {
            store: Box::new(store),
            snapshots: Box::new(snapshots),
        }
    }

    pub fn create(&self, path: &Path, graph: Graph, view: CanvasView) -> Result<OpenedProject> {
        let project = self.store.create(path, &graph, view)?;
        Ok((project, graph, view))
    }

    pub fn open(&self, path: &Path, current: Option<Session>) -> Result<OpenedProject> {
        if let Some(project) = current
            && project.matches_path(path)
        {
            let (graph, view) = project.reload().context("プロジェクトを読み直せません")?;
            return Ok((project, graph, view));
        }
        self.store
            .open(path)
            .with_context(|| format!("{} を開けません", path.display()))
    }

    pub fn import(&self, path: &Path) -> Result<Graph> {
        self.snapshots
            .read_json(path)
            .context("JSON の取り込みに失敗しました")
    }

    pub fn export_saved(&self, path: &Path, project: &dyn ProjectSession) -> Result<()> {
        let graph = project
            .saved_graph()
            .context("保存済みのグラフを読み込めません")?;
        self.snapshots
            .write_json(path, &graph)
            .context("JSON の書き出しに失敗しました")
    }
}
