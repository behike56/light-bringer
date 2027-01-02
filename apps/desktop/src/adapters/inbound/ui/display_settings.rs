use std::{
    fs::{self, File},
    io::{BufReader, ErrorKind},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum CanvasBackground {
    #[default]
    Dots,
    Grid,
    Plain,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub(super) struct DisplaySettings {
    pub(super) canvas_background: CanvasBackground,
}

impl DisplaySettings {
    pub(super) fn path() -> Option<PathBuf> {
        std::env::home_dir().map(|home| {
            home.join("Library/Application Support/Light Bringer/display-settings.json")
        })
    }

    pub(super) fn load(path: &Path) -> Result<Self> {
        let file = match File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error).context("表示設定ファイルを開けません"),
        };
        serde_json::from_reader(BufReader::new(file)).context("表示設定の内容を読み込めません")
    }

    pub(super) fn save(&self, path: &Path) -> Result<()> {
        let directory = path.parent().context("表示設定の保存先を取得できません")?;
        fs::create_dir_all(directory).context("表示設定の保存先を作成できません")?;
        let mut file =
            NamedTempFile::new_in(directory).context("表示設定ファイルを作成できません")?;
        serde_json::to_writer_pretty(&mut file, self).context("表示設定を書き込めません")?;
        file.as_file()
            .sync_all()
            .context("表示設定を書き込めません")?;
        file.persist(path)
            .context("表示設定ファイルを置き換えられません")?;
        Ok(())
    }
}
