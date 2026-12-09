use std::collections::HashMap;
use std::f64::consts::TAU;
use std::io::Cursor;
use std::path::Path;
use std::time::Instant;

use acadrust::entities::{
    CheckedProxyGraphicRecord, ExtendedEntityData, Insert, LwPolyline, Polyline2D,
    ProxyGraphicCommand, Spline,
};
use acadrust::tables::LineTypeElement;
use acadrust::types::{Handle, Matrix3, Vector3};
use acadrust::{CadDocument, DwgReader, DxfReader, DxfReaderConfiguration, EntityType};

use crate::model::{CoreError, DrawingUnit, LayerEntry, RawPartGeometry, RawSegment};
use crate::proxy::{
    Mat4Stack, decode_proxy_records, sample_arc_3d, sample_circle_3d, solve_arc_3pts,
    solve_circle_3pts,
};

/// 非切割辅助图层关键词（命中后默认取消勾选，用户仍可在界面手动启用）
const AUX_LAYER_KEYWORDS: &[&str] = &[
    "DEFPOINTS",
    "DIM",
    "TEXT",
    "CENTER",
    "AXIS",
    "FRAME",
    "TITLE",
    "ANNO",
    "HATCH",
    "BORDER",
    "NOTE",
    "HIDDEN",
    "DASH",
    "PHANTOM",
    "SYM",
    "WELD",
    "BEND",
    "SECTION",
    "CONSTRUCTION",
    "LAYOUT",
    "VIEWPORT",
    "标注",
    "尺寸",
    "文字",
    "中心",
    "轴线",
    "辅助",
    "图框",
    "标题",
    "说明",
    "虚线",
    "剖面",
    "符号",
    "双点",
    "点划",
    "消隐",
    "排图",
    "折弯",
    "焊缝",
];

/// 判断图层名称是否为常见非切割辅助层
pub fn is_auxiliary_layer_name(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    AUX_LAYER_KEYWORDS
        .iter()
        .any(|kw| upper.contains(kw) || name.contains(kw))
}

/// 基于 DWG/DXF 线型几何定义（`elements` 实段+留白）及名称判断是否为非实线（虚线/中心线/点划线/自定义焊缝线）
pub fn is_non_solid_linetype(name: &str, elements: &[LineTypeElement]) -> bool {
    let upper = name.trim().to_ascii_uppercase();
    if upper.is_empty()
        || upper == "BYLAYER"
        || upper == "BYBLOCK"
        || upper == "CONTINUOUS"
        || upper == "SOLID"
    {
        return false;
    }
    if !elements.is_empty() {
        let has_gap = elements.iter().any(|e| e.length < -1e-6);
        let has_dot = elements.iter().any(|e| e.length.abs() <= 1e-6);
        if has_gap || has_dot {
            return true;
        }
    }
    upper.contains("HIDDEN")
        || upper.contains("DASH")
        || upper.contains("CENTER")
        || upper.contains("PHANTOM")
        || upper.contains("DOT")
        || upper.contains("DIVIDE")
        || upper.contains("ISO02")
        || upper.contains("ISO03")
        || upper.contains("ISO04")
        || upper.contains("WELD")
        || upper.contains("BEND")
}

/// 从磁盘加载 `.dxf` 或 `.dwg` 文件并提取激光切割几何
pub fn load_part_from_file(path: &Path) -> Result<RawPartGeometry, CoreError> {
    let start = Instant::now();
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    let (doc, fmt) = match ext.as_str() {
        "dxf" => {
            let cfg = DxfReaderConfiguration {
                failsafe: true,
                ..Default::default()
            };
            let outcome = DxfReader::from_file(path)
                .and_then(|r| r.with_configuration(cfg).read_with_stats())
                .map_err(|e| CoreError::ParseFailed(e.to_string()))?;
            (outcome.document, "DXF")
        }
        "dwg" => {
            let outcome = DwgReader::from_file(path)
                .and_then(|mut r| r.read_with_stats())
                .map_err(|e| CoreError::ParseFailed(e.to_string()))?;
            (outcome.document, "DWG")
        }
        other => return Err(CoreError::UnsupportedFormat(other.to_string())),
    };

    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("Untitled")
        .to_string();
    let source_path = Some(path.to_string_lossy().into_owned());
    Ok(extract_document(
        &doc,
        name,
        source_path,
        fmt.to_string(),
        start.elapsed().as_secs_f64() * 1000.0,
    ))
}

/// 从内存 DXF 字符串提取激光切割几何（供单元测试与内置演示零件使用）
pub fn load_part_from_dxf_str(name: &str, dxf_content: &str) -> Result<RawPartGeometry, CoreError> {
    let start = Instant::now();
    let cfg = DxfReaderConfiguration {
        failsafe: true,
        ..Default::default()
    };
    let cursor = Cursor::new(dxf_content.as_bytes().to_vec());
    let outcome = DxfReader::from_reader(cursor)
        .and_then(|r| r.with_configuration(cfg).read_with_stats())
        .map_err(|e| CoreError::ParseFailed(e.to_string()))?;

    Ok(extract_document(
        &outcome.document,
        name.to_string(),
        None,
        "DXF".to_string(),
        start.elapsed().as_secs_f64() * 1000.0,
    ))
}

