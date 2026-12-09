//! 面向激光切割轮廓提取的轻量 DWG/DXF Proxy Graphics 解码与 3D 几何采样。
//!
//! 仅提取第三方 CAD 插件（中望机械、浩辰机械、天河 PCCAD、AutoCAD Mechanical 等）
//! 写入 `graphic_data` 中的矢量轮廓几何（线/多段线/多边形/圆/圆弧），忽略文字与纯填充。

use std::f64::consts::TAU;

use acadrust::entities::{CheckedProxyGraphicRecord, CheckedProxyGraphics};
use acadrust::types::Vector3;

/// 容错解码 Proxy Graphics 元文件字节流。
///
/// 优先走 `acadrust` 严格解码；遇第三方插件非标尾字节或单条损坏记录时自动退回逐记录切分，
/// 跳过损坏单条而不丢失其余有效切割轮廓。
pub fn decode_proxy_records(data: &[u8]) -> Vec<CheckedProxyGraphicRecord> {
    if data.len() < 8 {
        return Vec::new();
    }
    if let Ok(checked) = CheckedProxyGraphics::decode_checked(data) {
        return checked.records;
    }

    let total_size = u32::from_le_bytes(data[0..4].try_into().unwrap()) as usize;
    let record_count = u32::from_le_bytes(data[4..8].try_into().unwrap()) as usize;
    let limit = total_size.min(data.len());
    if limit < 8 {
        return Vec::new();
    }

    let mut out = Vec::with_capacity(record_count.min(4096));
    let mut offset = 8usize;
    let mut single_buf = Vec::new();

    for _ in 0..record_count.min(100_000) {
        if offset + 8 > limit {
            break;
        }
        let rec_size = u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap()) as usize;
        if rec_size < 8 {
            break;
        }
        let Some(rec_end) = offset.checked_add(rec_size) else {
            break;
        };
        if rec_end > limit {
            break;
        }

        let single_total = (8 + rec_size) as u32;
        single_buf.clear();
        single_buf.reserve(single_total as usize);
        single_buf.extend_from_slice(&single_total.to_le_bytes());
        single_buf.extend_from_slice(&1u32.to_le_bytes());
        single_buf.extend_from_slice(&data[offset..rec_end]);

        if let Ok(one) = CheckedProxyGraphics::decode_checked(&single_buf) {
            out.extend(one.records);
        }
        offset = rec_end;
    }

    out
}

/// 4×4 行主序矩阵栈（用于 Proxy Graphics `PushTransform` / `PopTransform`）
#[derive(Debug, Clone)]
pub struct Mat4Stack {
    stack: Vec<[f64; 16]>,
}

impl Mat4Stack {
    const IDENTITY: [f64; 16] = [
        1.0, 0.0, 0.0, 0.0, //
        0.0, 1.0, 0.0, 0.0, //
        0.0, 0.0, 1.0, 0.0, //
        0.0, 0.0, 0.0, 1.0,
    ];

    pub fn new() -> Self {
        Self {
            stack: vec![Self::IDENTITY],
        }
    }

    pub fn push(&mut self, m: [f64; 16]) {
        if self.stack.len() >= 64 {
            return;
        }
        let top = *self.stack.last().unwrap_or(&Self::IDENTITY);
        self.stack.push(mul_mat4(&top, &m));
    }

    pub fn pop(&mut self) {
        if self.stack.len() > 1 {
            self.stack.pop();
        }
    }

    #[inline]
    pub fn transform_point(&self, p: Vector3) -> Vector3 {
        let m = self.stack.last().unwrap_or(&Self::IDENTITY);
        let x = m[0] * p.x + m[1] * p.y + m[2] * p.z + m[3];
        let y = m[4] * p.x + m[5] * p.y + m[6] * p.z + m[7];
        let z = m[8] * p.x + m[9] * p.y + m[10] * p.z + m[11];
        Vector3::new(x, y, z)
    }
}

fn mul_mat4(a: &[f64; 16], b: &[f64; 16]) -> [f64; 16] {
    let mut r = [0.0f64; 16];
    for row in 0..4 {
        for col in 0..4 {
            r[row * 4 + col] = a[row * 4] * b[col]
                + a[row * 4 + 1] * b[4 + col]
                + a[row * 4 + 2] * b[8 + col]
                + a[row * 4 + 3] * b[12 + col];
        }
    }
    r
}

