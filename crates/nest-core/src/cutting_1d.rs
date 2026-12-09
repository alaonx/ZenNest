use serde::{Deserialize, Serialize};

/// 1D 下料单件需求条目
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BarDemand {
    pub label: String,
    pub length_mm: f64,
    pub qty: u32,
}

/// 1D 型材/管材原材工艺参数
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Cutting1DConfig {
    /// 原材定尺长度 (mm)，常见 6000 mm
    pub stock_length_mm: f64,
    /// 锯片/切割缝宽 (mm)，默认 3.0 mm
    pub kerf_mm: f64,
    /// 单根原材料头+料尾不可用端头总余量 (mm)，默认 20.0 mm
    pub trim_mm: f64,
}

impl Default for Cutting1DConfig {
    fn default() -> Self {
        Self {
            stock_length_mm: 6000.0,
            kerf_mm: 3.0,
            trim_mm: 20.0,
        }
    }
}

impl Cutting1DConfig {
    pub fn usable_length_mm(&self) -> f64 {
        (self.stock_length_mm - self.trim_mm).max(0.0)
    }
}

/// 单段切割出的零件
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CutPiece {
    pub label: String,
    pub length_mm: f64,
    /// 需求分组索引（用于 UI 统一着色）
    pub demand_idx: usize,
}

/// 单根原材的排料方案
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StockBarPlan {
    pub bar_index: usize,
    pub pieces: Vec<CutPiece>,
    pub parts_length_mm: f64,
    pub kerf_cuts: usize,
    pub kerf_loss_mm: f64,
    pub trim_mm: f64,
    pub remnant_mm: f64,
    pub utilization_pct: f64,
}

/// 1D 下料优化完整结果
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Cutting1DResult {
    pub usable_stock_length_mm: f64,
    pub total_bars: usize,
    pub total_pieces: usize,
    pub total_stock_length_mm: f64,
    pub total_parts_length_mm: f64,
    pub total_kerf_loss_mm: f64,
    pub total_trim_loss_mm: f64,
    pub total_remnant_mm: f64,
    /// 综合材料利用率（总有效零件长 / 总原材定尺长 * 100%）
    pub utilization_pct: f64,
    pub bars: Vec<StockBarPlan>,
    /// 超长无法下料的告警清单
    pub oversized_warnings: Vec<String>,
    /// 采用的最优策略名称
    pub algorithm_used: String,
}

#[derive(Debug, Clone)]
struct PieceItem {
    label: String,
    length_mm: f64,
    demand_idx: usize,
}

#[derive(Debug, Clone)]
struct Bin {
    items: Vec<PieceItem>,
    parts_sum: f64,
}

impl Bin {
    fn new() -> Self {
        Self {
            items: Vec::new(),
            parts_sum: 0.0,
        }
    }

    /// 计算当前箱内零件所需的最小有效占用长度：sum(L_i) + (k - 1) * kerf
    #[inline]
    fn min_required(&self, kerf: f64) -> f64 {
        if self.items.is_empty() {
            0.0
        } else {
            self.parts_sum + ((self.items.len() - 1) as f64) * kerf
        }
    }

    #[inline]
    fn can_fit(&self, len: f64, usable: f64, kerf: f64) -> bool {
        let extra = if self.items.is_empty() {
            len
        } else {
            len + kerf
        };
        self.min_required(kerf) + extra <= usable + 1e-6
    }

    #[inline]
    fn remaining_for_next(&self, usable: f64, kerf: f64) -> f64 {
        (usable - self.min_required(kerf)).max(0.0)
    }

    fn push(&mut self, item: PieceItem) {
        self.parts_sum += item.length_mm;
        self.items.push(item);
    }
}

