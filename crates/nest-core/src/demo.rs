use std::f64::consts::TAU;
use std::fmt::Write as _;

use crate::cutting_1d::BarDemand;

/// 内置演示零件定义（程序实时生成标准 R12 ASCII DXF）
pub struct DemoPartSpec {
    pub file_name: &'static str,
    pub qty: u32,
    pub dxf_content: String,
}

/// 生成 3 个真实感工业钣金 DXF 演示零件：
/// 1. DN100 法兰盘（含 1 处重复线段 + 1 处 0.12mm 微碎线 + 辅助 DIM 图层）
/// 2. L 型钣金安装支架（外轮廓故意留 1 处 0.8mm 开放断口，直观演示红色断点圆环标）
/// 3. 标准多孔连接板（圆角外框 + 4 螺栓孔 + 中央矩形减重口，0 缺陷绿标通过）
pub fn builtin_demo_parts() -> Vec<DemoPartSpec> {
    vec![
        DemoPartSpec {
            file_name: "Flange_DN100_DefectDemo.dxf",
            qty: 12,
            dxf_content: build_flange_demo_dxf(),
        },
        DemoPartSpec {
            file_name: "Bracket_OpenGap_Demo.dxf",
            qty: 20,
            dxf_content: build_bracket_open_gap_dxf(),
        },
        DemoPartSpec {
            file_name: "Plate_MultiHole_Clean.dxf",
            qty: 30,
            dxf_content: build_clean_plate_dxf(),
        },
    ]
}

/// 内置 1D 型材下料演示需求清单（适用于 6000mm 铝型材/方管框架）
pub fn builtin_demo_1d_demands() -> Vec<BarDemand> {
    vec![
        BarDemand {
            label: "立柱-A (Column)".to_string(),
            length_mm: 2250.0,
            qty: 6,
        },
        BarDemand {
            label: "主横梁-B (Beam)".to_string(),
            length_mm: 1850.0,
            qty: 8,
        },
        BarDemand {
            label: "侧支撑-C (Brace)".to_string(),
            length_mm: 1180.0,
            qty: 10,
        },
        BarDemand {
            label: "短连杆-D (Link)".to_string(),
            length_mm: 680.0,
            qty: 12,
        },
        BarDemand {
            label: "加强筋-E (Rib)".to_string(),
            length_mm: 420.0,
            qty: 14,
        },
    ]
}

/// 简易标准 R12 DXF 构建器（INSUNITS=4 毫米）
pub struct MiniDxfBuilder {
    entities: String,
}

impl MiniDxfBuilder {
    pub fn new() -> Self {
        Self {
            entities: String::with_capacity(4096),
        }
    }

    pub fn add_line(&mut self, layer: &str, x0: f64, y0: f64, x1: f64, y1: f64) {
        let _ = write!(
            self.entities,
            "0\nLINE\n8\n{layer}\n10\n{x0:.6}\n20\n{y0:.6}\n30\n0.0\n11\n{x1:.6}\n21\n{y1:.6}\n31\n0.0\n"
        );
    }

    pub fn add_circle(&mut self, layer: &str, cx: f64, cy: f64, r: f64) {
        let _ = write!(
            self.entities,
            "0\nCIRCLE\n8\n{layer}\n10\n{cx:.6}\n20\n{cy:.6}\n30\n0.0\n40\n{r:.6}\n"
        );
    }

    pub fn add_arc(
        &mut self,
        layer: &str,
        cx: f64,
        cy: f64,
        r: f64,
        start_deg: f64,
        end_deg: f64,
    ) {
        let _ = write!(
            self.entities,
            "0\nARC\n8\n{layer}\n10\n{cx:.6}\n20\n{cy:.6}\n30\n0.0\n40\n{r:.6}\n50\n{start_deg:.6}\n51\n{end_deg:.6}\n"
        );
    }

    pub fn add_rect(&mut self, layer: &str, x0: f64, y0: f64, x1: f64, y1: f64) {
        self.add_line(layer, x0, y0, x1, y0);
        self.add_line(layer, x1, y0, x1, y1);
        self.add_line(layer, x1, y1, x0, y1);
        self.add_line(layer, x0, y1, x0, y0);
    }

    pub fn finish(self) -> String {
        format!(
            "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1009\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{}0\nENDSEC\n0\nEOF\n",
            self.entities
        )
    }
}