/// 2D 仿射矩阵：x' = a*x + b*y + tx, y' = c*x + d*y + ty
#[derive(Debug, Clone, Copy)]
struct Mat2D {
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    tx: f64,
    ty: f64,
}

impl Mat2D {
    const IDENTITY: Self = Self {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        tx: 0.0,
        ty: 0.0,
    };

    fn from_insert(tx: f64, ty: f64, sx: f64, sy: f64, rot: f64, bx: f64, by: f64) -> Self {
        let cos = rot.cos();
        let sin = rot.sin();
        let a = cos * sx;
        let b = -sin * sy;
        let c = sin * sx;
        let d = cos * sy;
        Self {
            a,
            b,
            c,
            d,
            tx: tx - (a * bx + b * by),
            ty: ty - (c * bx + d * by),
        }
    }

    fn mul(&self, rhs: &Self) -> Self {
        Self {
            a: self.a * rhs.a + self.b * rhs.c,
            b: self.a * rhs.b + self.b * rhs.d,
            c: self.c * rhs.a + self.d * rhs.c,
            d: self.c * rhs.b + self.d * rhs.d,
            tx: self.a * rhs.tx + self.b * rhs.ty + self.tx,
            ty: self.c * rhs.tx + self.d * rhs.ty + self.ty,
        }
    }

    #[inline]
    fn apply(&self, p: [f64; 2]) -> [f64; 2] {
        [
            self.a * p[0] + self.b * p[1] + self.tx,
            self.c * p[0] + self.d * p[1] + self.ty,
        ]
    }

    #[inline]
    fn scale_approx(&self) -> f64 {
        let sx = self.a.hypot(self.c);
        let sy = self.b.hypot(self.d);
        0.5 * (sx + sy)
    }
}

struct Extractor<'a> {
    doc: &'a CadDocument,
    layers: Vec<LayerEntry>,
    layer_map: HashMap<String, usize>,
    /// `doc.layers` 序号 -> `self.layers` 索引（用于 Proxy Graphics `LayerIndex` 精准归属图层）
    doc_layer_idx_map: Vec<usize>,
    /// 线型名（小写）-> 是否非实线（基于 DWG `LineType.elements` 几何定义与名称综合判定）
    linetype_non_solid: HashMap<String, bool>,
    /// Proxy Graphics `LineTypeIndex` -> 是否非实线（按 AutoCAD/ODA 规范排除表头 `ByBlock`/`ByLayer`）
    proxy_linetype_non_solid: Vec<bool>,
    /// 每个图层默认线型是否为非实线
    layer_non_solid: Vec<bool>,
    segments: Vec<RawSegment>,
    next_entity_id: u32,
    skipped_non_cut: usize,
}

impl<'a> Extractor<'a> {
    fn new(doc: &'a CadDocument) -> Self {
        let mut linetype_non_solid = HashMap::new();
        let mut proxy_linetype_non_solid = Vec::new();
        for lt in doc.line_types.iter() {
            let non_solid = is_non_solid_linetype(&lt.name, &lt.elements);
            linetype_non_solid.insert(lt.name.to_ascii_lowercase(), non_solid);
            if !lt.name.eq_ignore_ascii_case("ByBlock") && !lt.name.eq_ignore_ascii_case("ByLayer") {
                proxy_linetype_non_solid.push(non_solid);
            }
        }

        let mut layers = Vec::new();
        let mut layer_map = HashMap::new();
        let mut doc_layer_idx_map = Vec::new();
        let mut layer_non_solid = Vec::new();

        for layer in doc.layers.iter() {
            let key = layer.name.to_ascii_lowercase();
            if let Some(&existing) = layer_map.get(&key) {
                doc_layer_idx_map.push(existing);
                continue;
            }
            let lt_non_solid = linetype_non_solid
                .get(&layer.line_type.to_ascii_lowercase())
                .copied()
                .unwrap_or_else(|| is_non_solid_linetype(&layer.line_type, &[]));
            let is_aux = is_auxiliary_layer_name(&layer.name) || lt_non_solid;
            let visible = !layer.flags.off && !layer.flags.frozen;
            let idx = layers.len();
            layer_map.insert(key, idx);
            doc_layer_idx_map.push(idx);
            layer_non_solid.push(lt_non_solid);
            layers.push(LayerEntry {
                name: layer.name.clone(),
                entity_count: 0,
                is_auxiliary: is_aux,
                default_included: visible && !is_aux,
            });
        }

        if !layer_map.contains_key("0") {
            let idx = layers.len();
            layer_map.insert("0".to_string(), idx);
            layer_non_solid.push(false);
            layers.push(LayerEntry {
                name: "0".to_string(),
                entity_count: 0,
                is_auxiliary: false,
                default_included: true,
            });
        }

        Self {
            doc,
            layers,
            layer_map,
            doc_layer_idx_map,
            linetype_non_solid,
            proxy_linetype_non_solid,
            layer_non_solid,
            segments: Vec::new(),
            next_entity_id: 1,
            skipped_non_cut: 0,
        }
    }

