use std::{fmt, path::Path, sync::Arc};

use anyhow::Result;

use crate::core::{canvas_view::CanvasView, graph::Graph};

pub type Session = Arc<dyn ProjectSession>;
pub type OpenedProject = (Session, Graph, CanvasView);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveProblem {
    ExternalChange,
    OriginalUnverified,
    Unconfirmed,
}

impl fmt::Display for SaveProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::ExternalChange => "開いているプロジェクトの外部変更を検出しました",
            Self::OriginalUnverified => "元のプロジェクトファイルを確認できません",
            Self::Unconfirmed => "保存内容の永続化を確認できませんでした",
        })
    }
}

impl std::error::Error for SaveProblem {}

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
