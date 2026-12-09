pub mod cutting_1d;
pub mod demo;
pub mod dxf_loader;
pub mod inspect;
pub mod model;
pub mod pricing;
pub mod project;
pub mod proxy;

pub use cutting_1d::{
    BarDemand, CutPiece, Cutting1DConfig, Cutting1DResult, StockBarPlan, optimize_1d_cutting,
};
pub use demo::{DemoPartSpec, MiniDxfBuilder, builtin_demo_1d_demands, builtin_demo_parts};
pub use dxf_loader::{
    is_auxiliary_layer_name, is_non_solid_linetype, load_part_from_dxf_str, load_part_from_file,
};
pub use inspect::{analyze_part, point_in_polygon, polygon_signed_area};
pub use model::{
    ContourLoop, CoreError, DefectFocusItem, DefectKind, DrawingUnit, DuplicateDefect,
    InspectConfig, LayerEntry, MicroDefect, OpenChain, OpenEndpointDefect, PartAnalysis,
    PartContour, RawPartGeometry, RawSegment,
};
pub use pricing::{
    BatchQuoteSummary, MATERIAL_PRESETS, MaterialPreset, PartQuote, PricingParams,
    WeightBillingMode, calculate_part_quote, summarize_batch_quotes,
};
pub use project::{PROJECT_FORMAT_VERSION, SavedPartEntry, ZenNestProject};

#[cfg(test)]
mod tests {
    use std::f64::consts::PI;

    use super::*;

    #[test]
    fn test_dxf_exact_geometry_net_area_and_defects() {
        // 构造 100x80 外框 + 半径 10 内圆孔 + 1 条 50mm 重线 + 1 条 0.10mm 微碎线 + 1 条 10mm 开放线（2 断点）
        let mut b = MiniDxfBuilder::new();
        b.add_rect("CUT", 0.0, 0.0, 100.0, 80.0);
        b.add_circle("CUT", 50.0, 40.0, 10.0);
        // 与底边部分共线重叠 50mm
        b.add_line("CUT", 10.0, 0.0, 60.0, 0.0);
        // 独立微碎线 0.10mm（孤立，会同时形成 2 个断点，测微碎线和断口）
        b.add_line("CUT", 15.0, 15.0, 15.10, 15.0);
        // 辅助图层不应参与计算
        b.add_line("DIM", -50.0, -50.0, 200.0, 200.0);

        let dxf = b.finish();
        let raw = load_part_from_dxf_str("test_part.dxf", &dxf).expect("DXF 应成功解析");
        assert_eq!(raw.detected_unit, DrawingUnit::Millimeters);

        let active_layers = raw.default_active_layers();
        // 验证 DIM 图层默认被排除
        let dim_idx = raw
            .layers
            .iter()
            .position(|l| l.name.eq_ignore_ascii_case("DIM"))
            .expect("应识别 DIM 图层");
        assert!(!active_layers[dim_idx], "DIM 辅助层默认应排除");

        let cfg = InspectConfig::default();
        let res = analyze_part(&raw, &active_layers, None, &cfg);

        // 1. 外包尺寸误差 < 0.01 mm
        assert!((res.bbox_w_mm - 100.0).abs() < 0.01, "bbox_w={}", res.bbox_w_mm);
        assert!((res.bbox_h_mm - 80.0).abs() < 0.01, "bbox_h={}", res.bbox_h_mm);
        assert!((res.gross_area_mm2 - 8000.0).abs() < 0.1);

        // 2. 精确检出重线、微碎线、断点
        assert_eq!(res.duplicate_defects.len(), 1, "应检出 1 处重线");
        assert!(
            (res.duplicate_overlap_length_mm - 50.0).abs() < 0.05,
            "重线长度应约 50mm，实际 {}",
            res.duplicate_overlap_length_mm
        );
        assert_eq!(res.micro_defects.len(), 1, "应检出 1 处微碎线（且圆孔离散段不误报）");
        assert!((res.micro_defects[0].length_mm - 0.10).abs() < 1e-4);
        assert_eq!(res.open_endpoints.len(), 2, "孤立微碎线两端应检出 2 个断点");

        // 3. 切割总长误差 < 0.5%（去重后 = 矩形周长 360 + 圆周长 2*pi*10 + 0.10）
        let expected_cut_len = 360.0 + 2.0 * PI * 10.0 + 0.10;
        let rel_len_err = (res.effective_cut_length_mm - expected_cut_len).abs() / expected_cut_len;
        assert!(
            rel_len_err < 0.005,
            "有效切割长误差过大: got {}, expected {}",
            res.effective_cut_length_mm,
            expected_cut_len
        );

        // 4. 净面积（外框 8000 - 内圆孔 pi*100）误差 < 1%
        let expected_net_area = 8000.0 - PI * 100.0;
        let rel_area_err = (res.net_area_mm2 - expected_net_area).abs() / expected_net_area;
        assert!(
            rel_area_err < 0.01,
            "净面积误差过大: got {}, expected {}",
            res.net_area_mm2,
            expected_net_area
        );
        assert_eq!(res.outer_loop_count, 1);
        assert_eq!(res.inner_hole_count, 1);
        assert_eq!(res.part_contours.len(), 1);
        assert_eq!(res.part_contours[0].holes.len(), 1);
    }