    fn is_linetype_name_non_solid(&self, name: &str) -> bool {
        let lower = name.trim().to_ascii_lowercase();
        if lower.is_empty() || lower == "bylayer" || lower == "byblock" || lower == "continuous" {
            return false;
        }
        self.linetype_non_solid
            .get(&lower)
            .copied()
            .unwrap_or_else(|| is_non_solid_linetype(name, &[]))
    }

    fn alloc_entity_id(&mut self) -> u32 {
        let id = self.next_entity_id;
        self.next_entity_id = self.next_entity_id.wrapping_add(1);
        id
    }

    fn resolve_layer(&mut self, name: &str, parent_layer: usize, depth: u8) -> usize {
        if (name.is_empty() || name == "0") && depth > 0 {
            return parent_layer;
        }
        let clean = if name.is_empty() { "0" } else { name };
        let key = clean.to_ascii_lowercase();
        if let Some(&idx) = self.layer_map.get(&key) {
            return idx;
        }
        let is_aux = is_auxiliary_layer_name(clean);
        let idx = self.layers.len();
        self.layer_map.insert(key, idx);
        self.layer_non_solid.push(false);
        self.layers.push(LayerEntry {
            name: clean.to_string(),
            entity_count: 0,
            is_auxiliary: is_aux,
            default_included: !is_aux,
        });
        idx
    }

    fn push_seg(
        &mut self,
        p0: [f64; 2],
        p1: [f64; 2],
        layer_idx: usize,
        entity_id: u32,
        is_curve_tess: bool,
        entity_total_len: f64,
    ) {
        if !p0[0].is_finite() || !p0[1].is_finite() || !p1[0].is_finite() || !p1[1].is_finite() {
            return;
        }
        self.segments.push(RawSegment {
            p0,
            p1,
            layer_idx,
            entity_id,
            is_curve_tess,
            entity_total_len,
        });
    }

    fn visit_block(&mut self, block_name: &str, mat: &Mat2D, parent_layer: usize, depth: u8) {
        if depth > 32 {
            return;
        }
        let handles: Vec<Handle> = match self.doc.block_records.get(block_name) {
            Some(br) => br.entity_handles.clone(),
            None => return,
        };
        for h in handles {
            if let Some(ent) = self.doc.get_entity(h) {
                self.visit_entity(ent, mat, parent_layer, depth);
            }
        }
    }

