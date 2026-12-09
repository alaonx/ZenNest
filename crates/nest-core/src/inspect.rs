use std::collections::{HashMap, HashSet};

use crate::model::{
    ContourLoop, DrawingUnit, DuplicateDefect, InspectConfig, MicroDefect, OpenChain,
    OpenEndpointDefect, PartAnalysis, PartContour, RawPartGeometry,
};

#[derive(Debug, Clone, Copy)]
struct SegMm {
    p0: [f64; 2],
    p1: [f64; 2],
    len: f64,
    dir: [f64; 2],
    layer_idx: usize,
    entity_id: u32,
    is_curve_tess: bool,
    entity_total_len: f64,
}

/// 对零件执行自动化激光切割工艺质检与精准算量
pub fn analyze_part(
    raw: &RawPartGeometry,
    active_layers: &[bool],
    unit_override: Option<DrawingUnit>,
    cfg: &InspectConfig,
) -> PartAnalysis {
    let scale = unit_override.unwrap_or(raw.detected_unit).to_mm_factor();

    let mut segs: Vec<SegMm> = Vec::with_capacity(raw.segments.len());
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut raw_cut_length_mm = 0.0;

    for s in &raw.segments {
        let on = active_layers.get(s.layer_idx).copied().unwrap_or(true);
        if !on {
            continue;
        }
        let p0 = [s.p0[0] * scale, s.p0[1] * scale];
        let p1 = [s.p1[0] * scale, s.p1[1] * scale];
        let dx = p1[0] - p0[0];
        let dy = p1[1] - p0[1];
        let len = dx.hypot(dy);
        let dir = if len > 1e-12 {
            [dx / len, dy / len]
        } else {
            [1.0, 0.0]
        };

        min_x = min_x.min(p0[0]).min(p1[0]);
        min_y = min_y.min(p0[1]).min(p1[1]);
        max_x = max_x.max(p0[0]).max(p1[0]);
        max_y = max_y.max(p0[1]).max(p1[1]);
        raw_cut_length_mm += len;

        segs.push(SegMm {
            p0,
            p1,
            len,
            dir,
            layer_idx: s.layer_idx,
            entity_id: s.entity_id,
            is_curve_tess: s.is_curve_tess,
            entity_total_len: s.entity_total_len * scale,
        });
    }

    if segs.is_empty() {
        return PartAnalysis::default();
    }

    let bbox_w_mm = (max_x - min_x).max(0.0);
    let bbox_h_mm = (max_y - min_y).max(0.0);
    let gross_area_mm2 = bbox_w_mm * bbox_h_mm;

    let layer_name = |idx: usize| -> String {
        raw.layers
            .get(idx)
            .map(|l| l.name.clone())
            .unwrap_or_else(|| "0".to_string())
    };

    // 1. 微碎线检测（区分真实直线碎片与曲线离散弦段，避免小圆孔误报）
    let micro_defects = detect_micro_segments(&segs, cfg.micro_threshold_mm, &layer_name);

    // 2. 空间网格桶加速重复/共线重叠线段检测 + 精确区间合并防多扣
    let (duplicate_defects, covered_lengths, duplicate_overlap_length_mm) =
        detect_duplicate_segments(&segs, cfg.dup_tol_mm, cfg.dup_angle_deg, &layer_name);

    let effective_cut_length_mm = if cfg.dedup_for_pricing {
        (raw_cut_length_mm - duplicate_overlap_length_mm).max(0.0)
    } else {
        raw_cut_length_mm
    };

    // 3. 过滤完全冗余重线与极微零长退化段后，执行空间哈希端点缝合、断点检测与轮廓环追踪
    let mut topo_segs: Vec<&SegMm> = Vec::with_capacity(segs.len());
    for (idx, seg) in segs.iter().enumerate() {
        if seg.len <= 1e-6 {
            continue;
        }
        // 完全被前面线段覆盖的重线不进入拓扑图，防止把正常封闭轮廓拆坏
        if covered_lengths[idx] >= seg.len - cfg.dup_tol_mm.max(1e-4) {
            continue;
        }
        topo_segs.push(seg);
    }

    let (mut closed_loops, open_chains, open_endpoints) =
        trace_topology(&topo_segs, cfg.gap_tol_mm, &layer_name);

    // 4. 射线法嵌套层级判定 + Shoelace 精准净面积计算 + 二期 PartContour 导出结构
    let (net_area_mm2, outer_loop_count, inner_hole_count, part_contours) =
        compute_nesting_and_net_area(&mut closed_loops);

    let pierce_count = closed_loops.len() + open_chains.len();

    PartAnalysis {
        active_segment_count: segs.len(),
        bbox_min: [min_x, min_y],
        bbox_max: [max_x, max_y],
        bbox_w_mm,
        bbox_h_mm,
        gross_area_mm2,
        net_area_mm2,
        raw_cut_length_mm,
        duplicate_overlap_length_mm,
        effective_cut_length_mm,
        pierce_count,
        outer_loop_count,
        inner_hole_count,
        closed_loops,
        open_chains,
        micro_defects,
        duplicate_defects,
        open_endpoints,
        part_contours,
    }
}