/// 执行 1D 型材/管材下料优化（FFD + BFD + 1-move / 1-swap / 2-to-1 局部寻优）
pub fn optimize_1d_cutting(cfg: &Cutting1DConfig, demands: &[BarDemand]) -> Cutting1DResult {
    let stock_len = cfg.stock_length_mm.max(0.0);
    let kerf = cfg.kerf_mm.max(0.0);
    let trim = cfg.trim_mm.max(0.0).min(stock_len);
    let usable = (stock_len - trim).max(0.0);

    let mut warnings = Vec::new();
    let mut items: Vec<PieceItem> = Vec::new();
    const MAX_PIECES_LIMIT: usize = 8000;

    for (d_idx, d) in demands.iter().enumerate() {
        if d.qty == 0 {
            continue;
        }
        if d.length_mm <= 0.0 || !d.length_mm.is_finite() {
            warnings.push(format!("「{}」长度无效 ({:.1} mm)", d.label, d.length_mm));
            continue;
        }
        if d.length_mm > usable + 1e-6 {
            warnings.push(format!(
                "「{}」长度 {:.1} mm 超过单根可用有效定尺 {:.1} mm（原材 {:.1} - 端头 {:.1}）",
                d.label, d.length_mm, usable, stock_len, trim
            ));
            continue;
        }
        let label = if d.label.trim().is_empty() {
            format!("P{}", d_idx + 1)
        } else {
            d.label.trim().to_string()
        };
        for _ in 0..d.qty {
            if items.len() >= MAX_PIECES_LIMIT {
                warnings.push(format!("总件数超过上限 {} 件，已截断后续件数", MAX_PIECES_LIMIT));
                break;
            }
            items.push(PieceItem {
                label: label.clone(),
                length_mm: d.length_mm,
                demand_idx: d_idx,
            });
        }
    }

    if items.is_empty() {
        return Cutting1DResult {
            usable_stock_length_mm: usable,
            oversized_warnings: warnings,
            ..Default::default()
        };
    }

    // 长度降序排列（同长按标签稳定排序）
    items.sort_by(|a, b| {
        b.length_mm
            .total_cmp(&a.length_mm)
            .then_with(|| a.demand_idx.cmp(&b.demand_idx))
    });

    let ffd = pack_ffd(&items, usable, kerf);
    let bfd = pack_bfd(&items, usable, kerf);

    let (mut best_bins, mut algo_name) = if is_better_solution(&bfd, &ffd, usable, kerf) {
        (bfd, "BFD + LocalSearch".to_string())
    } else {
        (ffd, "FFD + LocalSearch".to_string())
    };

    // 局部寻优（仅在合理规模下执行，毫秒级收敛）
    if best_bins.len() > 1 && best_bins.len() <= 300 {
        let improved = local_search_optimize(&mut best_bins, usable, kerf);
        if !improved {
            algo_name = if algo_name.starts_with("BFD") {
                "BFD".to_string()
            } else {
                "FFD".to_string()
            };
        }
    }

    // 按有效利用长度降序排列（最满的放前面，大块可用余料集中放在最后几根）
    best_bins.sort_by(|a, b| {
        b.parts_sum
            .total_cmp(&a.parts_sum)
            .then_with(|| b.items.len().cmp(&a.items.len()))
    });

    let mut bars = Vec::with_capacity(best_bins.len());
    let mut total_parts = 0.0;
    let mut total_kerf = 0.0;
    let mut total_trim = 0.0;
    let mut total_remnant = 0.0;
    let mut total_pieces = 0usize;

    for (idx, mut bin) in best_bins.into_iter().enumerate() {
        bin.items
            .sort_by(|a, b| b.length_mm.total_cmp(&a.length_mm));
        let k = bin.items.len();
        let parts_len = bin.parts_sum;
        let min_req = bin.min_required(kerf);
        let raw_rem = (usable - min_req).max(0.0);

        // 若剩有大于等于 1 刀锯缝的余料，需再切 1 刀截断最后一件；否则归入切缝微差，严格守恒 stock_len
        let (kerf_cuts, kerf_loss, remnant) = if raw_rem >= kerf - 1e-6 && raw_rem > 1e-6 {
            let cuts = k;
            let kloss = (cuts as f64) * kerf;
            let rem = (usable - parts_len - kloss).max(0.0);
            (cuts, kloss, rem)
        } else {
            let cuts = k.saturating_sub(1);
            let kloss = (usable - parts_len).max(0.0);
            (cuts, kloss, 0.0)
        };

        let util = if stock_len > 1e-9 {
            (parts_len / stock_len) * 100.0
        } else {
            0.0
        };

        total_pieces += k;
        total_parts += parts_len;
        total_kerf += kerf_loss;
        total_trim += trim;
        total_remnant += remnant;

        bars.push(StockBarPlan {
            bar_index: idx + 1,
            pieces: bin
                .items
                .into_iter()
                .map(|it| CutPiece {
                    label: it.label,
                    length_mm: it.length_mm,
                    demand_idx: it.demand_idx,
                })
                .collect(),
            parts_length_mm: parts_len,
            kerf_cuts,
            kerf_loss_mm: kerf_loss,
            trim_mm: trim,
            remnant_mm: remnant,
            utilization_pct: util,
        });
    }

    let total_bars = bars.len();
    let total_stock = (total_bars as f64) * stock_len;
    let utilization_pct = if total_stock > 1e-9 {
        (total_parts / total_stock) * 100.0
    } else {
        0.0
    };

    Cutting1DResult {
        usable_stock_length_mm: usable,
        total_bars,
        total_pieces,
        total_stock_length_mm: total_stock,
        total_parts_length_mm: total_parts,
        total_kerf_loss_mm: total_kerf,
        total_trim_loss_mm: total_trim,
        total_remnant_mm: total_remnant,
        utilization_pct,
        bars,
        oversized_warnings: warnings,
        algorithm_used: algo_name,
    }
}