impl Default for MiniDxfBuilder {
    fn default() -> Self {
        Self::new()
    }
}

fn build_flange_demo_dxf() -> String {
    let mut b = MiniDxfBuilder::new();
    // 外圆 R75 + 内通孔 R35
    b.add_circle("CUT", 0.0, 0.0, 75.0);
    b.add_circle("CUT", 0.0, 0.0, 35.0);

    // 6 个均布螺栓孔（分度圆 R56，孔径 Φ13）
    for i in 0..6 {
        let ang = TAU * (i as f64) / 6.0;
        b.add_circle("CUT", 56.0 * ang.cos(), 56.0 * ang.sin(), 6.5);
    }

    // 中央键槽装饰开口（18x10 封闭矩形窗口 + 刻意埋入 1 条重线）
    b.add_rect("CUT", -9.0, 42.0, 9.0, 50.0);
    // 刻意埋入的重复线段（完全重合底边）
    b.add_line("CUT", -9.0, 42.0, 9.0, 42.0);

    // 刻意埋入的 1 处微碎线（长度 0.12 mm，位于右下侧）
    b.add_line("CUT", 40.0, -40.0, 40.12, -40.0);

    // 辅助标注/中心线图层（会被自动过滤默认不计入切割）
    b.add_line("CENTER", -85.0, 0.0, 85.0, 0.0);
    b.add_line("CENTER", 0.0, -85.0, 0.0, 85.0);
    b.add_circle("DIM", 0.0, 0.0, 56.0);

    b.finish()
}

fn build_bracket_open_gap_dxf() -> String {
    let mut b = MiniDxfBuilder::new();
    // L 型支架外轮廓（160 x 110），左上顶边故意断开 0.8 mm 缺口以演示断点高亮
    b.add_line("0", 0.0, 0.0, 160.0, 0.0);
    b.add_line("0", 160.0, 0.0, 160.0, 48.0);
    b.add_line("0", 160.0, 48.0, 62.0, 48.0);
    b.add_line("0", 62.0, 48.0, 62.0, 110.0);
    // 顶边留出 0.8mm 开放断口（28.0..28.8）
    b.add_line("0", 62.0, 110.0, 28.8, 110.0);
    b.add_line("0", 28.0, 110.0, 0.0, 110.0);
    b.add_line("0", 0.0, 110.0, 0.0, 0.0);

    // 两个安装圆孔 + 1 个腰圆槽（封闭）
    b.add_circle("0", 31.0, 82.0, 8.0);
    b.add_circle("0", 31.0, 24.0, 8.0);
    // 腰圆槽（中心 Y=24, X=90..130, R=7）
    b.add_line("0", 90.0, 31.0, 130.0, 31.0);
    b.add_arc("0", 130.0, 24.0, 7.0, 270.0, 90.0);
    b.add_line("0", 130.0, 17.0, 90.0, 17.0);
    b.add_arc("0", 90.0, 24.0, 7.0, 90.0, 270.0);

    b.finish()
}

fn build_clean_plate_dxf() -> String {
    let mut b = MiniDxfBuilder::new();
    // 200 x 120 带四角 R10 倒圆角的全封闭外轮廓
    let w = 200.0;
    let h = 120.0;
    let r = 10.0;
    b.add_line("OUTER", r, 0.0, w - r, 0.0);
    b.add_arc("OUTER", w - r, r, r, 270.0, 360.0);
    b.add_line("OUTER", w, r, w, h - r);
    b.add_arc("OUTER", w - r, h - r, r, 0.0, 90.0);
    b.add_line("OUTER", w - r, h, r, h);
    b.add_arc("OUTER", r, h - r, r, 90.0, 180.0);
    b.add_line("OUTER", 0.0, h - r, 0.0, r);
    b.add_arc("OUTER", r, r, r, 180.0, 270.0);

    // 4 个 Φ12 安装孔
    for &(cx, cy) in &[(22.0, 22.0), (178.0, 22.0), (178.0, 98.0), (22.0, 98.0)] {
        b.add_circle("HOLES", cx, cy, 6.0);
    }

    // 中央 60 x 40 矩形减重窗
    b.add_rect("HOLES", 70.0, 40.0, 130.0, 80.0);

    b.finish()
}