    fn visit_entity(&mut self, ent: &EntityType, mat: &Mat2D, parent_layer: usize, depth: u8) {
        let common = ent.as_entity().common();
        if common.invisible {
            return;
        }
        let layer_idx = self.resolve_layer(&common.layer, parent_layer, depth);

        // 若实体自身显式覆写了非实线线型（如虚线/中心线/焊缝线，非 ByLayer），归入非切割跳过，防止污染切割路径
        if !matches!(ent, EntityType::Insert(_)) && self.is_linetype_name_non_solid(&common.linetype) {
            self.skipped_non_cut += 1;
            return;
        }

        match ent {
            EntityType::Line(line) => {
                let p0 = mat.apply([line.start.x, line.start.y]);
                let p1 = mat.apply([line.end.x, line.end.y]);
                let len = dist2(p0, p1);
                let eid = self.alloc_entity_id();
                self.push_seg(p0, p1, layer_idx, eid, false, len);
                self.layers[layer_idx].entity_count += 1;
            }

            EntityType::Circle(circle) => {
                let r = circle.radius.abs();
                if r <= 1e-10 {
                    return;
                }
                let ocs = ocs_matrix(circle.normal);
                let r_scaled = r * mat.scale_approx();
                let segs_n = adaptive_circle_segments(r_scaled);
                let eid = self.alloc_entity_id();

                let eval = |ang: f64| {
                    let pt = ocs_to_wcs(
                        &ocs,
                        circle.center.x + r * ang.cos(),
                        circle.center.y + r * ang.sin(),
                        circle.center.z,
                    );
                    mat.apply([pt.x, pt.y])
                };

                let first = eval(0.0);
                let mut pts = Vec::with_capacity(segs_n + 1);
                pts.push(first);
                for k in 1..segs_n {
                    let ang = TAU * (k as f64) / (segs_n as f64);
                    pts.push(eval(ang));
                }
                // 末点精确闭合回起点，杜绝浮点缝隙
                pts.push(first);

                let total_len: f64 = pts.windows(2).map(|w| dist2(w[0], w[1])).sum();
                for w in pts.windows(2) {
                    self.push_seg(w[0], w[1], layer_idx, eid, true, total_len);
                }
                self.layers[layer_idx].entity_count += 1;
            }

            EntityType::Arc(arc) => {
                let r = arc.radius.abs();
                let sweep = arc.sweep_angle();
                if r <= 1e-10 || sweep <= 1e-10 {
                    return;
                }
                let ocs = ocs_matrix(arc.normal);
                let r_scaled = r * mat.scale_approx();
                let segs_n = ((adaptive_circle_segments(r_scaled) as f64 * (sweep / TAU)).ceil()
                    as usize)
                    .clamp(8, 128);
                let eid = self.alloc_entity_id();

                let eval = |ang: f64| {
                    let pt = ocs_to_wcs(
                        &ocs,
                        arc.center.x + r * ang.cos(),
                        arc.center.y + r * ang.sin(),
                        arc.center.z,
                    );
                    mat.apply([pt.x, pt.y])
                };

                let mut pts = Vec::with_capacity(segs_n + 1);
                for k in 0..=segs_n {
                    let ang = arc.start_angle + sweep * (k as f64) / (segs_n as f64);
                    pts.push(eval(ang));
                }
                let total_len: f64 = pts.windows(2).map(|w| dist2(w[0], w[1])).sum();
                for w in pts.windows(2) {
                    self.push_seg(w[0], w[1], layer_idx, eid, true, total_len);
                }
                self.layers[layer_idx].entity_count += 1;
            }

            EntityType::Ellipse(ell) => {
                let maj = ell.major_axis;
                let a_len = maj.length();
                if a_len <= 1e-10 {
                    return;
                }
                let normal = if ell.normal.length() > 1e-10 {
                    ell.normal.normalize()
                } else {
                    Vector3::UNIT_Z
                };
                let minor_dir = normal.cross(&maj);
                let minor = if minor_dir.length() > 1e-10 {
                    minor_dir.normalize() * (a_len * ell.minor_axis_ratio)
                } else {
                    Vector3::new(-maj.y, maj.x, 0.0) * ell.minor_axis_ratio
                };

                let is_full = ell.is_full();
                let mut sweep = ell.end_parameter - ell.start_parameter;
                if is_full || sweep <= 1e-10 {
                    sweep = TAU;
                }
                let segs_n = ((96.0 * (sweep / TAU)).ceil() as usize).clamp(16, 128);
                let eid = self.alloc_entity_id();

                let eval = |t: f64| {
                    let x = ell.center.x + maj.x * t.cos() + minor.x * t.sin();
                    let y = ell.center.y + maj.y * t.cos() + minor.y * t.sin();
                    mat.apply([x, y])
                };

                let mut pts = Vec::with_capacity(segs_n + 1);
                let first = eval(ell.start_parameter);
                pts.push(first);
                for k in 1..segs_n {
                    let t = ell.start_parameter + sweep * (k as f64) / (segs_n as f64);
                    pts.push(eval(t));
                }
                pts.push(if is_full {
                    first
                } else {
                    eval(ell.start_parameter + sweep)
                });

                let total_len: f64 = pts.windows(2).map(|w| dist2(w[0], w[1])).sum();
                for w in pts.windows(2) {
                    self.push_seg(w[0], w[1], layer_idx, eid, true, total_len);
                }
                self.layers[layer_idx].entity_count += 1;
            }

            EntityType::LwPolyline(pl) => {
                self.extract_lwpolyline(pl, mat, layer_idx);
            }

            EntityType::Polyline2D(pl) => {
                self.extract_polyline2d(pl, mat, layer_idx);
            }

            EntityType::Polyline(pl) => {
                let pts: Vec<[f64; 2]> = pl
                    .vertices
                    .iter()
                    .map(|v| mat.apply([v.location.x, v.location.y]))
                    .collect();
                self.emit_linear_polyline(&pts, pl.flags.is_closed(), layer_idx, false);
            }

            EntityType::Polyline3D(pl) => {
                let pts: Vec<[f64; 2]> = pl
                    .vertices
                    .iter()
                    .map(|v| mat.apply([v.position.x, v.position.y]))
                    .collect();
                self.emit_linear_polyline(&pts, pl.flags.closed, layer_idx, false);
            }

            EntityType::Spline(sp) => {
                let pts = sample_spline_2d(sp, mat);
                self.emit_linear_polyline(&pts, sp.flags.closed, layer_idx, true);
            }

            EntityType::Insert(ins) => {
                self.extract_insert(ins, mat, layer_idx, depth);
            }

            // 文字、标注、填充、点、引线、视口等非切割实体直接跳过并计数
            EntityType::Text(_)
            | EntityType::MText(_)
            | EntityType::Dimension(_)
            | EntityType::Hatch(_)
            | EntityType::Solid(_)
            | EntityType::Point(_)
            | EntityType::Leader(_)
            | EntityType::MultiLeader(_)
            | EntityType::AttributeEntity(_)
            | EntityType::Viewport(_) => {
                self.skipped_non_cut += 1;
            }

            // 第三方 CAD 插件代理实体：按激光切割语义仅提取非填充实线轮廓几何（归属其原图层）
            EntityType::Unknown(u) => {
                if let Some(ref gd) = u.common.graphic_data {
                    if !self.extract_proxy_graphics(gd, mat, layer_idx) {
                        self.skipped_non_cut += 1;
                    }
                } else {
                    self.skipped_non_cut += 1;
                }
            }

            EntityType::Extended(ext) => {
                let mut handled = false;
                if let ExtendedEntityData::Proxy(ref proxy_data) = ext.data {
                    let bytes = proxy_data.graphics.data();
                    if !bytes.is_empty() {
                        handled = self.extract_proxy_graphics(&bytes, mat, layer_idx);
                    }
                }
                if !handled {
                    if let Some(ref gd) = ext.common.graphic_data {
                        handled = self.extract_proxy_graphics(gd, mat, layer_idx);
                    }
                }
                if !handled {
                    self.skipped_non_cut += 1;
                }
            }

            _ => {
                if let Some(ref gd) = common.graphic_data {
                    if !self.extract_proxy_graphics(gd, mat, layer_idx) {
                        self.skipped_non_cut += 1;
                    }
                } else {
                    self.skipped_non_cut += 1;
                }
            }
        }
    }