    #[test]
    fn test_open_gap_detection_and_triple_duplicate_no_overdeduct() {
        let mut b = MiniDxfBuilder::new();
        // 开放矩形（顶边留 1.0mm 断口）
        b.add_line("0", 0.0, 0.0, 100.0, 0.0);
        b.add_line("0", 100.0, 0.0, 100.0, 50.0);
        b.add_line("0", 100.0, 50.0, 51.0, 50.0);
        b.add_line("0", 50.0, 50.0, 0.0, 50.0);
        b.add_line("0", 0.0, 50.0, 0.0, 0.0);
        // 在底边叠加两条完全相同的重线（共 3 重线，去重后底边只应保留 100mm，扣除 200mm）
        b.add_line("0", 0.0, 0.0, 100.0, 0.0);
        b.add_line("0", 100.0, 0.0, 0.0, 0.0);

        let raw = load_part_from_dxf_str("open_triple.dxf", &b.finish()).unwrap();
        let active = raw.default_active_layers();
        let res = analyze_part(&raw, &active, None, &InspectConfig::default());

        assert_eq!(res.open_endpoints.len(), 2, "开放断口两侧应检出 2 个断点");
        assert_eq!(res.closed_loops.len(), 0);
        assert_eq!(res.open_chains.len(), 1);
        assert!(
            (res.duplicate_overlap_length_mm - 200.0).abs() < 0.05,
            "三重线应精确扣除 200mm，实际 {}",
            res.duplicate_overlap_length_mm
        );
        // 有效切割长 = 100 + 50 + 49 + 50 + 50 = 299mm
        assert!(
            (res.effective_cut_length_mm - 299.0).abs() < 0.05,
            "去重后有效切割长应为 299mm，实际 {}",
            res.effective_cut_length_mm
        );
    }

    #[test]
    fn test_pricing_formula_gross_and_net_modes() {
        // 1000 x 1000 矩形板，内含 500 x 500 方孔，厚 2mm，Q235 密度 7.85
        let mut b = MiniDxfBuilder::new();
        b.add_rect("0", 0.0, 0.0, 1000.0, 1000.0);
        b.add_rect("0", 250.0, 250.0, 750.0, 750.0);
        let raw = load_part_from_dxf_str("plate.dxf", &b.finish()).unwrap();
        let active = raw.default_active_layers();
        let analysis = analyze_part(&raw, &active, None, &InspectConfig::default());

        let mut params = PricingParams {
            density_g_cm3: 7.85,
            thickness_mm: 2.0,
            material_price_per_kg: 10.0,
            cut_price_per_m: 2.0,
            pierce_price: 0.5,
            setup_fee_per_part: 3.0,
            billing_mode: WeightBillingMode::GrossRect,
            ..Default::default()
        };

        let q_gross = calculate_part_quote(&analysis, &params, 5);
        // 毛重 = 1e6 mm² * 2mm * 7.85e-6 = 15.70 kg
        assert!((q_gross.gross_weight_kg - 15.70).abs() < 1e-3);
        // 净重 = 0.75e6 * 2 * 7.85e-6 = 11.775 kg
        assert!((q_gross.net_weight_kg - 11.775).abs() < 1e-3);
        // 切割总长 = 4m + 2m = 6m -> 切割费 12.0; 穿孔 2 次 -> 1.0; 附加费 3.0; 材料费 157.0
        assert!((q_gross.material_cost - 157.0).abs() < 1e-2);
        assert!((q_gross.cutting_cost - 12.0).abs() < 1e-2);
        assert!((q_gross.pierce_cost - 1.0).abs() < 1e-6);
        assert!((q_gross.unit_price - 173.0).abs() < 1e-2);
        assert!((q_gross.batch_total - 865.0).abs() < 1e-2);

        params.billing_mode = WeightBillingMode::NetArea;
        let q_net = calculate_part_quote(&analysis, &params, 2);
        assert!((q_net.material_cost - 117.75).abs() < 1e-2);
        assert!((q_net.unit_price - 133.75).abs() < 1e-2);

        let batch = summarize_batch_quotes(&[(&analysis, &q_gross), (&analysis, &q_net)]);
        assert_eq!(batch.total_qty, 7);
        assert!((batch.grand_total - (q_gross.batch_total + q_net.batch_total)).abs() < 1e-6);
    }

