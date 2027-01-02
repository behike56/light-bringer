use std::path::Path;

use anyhow::{Result, bail};

use crate::core::{
    graph::Graph,
    port::project::{SnapshotFiles, has_extension},
};

use super::{exchange, project, storage};

pub struct LocalSnapshots;

impl SnapshotFiles for LocalSnapshots {
    fn read_json(&self, path: &Path) -> Result<Graph> {
        exchange::read(path)
    }

    fn write_json(&self, path: &Path, graph: &Graph) -> Result<()> {
        exchange::write(path, graph)
    }

    fn read_source(&self, path: &Path) -> Result<(u32, Graph)> {
        if has_extension(path, "json") {
            exchange::read_snapshot(path)
        } else if has_extension(path, "sqlite") {
            storage::read_snapshot(path).map(|(version, graph, _)| (version, graph))
        } else if has_extension(path, "lbproj") {
            project::read_container_snapshot(path)
        } else {
            bail!("入力には .json、.lbproj、.sqlite を指定してください");
        }
    }
}
