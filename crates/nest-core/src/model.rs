use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("不支持的文件格式: {0}（仅支持 .dxf / .dwg）")]
    UnsupportedFormat(String),
    #[error("解析 CAD 图纸失败: {0}")]
    ParseFailed(String),
    #[error("读写工程文件失败: {0}")]
    Io(#[from] std::io::Error),
    #[error("工程文件 JSON 格式错误: {0}")]
    Json(#[from] serde_json::Error),
}

/// 图纸长度单位（对应 DXF/DWG INSUNITS）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum DrawingUnit {
    #[default]
    Millimeters,
    Centimeters,
    Meters,
    Inches,
    Feet,
}

impl DrawingUnit {
    pub const ALL: [DrawingUnit; 5] = [
        DrawingUnit::Millimeters,
        DrawingUnit::Centimeters,
        DrawingUnit::Meters,
        DrawingUnit::Inches,
        DrawingUnit::Feet,
    ];

    pub fn from_insunits(code: i16) -> Self {
        match code {
            1 => DrawingUnit::Inches,
            2 => DrawingUnit::Feet,
            4 => DrawingUnit::Millimeters,
            5 => DrawingUnit::Centimeters,
            6 => DrawingUnit::Meters,
            _ => DrawingUnit::Millimeters,
        }
    }

    /// 换算为毫米（mm）的乘数
    pub fn to_mm_factor(self) -> f64 {
        match self {
            DrawingUnit::Millimeters => 1.0,
            DrawingUnit::Centimeters => 10.0,
            DrawingUnit::Meters => 1000.0,
            DrawingUnit::Inches => 25.4,
            DrawingUnit::Feet => 304.8,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            DrawingUnit::Millimeters => "mm",
            DrawingUnit::Centimeters => "cm",
            DrawingUnit::Meters => "m",
            DrawingUnit::Inches => "in",
            DrawingUnit::Feet => "ft",
        }
    }
}

/// 图纸图层元数据
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LayerEntry {
    pub name: String,
    pub entity_count: usize,
    /// 是否被规则识别为非切割辅助层（标注、文字、中心线、图框等）
    pub is_auxiliary: bool,
    /// 默认是否参与切割计算与质检
    pub default_included: bool,
}

/// 原始切割几何线段（保留图纸原生单位，便于切换单位/图层时零重解析实时重算）
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct RawSegment {
    pub p0: [f64; 2],
    pub p1: [f64; 2],
    pub layer_idx: usize,
    pub entity_id: u32,
    /// 是否为圆/圆弧/椭圆/样条曲线离散生成的弦段（微碎线检测按整条曲线总长判定，避免小圆孔误报）
    pub is_curve_tess: bool,
    /// 所属原始几何实体的总长度（图纸原始单位）
    pub entity_total_len: f64,
}

/// 解析完成的单件图纸原始几何（不绑定任何 UI 状态）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawPartGeometry {
    pub name: String,
    pub source_path: Option<String>,
    pub file_format: String,
    pub detected_unit: DrawingUnit,
    pub layers: Vec<LayerEntry>,
    pub segments: Vec<RawSegment>,
    pub skipped_non_cut_count: usize,
    pub load_ms: f64,
}

impl RawPartGeometry {
    pub fn default_active_layers(&self) -> Vec<bool> {
        let mut flags: Vec<bool> = self.layers.iter().map(|l| l.default_included).collect();
        // 防御性回退：若所有带实体图层恰好都被识别为辅助层，则默认全选以免画布空白
        let any_active_with_entities = self
            .layers
            .iter()
            .zip(flags.iter())
            .any(|(l, &on)| on && l.entity_count > 0);
        if !any_active_with_entities {
            for f in &mut flags {
                *f = true;
            }
        }
        flags
    }
}

/// 自动化工艺质检可调参数
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct InspectConfig {
    /// 微碎线判定阈值（mm），默认 0.2 mm
    pub micro_threshold_mm: f64,
    /// 重线端点/垂直距离容差（mm），默认 0.02 mm
    pub dup_tol_mm: f64,
    /// 重线共线角度容差（度），默认 0.5°
    pub dup_angle_deg: f64,
    /// 开放轮廓端点缝合容差（mm），默认 0.05 mm
    pub gap_tol_mm: f64,
    /// 核价算量时是否自动扣除重复线段重叠长度
    pub dedup_for_pricing: bool,
}

impl Default for InspectConfig {
    fn default() -> Self {
        Self {
            micro_threshold_mm: 0.2,
            dup_tol_mm: 0.02,
            dup_angle_deg: 0.5,
            gap_tol_mm: 0.05,
            dedup_for_pricing: true,
        }
    }
}