    #[test]
    fn test_builtin_demos_parse_and_behave_as_expected() {
        let demos = builtin_demo_parts();
        assert_eq!(demos.len(), 3);

        // 1) 法兰盘：应检出重线 + 微碎线
        let r0 = load_part_from_dxf_str(demos[0].file_name, &demos[0].dxf_content).unwrap();
        let a0 = analyze_part(&r0, &r0.default_active_layers(), None, &InspectConfig::default());
        assert_eq!(a0.duplicate_defects.len(), 1);
        assert_eq!(a0.micro_defects.len(), 1);

        // 2) 开放断口支架：应检出 2 个开放断点
        let r1 = load_part_from_dxf_str(demos[1].file_name, &demos[1].dxf_content).unwrap();
        let a1 = analyze_part(&r1, &r1.default_active_layers(), None, &InspectConfig::default());
        assert_eq!(a1.open_endpoints.len(), 2);

        // 3) 标准清洁板：0 缺陷，200x120
        let r2 = load_part_from_dxf_str(demos[2].file_name, &demos[2].dxf_content).unwrap();
        let a2 = analyze_part(&r2, &r2.default_active_layers(), None, &InspectConfig::default());
        assert!(!a2.has_issues(), "标准清洁板不应有缺陷: {:?}", a2.defect_focus_items());
        assert!((a2.bbox_w_mm - 200.0).abs() < 0.05);
        assert!((a2.bbox_h_mm - 120.0).abs() < 0.05);
        assert_eq!(a2.outer_loop_count, 1);
        assert_eq!(a2.inner_hole_count, 5);
    }

    #[test]
    fn test_1d_cutting_stock_optimality_and_conservation() {
        // 经典最优解校验：6000mm 原材，无端头、锯缝 3mm
        // 3 根 2998mm -> 2998 + 3 + 2998 = 5999 <= 6000 -> 2 件放一根，第 3 件放第二根，共需 2 根
        let cfg = Cutting1DConfig {
            stock_length_mm: 6000.0,
            kerf_mm: 3.0,
            trim_mm: 0.0,
        };
        let demands = vec![
            BarDemand {
                label: "A".to_string(),
                length_mm: 2998.0,
                qty: 3,
            },
            BarDemand {
                label: "Oversize".to_string(),
                length_mm: 6500.0,
                qty: 1,
            },
        ];
        let res = optimize_1d_cutting(&cfg, &demands);
        assert_eq!(res.oversized_warnings.len(), 1, "应报出 1 个超长警告");
        assert_eq!(res.total_bars, 2, "3 件 2998mm 应恰好需要 2 根 6000mm 原材");
        assert_eq!(res.total_pieces, 3);

        // 校验每根原材严格满足长度守恒：parts + kerf_loss + trim + remnant == stock_length
        for bar in &res.bars {
            let sum = bar.parts_length_mm + bar.kerf_loss_mm + bar.trim_mm + bar.remnant_mm;
            assert!(
                (sum - cfg.stock_length_mm).abs() < 1e-4,
                "第 {} 根长度不守恒: sum={}, stock={}",
                bar.bar_index,
                sum,
                cfg.stock_length_mm
            );
            assert!(bar.parts_length_mm <= cfg.usable_length_mm() + 1e-6);
        }

        // 测试局部寻优在复杂多规格下能得到高利用率（>= 85%）
        let demo_cfg = Cutting1DConfig::default();
        let demo_res = optimize_1d_cutting(&demo_cfg, &builtin_demo_1d_demands());
        assert!(demo_res.oversized_warnings.is_empty());
        assert_eq!(demo_res.total_pieces, 50);
        assert!(
            demo_res.utilization_pct > 85.0,
            "演示数据利用率应高于 85%，实际 {:.2}%",
            demo_res.utilization_pct
        );
        for bar in &demo_res.bars {
            let sum = bar.parts_length_mm + bar.kerf_loss_mm + bar.trim_mm + bar.remnant_mm;
            assert!((sum - demo_cfg.stock_length_mm).abs() < 1e-4);
        }
    }