fn detect_micro_segments(
    segs: &[SegMm],
    threshold_mm: f64,
    layer_name: &dyn Fn(usize) -> String,
) -> Vec<MicroDefect> {
    let mut out = Vec::new();
    let mut reported_curve_entities: HashSet<u32> = HashSet::new();

    for s in segs {
        if s.is_curve_tess {
            if s.entity_total_len < threshold_mm && reported_curve_entities.insert(s.entity_id) {
                out.push(MicroDefect {
                    p0: s.p0,
                    p1: s.p1,
                    center: [0.5 * (s.p0[0] + s.p1[0]), 0.5 * (s.p0[1] + s.p1[1])],
                    length_mm: s.entity_total_len,
                    layer_name: layer_name(s.layer_idx),
                });
            }
        } else if s.len < threshold_mm {
            out.push(MicroDefect {
                p0: s.p0,
                p1: s.p1,
                center: [0.5 * (s.p0[0] + s.p1[0]), 0.5 * (s.p0[1] + s.p1[1])],
                length_mm: s.len,
                layer_name: layer_name(s.layer_idx),
            });
        }
    }
    out
}

/// 空间网格桶加速重复/共线重叠检测
fn detect_duplicate_segments(
    segs: &[SegMm],
    dup_tol_mm: f64,
    dup_angle_deg: f64,
    layer_name: &dyn Fn(usize) -> String,
) -> (Vec<DuplicateDefect>, Vec<f64>, f64) {
    let n = segs.len();
    let tol = dup_tol_mm.max(1e-5);
    let cos_thresh = dup_angle_deg.clamp(0.01, 15.0).to_radians().cos();

    // 自适应网格尺寸，避免大线段填满海量格桶
    let cell = (tol * 25.0).max(5.0);
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    let mut large_segs: Vec<usize> = Vec::new();

    for (idx, s) in segs.iter().enumerate() {
        if s.len <= 1e-6 {
            continue;
        }
        let gx0 = ((s.p0[0].min(s.p1[0]) - tol) / cell).floor() as i64;
        let gx1 = ((s.p0[0].max(s.p1[0]) + tol) / cell).floor() as i64;
        let gy0 = ((s.p0[1].min(s.p1[1]) - tol) / cell).floor() as i64;
        let gy1 = ((s.p0[1].max(s.p1[1]) + tol) / cell).floor() as i64;

        let span_cells = (gx1 - gx0 + 1).saturating_mul(gy1 - gy0 + 1);
        if span_cells > 64 {
            large_segs.push(idx);
        } else {
            for gx in gx0..=gx1 {
                for gy in gy0..=gy1 {
                    grid.entry((gx, gy)).or_default().push(idx);
                }
            }
        }
    }

    // 仅将重叠投影区间记录到后出现线段 j 上，随后合并区间，彻底避免三重线多扣
    let mut covered_intervals: Vec<Vec<(f64, f64)>> = vec![Vec::new(); n];
    let mut visited_pairs: HashSet<(usize, usize)> = HashSet::new();

    let mut test_pair = |a: usize, b: usize| {
        let (i, j) = if a < b { (a, b) } else { (b, a) };
        if i == j || !visited_pairs.insert((i, j)) {
            return;
        }
        let si = &segs[i];
        let sj = &segs[j];
        if si.len <= 1e-6 || sj.len <= 1e-6 {
            return;
        }
        // 同曲线实体离散弦段不互判重线
        if si.is_curve_tess && sj.is_curve_tess && si.entity_id == sj.entity_id {
            return;
        }
        // AABB 快速排斥
        if si.p0[0].max(si.p1[0]) + tol < sj.p0[0].min(sj.p1[0])
            || sj.p0[0].max(sj.p1[0]) + tol < si.p0[0].min(si.p1[0])
            || si.p0[1].max(si.p1[1]) + tol < sj.p0[1].min(sj.p1[1])
            || sj.p0[1].max(sj.p1[1]) + tol < si.p0[1].min(si.p1[1])
        {
            return;
        }
        // 角度共线判定
        let dot = (si.dir[0] * sj.dir[0] + si.dir[1] * sj.dir[1]).abs();
        if dot < cos_thresh {
            return;
        }
        // 垂直距离判定（取较长线段作基准直线更稳定）
        let (base, other) = if si.len >= sj.len { (si, sj) } else { (sj, si) };
        let d0 = perp_dist(other.p0, base.p0, base.dir);
        let d1 = perp_dist(other.p1, base.p0, base.dir);
        if d0 > tol || d1 > tol {
            return;
        }

        // 将 si 的两端点投影到 sj 的参数轴 [0, sj.len] 上，计算在 sj 上的精确覆盖区间
        let t0 = (si.p0[0] - sj.p0[0]) * sj.dir[0] + (si.p0[1] - sj.p0[1]) * sj.dir[1];
        let t1 = (si.p1[0] - sj.p0[0]) * sj.dir[0] + (si.p1[1] - sj.p0[1]) * sj.dir[1];
        let lo = t0.min(t1).max(0.0);
        let hi = t0.max(t1).min(sj.len);
        if hi - lo > tol.max(1e-4) {
            covered_intervals[j].push((lo, hi));
        }
    };

    for bucket in grid.values() {
        if bucket.len() < 2 {
            continue;
        }
        for idx_a in 0..bucket.len() {
            for idx_b in (idx_a + 1)..bucket.len() {
                test_pair(bucket[idx_a], bucket[idx_b]);
            }
        }
    }

    // 大线段与全量线段（含其余大线段）交叉比对
    for &big in &large_segs {
        for other in 0..n {
            if other != big {
                test_pair(big, other);
            }
        }
    }

    let mut defects = Vec::new();
    let mut covered_lengths = vec![0.0; n];
    let mut total_overlap = 0.0;

    for (j, intervals) in covered_intervals.into_iter().enumerate() {
        if intervals.is_empty() {
            continue;
        }
        let merged = merge_intervals(intervals);
        let sj = &segs[j];
        let mut cov = 0.0;
        for (lo, hi) in merged {
            let olen = hi - lo;
            if olen <= tol.max(1e-4) {
                continue;
            }
            cov += olen;
            let o0 = [sj.p0[0] + sj.dir[0] * lo, sj.p0[1] + sj.dir[1] * lo];
            let o1 = [sj.p0[0] + sj.dir[0] * hi, sj.p0[1] + sj.dir[1] * hi];
            defects.push(DuplicateDefect {
                p0: o0,
                p1: o1,
                center: [0.5 * (o0[0] + o1[0]), 0.5 * (o0[1] + o1[1])],
                overlap_length_mm: olen,
                layer_name: layer_name(sj.layer_idx),
            });
        }
        covered_lengths[j] = cov;
        total_overlap += cov;
    }

    (defects, covered_lengths, total_overlap)
}