fn ortho_basis(normal: Vector3) -> (Vector3, Vector3) {
    let n = if normal.length() > 1e-10 {
        normal.normalize()
    } else {
        Vector3::UNIT_Z
    };
    let ref_axis = if n.x.abs() < 1.0 / 64.0 && n.y.abs() < 1.0 / 64.0 {
        Vector3::UNIT_Y
    } else {
        Vector3::UNIT_Z
    };
    let u = ref_axis.cross(&n).normalize();
    let v = n.cross(&u).normalize();
    (u, v)
}

/// 采样 3D 完整圆（首尾精确闭合）
pub fn sample_circle_3d(center: Vector3, radius: f64, normal: Vector3, segs: usize) -> Vec<Vector3> {
    let r = radius.abs();
    if r <= 1e-10 || segs < 3 {
        return Vec::new();
    }
    let (u, v) = ortho_basis(normal);
    let mut pts = Vec::with_capacity(segs + 1);
    for k in 0..segs {
        let ang = TAU * (k as f64) / (segs as f64);
        let (c, s) = (ang.cos(), ang.sin());
        pts.push(Vector3::new(
            center.x + r * (u.x * c + v.x * s),
            center.y + r * (u.y * c + v.y * s),
            center.z + r * (u.z * c + v.z * s),
        ));
    }
    if let Some(&first) = pts.first() {
        pts.push(first);
    }
    pts
}

/// 由空间三点求解外接圆 `(center, radius, normal)`
pub fn solve_circle_3pts(p1: Vector3, p2: Vector3, p3: Vector3) -> Option<(Vector3, f64, Vector3)> {
    let a = p2 - p1;
    let b = p3 - p1;
    let axb = a.cross(&b);
    let denom = 2.0 * axb.length_squared();
    if denom <= 1e-18 {
        return None;
    }
    let a2 = a.length_squared();
    let b2 = b.length_squared();
    let term1 = axb.cross(&a) * b2;
    let term2 = b.cross(&axb) * a2;
    let offset = (term1 + term2) * (1.0 / denom);
    let center = p1 + offset;
    let radius = offset.length();
    if !radius.is_finite() || radius <= 1e-10 {
        return None;
    }
    Some((center, radius, axb.normalize()))
}

/// 采样 3D 圆弧
pub fn sample_arc_3d(
    center: Vector3,
    radius: f64,
    normal: Vector3,
    start_dir: Vector3,
    sweep_angle: f64,
    segs: usize,
) -> Vec<Vector3> {
    let r = radius.abs();
    if r <= 1e-10 || sweep_angle.abs() <= 1e-10 || segs < 1 {
        return Vec::new();
    }
    let n = if normal.length() > 1e-10 {
        normal.normalize()
    } else {
        Vector3::UNIT_Z
    };
    let proj = start_dir - n * start_dir.dot(&n);
    let u = if proj.length() > 1e-10 {
        proj.normalize()
    } else {
        ortho_basis(n).0
    };
    let v = n.cross(&u).normalize();

    let mut pts = Vec::with_capacity(segs + 1);
    for k in 0..=segs {
        let ang = sweep_angle * (k as f64) / (segs as f64);
        let (c, s) = (ang.cos(), ang.sin());
        pts.push(Vector3::new(
            center.x + r * (u.x * c + v.x * s),
            center.y + r * (u.y * c + v.y * s),
            center.z + r * (u.z * c + v.z * s),
        ));
    }
    pts
}

/// 由空间三点（起点 `p1`、途经点 `p2`、终点 `p3`）求解圆弧参数
pub fn solve_arc_3pts(p1: Vector3, p2: Vector3, p3: Vector3) -> Option<(Vector3, f64, Vector3, Vector3, f64)> {
    let (center, radius, mut normal) = solve_circle_3pts(p1, p2, p3)?;
    let u = (p1 - center).normalize();
    let mut v = normal.cross(&u).normalize();
    let d2 = p2 - center;
    let d3 = p3 - center;
    let mut a2 = d2.dot(&v).atan2(d2.dot(&u)).rem_euclid(TAU);
    let mut a3 = d3.dot(&v).atan2(d3.dot(&u)).rem_euclid(TAU);
    if a2 > a3 {
        normal = Vector3::new(-normal.x, -normal.y, -normal.z);
        v = normal.cross(&u).normalize();
        a2 = d2.dot(&v).atan2(d2.dot(&u)).rem_euclid(TAU);
        a3 = d3.dot(&v).atan2(d3.dot(&u)).rem_euclid(TAU);
    }
    if a2 <= 1e-10 || a3 <= 1e-10 {
        return None;
    }
    Some((center, radius, normal, u, a3))
}