    #[test]
    fn test_lwpolyline_bulge_arc_length_and_area() {
        // 标准 R2000 DXF LWPOLYLINE：带 bulge=1.0 半圆凸度的封闭跑道槽（直段 40mm + 两端 R10 半圆）
        // 理论周长 = 2*40 + 2*pi*10 = 142.83185 mm，理论面积 = 40*20 + pi*100 = 1114.159 mm²
        let dxf = "\
0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
0\nSECTION\n2\nENTITIES\n\
0\nLWPOLYLINE\n8\nCUT\n90\n4\n70\n1\n\
10\n0.0\n20\n0.0\n42\n0.0\n\
10\n40.0\n20\n0.0\n42\n1.0\n\
10\n40.0\n20\n20.0\n42\n0.0\n\
10\n0.0\n20\n20.0\n42\n1.0\n\
0\nENDSEC\n0\nEOF\n";

        let raw = load_part_from_dxf_str("slot_bulge.dxf", dxf).expect("应解析 LWPOLYLINE");
        let res = analyze_part(
            &raw,
            &raw.default_active_layers(),
            None,
            &InspectConfig::default(),
        );
        assert!(!res.has_issues(), "凸度跑道槽应为 0 缺陷封闭轮廓");
        assert!((res.bbox_w_mm - 60.0).abs() < 0.05, "bbox_w={}", res.bbox_w_mm);
        assert!((res.bbox_h_mm - 20.0).abs() < 0.05, "bbox_h={}", res.bbox_h_mm);

        let expected_len = 80.0 + 2.0 * PI * 10.0;
        let expected_area = 800.0 + PI * 100.0;
        assert!(
            ((res.effective_cut_length_mm - expected_len).abs() / expected_len) < 0.005,
            "弧段总长误差超标: got {}, expected {}",
            res.effective_cut_length_mm,
            expected_len
        );
        assert!(
            ((res.net_area_mm2 - expected_area).abs() / expected_area) < 0.01,
            "凸度槽面积误差超标: got {}, expected {}",
            res.net_area_mm2,
            expected_area
        );
    }

    #[test]
    fn test_unit_detection_inches_and_override() {
        // INSUNITS = 1 (Inches): 10 x 5 inch 矩形 -> 自动换算 254 x 127 mm
        let dxf = "\
0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1009\n9\n$INSUNITS\n70\n1\n0\nENDSEC\n\
0\nSECTION\n2\nENTITIES\n\
0\nLINE\n8\n0\n10\n0\n20\n0\n11\n10\n21\n0\n\
0\nLINE\n8\n0\n10\n10\n20\n0\n11\n10\n21\n5\n\
0\nLINE\n8\n0\n10\n10\n20\n5\n11\n0\n21\n5\n\
0\nLINE\n8\n0\n10\n0\n20\n5\n11\n0\n21\n0\n\
0\nENDSEC\n0\nEOF\n";

        let raw = load_part_from_dxf_str("inch_plate.dxf", dxf).unwrap();
        assert_eq!(raw.detected_unit, DrawingUnit::Inches);

        let active = raw.default_active_layers();
        let res_in = analyze_part(&raw, &active, None, &InspectConfig::default());
        assert!((res_in.bbox_w_mm - 254.0).abs() < 0.01);
        assert!((res_in.bbox_h_mm - 127.0).abs() < 0.01);

        // 覆写单位为毫米
        let res_mm = analyze_part(
            &raw,
            &active,
            Some(DrawingUnit::Millimeters),
            &InspectConfig::default(),
        );
        assert!((res_mm.bbox_w_mm - 10.0).abs() < 0.01);
        assert!((res_mm.bbox_h_mm - 5.0).abs() < 0.01);
    }