fn merge_intervals(mut ivs: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    ivs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f64, f64)> = Vec::new();
    for (lo, hi) in ivs {
        if let Some(last) = out.last_mut() {
            if lo <= last.1 + 1e-6 {
                last.1 = last.1.max(hi);
                continue;
            }
        }
        out.push((lo, hi));
    }
    out
}

#[inline]
fn perp_dist(p: [f64; 2], line_p0: [f64; 2], unit_dir: [f64; 2]) -> f64 {
    let vx = p[0] - line_p0[0];
    let vy = p[1] - line_p0[1];
    (vx * unit_dir[1] - vy * unit_dir[0]).abs()
}

struct UnionFind {
    parent: Vec<usize>,
}

impl UnionFind {
    fn new(n: usize) -> Self {
        Self {
            parent: (0..n).collect(),
        }
    }

    fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            self.parent[x] = self.parent[self.parent[x]];
            x = self.parent[x];
        }
        x
    }

    fn union(&mut self, a: usize, b: usize) {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra != rb {
            self.parent[rb] = ra;
        }
    }
}

/// 空间哈希并查集端点缝合 + 连接度图开放断点检测 + 封闭轮廓与开放链追踪
fn trace_topology(
    segs: &[&SegMm],
    gap_tol_mm: f64,
    layer_name: &dyn Fn(usize) -> String,
) -> (Vec<ContourLoop>, Vec<OpenChain>, Vec<OpenEndpointDefect>) {
    if segs.is_empty() {
        return (Vec::new(), Vec::new(), Vec::new());
    }

    let tol = gap_tol_mm.max(1e-4);
    let tol_sq = tol * tol;
    let total_eps = segs.len() * 2;
    let mut ep_coords: Vec<[f64; 2]> = Vec::with_capacity(total_eps);
    let mut ep_layer: Vec<usize> = Vec::with_capacity(total_eps);

    for s in segs {
        ep_coords.push(s.p0);
        ep_layer.push(s.layer_idx);
        ep_coords.push(s.p1);
        ep_layer.push(s.layer_idx);
    }

    // 空间哈希 3x3 邻域精确缝合（绝无格线边界割裂问题）
    let mut uf = UnionFind::new(total_eps);
    let mut cell_map: HashMap<(i64, i64), Vec<usize>> = HashMap::with_capacity(total_eps);

    for (idx, &p) in ep_coords.iter().enumerate() {
        let gx = (p[0] / tol).floor() as i64;
        let gy = (p[1] / tol).floor() as i64;
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some(list) = cell_map.get(&(gx + dx, gy + dy)) {
                    for &other in list {
                        let q = ep_coords[other];
                        let d2 = (p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2);
                        if d2 <= tol_sq {
                            uf.union(idx, other);
                        }
                    }
                }
            }
        }
        cell_map.entry((gx, gy)).or_default().push(idx);
    }

    // 归并为紧凑节点索引并计算平均节点坐标
    let mut root_to_node: HashMap<usize, usize> = HashMap::new();
    let mut node_sum: Vec<[f64; 2]> = Vec::new();
    let mut node_cnt: Vec<usize> = Vec::new();
    let mut node_layer: Vec<usize> = Vec::new();
    let mut ep_node: Vec<usize> = vec![0; total_eps];

    for idx in 0..total_eps {
        let root = uf.find(idx);
        let nid = *root_to_node.entry(root).or_insert_with(|| {
            let id = node_sum.len();
            node_sum.push([0.0, 0.0]);
            node_cnt.push(0);
            node_layer.push(ep_layer[idx]);
            id
        });
        node_sum[nid][0] += ep_coords[idx][0];
        node_sum[nid][1] += ep_coords[idx][1];
        node_cnt[nid] += 1;
        ep_node[idx] = nid;
    }

    let node_pos: Vec<[f64; 2]> = node_sum
        .iter()
        .zip(node_cnt.iter())
        .map(|(s, &c)| [s[0] / c as f64, s[1] / c as f64])
        .collect();

    let mut edges: Vec<TopoEdge> = Vec::with_capacity(segs.len());
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); node_pos.len()];

    for (i, s) in segs.iter().enumerate() {
        let u = ep_node[i * 2];
        let v = ep_node[i * 2 + 1];
        if u == v {
            continue;
        }
        let eid = edges.len();
        edges.push(TopoEdge { u, v, len: s.len });
        adj[u].push(eid);
        adj[v].push(eid);
    }

    // 度数 = 1 的节点即为开放轮廓断点
    let mut open_endpoints = Vec::new();
    for (nid, inc) in adj.iter().enumerate() {
        if inc.len() == 1 {
            open_endpoints.push(OpenEndpointDefect {
                pos: node_pos[nid],
                layer_name: layer_name(node_layer[nid]),
            });
        }
    }

    let mut visited = vec![false; edges.len()];
    let mut closed_loops: Vec<ContourLoop> = Vec::new();
    let mut open_chains: Vec<OpenChain> = Vec::new();

    // 阶段 A：优先从所有度数 = 1 的断点追踪开放链
    for start_node in 0..adj.len() {
        if adj[start_node].len() != 1 {
            continue;
        }
        let Some(&first_edge) = adj[start_node].iter().find(|&&e| !visited[e]) else {
            continue;
        };
        let (pts, len, closed) =
            walk_path(start_node, first_edge, &edges, &adj, &node_pos, &mut visited);
        if closed {
            if let Some(lp) = build_contour_loop(pts, len) {
                closed_loops.push(lp);
            }
        } else if pts.len() >= 2 {
            open_chains.push(OpenChain {
                points: pts,
                length_mm: len,
            });
        }
    }

    // 阶段 B：追踪剩余所有边（封闭轮廓或汇交分支）
    for eid in 0..edges.len() {
        if visited[eid] {
            continue;
        }
        let start_node = edges[eid].u;
        let (pts, len, closed) =
            walk_path(start_node, eid, &edges, &adj, &node_pos, &mut visited);
        if closed {
            if let Some(lp) = build_contour_loop(pts, len) {
                closed_loops.push(lp);
            }
        } else if pts.len() >= 2 {
            open_chains.push(OpenChain {
                points: pts,
                length_mm: len,
            });
        }
    }

    (closed_loops, open_chains, open_endpoints)
}