fn pack_ffd(items: &[PieceItem], usable: f64, kerf: f64) -> Vec<Bin> {
    let mut bins: Vec<Bin> = Vec::new();
    for item in items {
        let mut placed = false;
        for bin in &mut bins {
            if bin.can_fit(item.length_mm, usable, kerf) {
                bin.push(item.clone());
                placed = true;
                break;
            }
        }
        if !placed {
            let mut b = Bin::new();
            b.push(item.clone());
            bins.push(b);
        }
    }
    bins
}

fn pack_bfd(items: &[PieceItem], usable: f64, kerf: f64) -> Vec<Bin> {
    let mut bins: Vec<Bin> = Vec::new();
    for item in items {
        let mut best_idx: Option<usize> = None;
        let mut best_left = f64::INFINITY;
        for (i, bin) in bins.iter().enumerate() {
            if bin.can_fit(item.length_mm, usable, kerf) {
                let extra = if bin.items.is_empty() {
                    item.length_mm
                } else {
                    item.length_mm + kerf
                };
                let left = usable - (bin.min_required(kerf) + extra);
                if left < best_left {
                    best_left = left;
                    best_idx = Some(i);
                }
            }
        }
        if let Some(idx) = best_idx {
            bins[idx].push(item.clone());
        } else {
            let mut b = Bin::new();
            b.push(item.clone());
            bins.push(b);
        }
    }
    bins
}

/// 评价函数：原材根数越少越优；根数相同时，余料平方和越大越优（促使余料集中到末根以便二次利用）
fn score_concentration(bins: &[Bin], usable: f64, kerf: f64) -> f64 {
    bins.iter()
        .map(|b| {
            let rem = b.remaining_for_next(usable, kerf);
            rem * rem
        })
        .sum()
}

fn is_better_solution(cand: &[Bin], base: &[Bin], usable: f64, kerf: f64) -> bool {
    if cand.len() != base.len() {
        return cand.len() < base.len();
    }
    score_concentration(cand, usable, kerf) > score_concentration(base, usable, kerf) + 1e-4
}

fn bin_valid_after_sum(parts_sum: f64, count: usize, usable: f64, kerf: f64) -> bool {
    if count == 0 {
        return true;
    }
    parts_sum + ((count - 1) as f64) * kerf <= usable + 1e-6
}

fn bin_rem_sq(parts_sum: f64, count: usize, usable: f64, kerf: f64) -> f64 {
    let req = if count == 0 {
        0.0
    } else {
        parts_sum + ((count - 1) as f64) * kerf
    };
    let rem = (usable - req).max(0.0);
    rem * rem
}

