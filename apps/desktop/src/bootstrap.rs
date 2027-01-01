use std::{process::ExitCode, sync::Arc};

use crate::{
    adapters::{
        inbound::{cli, ui},
        outbound::{neo4j::Neo4j, project::LocalProjects, snapshots::LocalSnapshots},
    },
    application::ProjectFiles,
};

pub fn run() -> ExitCode {
    if std::env::args_os().nth(1).as_deref() == Some("neo4j".as_ref()) {
        return cli::run_cli(&LocalSnapshots, Neo4j::connect);
    }
    ui::run(project_files());
    ExitCode::SUCCESS
}

pub fn project_files() -> Arc<ProjectFiles> {
    Arc::new(ProjectFiles::new(LocalProjects, LocalSnapshots))
}