#[derive(Debug, Clone, Copy)]
struct TopoEdge {
    u: usize,
    v: usize,
    len: f64,
}

impl TopoEdge {
    #[inline]
    fn other(self, node: usize) -> usize {
        if self.u == node { self.v } else { self.u }
    }
}

fn walk_path(
    start_node: usize,
    first_edge: usize,
    edges: &[TopoEdge],
    adj: &[Vec<usize>],
    node_pos: &[[f64; 2]],
    visited: &mut [bool],
) -> (Vec<[f64; 2]>, f64, bool) {
    visited[first_edge] = true;
    let mut prev_node = start_node;
    let mut cur_node = edges[first_edge].other(start_node);
    let mut total_len = edges[first_edge].len;
    let mut pts = vec![node_pos[start_node], node_pos[cur_node]];

    loop {
        if cur_node == start_node {
            // 首尾闭合，移除末尾重复的 start_node 坐标
            pts.pop();
            return (pts, total_len, true);
        }

        let candidates: Vec<usize> = adj[cur_node]
            .iter()
            .copied()
            .filter(|&e| !visited[e])
            .collect();
        if candidates.is_empty() {
            return (pts, total_len, false);
        }

        // 若度数 > 2 存在多个候选出边，优先选能直接闭合或与当前行进方向夹角最小的边
        let next_edge = if candidates.len() == 1 {
            candidates[0]
        } else if let Some(&closing) = candidates
            .iter()
            .find(|&&e| edges[e].other(cur_node) == start_node)
        {
            closing
        } else {
            let p_prev = node_pos[prev_node];
            let p_cur = node_pos[cur_node];
            let vx = p_cur[0] - p_prev[0];
            let vy = p_cur[1] - p_prev[1];
            let vlen = vx.hypot(vy).max(1e-12);
            let ux = vx / vlen;
            let uy = vy / vlen;

            candidates
                .into_iter()
                .max_by(|&ea, &eb| {
                    let pa = node_pos[edges[ea].other(cur_node)];
                    let pb = node_pos[edges[eb].other(cur_node)];
                    let da = {
                        let dx = pa[0] - p_cur[0];
                        let dy = pa[1] - p_cur[1];
                        let l = dx.hypot(dy).max(1e-12);
                        (dx * ux + dy * uy) / l
                    };
                    let db = {
                        let dx = pb[0] - p_cur[0];
                        let dy = pb[1] - p_cur[1];
                        let l = dx.hypot(dy).max(1e-12);
                        (dx * ux + dy * uy) / l
                    };
                    da.total_cmp(&db)
                })
                .unwrap()
        };

        visited[next_edge] = true;
        prev_node = cur_node;
        cur_node = edges[next_edge].other(cur_node);
        total_len += edges[next_edge].len;
        pts.push(node_pos[cur_node]);
    }
}

