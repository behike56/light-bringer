use anyhow::{Result, ensure};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CanvasView {
    pub pan_x: f64,
    pub pan_y: f64,
    pub zoom: f64,
}

impl Default for CanvasView {
    fn default() -> Self {
        Self {
            pan_x: 0.0,
            pan_y: 0.0,
            zoom: 1.0,
        }
    }
}

impl CanvasView {
    pub const MIN_ZOOM: f64 = 0.2;
    pub const MAX_ZOOM: f64 = 3.0;

    pub fn validate(self) -> Result<()> {
        ensure!(
            self.pan_x.is_finite()
                && self.pan_y.is_finite()
                && (Self::MIN_ZOOM..=Self::MAX_ZOOM).contains(&self.zoom),
            "ダイアグラムの表示位置またはズーム倍率が無効です"
        );
        Ok(())
    }
}