    #[test]
    fn test_project_zennest_json_roundtrip_no_bom() {
        let demos = builtin_demo_parts();
        let raw = load_part_from_dxf_str(demos[2].file_name, &demos[2].dxf_content).unwrap();
        let active = raw.default_active_layers();
        let proj = ZenNestProject {
            format_version: PROJECT_FORMAT_VERSION,
            active_mode: "sheet".to_string(),
            inspect_config: InspectConfig::default(),
            pricing_params: PricingParams::default(),
            parts: vec![SavedPartEntry {
                raw,
                active_layers: active,
                unit_override: None,
                qty: 15,
            }],
            cutting_1d_config: Cutting1DConfig::default(),
            cutting_1d_demands: builtin_demo_1d_demands(),
        };

        let tmp = std::env::temp_dir().join("zennest_unit_roundtrip.zennest");
        proj.save_to_file(&tmp).expect("保存 .zennest 失败");
        let bytes = std::fs::read(&tmp).unwrap();
        assert!(
            !bytes.starts_with(&[0xEF, 0xBB, 0xBF]),
            ".zennest JSON 必须为无 BOM UTF-8"
        );
        let loaded = ZenNestProject::load_from_file(&tmp).expect("读取 .zennest 失败");
        let _ = std::fs::remove_file(&tmp);

        assert_eq!(loaded.format_version, PROJECT_FORMAT_VERSION);
        assert_eq!(loaded.parts.len(), 1);
        assert_eq!(loaded.parts[0].qty, 15);
        assert_eq!(loaded.cutting_1d_demands.len(), 5);
    }

    #[test]
    fn test_1d_exact_fit_and_local_search_concentration() {
        // 精确拼满边界：6000mm 原材，无端头，锯缝 3mm，切 3 根 1998mm -> 3*1998 + 2*3 = 6000.0mm
        let cfg = Cutting1DConfig {
            stock_length_mm: 6000.0,
            kerf_mm: 3.0,
            trim_mm: 0.0,
        };
        let demands = vec![BarDemand {
            label: "Exact".to_string(),
            length_mm: 1998.0,
            qty: 3,
        }];
        let res = optimize_1d_cutting(&cfg, &demands);
        assert_eq!(res.total_bars, 1, "3*1998 + 2*3 = 6000 必须恰好排进 1 根");
        assert_eq!(res.bars[0].kerf_cuts, 2);
        assert!(res.bars[0].remnant_mm < 1e-4);

        // 验证 2-to-1 / 1-swap 集中余料：2 个 2500 + 2 个 2000 + 2 个 1500 在 6000mm(kerf=0,trim=0) 下恰好 2 根 100% 满载
        let cfg_zero = Cutting1DConfig {
            stock_length_mm: 6000.0,
            kerf_mm: 0.0,
            trim_mm: 0.0,
        };
        let pack_demands = vec![
            BarDemand { label: "A".into(), length_mm: 2500.0, qty: 2 },
            BarDemand { label: "B".into(), length_mm: 2000.0, qty: 2 },
            BarDemand { label: "C".into(), length_mm: 1500.0, qty: 2 },
        ];
        let res2 = optimize_1d_cutting(&cfg_zero, &pack_demands);
        assert_eq!(res2.total_bars, 2, "总长 12000mm 应由局部寻优精确排成 2 根 100% 利用率");
        assert!((res2.utilization_pct - 100.0).abs() < 1e-4);
    }

    #[test]
    fn test_aux_layers_and_custom_linetype_geometry_detection() {
        use acadrust::tables::LineTypeElement;

        // 常见国产工程图辅助层应自动识别
        for layer in [
            "4虚线层",
            "5剖面线层",
            "8符号标注层",
            "9双点划线层",
            "轮廓虚线层",
            "消隐层",
            "折弯线",
            "BEND_LINES",
            "HIDDEN",
        ] {
            assert!(is_auxiliary_layer_name(layer), "应识别辅助层: {layer}");
        }
        assert!(!is_auxiliary_layer_name("0"));
        assert!(!is_auxiliary_layer_name("1轮廓实线层"));
        assert!(!is_auxiliary_layer_name("CUT_OUTER"));

        // 自定义名称（不含 DASH/HIDDEN）但几何定义含正实段+负留白的线型（如焊缝线 ACISOWELD）应自动识别为非实线
        let weld_elems = vec![LineTypeElement::dash(3.0), LineTypeElement::space(1.5)];
        assert!(is_non_solid_linetype("ACISOWELD", &weld_elems));
        assert!(is_non_solid_linetype("CUSTOM_LT_99", &weld_elems));
        assert!(!is_non_solid_linetype("Continuous", &[]));
        assert!(!is_non_solid_linetype("ByLayer", &[]));
    }