fn build_contour_loop(pts: Vec<[f64; 2]>, length_mm: f64) -> Option<ContourLoop> {
    if pts.len() < 3 {
        return None;
    }
    let area = polygon_signed_area(&pts).abs();
    let mut bmin = [f64::INFINITY, f64::INFINITY];
    let mut bmax = [f64::NEG_INFINITY, f64::NEG_INFINITY];
    for &p in &pts {
        bmin[0] = bmin[0].min(p[0]);
        bmin[1] = bmin[1].min(p[1]);
        bmax[0] = bmax[0].max(p[0]);
        bmax[1] = bmax[1].max(p[1]);
    }
    Some(ContourLoop {
        points: pts,
        length_mm,
        area_mm2: area,
        bbox_min: bmin,
        bbox_max: bmax,
        nesting_depth: 0,
        is_outer: true,
    })
}

/// 射线法判定嵌套层级 + Shoelace 精准净面积计算 + 二期 PartContour 组装
fn compute_nesting_and_net_area(
    loops: &mut [ContourLoop],
) -> (f64, usize, usize, Vec<PartContour>) {
    if loops.is_empty() {
        return (0.0, 0, 0, Vec::new());
    }

    // 按面积降序排列，保证包含者一定排在被包含者之前
    loops.sort_by(|a, b| b.area_mm2.total_cmp(&a.area_mm2));

    let m = loops.len();
    let mut parent: Vec<Option<usize>> = vec![None; m];

    for i in 0..m {
        let test_pt = representative_point(&loops[i].points);
        let mut depth = 0usize;
        let mut immediate_parent: Option<usize> = None;

        for j in 0..i {
            // AABB 快速过滤（必须严格包围或相等）
            if loops[j].bbox_min[0] > loops[i].bbox_max[0]
                || loops[j].bbox_max[0] < loops[i].bbox_min[0]
                || loops[j].bbox_min[1] > loops[i].bbox_max[1]
                || loops[j].bbox_max[1] < loops[i].bbox_min[1]
            {
                continue;
            }
            if point_in_polygon(test_pt, &loops[j].points) {
                depth += 1;
                // 由于按面积降序，最后一个包含 i 的 j 就是面积最小的直接父环
                immediate_parent = Some(j);
            }
        }
        loops[i].nesting_depth = depth;
        loops[i].is_outer = depth % 2 == 0;
        parent[i] = immediate_parent;
    }

    let mut net_area = 0.0;
    let mut outer_count = 0usize;
    let mut hole_count = 0usize;
    let mut outer_idx_to_contour: HashMap<usize, usize> = HashMap::new();
    let mut part_contours: Vec<PartContour> = Vec::new();

    for (i, lp) in loops.iter().enumerate() {
        if lp.is_outer {
            net_area += lp.area_mm2;
            outer_count += 1;
            let cid = part_contours.len();
            outer_idx_to_contour.insert(i, cid);
            part_contours.push(PartContour {
                outer: lp.points.clone(),
                holes: Vec::new(),
                bbox_min: lp.bbox_min,
                bbox_max: lp.bbox_max,
                net_area_mm2: lp.area_mm2,
            });
        } else {
            net_area -= lp.area_mm2;
            hole_count += 1;
            if let Some(p_idx) = parent[i] {
                if let Some(&cid) = outer_idx_to_contour.get(&p_idx) {
                    part_contours[cid].holes.push(lp.points.clone());
                    part_contours[cid].net_area_mm2 =
                        (part_contours[cid].net_area_mm2 - lp.area_mm2).max(0.0);
                }
            }
        }
    }

    (
        net_area.max(0.0),
        outer_count,
        hole_count,
        part_contours,
    )
}

