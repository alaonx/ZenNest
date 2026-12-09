use serde::{Deserialize, Serialize};

use crate::model::PartAnalysis;

/// 内置常用钣金材质预设
#[derive(Debug, Clone, Copy)]
pub struct MaterialPreset {
    pub id: &'static str,
    pub name_zh: &'static str,
    pub name_en: &'static str,
    /// 密度 (g/cm³)
    pub density_g_cm3: f64,
    /// 参考板材单价 (元/kg)
    pub ref_price_per_kg: f64,
    /// 典型参考激光切割单价 (元/m, 以 2~3mm 碳钢基准参考)
    pub ref_cut_price_per_m: f64,
}

pub const MATERIAL_PRESETS: &[MaterialPreset] = &[
    MaterialPreset {
        id: "Q235",
        name_zh: "Q235 碳钢",
        name_en: "Q235 Carbon Steel",
        density_g_cm3: 7.85,
        ref_price_per_kg: 5.2,
        ref_cut_price_per_m: 1.8,
    },
    MaterialPreset {
        id: "SUS304",
        name_zh: "304 不锈钢",
        name_en: "304 Stainless Steel",
        density_g_cm3: 7.93,
        ref_price_per_kg: 16.5,
        ref_cut_price_per_m: 2.5,
    },
    MaterialPreset {
        id: "SUS316",
        name_zh: "316 不锈钢",
        name_en: "316 Stainless Steel",
        density_g_cm3: 7.98,
        ref_price_per_kg: 24.0,
        ref_cut_price_per_m: 2.8,
    },
    MaterialPreset {
        id: "AL5052",
        name_zh: "5052 铝合金",
        name_en: "5052 Aluminum",
        density_g_cm3: 2.68,
        ref_price_per_kg: 23.5,
        ref_cut_price_per_m: 2.6,
    },
    MaterialPreset {
        id: "AL6061",
        name_zh: "6061 铝合金",
        name_en: "6061 Aluminum",
        density_g_cm3: 2.70,
        ref_price_per_kg: 25.0,
        ref_cut_price_per_m: 2.6,
    },
    MaterialPreset {
        id: "H62",
        name_zh: "H62 黄铜",
        name_en: "H62 Brass",
        density_g_cm3: 8.50,
        ref_price_per_kg: 58.0,
        ref_cut_price_per_m: 3.5,
    },
    MaterialPreset {
        id: "SGCC",
        name_zh: "SGCC 镀锌板",
        name_en: "SGCC Galvanized",
        density_g_cm3: 7.85,
        ref_price_per_kg: 5.8,
        ref_cut_price_per_m: 1.9,
    },
];

/// 计料模式（毛坯外包矩形计重 vs 零件净面积计重）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum WeightBillingMode {
    /// 按外包毛坯矩形重量计材料费（钣金厂常用报价标准，已隐含基础废料）
    #[default]
    GrossRect,
    /// 按净面积重量计材料费（适用于已共边/紧凑排料场景）
    NetArea,
}

/// 激光钣金核价参数
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PricingParams {
    pub material_id: String,
    pub material_name: String,
    /// 材质密度 (g/cm³)
    pub density_g_cm3: f64,
    /// 板厚 (mm)
    pub thickness_mm: f64,
    /// 板材单价 (元/kg)
    pub material_price_per_kg: f64,
    /// 激光切割单价 (元/m)
    pub cut_price_per_m: f64,
    /// 激光穿孔单价 (元/次)
    pub pierce_price: f64,
    /// 单件开机/上下料工艺附加费 (元/件)
    pub setup_fee_per_part: f64,
    /// 计料方式
    pub billing_mode: WeightBillingMode,
}

impl Default for PricingParams {
    fn default() -> Self {
        let p = &MATERIAL_PRESETS[0];
        Self {
            material_id: p.id.to_string(),
            material_name: p.name_zh.to_string(),
            density_g_cm3: p.density_g_cm3,
            thickness_mm: 3.0,
            material_price_per_kg: p.ref_price_per_kg,
            cut_price_per_m: p.ref_cut_price_per_m,
            pierce_price: 0.15,
            setup_fee_per_part: 1.0,
            billing_mode: WeightBillingMode::GrossRect,
        }
    }
}

