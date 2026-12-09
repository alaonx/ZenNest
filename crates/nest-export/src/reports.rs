use std::path::Path;

use nest_core::{
    BatchQuoteSummary, Cutting1DConfig, Cutting1DResult, PartAnalysis, PartQuote, PricingParams,
    WeightBillingMode,
};
use thiserror::Error;

use crate::xlsx::{Cell, CellStyle, Sheet, Workbook};

#[derive(Debug, Error)]
pub enum ExportError {
    #[error("写入导出文件失败: {0}")]
    Io(#[from] std::io::Error),
}

/// 导出报价单时的单个零件行视图
pub struct QuoteExportItem<'a> {
    pub part_name: &'a str,
    pub analysis: &'a PartAnalysis,
    pub quote: &'a PartQuote,
}

/// 生成钣金/激光核价报价单 `.xlsx` 字节流（多工作表：报价汇总 + 工艺质检明细）
pub fn build_sheet_quote_xlsx_bytes(
    items: &[QuoteExportItem<'_>],
    summary: &BatchQuoteSummary,
    params: &PricingParams,
) -> Vec<u8> {
    let mut wb = Workbook::new();

    // Sheet 1: 报价汇总
    let mut s1 = Sheet::new("钣金激光核价汇总");
    s1.add_row(vec![
        Cell::text("序号", CellStyle::Header),
        Cell::text("零件文件名", CellStyle::Header),
        Cell::text("工艺状态", CellStyle::Header),
        Cell::text("材质", CellStyle::Header),
        Cell::text("板厚(mm)", CellStyle::Header),
        Cell::text("外包宽(mm)", CellStyle::Header),
        Cell::text("外包高(mm)", CellStyle::Header),
        Cell::text("有效切长(m)", CellStyle::Header),
        Cell::text("穿孔数", CellStyle::Header),
        Cell::text("单件净重(kg)", CellStyle::Header),
        Cell::text("单件毛重(kg)", CellStyle::Header),
        Cell::text("材料费(元)", CellStyle::Header),
        Cell::text("切割费(元)", CellStyle::Header),
        Cell::text("穿孔费(元)", CellStyle::Header),
        Cell::text("附加费(元)", CellStyle::Header),
        Cell::text("单件总价(元)", CellStyle::Header),
        Cell::text("件数", CellStyle::Header),
        Cell::text("批量小计(元)", CellStyle::Header),
    ]);

    for (idx, item) in items.iter().enumerate() {
        let a = item.analysis;
        let q = item.quote;
        let (status_txt, status_style) = if a.has_issues() {
            (format!("告警 ({}项)", a.issue_count()), CellStyle::StatusAlert)
        } else {
            ("正常".to_string(), CellStyle::StatusOk)
        };
        s1.add_row(vec![
            Cell::num((idx + 1) as f64, CellStyle::Int),
            Cell::text(item.part_name, CellStyle::Normal),
            Cell::text(status_txt, status_style),
            Cell::text(&params.material_name, CellStyle::Normal),
            Cell::num(params.thickness_mm, CellStyle::Dec2),
            Cell::num(a.bbox_w_mm, CellStyle::Dec2),
            Cell::num(a.bbox_h_mm, CellStyle::Dec2),
            Cell::num(a.effective_cut_length_mm / 1000.0, CellStyle::Dec3),
            Cell::num(a.pierce_count as f64, CellStyle::Int),
            Cell::num(q.net_weight_kg, CellStyle::Dec3),
            Cell::num(q.gross_weight_kg, CellStyle::Dec3),
            Cell::num(q.material_cost, CellStyle::Dec2),
            Cell::num(q.cutting_cost, CellStyle::Dec2),
            Cell::num(q.pierce_cost, CellStyle::Dec2),
            Cell::num(q.setup_cost, CellStyle::Dec2),
            Cell::num(q.unit_price, CellStyle::Dec2),
            Cell::num(q.qty as f64, CellStyle::Int),
            Cell::num(q.batch_total, CellStyle::Dec2),
        ]);
    }

    let billing_label = match params.billing_mode {
        WeightBillingMode::GrossRect => "计料: 毛坯矩形重",
        WeightBillingMode::NetArea => "计料: 零件净面积重",
    };
    s1.add_row(vec![
        Cell::text("合计", CellStyle::TotalText),
        Cell::text(format!("共 {} 种零件 ({})", summary.part_types, billing_label), CellStyle::TotalText),
        Cell::empty(CellStyle::TotalText),
        Cell::empty(CellStyle::TotalText),
        Cell::empty(CellStyle::TotalText),
        Cell::empty(CellStyle::TotalText),
        Cell::empty(CellStyle::TotalText),
        Cell::num(summary.total_cut_length_m, CellStyle::TotalDec2),
        Cell::num(summary.total_pierces as f64, CellStyle::TotalText),
        Cell::num(summary.total_net_weight_kg, CellStyle::TotalDec2),
        Cell::num(summary.total_gross_weight_kg, CellStyle::TotalDec2),
        Cell::num(summary.total_material_cost, CellStyle::TotalDec2),
        Cell::num(summary.total_cutting_cost, CellStyle::TotalDec2),
        Cell::num(summary.total_pierce_cost, CellStyle::TotalDec2),
        Cell::num(summary.total_setup_cost, CellStyle::TotalDec2),
        Cell::empty(CellStyle::TotalText),
        Cell::num(summary.total_qty as f64, CellStyle::TotalText),
        Cell::num(summary.grand_total, CellStyle::TotalDec2),
    ]);
    wb.add_sheet(s1);

    // Sheet 2: 工艺质检缺陷明细
    let mut s2 = Sheet::new("工艺质检缺陷明细");
    s2.add_row(vec![
        Cell::text("零件文件名", CellStyle::Header),
        Cell::text("缺陷类型", CellStyle::Header),
        Cell::text("所在图层", CellStyle::Header),
        Cell::text("X 坐标(mm)", CellStyle::Header),
        Cell::text("Y 坐标(mm)", CellStyle::Header),
        Cell::text("缺陷长度/说明", CellStyle::Header),
    ]);

    let mut defect_rows = 0usize;
    for item in items {
        let a = item.analysis;
        for ep in &a.open_endpoints {
            defect_rows += 1;
            s2.add_row(vec![
                Cell::text(item.part_name, CellStyle::Normal),
                Cell::text("开放轮廓断点", CellStyle::StatusAlert),
                Cell::text(&ep.layer_name, CellStyle::Normal),
                Cell::num(ep.pos[0], CellStyle::Dec3),
                Cell::num(ep.pos[1], CellStyle::Dec3),
                Cell::text("端点未闭合（度数=1）", CellStyle::Normal),
            ]);
        }
        for dup in &a.duplicate_defects {
            defect_rows += 1;
            s2.add_row(vec![
                Cell::text(item.part_name, CellStyle::Normal),
                Cell::text("重复/重叠线段", CellStyle::StatusAlert),
                Cell::text(&dup.layer_name, CellStyle::Normal),
                Cell::num(dup.center[0], CellStyle::Dec3),
                Cell::num(dup.center[1], CellStyle::Dec3),
                Cell::text(format!("重叠长度 {:.3} mm", dup.overlap_length_mm), CellStyle::Normal),
            ]);
        }
        for m in &a.micro_defects {
            defect_rows += 1;
            s2.add_row(vec![
                Cell::text(item.part_name, CellStyle::Normal),
                Cell::text("微碎线", CellStyle::StatusAlert),
                Cell::text(&m.layer_name, CellStyle::Normal),
                Cell::num(m.center[0], CellStyle::Dec3),
                Cell::num(m.center[1], CellStyle::Dec3),
                Cell::text(format!("片段长度 {:.4} mm", m.length_mm), CellStyle::Normal),
            ]);
        }
    }
    if defect_rows == 0 {
        s2.add_row(vec![
            Cell::text("全部零件", CellStyle::Normal),
            Cell::text("全部通过", CellStyle::StatusOk),
            Cell::text("-", CellStyle::Normal),
            Cell::empty(CellStyle::Normal),
            Cell::empty(CellStyle::Normal),
            Cell::text("未检出开放断点、重复线段或微碎线", CellStyle::Normal),
        ]);
    }
    wb.add_sheet(s2);

    wb.to_xlsx_bytes()
}

pub fn export_sheet_quote_xlsx(
    path: &Path,
    items: &[QuoteExportItem<'_>],
    summary: &BatchQuoteSummary,
    params: &PricingParams,
) -> Result<(), ExportError> {
    let bytes = build_sheet_quote_xlsx_bytes(items, summary, params);
    std::fs::write(path, bytes)?;
    Ok(())
}

/// 生成钣金/激光核价报价单 UTF-8 with BOM `.csv` 字节流
pub fn build_sheet_quote_csv_bytes(
    items: &[QuoteExportItem<'_>],
    summary: &BatchQuoteSummary,
    params: &PricingParams,
) -> Vec<u8> {
    let mut csv = String::with_capacity(2048);
    csv.push_str(
        "序号,零件文件名,工艺状态,材质,板厚(mm),外包宽(mm),外包高(mm),有效切长(m),穿孔数,单件净重(kg),单件毛重(kg),材料费(元),切割费(元),穿孔费(元),附加费(元),单件总价(元),件数,批量小计(元)\r\n",
    );

    for (idx, item) in items.iter().enumerate() {
        let a = item.analysis;
        let q = item.quote;
        let status = if a.has_issues() {
            format!("告警({}项)", a.issue_count())
        } else {
            "正常".to_string()
        };
        let row = [
            (idx + 1).to_string(),
            csv_escape(item.part_name),
            csv_escape(&status),
            csv_escape(&params.material_name),
            format!("{:.2}", params.thickness_mm),
            format!("{:.2}", a.bbox_w_mm),
            format!("{:.2}", a.bbox_h_mm),
            format!("{:.3}", a.effective_cut_length_mm / 1000.0),
            a.pierce_count.to_string(),
            format!("{:.3}", q.net_weight_kg),
            format!("{:.3}", q.gross_weight_kg),
            format!("{:.2}", q.material_cost),
            format!("{:.2}", q.cutting_cost),
            format!("{:.2}", q.pierce_cost),
            format!("{:.2}", q.setup_cost),
            format!("{:.2}", q.unit_price),
            q.qty.to_string(),
            format!("{:.2}", q.batch_total),
        ];
        csv.push_str(&row.join(","));
        csv.push_str("\r\n");
    }

    let total_row = [
        "合计".to_string(),
        csv_escape(&format!("共 {} 种零件", summary.part_types)),
        String::new(),
        String::new(),
        String::new(),
        String::new(),
        String::new(),
        format!("{:.3}", summary.total_cut_length_m),
        summary.total_pierces.to_string(),
        format!("{:.3}", summary.total_net_weight_kg),
        format!("{:.3}", summary.total_gross_weight_kg),
        format!("{:.2}", summary.total_material_cost),
        format!("{:.2}", summary.total_cutting_cost),
        format!("{:.2}", summary.total_pierce_cost),
        format!("{:.2}", summary.total_setup_cost),
        String::new(),
        summary.total_qty.to_string(),
        format!("{:.2}", summary.grand_total),
    ];
    csv.push_str(&total_row.join(","));
    csv.push_str("\r\n");

    let mut out = Vec::with_capacity(3 + csv.len());
    out.extend_from_slice(&[0xEF, 0xBB, 0xBF]); // UTF-8 BOM，确保 Excel 直接双击打开不乱码
    out.extend_from_slice(csv.as_bytes());
    out
}

pub fn export_sheet_quote_csv(
    path: &Path,
    items: &[QuoteExportItem<'_>],
    summary: &BatchQuoteSummary,
    params: &PricingParams,
) -> Result<(), ExportError> {
    let bytes = build_sheet_quote_csv_bytes(items, summary, params);
    std::fs::write(path, bytes)?;
    Ok(())
}

/// 生成 1D 型材下料优化单 `.xlsx` 字节流（双工作表：逐根排版方案 + 原材汇总指标）
pub fn build_cutting_1d_xlsx_bytes(cfg: &Cutting1DConfig, result: &Cutting1DResult) -> Vec<u8> {
    let mut wb = Workbook::new();

    // Sheet 1: 逐根排料方案
    let mut s1 = Sheet::new("1D型材下料方案");
    s1.add_row(vec![
        Cell::text("原材编号", CellStyle::Header),
        Cell::text("件数", CellStyle::Header),
        Cell::text("切割排料段明细(mm)", CellStyle::Header),
        Cell::text("有效零件长(mm)", CellStyle::Header),
        Cell::text("锯缝损耗(mm)", CellStyle::Header),
        Cell::text("端头余量(mm)", CellStyle::Header),
        Cell::text("剩余余料(mm)", CellStyle::Header),
        Cell::text("单根利用率", CellStyle::Header),
    ]);

    for bar in &result.bars {
        let seg_desc: Vec<String> = bar
            .pieces
            .iter()
            .map(|p| format!("{} ({:.1})", p.label, p.length_mm))
            .collect();
        s1.add_row(vec![
            Cell::text(format!("#{}", bar.bar_index), CellStyle::Normal),
            Cell::num(bar.pieces.len() as f64, CellStyle::Int),
            Cell::text(seg_desc.join("  +  "), CellStyle::Normal),
            Cell::num(bar.parts_length_mm, CellStyle::Dec2),
            Cell::num(bar.kerf_loss_mm, CellStyle::Dec2),
            Cell::num(bar.trim_mm, CellStyle::Dec2),
            Cell::num(bar.remnant_mm, CellStyle::Dec2),
            Cell::num(bar.utilization_pct / 100.0, CellStyle::Percent),
        ]);
    }

    s1.add_row(vec![
        Cell::text("合计", CellStyle::TotalText),
        Cell::num(result.total_pieces as f64, CellStyle::TotalText),
        Cell::text(
            format!("共需 {} 根定尺 {:.0} mm 原材", result.total_bars, cfg.stock_length_mm),
            CellStyle::TotalText,
        ),
        Cell::num(result.total_parts_length_mm, CellStyle::TotalDec2),
        Cell::num(result.total_kerf_loss_mm, CellStyle::TotalDec2),
        Cell::num(result.total_trim_loss_mm, CellStyle::TotalDec2),
        Cell::num(result.total_remnant_mm, CellStyle::TotalDec2),
        Cell::num(result.utilization_pct / 100.0, CellStyle::Percent),
    ]);
    wb.add_sheet(s1);

    // Sheet 2: 参数与汇总指标
    let mut s2 = Sheet::new("下料参数与汇总");
    s2.add_row(vec![
        Cell::text("指标项", CellStyle::Header),
        Cell::text("数值", CellStyle::Header),
        Cell::text("单位/说明", CellStyle::Header),
    ]);
    s2.add_row(vec![
        Cell::text("原材定尺长度", CellStyle::Normal),
        Cell::num(cfg.stock_length_mm, CellStyle::Dec2),
        Cell::text("mm", CellStyle::Normal),
    ]);
    s2.add_row(vec![
        Cell::text("锯缝宽度 (Kerf)", CellStyle::Normal),
        Cell::num(cfg.kerf_mm, CellStyle::Dec2),
        Cell::text("mm", CellStyle::Normal),
    ]);
    s2.add_row(vec![
        Cell::text("料头+料尾不可用余量", CellStyle::Normal),
        Cell::num(cfg.trim_mm, CellStyle::Dec2),
        Cell::text("mm", CellStyle::Normal),
    ]);
    s2.add_row(vec![
        Cell::text("总需原材根数", CellStyle::TotalText),
        Cell::num(result.total_bars as f64, CellStyle::TotalText),
        Cell::text("根", CellStyle::TotalText),
    ]);
    s2.add_row(vec![
        Cell::text("综合材料利用率", CellStyle::TotalText),
        Cell::num(result.utilization_pct / 100.0, CellStyle::Percent),
        Cell::text(&result.algorithm_used, CellStyle::TotalText),
    ]);
    wb.add_sheet(s2);

    wb.to_xlsx_bytes()
}

pub fn export_cutting_1d_xlsx(
    path: &Path,
    cfg: &Cutting1DConfig,
    result: &Cutting1DResult,
) -> Result<(), ExportError> {
    let bytes = build_cutting_1d_xlsx_bytes(cfg, result);
    std::fs::write(path, bytes)?;
    Ok(())
}

/// 生成 1D 型材下料优化单 UTF-8 with BOM `.csv` 字节流
pub fn build_cutting_1d_csv_bytes(cfg: &Cutting1DConfig, result: &Cutting1DResult) -> Vec<u8> {
    let mut csv = String::with_capacity(2048);
    csv.push_str(
        "原材编号,件数,切割排料段明细(mm),有效零件长(mm),锯缝损耗(mm),端头余量(mm),剩余余料(mm),单根利用率(%)\r\n",
    );

    for bar in &result.bars {
        let seg_desc: Vec<String> = bar
            .pieces
            .iter()
            .map(|p| format!("{}({:.1})", p.label, p.length_mm))
            .collect();
        let row = [
            format!("#{}", bar.bar_index),
            bar.pieces.len().to_string(),
            csv_escape(&seg_desc.join(" + ")),
            format!("{:.2}", bar.parts_length_mm),
            format!("{:.2}", bar.kerf_loss_mm),
            format!("{:.2}", bar.trim_mm),
            format!("{:.2}", bar.remnant_mm),
            format!("{:.2}", bar.utilization_pct),
        ];
        csv.push_str(&row.join(","));
        csv.push_str("\r\n");
    }

    let summary_row = [
        "合计".to_string(),
        result.total_pieces.to_string(),
        csv_escape(&format!(
            "原材定尺 {:.0} mm x {} 根 (锯缝 {:.1} mm, 端头 {:.1} mm)",
            cfg.stock_length_mm, result.total_bars, cfg.kerf_mm, cfg.trim_mm
        )),
        format!("{:.2}", result.total_parts_length_mm),
        format!("{:.2}", result.total_kerf_loss_mm),
        format!("{:.2}", result.total_trim_loss_mm),
        format!("{:.2}", result.total_remnant_mm),
        format!("{:.2}", result.utilization_pct),
    ];
    csv.push_str(&summary_row.join(","));
    csv.push_str("\r\n");

    let mut out = Vec::with_capacity(3 + csv.len());
    out.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
    out.extend_from_slice(csv.as_bytes());
    out
}

pub fn export_cutting_1d_csv(
    path: &Path,
    cfg: &Cutting1DConfig,
    result: &Cutting1DResult,
) -> Result<(), ExportError> {
    let bytes = build_cutting_1d_csv_bytes(cfg, result);
    std::fs::write(path, bytes)?;
    Ok(())
}

/// 标准 RFC 4180 CSV 字段转义（包含逗号、双引号、回车或换行时自动包裹双引号并倍增内部引号）
pub fn csv_escape(field: &str) -> String {
    if field.contains([',', '"', '\r', '\n']) {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_string()
    }
}