/// 为封闭环选择一个可靠的测试点（取第一条边中点向内极小偏移，若退化则回退顶点）
fn representative_point(poly: &[[f64; 2]]) -> [f64; 2] {
    if poly.len() < 3 {
        return poly.first().copied().unwrap_or([0.0, 0.0]);
    }
    let signed = polygon_signed_area(poly);
    let sign = if signed >= 0.0 { 1.0 } else { -1.0 };
    for i in 0..poly.len() {
        let a = poly[i];
        let b = poly[(i + 1) % poly.len()];
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        let len = dx.hypot(dy);
        if len > 1e-6 {
            let eps = (len * 1e-3).min(1e-3);
            let nx = -dy / len * sign;
            let ny = dx / len * sign;
            let cand = [0.5 * (a[0] + b[0]) + nx * eps, 0.5 * (a[1] + b[1]) + ny * eps];
            if point_in_polygon(cand, poly) {
                return cand;
            }
        }
    }
    poly[0]
}

/// Shoelace 多边形有符号面积公式（CCW 为正，CW 为负）
pub fn polygon_signed_area(pts: &[[f64; 2]]) -> f64 {
    let n = pts.len();
    if n < 3 {
        return 0.0;
    }
    let mut sum = 0.0;
    for i in 0..n {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        sum += a[0] * b[1] - b[0] * a[1];
    }
    0.5 * sum
}

/// 标准奇偶射线法判断点是否在多边形内部
pub fn point_in_polygon(p: [f64; 2], poly: &[[f64; 2]]) -> bool {
    let n = poly.len();
    if n < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let pi = poly[i];
        let pj = poly[j];
        let crosses = (pi[1] > p[1]) != (pj[1] > p[1]);
        if crosses {
            let x_inter = pi[0] + (p[1] - pi[1]) * (pj[0] - pi[0]) / (pj[1] - pi[1]);
            if p[0] < x_inter {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}