    fn extract_lwpolyline(&mut self, pl: &LwPolyline, mat: &Mat2D, layer_idx: usize) {
        let n = pl.vertices.len();
        if n < 2 {
            return;
        }
        let ocs = ocs_matrix(pl.normal);
        let seg_pairs = if pl.is_closed { n } else { n - 1 };
        let eid = self.alloc_entity_id();

        let mut emitted = false;
        for i in 0..seg_pairs {
            let v0 = &pl.vertices[i];
            let v1 = &pl.vertices[(i + 1) % n];
            let is_arc = v0.bulge.abs() >= 1e-8;
            let sub = sample_bulge_segment(
                [v0.location.x, v0.location.y],
                [v1.location.x, v1.location.y],
                v0.bulge,
            );
            let world_pts: Vec<[f64; 2]> = sub
                .iter()
                .map(|p| {
                    let w = ocs_to_wcs(&ocs, p[0], p[1], pl.elevation);
                    mat.apply([w.x, w.y])
                })
                .collect();
            let sub_len: f64 = world_pts.windows(2).map(|w| dist2(w[0], w[1])).sum();
            for w in world_pts.windows(2) {
                self.push_seg(w[0], w[1], layer_idx, eid, is_arc, sub_len);
                emitted = true;
            }
        }
        if emitted {
            self.layers[layer_idx].entity_count += 1;
        }
    }

    fn extract_polyline2d(&mut self, pl: &Polyline2D, mat: &Mat2D, layer_idx: usize) {
        let n = pl.vertices.len();
        if n < 2 {
            return;
        }
        let ocs = ocs_matrix(pl.normal);
        let seg_pairs = if pl.is_closed() { n } else { n - 1 };
        let eid = self.alloc_entity_id();

        let mut emitted = false;
        for i in 0..seg_pairs {
            let v0 = &pl.vertices[i];
            let v1 = &pl.vertices[(i + 1) % n];
            let is_arc = v0.bulge.abs() >= 1e-8;
            let sub = sample_bulge_segment(
                [v0.location.x, v0.location.y],
                [v1.location.x, v1.location.y],
                v0.bulge,
            );
            let world_pts: Vec<[f64; 2]> = sub
                .iter()
                .map(|p| {
                    let w = ocs_to_wcs(&ocs, p[0], p[1], pl.elevation);
                    mat.apply([w.x, w.y])
                })
                .collect();
            let sub_len: f64 = world_pts.windows(2).map(|w| dist2(w[0], w[1])).sum();
            for w in world_pts.windows(2) {
                self.push_seg(w[0], w[1], layer_idx, eid, is_arc, sub_len);
                emitted = true;
            }
        }
        if emitted {
            self.layers[layer_idx].entity_count += 1;
        }
    }