/// 微碎线缺陷
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MicroDefect {
    pub p0: [f64; 2],
    pub p1: [f64; 2],
    pub center: [f64; 2],
    pub length_mm: f64,
    pub layer_name: String,
}

/// 重复/部分共线重叠线段缺陷
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateDefect {
    pub p0: [f64; 2],
    pub p1: [f64; 2],
    pub center: [f64; 2],
    pub overlap_length_mm: f64,
    pub layer_name: String,
}

/// 开放轮廓断点（端点连接度 = 1）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenEndpointDefect {
    pub pos: [f64; 2],
    pub layer_name: String,
}

/// 封闭切割轮廓环
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContourLoop {
    /// 按顺序排列的封闭多边形顶点（首尾不重复，隐含最后点连回第 0 点）
    pub points: Vec<[f64; 2]>,
    pub length_mm: f64,
    pub area_mm2: f64,
    pub bbox_min: [f64; 2],
    pub bbox_max: [f64; 2],
    /// 嵌套层级：0/2/4 为外轮廓，1/3/5 为内孔
    pub nesting_depth: usize,
    pub is_outer: bool,
}

/// 开放切割链
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenChain {
    pub points: Vec<[f64; 2]>,
    pub length_mm: f64,
}

/// 预留给二期 2D 异形套料引擎（如 jagua-rs）的标准带孔零件轮廓表达
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PartContour {
    pub outer: Vec<[f64; 2]>,
    pub holes: Vec<Vec<[f64; 2]>>,
    pub bbox_min: [f64; 2],
    pub bbox_max: [f64; 2],
    pub net_area_mm2: f64,
}

/// 用于 2D 画布聚焦定位的统一缺陷引用
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DefectKind {
    OpenEndpoint,
    Duplicate,
    MicroSegment,
}

#[derive(Debug, Clone)]
pub struct DefectFocusItem {
    pub kind: DefectKind,
    pub pos: [f64; 2],
    pub summary: String,
}

/// 单件工艺质检与算量完整分析结果（全部坐标与尺寸均已换算为 mm）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PartAnalysis {
    pub active_segment_count: usize,
    pub bbox_min: [f64; 2],
    pub bbox_max: [f64; 2],
    pub bbox_w_mm: f64,
    pub bbox_h_mm: f64,
    pub gross_area_mm2: f64,
    pub net_area_mm2: f64,
    /// 原始未去重总切割路径长（mm）
    pub raw_cut_length_mm: f64,
    /// 重复线段冗余重叠总长（mm）
    pub duplicate_overlap_length_mm: f64,
    /// 核价采用的有效切割路径总长（mm）
    pub effective_cut_length_mm: f64,
    /// 穿孔数（封闭轮廓数 + 开放切割链数）
    pub pierce_count: usize,
    pub outer_loop_count: usize,
    pub inner_hole_count: usize,
    pub closed_loops: Vec<ContourLoop>,
    pub open_chains: Vec<OpenChain>,
    pub micro_defects: Vec<MicroDefect>,
    pub duplicate_defects: Vec<DuplicateDefect>,
    pub open_endpoints: Vec<OpenEndpointDefect>,
    pub part_contours: Vec<PartContour>,
}

impl PartAnalysis {
    pub fn issue_count(&self) -> usize {
        self.open_endpoints.len() + self.duplicate_defects.len() + self.micro_defects.len()
    }

    pub fn has_issues(&self) -> bool {
        self.issue_count() > 0
    }

    pub fn has_critical_open_gap(&self) -> bool {
        !self.open_endpoints.is_empty()
    }

    /// 列出全部可点击跳转定位的缺陷清单（按严重度：开放断点 -> 重线 -> 微碎线）
    pub fn defect_focus_items(&self) -> Vec<DefectFocusItem> {
        let mut items = Vec::with_capacity(self.issue_count());
        for (i, ep) in self.open_endpoints.iter().enumerate() {
            items.push(DefectFocusItem {
                kind: DefectKind::OpenEndpoint,
                pos: ep.pos,
                summary: format!("断点 #{} ({:.2}, {:.2})", i + 1, ep.pos[0], ep.pos[1]),
            });
        }
        for (i, dup) in self.duplicate_defects.iter().enumerate() {
            items.push(DefectFocusItem {
                kind: DefectKind::Duplicate,
                pos: dup.center,
                summary: format!("重线 #{} ({:.2} mm)", i + 1, dup.overlap_length_mm),
            });
        }
        for (i, m) in self.micro_defects.iter().enumerate() {
            items.push(DefectFocusItem {
                kind: DefectKind::MicroSegment,
                pos: m.center,
                summary: format!("微碎线 #{} ({:.3} mm)", i + 1, m.length_mm),
            });
        }
        items
    }
}
