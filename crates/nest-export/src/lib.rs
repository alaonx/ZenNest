pub mod reports;
pub mod xlsx;

pub use reports::{
    ExportError, QuoteExportItem, build_cutting_1d_csv_bytes, build_cutting_1d_xlsx_bytes,
    build_sheet_quote_csv_bytes, build_sheet_quote_xlsx_bytes, csv_escape, export_cutting_1d_csv,
    export_cutting_1d_xlsx, export_sheet_quote_csv, export_sheet_quote_xlsx,
};
pub use xlsx::{Cell, CellStyle, CellValue, Sheet, Workbook};

#[cfg(test)]
mod tests {
    use super::*;
    use nest_core::{
        Cutting1DConfig, InspectConfig, PricingParams, analyze_part, builtin_demo_1d_demands,
        builtin_demo_parts, calculate_part_quote, load_part_from_dxf_str, optimize_1d_cutting,
        summarize_batch_quotes,
    };

    #[test]
    fn test_xlsx_zip_magic_ooxml_parts_and_content() {
        let demos = builtin_demo_parts();
        let raw = load_part_from_dxf_str(demos[0].file_name, &demos[0].dxf_content).unwrap();
        let analysis = analyze_part(
            &raw,
            &raw.default_active_layers(),
            None,
            &InspectConfig::default(),
        );
        let params = PricingParams::default();
        let quote = calculate_part_quote(&analysis, &params, 10);
        let summary = summarize_batch_quotes(&[(&analysis, &quote)]);

        let bytes = build_sheet_quote_xlsx_bytes(
            &[QuoteExportItem {
                part_name: "Plate, \"A1\" <test>.dxf",
                analysis: &analysis,
                quote: &quote,
            }],
            &summary,
            &params,
        );

        // 1. 验证标准 ZIP Local File Header 魔数 PK\x03\x04
        assert!(bytes.len() > 1000);
        assert_eq!(&bytes[0..4], b"PK\x03\x04");
        // 验证存在 End of Central Directory 签名 PK\x05\x06
        assert!(
            bytes.windows(4).any(|w| w == b"PK\x05\x06"),
            "缺少 ZIP EOCD 签名"
        );

        // 2. 因为采用无压缩 Store，可直接验证关键 OOXML 部件名与 XML 转义内容存在
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("[Content_Types].xml"));
        assert!(text.contains("_rels/.rels"));
        assert!(text.contains("xl/workbook.xml"));
        assert!(text.contains("xl/_rels/workbook.xml.rels"));
        assert!(text.contains("xl/styles.xml"));
        assert!(text.contains("xl/worksheets/sheet1.xml"));
        assert!(text.contains("xl/worksheets/sheet2.xml"));
        assert!(text.contains("钣金激光核价汇总"));
        assert!(text.contains("工艺质检缺陷明细"));
        // 验证特殊 XML 字符被正确转义
        assert!(text.contains("Plate, &quot;A1&quot; &lt;test&gt;.dxf"));
    }

    #[test]
    fn test_csv_utf8_bom_and_rfc4180_escaping() {
        assert_eq!(csv_escape("plain"), "plain");
        assert_eq!(csv_escape("a,b"), "\"a,b\"");
        assert_eq!(csv_escape("a\"b"), "\"a\"\"b\"");

        let demos = builtin_demo_parts();
        let raw = load_part_from_dxf_str(demos[2].file_name, &demos[2].dxf_content).unwrap();
        let analysis = analyze_part(
            &raw,
            &raw.default_active_layers(),
            None,
            &InspectConfig::default(),
        );
        let params = PricingParams::default();
        let quote = calculate_part_quote(&analysis, &params, 5);
        let summary = summarize_batch_quotes(&[(&analysis, &quote)]);

        let bytes = build_sheet_quote_csv_bytes(
            &[QuoteExportItem {
                part_name: "Part, \"Quoted\".dxf",
                analysis: &analysis,
                quote: &quote,
            }],
            &summary,
            &params,
        );

        // 校验 UTF-8 BOM
        assert_eq!(&bytes[0..3], &[0xEF, 0xBB, 0xBF]);
        let content = std::str::from_utf8(&bytes[3..]).expect("CSV 必须为合法 UTF-8");
        assert!(content.contains("\"Part, \"\"Quoted\"\".dxf\""));
        assert!(content.contains("合计"));
    }

    #[test]
    fn test_cutting_1d_xlsx_and_csv_exports() {
        let cfg = Cutting1DConfig::default();
        let res = optimize_1d_cutting(&cfg, &builtin_demo_1d_demands());

        let xlsx = build_cutting_1d_xlsx_bytes(&cfg, &res);
        assert_eq!(&xlsx[0..4], b"PK\x03\x04");
        let text = String::from_utf8_lossy(&xlsx);
        assert!(text.contains("1D型材下料方案"));
        assert!(text.contains("下料参数与汇总"));
        assert!(text.contains("立柱-A"));

        let csv = build_cutting_1d_csv_bytes(&cfg, &res);
        assert_eq!(&csv[0..3], &[0xEF, 0xBB, 0xBF]);
        let csv_str = std::str::from_utf8(&csv[3..]).unwrap();
        assert!(csv_str.contains("原材编号,件数"));
        assert!(csv_str.contains("#1,"));
    }

    #[test]
    fn test_xlsx_zip_directory_structure_integrity() {
        let cfg = Cutting1DConfig::default();
        let res = optimize_1d_cutting(&cfg, &builtin_demo_1d_demands());
        let bytes = build_cutting_1d_xlsx_bytes(&cfg, &res);

        // 校验 EOCD 末尾 22 字节并逐条遍历 Central Directory 核验 Local Header 偏移与大小
        assert!(bytes.len() >= 22);
        let eocd = &bytes[bytes.len() - 22..];
        assert_eq!(&eocd[0..4], b"PK\x05\x06");
        let entry_count = u16::from_le_bytes([eocd[8], eocd[9]]) as usize;
        let cd_size = u32::from_le_bytes([eocd[12], eocd[13], eocd[14], eocd[15]]) as usize;
        let cd_offset = u32::from_le_bytes([eocd[16], eocd[17], eocd[18], eocd[19]]) as usize;

        assert_eq!(entry_count, 7, "双工作表 XLSX 应精确包含 7 个 OOXML ZIP 部件");
        assert_eq!(cd_offset + cd_size + 22, bytes.len());

        let mut pos = cd_offset;
        for _ in 0..entry_count {
            assert_eq!(&bytes[pos..pos + 4], b"PK\x01\x02");
            let name_len = u16::from_le_bytes([bytes[pos + 28], bytes[pos + 29]]) as usize;
            let local_off = u32::from_le_bytes([
                bytes[pos + 42],
                bytes[pos + 43],
                bytes[pos + 44],
                bytes[pos + 45],
            ]) as usize;
            assert_eq!(&bytes[local_off..local_off + 4], b"PK\x03\x04");
            pos += 46 + name_len;
        }
        assert_eq!(pos, cd_offset + cd_size);
    }
}