    fn emit_linear_polyline(
        &mut self,
        pts: &[[f64; 2]],
        closed: bool,
        layer_idx: usize,
        is_curve_tess: bool,
    ) {
        if pts.len() < 2 {
            return;
        }
        let eid = self.alloc_entity_id();
        let mut total_len: f64 = pts.windows(2).map(|w| dist2(w[0], w[1])).sum();
        let need_close = closed && pts.len() >= 3 && dist2(pts[0], *pts.last().unwrap()) > 1e-9;
        if need_close {
            total_len += dist2(*pts.last().unwrap(), pts[0]);
        }

        for w in pts.windows(2) {
            let seg_len = if is_curve_tess {
                total_len
            } else {
                dist2(w[0], w[1])
            };
            self.push_seg(w[0], w[1], layer_idx, eid, is_curve_tess, seg_len);
        }
        if need_close {
            let last = *pts.last().unwrap();
            let seg_len = if is_curve_tess {
                total_len
            } else {
                dist2(last, pts[0])
            };
            self.push_seg(last, pts[0], layer_idx, eid, is_curve_tess, seg_len);
        }
        self.layers[layer_idx].entity_count += 1;
    }

    fn extract_insert(&mut self, ins: &Insert, mat: &Mat2D, layer_idx: usize, depth: u8) {
        let base_pt = self
            .doc
            .block_records
            .get(&ins.block_name)
            .map(|br| br.base_point)
            .unwrap_or(Vector3::ZERO);

        let cols = ins.column_count.max(1).min(200) as usize;
        let rows = ins.row_count.max(1).min(200) as usize;
        let cos = ins.rotation.cos();
        let sin = ins.rotation.sin();

        for r in 0..rows {
            for c in 0..cols {
                let lx = (c as f64) * ins.column_spacing;
                let ly = (r as f64) * ins.row_spacing;
                let tx = ins.insert_point.x + lx * cos - ly * sin;
                let ty = ins.insert_point.y + lx * sin + ly * cos;
                let local = Mat2D::from_insert(
                    tx,
                    ty,
                    ins.x_scale(),
                    ins.y_scale(),
                    ins.rotation,
                    base_pt.x,
                    base_pt.y,
                );
                let combined = mat.mul(&local);
                self.visit_block(&ins.block_name, &combined, layer_idx, depth + 1);
            }
        }
    }

    /// 提取 Proxy Graphics 中的非填充、实线矢量轮廓几何（线/多段线/多边形/圆/圆弧）。
    /// 返回是否成功提取到至少一段有效轮廓线段。
    fn extract_proxy_graphics(&mut self, data: &[u8], mat: &Mat2D, default_layer: usize) -> bool {
        let records = decode_proxy_records(data);
        if records.is_empty() {
            return false;
        }

        let mut stack = Mat4Stack::new();
        let mut cur_layer = default_layer;
        let mut cur_fill = false;
        // None 表示跟随图层线型，Some(bool) 表示 Proxy 内显式覆盖了线型是否为非实线
        let mut cur_lt_override_non_solid: Option<bool> = None;
        let mut emitted_any = false;

        let map_pts = |stack: &Mat4Stack, pts3: &[Vector3]| -> Vec<[f64; 2]> {
            pts3.iter()
                .map(|&p| {
                    let w = stack.transform_point(p);
                    mat.apply([w.x, w.y])
                })
                .collect()
        };

        for rec in records {
            let CheckedProxyGraphicRecord::Command(cmd) = rec else {
                continue;
            };
            match cmd {
                ProxyGraphicCommand::PushTransform(m) => stack.push(m),
                ProxyGraphicCommand::PopTransform => stack.pop(),
                ProxyGraphicCommand::Fill(f) => cur_fill = f,
                ProxyGraphicCommand::LayerIndex(idx) => {
                    if let Some(&mapped) = self.doc_layer_idx_map.get(idx as usize) {
                        cur_layer = mapped;
                    }
                }
                ProxyGraphicCommand::LineTypeIndex(idx) => {
                    if idx == 32767 || idx == u32::MAX {
                        cur_lt_override_non_solid = None;
                    } else if let Some(&ns) = self.proxy_linetype_non_solid.get(idx as usize) {
                        cur_lt_override_non_solid = Some(ns);
                    }
                }
                ProxyGraphicCommand::Polyline(pts)
                | ProxyGraphicCommand::PolylineWithNormal { vertices: pts, .. } => {
                    if cur_fill || cur_lt_override_non_solid == Some(true) || pts.len() < 2 {
                        continue;
                    }
                    let pts2 = map_pts(&stack, &pts);
                    self.emit_linear_polyline(&pts2, false, cur_layer, false);
                    emitted_any = true;
                }
                ProxyGraphicCommand::Polygon(pts) => {
                    if cur_fill || cur_lt_override_non_solid == Some(true) || pts.len() < 3 {
                        continue;
                    }
                    let pts2 = map_pts(&stack, &pts);
                    self.emit_linear_polyline(&pts2, true, cur_layer, false);
                    emitted_any = true;
                }
                ProxyGraphicCommand::Circle {
                    center,
                    radius,
                    normal,
                } => {
                    if cur_fill || cur_lt_override_non_solid == Some(true) {
                        continue;
                    }
                    let segs = adaptive_circle_segments(radius.abs() * mat.scale_approx());
                    let pts3 = sample_circle_3d(center, radius, normal, segs);
                    if pts3.len() >= 4 {
                        let pts2 = map_pts(&stack, &pts3);
                        self.emit_linear_polyline(&pts2, true, cur_layer, true);
                        emitted_any = true;
                    }
                }
                ProxyGraphicCommand::Circle3([p1, p2, p3]) => {
                    if cur_fill || cur_lt_override_non_solid == Some(true) {
                        continue;
                    }
                    if let Some((c, r, n)) = solve_circle_3pts(p1, p2, p3) {
                        let segs = adaptive_circle_segments(r * mat.scale_approx());
                        let pts3 = sample_circle_3d(c, r, n, segs);
                        if pts3.len() >= 4 {
                            let pts2 = map_pts(&stack, &pts3);
                            self.emit_linear_polyline(&pts2, true, cur_layer, true);
                            emitted_any = true;
                        }
                    }
                }
                ProxyGraphicCommand::CircularArc {
                    center,
                    radius,
                    normal,
                    start_direction,
                    sweep_angle,
                    ..
                } => {
                    if cur_fill || cur_lt_override_non_solid == Some(true) {
                        continue;
                    }
                    let segs = ((adaptive_circle_segments(radius.abs() * mat.scale_approx()) as f64
                        * (sweep_angle.abs() / TAU))
                        .ceil() as usize)
                        .clamp(8, 128);
                    let pts3 = sample_arc_3d(center, radius, normal, start_direction, sweep_angle, segs);
                    if pts3.len() >= 2 {
                        let pts2 = map_pts(&stack, &pts3);
                        self.emit_linear_polyline(&pts2, false, cur_layer, true);
                        emitted_any = true;
                    }
                }
                ProxyGraphicCommand::CircularArc3 {
                    points: [p1, p2, p3],
                    ..
                } => {
                    if cur_fill || cur_lt_override_non_solid == Some(true) {
                        continue;
                    }
                    if let Some((c, r, n, u, sweep)) = solve_arc_3pts(p1, p2, p3) {
                        let segs = ((adaptive_circle_segments(r * mat.scale_approx()) as f64
                            * (sweep.abs() / TAU))
                            .ceil() as usize)
                            .clamp(8, 128);
                        let pts3 = sample_arc_3d(c, r, n, u, sweep, segs);
                        if pts3.len() >= 2 {
                            let pts2 = map_pts(&stack, &pts3);
                            self.emit_linear_polyline(&pts2, false, cur_layer, true);
                            emitted_any = true;
                        }
                    }
                }
                _ => {}
            }
        }

        emitted_any
    }
}