impl PricingParams {
    pub fn apply_preset(&mut self, preset: &MaterialPreset, english: bool) {
        self.material_id = preset.id.to_string();
        self.material_name = if english {
            preset.name_en.to_string()
        } else {
            preset.name_zh.to_string()
        };
        self.density_g_cm3 = preset.density_g_cm3;
        self.material_price_per_kg = preset.ref_price_per_kg;
        self.cut_price_per_m = preset.ref_cut_price_per_m;
    }
}

/// 单件核价明细结果
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PartQuote {
    pub qty: u32,
    pub net_weight_kg: f64,
    pub gross_weight_kg: f64,
    pub billing_weight_kg: f64,
    pub material_cost: f64,
    pub cutting_cost: f64,
    pub pierce_cost: f64,
    pub setup_cost: f64,
    pub unit_price: f64,
    pub batch_total: f64,
}

/// 批量零件报价汇总
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BatchQuoteSummary {
    pub part_types: usize,
    pub total_qty: u32,
    pub total_net_weight_kg: f64,
    pub total_gross_weight_kg: f64,
    pub total_cut_length_m: f64,
    pub total_pierces: u64,
    pub total_material_cost: f64,
    pub total_cutting_cost: f64,
    pub total_pierce_cost: f64,
    pub total_setup_cost: f64,
    pub grand_total: f64,
}

/// 计算单件工艺算量与报价明细
pub fn calculate_part_quote(analysis: &PartAnalysis, params: &PricingParams, qty: u32) -> PartQuote {
    // 1 mm³ * (density g/cm³) = density * 1e-6 kg
    let factor = params.thickness_mm.max(0.0) * params.density_g_cm3.max(0.0) * 1e-6;
    let net_weight_kg = analysis.net_area_mm2.max(0.0) * factor;
    let gross_weight_kg = analysis.gross_area_mm2.max(0.0) * factor;
    let billing_weight_kg = match params.billing_mode {
        WeightBillingMode::GrossRect => gross_weight_kg,
        WeightBillingMode::NetArea => {
            if net_weight_kg > 1e-9 {
                net_weight_kg
            } else {
                gross_weight_kg
            }
        }
    };

    let material_cost = billing_weight_kg * params.material_price_per_kg.max(0.0);
    let cutting_cost =
        (analysis.effective_cut_length_mm.max(0.0) / 1000.0) * params.cut_price_per_m.max(0.0);
    let pierce_cost = (analysis.pierce_count as f64) * params.pierce_price.max(0.0);
    let setup_cost = params.setup_fee_per_part.max(0.0);
    let unit_price = material_cost + cutting_cost + pierce_cost + setup_cost;
    let batch_total = unit_price * (qty as f64);

    PartQuote {
        qty,
        net_weight_kg,
        gross_weight_kg,
        billing_weight_kg,
        material_cost,
        cutting_cost,
        pierce_cost,
        setup_cost,
        unit_price,
        batch_total,
    }
}

/// 汇总全批零件报价
pub fn summarize_batch_quotes(items: &[(&PartAnalysis, &PartQuote)]) -> BatchQuoteSummary {
    let mut sum = BatchQuoteSummary {
        part_types: items.len(),
        ..Default::default()
    };
    for (analysis, q) in items {
        let qf = q.qty as f64;
        sum.total_qty = sum.total_qty.saturating_add(q.qty);
        sum.total_net_weight_kg += q.net_weight_kg * qf;
        sum.total_gross_weight_kg += q.gross_weight_kg * qf;
        sum.total_cut_length_m += (analysis.effective_cut_length_mm / 1000.0) * qf;
        sum.total_pierces = sum
            .total_pierces
            .saturating_add((analysis.pierce_count as u64).saturating_mul(q.qty as u64));
        sum.total_material_cost += q.material_cost * qf;
        sum.total_cutting_cost += q.cutting_cost * qf;
        sum.total_pierce_cost += q.pierce_cost * qf;
        sum.total_setup_cost += q.setup_cost * qf;
        sum.grand_total += q.batch_total;
    }
    sum
}
