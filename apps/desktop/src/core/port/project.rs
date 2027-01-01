use std::{path::Path, sync::Arc};

use anyhow::Result;

use crate::core::{canvas_view::CanvasView, graph::Graph};

pub type Session = Arc<dyn ProjectSession>;
pub type OpenedProject = (Session, Graph, CanvasView);

pub trait ProjectSession: Send + Sync {
    fn path(&self) -> &Path;
    fn matches_path(&self, path: &Path) -> bool;
    fn reload(&self) -> Result<(Graph, CanvasView)>;
    fn needs_upgrade(&self) -> bool;
    fn saved_graph(&self) -> Result<Graph>;
    fn save(&self, graph: &Graph, view: CanvasView) -> Result<()>;
}

pub trait ProjectStore: Send + Sync {
    fn create(&self, path: &Path, graph: &Graph, view: CanvasView) -> Result<Session>;
    fn open(&self, path: &Path) -> Result<OpenedProject>;
}

pub trait SnapshotFiles: Send + Sync {
    fn read_json(&self, path: &Path) -> Result<Graph>;
    fn write_json(&self, path: &Path, graph: &Graph) -> Result<()>;
    fn read_source(&self, path: &Path) -> Result<(u32, Graph)>;
}

pub fn has_extension(path: &Path, extension: &str) -> bool {
    path.extension()
        .is_some_and(|value| value.eq_ignore_ascii_case(extension))
}