pub(crate) fn extract_document(
    doc: &CadDocument,
    name: String,
    source_path: Option<String>,
    file_format: String,
    load_ms: f64,
) -> RawPartGeometry {
    let detected_unit = DrawingUnit::from_insunits(doc.header.insertion_units);
    let mut extractor = Extractor::new(doc);
    let default_layer = *extractor.layer_map.get("0").unwrap_or(&0);
    extractor.visit_block("*Model_Space", &Mat2D::IDENTITY, default_layer, 0);

    // 兜底：部分极简 DXF 未显式写入 BLOCK_RECORD("*Model_Space") 时，直接遍历 doc.entities()
    if extractor.segments.is_empty() && extractor.skipped_non_cut == 0 {
        for ent in doc.entities() {
            extractor.visit_entity(ent, &Mat2D::IDENTITY, default_layer, 0);
        }
    }

    RawPartGeometry {
        name,
        source_path,
        file_format,
        detected_unit,
        layers: extractor.layers,
        segments: extractor.segments,
        skipped_non_cut_count: extractor.skipped_non_cut,
        load_ms,
    }
}

#[inline]
fn dist2(a: [f64; 2], b: [f64; 2]) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

#[inline]
fn ocs_matrix(normal: Vector3) -> Option<Matrix3> {
    if (normal.x.abs() < 1e-9 && normal.y.abs() < 1e-9 && (normal.z - 1.0).abs() < 1e-9)
        || normal.length() < 1e-9
    {
        None
    } else {
        Some(Matrix3::arbitrary_axis(normal))
    }
}

#[inline]
fn ocs_to_wcs(ocs: &Option<Matrix3>, x: f64, y: f64, z: f64) -> Vector3 {
    match ocs {
        None => Vector3::new(x, y, z),
        Some(m) => *m * Vector3::new(x, y, z),
    }
}

fn adaptive_circle_segments(radius: f64) -> usize {
    if radius < 3.0 {
        48
    } else if radius < 30.0 {
        72
    } else {
        96
    }
}