/// 局部搜索：1-move（拆空少件根）+ 1-swap + 2-to-1 swap（降根数或最大化余料集中度）
fn local_search_optimize(bins: &mut Vec<Bin>, usable: f64, kerf: f64) -> bool {
    let mut ever_improved = false;

    for _round in 0..24 {
        let mut changed = false;

        // 1) 1-move：尝试把某件移到另一根（能腾空整根或提升余料集中度）
        'move_loop: for i in 0..bins.len() {
            for idx_a in 0..bins[i].items.len() {
                let len_a = bins[i].items[idx_a].length_mm;
                let cur_score = bin_rem_sq(bins[i].parts_sum, bins[i].items.len(), usable, kerf);
                for j in 0..bins.len() {
                    if i == j {
                        continue;
                    }
                    if !bins[j].can_fit(len_a, usable, kerf) {
                        continue;
                    }
                    let old_pair =
                        cur_score + bin_rem_sq(bins[j].parts_sum, bins[j].items.len(), usable, kerf);
                    let new_i_cnt = bins[i].items.len() - 1;
                    let new_i_sum = bins[i].parts_sum - len_a;
                    let new_j_cnt = bins[j].items.len() + 1;
                    let new_j_sum = bins[j].parts_sum + len_a;
                    let empties_bin = new_i_cnt == 0;
                    let new_pair = bin_rem_sq(new_i_sum, new_i_cnt, usable, kerf)
                        + bin_rem_sq(new_j_sum, new_j_cnt, usable, kerf);

                    if empties_bin || new_pair > old_pair + 1e-3 {
                        let item = bins[i].items.remove(idx_a);
                        bins[i].parts_sum -= item.length_mm;
                        bins[j].push(item);
                        if bins[i].items.is_empty() {
                            bins.remove(i);
                        }
                        changed = true;
                        ever_improved = true;
                        break 'move_loop;
                    }
                }
            }
        }
        if changed {
            continue;
        }

        // 2) 1-swap：交换两根原材各 1 件以进一步集中余料
        'swap1_loop: for i in 0..bins.len() {
            for j in (i + 1)..bins.len() {
                let old_pair = bin_rem_sq(bins[i].parts_sum, bins[i].items.len(), usable, kerf)
                    + bin_rem_sq(bins[j].parts_sum, bins[j].items.len(), usable, kerf);
                let ni = bins[i].items.len();
                let nj = bins[j].items.len();

                for ia in 0..ni {
                    let la = bins[i].items[ia].length_mm;
                    for jb in 0..nj {
                        let lb = bins[j].items[jb].length_mm;
                        if (la - lb).abs() < 1e-4 {
                            continue;
                        }
                        let new_si = bins[i].parts_sum - la + lb;
                        let new_sj = bins[j].parts_sum - lb + la;
                        if !bin_valid_after_sum(new_si, ni, usable, kerf)
                            || !bin_valid_after_sum(new_sj, nj, usable, kerf)
                        {
                            continue;
                        }
                        let new_pair = bin_rem_sq(new_si, ni, usable, kerf)
                            + bin_rem_sq(new_sj, nj, usable, kerf);
                        if new_pair > old_pair + 1e-2 {
                            let item_a = bins[i].items[ia].clone();
                            let item_b = bins[j].items[jb].clone();
                            bins[i].items[ia] = item_b;
                            bins[j].items[jb] = item_a;
                            bins[i].parts_sum = new_si;
                            bins[j].parts_sum = new_sj;
                            changed = true;
                            ever_improved = true;
                            break 'swap1_loop;
                        }
                    }
                }
            }
        }
        if changed {
            continue;
        }

        // 3) 2-to-1 swap：把 A 根的 2 件换 B 根的 1 件，常可突破纯贪心瓶颈
        'swap21_loop: for i in 0..bins.len() {
            if bins[i].items.len() < 2 || bins[i].items.len() > 16 {
                continue;
            }
            for j in 0..bins.len() {
                if i == j || bins[j].items.len() > 16 {
                    continue;
                }
                let ni = bins[i].items.len();
                let nj = bins[j].items.len();
                let old_pair = bin_rem_sq(bins[i].parts_sum, ni, usable, kerf)
                    + bin_rem_sq(bins[j].parts_sum, nj, usable, kerf);

                for a1 in 0..ni {
                    for a2 in (a1 + 1)..ni {
                        let sum_a = bins[i].items[a1].length_mm + bins[i].items[a2].length_mm;
                        for b1 in 0..nj {
                            let len_b = bins[j].items[b1].length_mm;
                            let new_si = bins[i].parts_sum - sum_a + len_b;
                            let new_sj = bins[j].parts_sum - len_b + sum_a;
                            let new_ni = ni - 1;
                            let new_nj = nj + 1;
                            if !bin_valid_after_sum(new_si, new_ni, usable, kerf)
                                || !bin_valid_after_sum(new_sj, new_nj, usable, kerf)
                            {
                                continue;
                            }
                            let new_pair = bin_rem_sq(new_si, new_ni, usable, kerf)
                                + bin_rem_sq(new_sj, new_nj, usable, kerf);
                            if new_pair > old_pair + 1e-2 {
                                let it_a2 = bins[i].items.remove(a2);
                                let it_a1 = bins[i].items.remove(a1);
                                let it_b1 = bins[j].items.remove(b1);
                                bins[i].items.push(it_b1);
                                bins[j].items.push(it_a1);
                                bins[j].items.push(it_a2);
                                bins[i].parts_sum = new_si;
                                bins[j].parts_sum = new_sj;
                                changed = true;
                                ever_improved = true;
                                break 'swap21_loop;
                            }
                        }
                    }
                }
            }
        }

        if !changed {
            break;
        }
    }

    ever_improved
}
