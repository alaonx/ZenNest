use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::cutting_1d::{BarDemand, Cutting1DConfig};
use crate::model::{CoreError, DrawingUnit, InspectConfig, RawPartGeometry};
use crate::pricing::PricingParams;

pub const PROJECT_FORMAT_VERSION: u32 = 1;

/// 工程中保存的单个零件记录
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedPartEntry {
    pub raw: RawPartGeometry,
    pub active_layers: Vec<bool>,
    pub unit_override: Option<DrawingUnit>,
    pub qty: u32,
}

/// `.zennest` 工程文件完整持久化结构（无 BOM UTF-8 JSON）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ZenNestProject {
    pub format_version: u32,
    pub active_mode: String,
    pub inspect_config: InspectConfig,
    pub pricing_params: PricingParams,
    pub parts: Vec<SavedPartEntry>,
    pub cutting_1d_config: Cutting1DConfig,
    pub cutting_1d_demands: Vec<BarDemand>,
}

impl ZenNestProject {
    pub fn save_to_file(&self, path: &Path) -> Result<(), CoreError> {
        let json = serde_json::to_string_pretty(self)?;
        std::fs::write(path, json.as_bytes())?;
        Ok(())
    }

    pub fn load_from_file(path: &Path) -> Result<Self, CoreError> {
        let content = std::fs::read_to_string(path)?;
        let clean = content.strip_prefix('\u{feff}').unwrap_or(&content);
        let project: Self = serde_json::from_str(clean)?;
        Ok(project)
    }
}