/// 将多段线凸度弧段 (bulge = tan(theta/4)) 离散为精确弦点序列
fn sample_bulge_segment(p0: [f64; 2], p1: [f64; 2], bulge: f64) -> Vec<[f64; 2]> {
    if bulge.abs() < 1e-8 {
        return vec![p0, p1];
    }
    let dx = p1[0] - p0[0];
    let dy = p1[1] - p0[1];
    let chord = dx.hypot(dy);
    if chord < 1e-10 {
        return vec![p0];
    }
    let theta = 4.0 * bulge.atan();
    let radius = chord * (1.0 + bulge * bulge) / (4.0 * bulge.abs());
    let mx = 0.5 * (p0[0] + p1[0]);
    let my = 0.5 * (p0[1] + p1[1]);
    let nx = -dy / chord;
    let ny = dx / chord;
    let h = chord * (1.0 - bulge * bulge) / (4.0 * bulge);
    let cx = mx + h * nx;
    let cy = my + h * ny;
    let start_ang = (p0[1] - cy).atan2(p0[0] - cx);
    let steps = ((72.0 * (theta.abs() / TAU)).ceil() as usize).clamp(6, 96);

    let mut pts = Vec::with_capacity(steps + 1);
    pts.push(p0);
    for k in 1..steps {
        let ang = start_ang + theta * (k as f64) / (steps as f64);
        pts.push([cx + radius * ang.cos(), cy + radius * ang.sin()]);
    }
    pts.push(p1);
    pts
}

/// 有理 B-Spline (NURBS) Cox-de Boor 求值离散
fn sample_spline_2d(sp: &Spline, mat: &Mat2D) -> Vec<[f64; 2]> {
    if sp.control_points.len() < 2 {
        return sp
            .fit_points
            .iter()
            .map(|p| mat.apply([p.x, p.y]))
            .collect();
    }

    let n = sp.control_points.len();
    let p = (sp.degree.max(1) as usize).min(n - 1);
    let knots: Vec<f64> = if sp.knots.len() == n + p + 1 {
        sp.knots.clone()
    } else {
        let m = n + p + 1;
        let mut ks = Vec::with_capacity(m);
        for i in 0..m {
            if i <= p {
                ks.push(0.0);
            } else if i >= m - p - 1 {
                ks.push(1.0);
            } else {
                ks.push((i - p) as f64 / (n - p) as f64);
            }
        }
        ks
    };

    let t_min = knots[p];
    let t_max = knots[n];
    if (t_max - t_min).abs() < 1e-12 {
        return sp
            .control_points
            .iter()
            .map(|cp| mat.apply([cp.x, cp.y]))
            .collect();
    }

    let has_weights = sp.weights.len() == n;
    let samples = (n * 12).clamp(32, 240);
    let mut out = Vec::with_capacity(samples + 1);
    for s in 0..=samples {
        let u = if s == samples {
            t_max
        } else {
            t_min + (t_max - t_min) * (s as f64) / (samples as f64)
        };
        let span = find_knot_span(n, p, u, &knots);
        let pt = de_boor_2d(
            span,
            p,
            u,
            &knots,
            &sp.control_points,
            if has_weights { Some(&sp.weights) } else { None },
        );
        out.push(mat.apply(pt));
    }
    out
}

fn find_knot_span(n: usize, p: usize, u: f64, knots: &[f64]) -> usize {
    if u >= knots[n] {
        return n - 1;
    }
    if u <= knots[p] {
        return p;
    }
    let mut low = p;
    let mut high = n;
    let mut mid = (low + high) / 2;
    while u < knots[mid] || u >= knots[mid + 1] {
        if u < knots[mid] {
            high = mid;
        } else {
            low = mid;
        }
        mid = (low + high) / 2;
        if low + 1 >= high {
            break;
        }
    }
    mid
}

fn de_boor_2d(
    k: usize,
    p: usize,
    u: f64,
    knots: &[f64],
    cps: &[Vector3],
    weights: Option<&[f64]>,
) -> [f64; 2] {
    let mut d: Vec<[f64; 3]> = Vec::with_capacity(p + 1);
    for j in 0..=p {
        let idx = (k + j).saturating_sub(p).min(cps.len() - 1);
        let w = weights.map(|ws| ws[idx]).unwrap_or(1.0);
        let cp = cps[idx];
        d.push([cp.x * w, cp.y * w, w]);
    }
    for r in 1..=p {
        for j in (r..=p).rev() {
            let idx = (k + j).saturating_sub(p);
            let denom = knots[idx + p + 1 - r] - knots[idx];
            let alpha = if denom.abs() > 1e-12 {
                (u - knots[idx]) / denom
            } else {
                0.0
            };
            let one_m = 1.0 - alpha;
            d[j][0] = one_m * d[j - 1][0] + alpha * d[j][0];
            d[j][1] = one_m * d[j - 1][1] + alpha * d[j][1];
            d[j][2] = one_m * d[j - 1][2] + alpha * d[j][2];
        }
    }
    let w = if d[p][2].abs() > 1e-12 { d[p][2] } else { 1.0 };
    [d[p][0] / w, d[p][1] / w]
}