    #[test]
    fn test_proxy_entity_cut_geometry_and_fault_tolerance() {
        use acadrust::entities::{
            CheckedProxyGraphicRecord, CheckedProxyGraphics, ProxyGraphicCommand, UnknownEntity,
        };
        use acadrust::tables::{Layer, LineType, LineTypeElement};
        use acadrust::types::Vector3;
        use acadrust::{CadDocument, EntityType};

        let mut doc = CadDocument::new();
        // 添加一条名称不含 DASH 的自定义虚线，并绑定到自定义图层
        let mut custom_lt = LineType::new("MY_CUSTOM_DASH");
        custom_lt.elements = vec![LineTypeElement::dash(4.0), LineTypeElement::space(2.0)];
        doc.line_types.add(custom_lt).unwrap();

        let mut aux_layer = Layer::new("CUSTOM_BY_LT");
        aux_layer.line_type = "MY_CUSTOM_DASH".to_string();
        doc.layers.add(aux_layer).unwrap();

        // 构造带 Proxy Graphics 的代理实体：1 个 100x50 闭合外框 + 1 个半径 10 内圆 + 1 个实心填充圆（应被忽略）
        let graphics = CheckedProxyGraphics {
            records: vec![
                CheckedProxyGraphicRecord::Command(ProxyGraphicCommand::Polygon(vec![
                    Vector3::new(0.0, 0.0, 0.0),
                    Vector3::new(100.0, 0.0, 0.0),
                    Vector3::new(100.0, 50.0, 0.0),
                    Vector3::new(0.0, 50.0, 0.0),
                ])),
                CheckedProxyGraphicRecord::Command(ProxyGraphicCommand::Circle {
                    center: Vector3::new(50.0, 25.0, 0.0),
                    radius: 10.0,
                    normal: Vector3::UNIT_Z,
                }),
                // 实心填充圆（例如引线端点实心圆点）不应进入切割路径
                CheckedProxyGraphicRecord::Command(ProxyGraphicCommand::Fill(true)),
                CheckedProxyGraphicRecord::Command(ProxyGraphicCommand::Circle {
                    center: Vector3::new(10.0, 10.0, 0.0),
                    radius: 2.0,
                    normal: Vector3::UNIT_Z,
                }),
            ],
        };
        let mut encoded = graphics.encode_checked().expect("ProxyGraphics 编码应成功");
        // 追加 2 个非标垃圾尾字节验证容错解码器不丢弃有效轮廓
        encoded.extend_from_slice(&[0xDE, 0xAD]);

        let mut proxy_ent = UnknownEntity::new("ZWM_CUSTOM_PART");
        proxy_ent.common.layer = "0".to_string();
        proxy_ent.common.graphic_data = Some(encoded);
        doc.add_entity(EntityType::Unknown(proxy_ent)).unwrap();

        let raw = dxf_loader::extract_document(&doc, "proxy_part.dwg".into(), None, "DWG".into(), 0.0);
        // CUSTOM_BY_LT 因绑定了自定义几何虚线，必须默认标记为辅助层
        let custom_idx = raw
            .layers
            .iter()
            .position(|l| l.name == "CUSTOM_BY_LT")
            .expect("应包含 CUSTOM_BY_LT 图层");
        assert!(raw.layers[custom_idx].is_auxiliary);
        assert!(!raw.layers[custom_idx].default_included);

        let active = raw.default_active_layers();
        let res = analyze_part(&raw, &active, None, &InspectConfig::default());
        assert!((res.bbox_w_mm - 100.0).abs() < 0.05);
        assert!((res.bbox_h_mm - 50.0).abs() < 0.05);
        // 应只有 1 外框 + 1 内孔 = 2 穿孔（实心圆点已被忽略）
        assert_eq!(res.pierce_count, 2, "实心填充圆点不应计入切割穿孔");
        let expected_area = 100.0 * 50.0 - PI * 10.0 * 10.0;
        assert!(
            (res.net_area_mm2 - expected_area).abs() / expected_area < 0.015,
            "代理实体净面积误差过大: got={}, expected={}",
            res.net_area_mm2,
            expected_area
        );
    }
}
