use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};

use eframe::egui::{
    self, Color32, CornerRadius, FontId, Margin, Sense, Stroke, Vec2,
};
use nest_core::{
    BarDemand, BatchQuoteSummary, Cutting1DConfig, Cutting1DResult, DrawingUnit, InspectConfig,
    MATERIAL_PRESETS, PartAnalysis, PartQuote, PricingParams, PROJECT_FORMAT_VERSION,
    RawPartGeometry, SavedPartEntry, WeightBillingMode, ZenNestProject, analyze_part,
    builtin_demo_1d_demands, builtin_demo_parts, calculate_part_quote, load_part_from_dxf_str,
    load_part_from_file, optimize_1d_cutting, summarize_batch_quotes,
};
use nest_export::{
    QuoteExportItem, export_cutting_1d_csv, export_cutting_1d_xlsx, export_sheet_quote_csv,
    export_sheet_quote_xlsx,
};

use crate::canvas::{CanvasCamera, CanvasOptions, show_part_canvas};
use crate::i18n::Lang;
use crate::shell_ext::sync_native_titlebar_theme;
use crate::single_instance::SingleInstanceGuard;
use crate::theme::{
    ThemePalette, apply_zennest_theme, card_frame, mini_icon_btn, primary_btn, section_header,
    segment_tab, subtle_vsep, toolbar_btn,
};
use crate::updater::{
    GITHUB_ISSUES_URL, GITHUB_REPO_URL, UpdateCheckResult, check_latest_release, open_external_url,
};
use crate::view_1d::show_1d_workspace;

const APP_VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"));
const APP_LICENSE: &str = "Apache-2.0";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AboutTab {
    About,
    Shortcuts,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkMode {
    SheetQuote,
    Cutting1D,
}

pub struct StartupConfig {
    pub dark_theme: bool,
    pub mode: WorkMode,
    pub load_demo: bool,
    pub open_about: bool,
    pub initial_paths: Vec<PathBuf>,
}

struct PartItem {
    id: u64,
    raw: RawPartGeometry,
    active_layers: Vec<bool>,
    unit_override: Option<DrawingUnit>,
    qty: u32,
    analysis: PartAnalysis,
    quote: PartQuote,
}

enum UpdateState {
    Idle,
    Checking(Receiver<UpdateCheckResult>),
    Done(UpdateCheckResult),
}

pub struct ZenNestApp {
    dark_theme: bool,
    lang: Lang,
    mode: WorkMode,

    // 模式一：DXF/DWG 审图核价
    next_part_id: u64,
    parts: Vec<PartItem>,
    selected_idx: Option<usize>,
    inspect_cfg: InspectConfig,
    pricing: PricingParams,
    batch_summary: BatchQuoteSummary,
    camera: CanvasCamera,
    canvas_opts: CanvasOptions,

    // 模式二：1D 型材下料优化
    cfg_1d: Cutting1DConfig,
    demands_1d: Vec<BarDemand>,
    result_1d: Cutting1DResult,

    // 工程路径、单实例守卫、图标纹理、通知与关于窗口
    current_project_path: Option<PathBuf>,
    instance_guard: SingleInstanceGuard,
    titlebar_synced: bool,
    brand_icon_tex: Option<egui::TextureHandle>,
    last_canvas_viewport: Option<egui::Rect>,
    toast_msg: Option<(String, bool, f32)>,
    show_about: bool,
    about_tab: AboutTab,
    update_state: UpdateState,
}

impl ZenNestApp {
    pub fn new(
        ctx: &egui::Context,
        startup: StartupConfig,
        instance_guard: SingleInstanceGuard,
    ) -> Self {
        apply_theme(ctx, startup.dark_theme);

        let brand_icon_tex =
            image::load_from_memory_with_format(crate::APP_ICON_PNG, image::ImageFormat::Png)
                .ok()
                .map(|img| {
                    let rgba = img.to_rgba8();
                    let (w, h) = rgba.dimensions();
                    let color_img = egui::ColorImage::from_rgba_unmultiplied(
                        [w as usize, h as usize],
                        rgba.as_raw(),
                    );
                    ctx.load_texture("zennest_brand_icon", color_img, egui::TextureOptions::LINEAR)
                });

        let cfg_1d = Cutting1DConfig::default();
        let demands_1d = builtin_demo_1d_demands();
        let result_1d = optimize_1d_cutting(&cfg_1d, &demands_1d);

        let mut app = Self {
            dark_theme: startup.dark_theme,
            lang: Lang::Zh,
            mode: startup.mode,
            next_part_id: 1,
            parts: Vec::new(),
            selected_idx: None,
            inspect_cfg: InspectConfig::default(),
            pricing: PricingParams::default(),
            batch_summary: BatchQuoteSummary::default(),
            camera: CanvasCamera::default(),
            canvas_opts: CanvasOptions::default(),
            cfg_1d,
            demands_1d,
            result_1d,
            current_project_path: None,
            instance_guard,
            titlebar_synced: false,
            brand_icon_tex,
            last_canvas_viewport: None,
            toast_msg: None,
            show_about: startup.open_about,
            about_tab: AboutTab::About,
            update_state: UpdateState::Idle,
        };

        if !startup.initial_paths.is_empty() {
            app.import_paths(&startup.initial_paths);
        } else if startup.load_demo {
            app.load_demo_parts();
        }

        app
    }

    fn paint_brand_icon(&self, ui: &mut egui::Ui, size: f32) {
        if let Some(ref tex) = self.brand_icon_tex {
            ui.add(egui::Image::new((tex.id(), Vec2::splat(size))));
        } else {
            let _ = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
        }
    }

    fn poll_ipc_requests(&mut self, ctx: &egui::Context) {
        let mut incoming = Vec::new();
        while let Ok(paths) = self.instance_guard.rx.try_recv() {
            incoming.extend(paths);
        }
        if !incoming.is_empty() {
            self.import_paths(&incoming);
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            ctx.request_repaint();
        }
    }

    fn focus_next_defect(&mut self) {
        let Some(idx) = self.selected_idx.filter(|&i| i < self.parts.len()) else {
            return;
        };
        let Some(viewport) = self.last_canvas_viewport else {
            return;
        };
        let analysis = &self.parts[idx].analysis;
        let focus_items = analysis.defect_focus_items();
        if focus_items.is_empty() {
            self.set_toast(
                self.lang.pick("当前零件未检出工艺缺陷", "No defects found on current part"),
                false,
            );
            return;
        }
        if self.canvas_opts.defect_cursor >= focus_items.len() {
            self.canvas_opts.defect_cursor = 0;
        }
        let cur = &focus_items[self.canvas_opts.defect_cursor];
        self.camera.focus_point(cur.pos, analysis, viewport);
        self.canvas_opts.defect_cursor = (self.canvas_opts.defect_cursor + 1) % focus_items.len();
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if self.show_about {
            return;
        }
        let typing = ctx.egui_wants_keyboard_input();
        let (ctrl_o, ctrl_s, ctrl_e, ctrl_shift_e, esc, key_1, key_2, key_f, key_l, key_b, key_n, key_up, key_down) =
            ctx.input(|i| {
                let cmd = i.modifiers.ctrl || i.modifiers.command;
                let shift = i.modifiers.shift;
                let no_mod = !cmd && !i.modifiers.alt;
                (
                    cmd && !shift && i.key_pressed(egui::Key::O),
                    cmd && !shift && i.key_pressed(egui::Key::S),
                    cmd && !shift && i.key_pressed(egui::Key::E),
                    cmd && shift && i.key_pressed(egui::Key::E),
                    i.key_pressed(egui::Key::Escape),
                    !typing && no_mod && i.key_pressed(egui::Key::Num1),
                    !typing && no_mod && i.key_pressed(egui::Key::Num2),
                    !typing && no_mod && i.key_pressed(egui::Key::F),
                    !typing && no_mod && i.key_pressed(egui::Key::L),
                    !typing && no_mod && i.key_pressed(egui::Key::B),
                    !typing
                        && no_mod
                        && (i.key_pressed(egui::Key::N) || i.key_pressed(egui::Key::Space)),
                    !typing && no_mod && i.key_pressed(egui::Key::ArrowUp),
                    !typing && no_mod && i.key_pressed(egui::Key::ArrowDown),
                )
            });

        if esc && self.canvas_opts.show_layers_popup {
            self.canvas_opts.show_layers_popup = false;
        }
        if ctrl_o {
            match self.mode {
                WorkMode::SheetQuote => self.trigger_import_dialog(),
                WorkMode::Cutting1D => self.open_project_dialog(),
            }
        }
        if ctrl_s {
            self.save_project_dialog();
        }
        if ctrl_shift_e {
            self.export_current_csv();
        } else if ctrl_e {
            self.export_current_xlsx();
        }
        if key_1 {
            self.mode = WorkMode::SheetQuote;
        } else if key_2 {
            self.mode = WorkMode::Cutting1D;
        }

        if self.mode == WorkMode::SheetQuote {
            if key_f {
                self.camera.fitted_for_part_id = None;
                self.camera.highlight_pos = None;
            }
            if key_l && self.selected_idx.is_some() {
                self.canvas_opts.show_layers_popup = !self.canvas_opts.show_layers_popup;
            }
            if key_b {
                self.canvas_opts.show_bbox = !self.canvas_opts.show_bbox;
            }
            if key_n {
                self.focus_next_defect();
            }
            if key_up && !self.parts.is_empty() {
                let next = match self.selected_idx {
                    Some(i) if i > 0 => i - 1,
                    _ => self.parts.len() - 1,
                };
                self.selected_idx = Some(next);
            } else if key_down && !self.parts.is_empty() {
                let next = match self.selected_idx {
                    Some(i) => (i + 1) % self.parts.len(),
                    None => 0,
                };
                self.selected_idx = Some(next);
            }
        }
    }

    fn set_toast(&mut self, msg: impl Into<String>, is_error: bool) {
        self.toast_msg = Some((msg.into(), is_error, 4.0));
    }

    fn alloc_id(&mut self) -> u64 {
        let id = self.next_part_id;
        self.next_part_id += 1;
        id
    }

    fn load_demo_parts(&mut self) {
        let demos = builtin_demo_parts();
        let mut added = 0usize;
        for spec in demos {
            if let Ok(raw) = load_part_from_dxf_str(spec.file_name, &spec.dxf_content) {
                let active_layers = raw.default_active_layers();
                let analysis = analyze_part(&raw, &active_layers, None, &self.inspect_cfg);
                let quote = calculate_part_quote(&analysis, &self.pricing, spec.qty);
                let id = self.alloc_id();
                self.parts.push(PartItem {
                    id,
                    raw,
                    active_layers,
                    unit_override: None,
                    qty: spec.qty,
                    analysis,
                    quote,
                });
                added += 1;
            }
        }
        if added > 0 {
            self.selected_idx = Some(0);
            self.camera.fitted_for_part_id = None;
            self.recompute_summary();
            self.set_toast(
                self.lang.pick(
                    "已加载 3 个内置激光钣金演示零件（含断口/重线/微碎线与正常件）",
                    "Loaded 3 built-in demo sheet-metal parts",
                ),
                false,
            );
        }
    }

    fn import_paths(&mut self, paths: &[PathBuf]) {
        let mut cad_files: Vec<PathBuf> = Vec::new();
        let mut project_file: Option<PathBuf> = None;

        for p in paths {
            if p.is_dir() {
                collect_cad_files_in_dir(p, &mut cad_files, 0);
            } else if let Some(ext) = p.extension().and_then(|s| s.to_str()) {
                match ext.to_ascii_lowercase().as_str() {
                    "zennest" => project_file = Some(p.clone()),
                    "dxf" | "dwg" => cad_files.push(p.clone()),
                    _ => {}
                }
            }
        }

        if let Some(proj_path) = project_file {
            self.open_project_file(&proj_path);
            if cad_files.is_empty() {
                return;
            }
        }

        let mut ok_cnt = 0usize;
        let mut fail_msgs = Vec::new();
        for f in cad_files {
            match load_part_from_file(&f) {
                Ok(raw) => {
                    let active_layers = raw.default_active_layers();
                    let analysis = analyze_part(&raw, &active_layers, None, &self.inspect_cfg);
                    let qty = 1;
                    let quote = calculate_part_quote(&analysis, &self.pricing, qty);
                    let id = self.alloc_id();
                    self.parts.push(PartItem {
                        id,
                        raw,
                        active_layers,
                        unit_override: None,
                        qty,
                        analysis,
                        quote,
                    });
                    ok_cnt += 1;
                }
                Err(e) => fail_msgs.push(format!("{}: {}", f.display(), e)),
            }
        }

        if ok_cnt > 0 {
            self.mode = WorkMode::SheetQuote;
            if self.selected_idx.is_none() {
                self.selected_idx = Some(0);
            } else {
                self.selected_idx = Some(self.parts.len().saturating_sub(1));
            }
            self.camera.fitted_for_part_id = None;
            self.recompute_summary();
            self.set_toast(
                format!(
                    "{} {} {}",
                    self.lang.pick("成功导入", "Imported"),
                    ok_cnt,
                    self.lang.pick("个图纸零件", "CAD part(s)")
                ),
                false,
            );
        } else if !fail_msgs.is_empty() {
            self.set_toast(fail_msgs[0].clone(), true);
        }
    }

    fn recompute_single_part(&mut self, idx: usize) {
        if let Some(item) = self.parts.get_mut(idx) {
            item.analysis = analyze_part(
                &item.raw,
                &item.active_layers,
                item.unit_override,
                &self.inspect_cfg,
            );
            item.quote = calculate_part_quote(&item.analysis, &self.pricing, item.qty);
        }
        self.recompute_summary();
    }

    fn recompute_all_analysis(&mut self) {
        for item in &mut self.parts {
            item.analysis = analyze_part(
                &item.raw,
                &item.active_layers,
                item.unit_override,
                &self.inspect_cfg,
            );
            item.quote = calculate_part_quote(&item.analysis, &self.pricing, item.qty);
        }
        self.recompute_summary();
    }

    fn recompute_all_quotes(&mut self) {
        for item in &mut self.parts {
            item.quote = calculate_part_quote(&item.analysis, &self.pricing, item.qty);
        }
        self.recompute_summary();
    }

    fn recompute_summary(&mut self) {
        let pairs: Vec<(&PartAnalysis, &PartQuote)> =
            self.parts.iter().map(|p| (&p.analysis, &p.quote)).collect();
        self.batch_summary = summarize_batch_quotes(&pairs);
    }

    fn recompute_1d(&mut self) {
        self.result_1d = optimize_1d_cutting(&self.cfg_1d, &self.demands_1d);
    }

    fn save_project_dialog(&mut self) {
        let mut dialog = rfd::FileDialog::new()
            .add_filter("ZenNest Project", &["zennest"])
            .set_file_name("quote_project.zennest");
        if let Some(ref cur) = self.current_project_path {
            if let Some(parent) = cur.parent() {
                dialog = dialog.set_directory(parent);
            }
        }
        if let Some(path) = dialog.save_file() {
            let proj = ZenNestProject {
                format_version: PROJECT_FORMAT_VERSION,
                active_mode: match self.mode {
                    WorkMode::SheetQuote => "sheet".to_string(),
                    WorkMode::Cutting1D => "1d".to_string(),
                },
                inspect_config: self.inspect_cfg,
                pricing_params: self.pricing.clone(),
                parts: self
                    .parts
                    .iter()
                    .map(|p| SavedPartEntry {
                        raw: p.raw.clone(),
                        active_layers: p.active_layers.clone(),
                        unit_override: p.unit_override,
                        qty: p.qty,
                    })
                    .collect(),
                cutting_1d_config: self.cfg_1d.clone(),
                cutting_1d_demands: self.demands_1d.clone(),
            };
            match proj.save_to_file(&path) {
                Ok(()) => {
                    self.current_project_path = Some(path.clone());
                    self.set_toast(
                        format!(
                            "{}: {}",
                            self.lang.pick("工程已保存", "Saved"),
                            path.file_name().unwrap_or_default().to_string_lossy()
                        ),
                        false,
                    );
                }
                Err(e) => self.set_toast(e.to_string(), true),
            }
        }
    }

    fn open_project_dialog(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("ZenNest Project", &["zennest"])
            .pick_file()
        {
            self.open_project_file(&path);
        }
    }

    fn open_project_file(&mut self, path: &Path) {
        match ZenNestProject::load_from_file(path) {
            Ok(proj) => {
                self.inspect_cfg = proj.inspect_config;
                self.pricing = proj.pricing_params;
                self.cfg_1d = proj.cutting_1d_config;
                self.demands_1d = proj.cutting_1d_demands;
                self.mode = if proj.active_mode == "1d" {
                    WorkMode::Cutting1D
                } else {
                    WorkMode::SheetQuote
                };
                self.parts.clear();
                for entry in proj.parts {
                    let analysis = analyze_part(
                        &entry.raw,
                        &entry.active_layers,
                        entry.unit_override,
                        &self.inspect_cfg,
                    );
                    let quote = calculate_part_quote(&analysis, &self.pricing, entry.qty);
                    let id = self.alloc_id();
                    self.parts.push(PartItem {
                        id,
                        raw: entry.raw,
                        active_layers: entry.active_layers,
                        unit_override: entry.unit_override,
                        qty: entry.qty,
                        analysis,
                        quote,
                    });
                }
                self.selected_idx = if self.parts.is_empty() { None } else { Some(0) };
                self.camera.fitted_for_part_id = None;
                self.recompute_summary();
                self.recompute_1d();
                self.current_project_path = Some(path.to_path_buf());
                self.set_toast(
                    format!(
                        "{}: {}",
                        self.lang.pick("已打开工程", "Opened"),
                        path.file_name().unwrap_or_default().to_string_lossy()
                    ),
                    false,
                );
            }
            Err(e) => self.set_toast(e.to_string(), true),
        }
    }

    fn export_current_xlsx(&mut self) {
        match self.mode {
            WorkMode::SheetQuote => {
                if self.parts.is_empty() {
                    return;
                }
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("Excel Workbook", &["xlsx"])
                    .set_file_name("ZenNest_SheetMetal_Quote.xlsx")
                    .save_file()
                {
                    let rows: Vec<QuoteExportItem<'_>> = self
                        .parts
                        .iter()
                        .map(|p| QuoteExportItem {
                            part_name: &p.raw.name,
                            analysis: &p.analysis,
                            quote: &p.quote,
                        })
                        .collect();
                    match export_sheet_quote_xlsx(&path, &rows, &self.batch_summary, &self.pricing)
                    {
                        Ok(()) => self.set_toast(
                            format!(
                                "{}: {}",
                                self.lang.pick("已导出 Excel 报价单", "Exported XLSX"),
                                path.display()
                            ),
                            false,
                        ),
                        Err(e) => self.set_toast(e.to_string(), true),
                    }
                }
            }
            WorkMode::Cutting1D => {
                if self.result_1d.bars.is_empty() {
                    return;
                }
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("Excel Workbook", &["xlsx"])
                    .set_file_name("ZenNest_1D_CuttingPlan.xlsx")
                    .save_file()
                {
                    match export_cutting_1d_xlsx(&path, &self.cfg_1d, &self.result_1d) {
                        Ok(()) => self.set_toast(
                            format!(
                                "{}: {}",
                                self.lang.pick("已导出 Excel 下料单", "Exported XLSX"),
                                path.display()
                            ),
                            false,
                        ),
                        Err(e) => self.set_toast(e.to_string(), true),
                    }
                }
            }
        }
    }

    fn export_current_csv(&mut self) {
        match self.mode {
            WorkMode::SheetQuote => {
                if self.parts.is_empty() {
                    return;
                }
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("CSV (UTF-8)", &["csv"])
                    .set_file_name("ZenNest_SheetMetal_Quote.csv")
                    .save_file()
                {
                    let rows: Vec<QuoteExportItem<'_>> = self
                        .parts
                        .iter()
                        .map(|p| QuoteExportItem {
                            part_name: &p.raw.name,
                            analysis: &p.analysis,
                            quote: &p.quote,
                        })
                        .collect();
                    match export_sheet_quote_csv(&path, &rows, &self.batch_summary, &self.pricing) {
                        Ok(()) => self.set_toast(
                            format!(
                                "{}: {}",
                                self.lang.pick("已导出 CSV 报价单", "Exported CSV"),
                                path.display()
                            ),
                            false,
                        ),
                        Err(e) => self.set_toast(e.to_string(), true),
                    }
                }
            }
            WorkMode::Cutting1D => {
                if self.result_1d.bars.is_empty() {
                    return;
                }
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("CSV (UTF-8)", &["csv"])
                    .set_file_name("ZenNest_1D_CuttingPlan.csv")
                    .save_file()
                {
                    match export_cutting_1d_csv(&path, &self.cfg_1d, &self.result_1d) {
                        Ok(()) => self.set_toast(
                            format!(
                                "{}: {}",
                                self.lang.pick("已导出 CSV 下料单", "Exported CSV"),
                                path.display()
                            ),
                            false,
                        ),
                        Err(e) => self.set_toast(e.to_string(), true),
                    }
                }
            }
        }
    }

    fn copy_quote_summary_to_clipboard(&mut self) {
        let s = &self.batch_summary;
        let text = format!(
            "ZenNest 激光钣金核价汇总\n材质: {} | 板厚: {:.2} mm | 零件种数: {} | 总件数: {}\n总有效切割长: {:.2} m | 总穿孔: {} 次\n总净重: {:.2} kg | 总毛重: {:.2} kg\n材料费: {:.2} 元 | 切割费: {:.2} 元 | 穿孔费: {:.2} 元 | 附加费: {:.2} 元\n批量预估总价: {:.2} 元",
            self.pricing.material_name,
            self.pricing.thickness_mm,
            s.part_types,
            s.total_qty,
            s.total_cut_length_m,
            s.total_pierces,
            s.total_net_weight_kg,
            s.total_gross_weight_kg,
            s.total_material_cost,
            s.total_cutting_cost,
            s.total_pierce_cost,
            s.total_setup_cost,
            s.grand_total
        );
        match arboard::Clipboard::new().and_then(|mut cb| cb.set_text(text)) {
            Ok(()) => self.set_toast(
                self.lang
                    .pick("已复制全批报价汇总到剪贴板", "Copied quote summary to clipboard"),
                false,
            ),
            Err(e) => self.set_toast(e.to_string(), true),
        }
    }

    fn trigger_import_dialog(&mut self) {
        if let Some(files) = rfd::FileDialog::new()
            .add_filter("CAD Drawings & Projects", &["dxf", "dwg", "zennest"])
            .pick_files()
        {
            self.import_paths(&files);
        }
    }

    fn trigger_update_check(&mut self, ctx: egui::Context) {
        let (tx, rx) = mpsc::channel();
        let ver = env!("CARGO_PKG_VERSION").to_string();
        std::thread::spawn(move || {
            let res = check_latest_release(&ver);
            let _ = tx.send(res);
            ctx.request_repaint();
        });
        self.update_state = UpdateState::Checking(rx);
    }

    fn poll_update_check(&mut self) {
        if let UpdateState::Checking(ref rx) = self.update_state {
            if let Ok(res) = rx.try_recv() {
                self.update_state = UpdateState::Done(res);
            }
        }
    }

    fn show_top_bar(&mut self, ui: &mut egui::Ui, p: &ThemePalette) {
        let ctx = ui.ctx().clone();
        egui::Panel::top("zennest_top_bar")
            .exact_size(46.0)
            .frame(
                egui::Frame::new()
                    .fill(p.surface_bar)
                    .stroke(Stroke::new(1.0, p.border))
                    .inner_margin(Margin::symmetric(12, 6)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;

                    // 品牌标
                    egui::Frame::new()
                        .fill(p.accent)
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::symmetric(6, 2))
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new("ZN")
                                    .size(12.0)
                                    .strong()
                                    .color(Color32::WHITE),
                            );
                        });
                    ui.label(
                        egui::RichText::new("ZenNest")
                            .size(14.5)
                            .strong()
                            .color(p.text_primary),
                    );

                    subtle_vsep(ui, p);

                    // 双工作模式分段胶囊
                    egui::Frame::new()
                        .fill(p.surface_subtle)
                        .stroke(Stroke::new(1.0, p.border))
                        .corner_radius(CornerRadius::same(7))
                        .inner_margin(Margin::same(2))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                if segment_tab(
                                    ui,
                                    p,
                                    self.mode == WorkMode::SheetQuote,
                                    self.lang.pick("DXF/DWG 审图核价", "Sheet Inspection & Quote"),
                                )
                                .clicked()
                                {
                                    self.mode = WorkMode::SheetQuote;
                                }
                                if segment_tab(
                                    ui,
                                    p,
                                    self.mode == WorkMode::Cutting1D,
                                    self.lang.pick("1D 型材下料优化", "1D Stock Cutting"),
                                )
                                .clicked()
                                {
                                    self.mode = WorkMode::Cutting1D;
                                }
                            });
                        });

                    subtle_vsep(ui, p);

                    if self.mode == WorkMode::SheetQuote {
                        if primary_btn(
                            ui,
                            p,
                            self.lang.pick("导入图纸", "Import CAD"),
                            true,
                        )
                        .clicked()
                        {
                            self.trigger_import_dialog();
                        }
                        if toolbar_btn(
                            ui,
                            p,
                            self.lang.pick("加载示例", "Demo"),
                            true,
                        )
                        .clicked()
                        {
                            self.load_demo_parts();
                        }
                    }

                    if toolbar_btn(ui, p, self.lang.pick("打开工程", "Open"), true).clicked() {
                        self.open_project_dialog();
                    }
                    if toolbar_btn(ui, p, self.lang.pick("保存工程", "Save"), true).clicked() {
                        self.save_project_dialog();
                    }

                    subtle_vsep(ui, p);

                    let can_export = match self.mode {
                        WorkMode::SheetQuote => !self.parts.is_empty(),
                        WorkMode::Cutting1D => !self.result_1d.bars.is_empty(),
                    };
                    if toolbar_btn(ui, p, self.lang.pick("导出 XLSX", "Export XLSX"), can_export)
                        .clicked()
                    {
                        self.export_current_xlsx();
                    }
                    if toolbar_btn(ui, p, self.lang.pick("导出 CSV", "Export CSV"), can_export)
                        .clicked()
                    {
                        self.export_current_csv();
                    }

                    // 右侧系统工具组
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if toolbar_btn(ui, p, self.lang.pick("关于", "About"), true).clicked() {
                            self.about_tab = AboutTab::About;
                            self.show_about = true;
                        }
                        let theme_lbl = if self.dark_theme {
                            self.lang.pick("浅色", "Light")
                        } else {
                            self.lang.pick("深色", "Dark")
                        };
                        if toolbar_btn(ui, p, theme_lbl, true).clicked() {
                            self.dark_theme = !self.dark_theme;
                            apply_theme(&ctx, self.dark_theme);
                        }
                        let lang_lbl = if self.lang.is_en() { "中文" } else { "EN" };
                        if toolbar_btn(ui, p, lang_lbl, true).clicked() {
                            self.lang = self.lang.toggle();
                        }
                    });
                });
            });
    }

    fn show_sheet_quote_workspace(&mut self, ui: &mut egui::Ui, p: &ThemePalette) {
        // 左侧批量零件队列面板
        egui::Panel::left("sheet_parts_queue")
            .resizable(true)
            .default_size(252.0)
            .min_size(210.0)
            .max_size(360.0)
            .frame(
                egui::Frame::new()
                    .fill(p.surface_panel)
                    .stroke(Stroke::new(1.0, p.border))
                    .inner_margin(Margin::same(10)),
            )
            .show(ui, |ui| {
                let badge = format!("{}", self.parts.len());
                ui.horizontal(|ui| {
                    section_header(
                        ui,
                        p,
                        self.lang.pick("批量零件队列", "Part Queue"),
                        Some(&badge),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if !self.parts.is_empty()
                            && ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new(self.lang.pick("清空", "Clear"))
                                            .size(11.0)
                                            .color(p.text_muted),
                                    )
                                    .fill(Color32::TRANSPARENT)
                                    .stroke(Stroke::NONE),
                                )
                                .clicked()
                        {
                            self.parts.clear();
                            self.selected_idx = None;
                            self.recompute_summary();
                        }
                    });
                });
                ui.add_space(6.0);

                let mut delete_idx: Option<usize> = None;
                let mut qty_changed_idx: Option<usize> = None;

                egui::ScrollArea::vertical()
                    .id_salt("parts_queue_scroll")
                    .show(ui, |ui| {
                        if self.parts.is_empty() {
                            ui.add_space(24.0);
                            ui.vertical_centered(|ui| {
                                ui.label(
                                    egui::RichText::new(self.lang.pick(
                                        "暂无零件\n支持拖放多个 DXF/DWG 或文件夹",
                                        "No parts yet\nDrag & drop DXF/DWG files or folders",
                                    ))
                                    .size(12.0)
                                    .color(p.text_muted),
                                );
                            });
                            return;
                        }

                        for (idx, part) in self.parts.iter_mut().enumerate() {
                            let selected = self.selected_idx == Some(idx);
                            let fill = if selected {
                                p.accent_soft
                            } else {
                                p.surface_elevated
                            };
                            let stroke = Stroke::new(
                                1.0,
                                if selected { p.accent_border } else { p.border },
                            );

                            let frame_resp = egui::Frame::new()
                                .fill(fill)
                                .stroke(stroke)
                                .corner_radius(CornerRadius::same(7))
                                .inner_margin(Margin::symmetric(8, 7))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        // 工艺状态圆点
                                        let status_col = if part.analysis.has_critical_open_gap() {
                                            p.danger
                                        } else if part.analysis.has_issues() {
                                            p.warning
                                        } else {
                                            p.success
                                        };
                                        let (dr, _) = ui.allocate_exact_size(
                                            Vec2::splat(9.0),
                                            Sense::hover(),
                                        );
                                        ui.painter().circle_filled(dr.center(), 4.2, status_col);

                                        let name_max_w = (ui.available_width() - 26.0).max(60.0);
                                        let name_lbl = ui
                                            .allocate_ui_with_layout(
                                                Vec2::new(name_max_w, 18.0),
                                                egui::Layout::left_to_right(egui::Align::Center),
                                                |ui| {
                                                    ui.add(
                                                        egui::Label::new(
                                                            egui::RichText::new(&part.raw.name)
                                                                .size(12.0)
                                                                .strong()
                                                                .color(p.text_primary),
                                                        )
                                                        .truncate()
                                                        .sense(Sense::click()),
                                                    )
                                                },
                                            )
                                            .inner;
                                        if name_lbl.clicked() {
                                            self.selected_idx = Some(idx);
                                        }

                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            egui::RichText::new("×")
                                                                .size(12.5)
                                                                .color(p.text_muted),
                                                        )
                                                        .fill(Color32::TRANSPARENT)
                                                        .stroke(Stroke::NONE),
                                                    )
                                                    .clicked()
                                                {
                                                    delete_idx = Some(idx);
                                                }
                                            },
                                        );
                                    });

                                    ui.add_space(3.0);
                                    ui.horizontal(|ui| {
                                        let dim_txt = format!(
                                            "{:.0}×{:.0} mm",
                                            part.analysis.bbox_w_mm, part.analysis.bbox_h_mm
                                        );
                                        ui.label(
                                            egui::RichText::new(dim_txt)
                                                .font(FontId::monospace(10.5))
                                                .color(p.text_secondary),
                                        );

                                        if part.analysis.has_issues() {
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "· {}{}",
                                                    part.analysis.issue_count(),
                                                    self.lang.pick("项", "!")
                                                ))
                                                .size(10.5)
                                                .color(if part.analysis.has_critical_open_gap() {
                                                    p.danger
                                                } else {
                                                    p.warning
                                                }),
                                            );
                                        }

                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if ui
                                                    .add(
                                                        egui::DragValue::new(&mut part.qty)
                                                            .prefix("×")
                                                            .speed(0.2)
                                                            .range(1..=100_000),
                                                    )
                                                    .changed()
                                                {
                                                    qty_changed_idx = Some(idx);
                                                }
                                            },
                                        );
                                    });
                                });

                            if frame_resp.response.interact(Sense::click()).clicked() {
                                self.selected_idx = Some(idx);
                            }
                            ui.add_space(5.0);
                        }
                    });

                if let Some(rm) = delete_idx {
                    self.parts.remove(rm);
                    if self.parts.is_empty() {
                        self.selected_idx = None;
                    } else if let Some(sel) = self.selected_idx {
                        if sel >= self.parts.len() {
                            self.selected_idx = Some(self.parts.len() - 1);
                        }
                    }
                    self.camera.fitted_for_part_id = None;
                    self.recompute_summary();
                } else if let Some(qi) = qty_changed_idx {
                    if let Some(item) = self.parts.get_mut(qi) {
                        item.quote = calculate_part_quote(&item.analysis, &self.pricing, item.qty);
                    }
                    self.recompute_summary();
                }
            });

        // 右侧核价参数 + 单件明细 + 全批报价总览面板
        egui::Panel::right("sheet_pricing_panel")
            .resizable(true)
            .default_size(310.0)
            .min_size(275.0)
            .max_size(420.0)
            .frame(
                egui::Frame::new()
                    .fill(p.surface_panel)
                    .stroke(Stroke::new(1.0, p.border))
                    .inner_margin(Margin::same(12)),
            )
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("pricing_right_scroll")
                    .show(ui, |ui| {
                        self.show_pricing_and_summary_panel(ui, p);
                    });
            });

        // 中央 2D 矢量审图主画布
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(p.canvas_bg).inner_margin(Margin::ZERO))
            .show(ui, |ui| {
                self.last_canvas_viewport = Some(ui.available_rect_before_wrap());
                let sel_idx = self.selected_idx.filter(|&i| i < self.parts.len());
                let canvas_actions = if let Some(idx) = sel_idx {
                    let part = &mut self.parts[idx];
                    show_part_canvas(
                        ui,
                        p,
                        self.lang,
                        Some(part.id),
                        Some(&part.raw),
                        Some(&mut part.active_layers),
                        part.unit_override,
                        Some(&part.analysis),
                        &mut self.camera,
                        &mut self.canvas_opts,
                    )
                } else {
                    show_part_canvas(
                        ui,
                        p,
                        self.lang,
                        None,
                        None,
                        None,
                        None,
                        None,
                        &mut self.camera,
                        &mut self.canvas_opts,
                    )
                };

                if let Some(idx) = sel_idx {
                    if let Some(new_unit) = canvas_actions.unit_changed {
                        self.parts[idx].unit_override = new_unit;
                        self.recompute_single_part(idx);
                        self.camera.fitted_for_part_id = None;
                    } else if canvas_actions.layers_changed {
                        self.recompute_single_part(idx);
                    }
                }
                if canvas_actions.load_demo_clicked {
                    self.load_demo_parts();
                }
                if canvas_actions.import_clicked {
                    self.trigger_import_dialog();
                }
            });
    }

    fn show_pricing_and_summary_panel(&mut self, ui: &mut egui::Ui, p: &ThemePalette) {
        let lang = self.lang;
        section_header(ui, p, lang.pick("钣金材质与核价参数", "Material & Pricing"), None);
        ui.add_space(6.0);

        let mut pricing_changed = false;
        let mut inspect_changed = false;

        card_frame(p).show(ui, |ui| {
            // 材质预设下拉
            ui.horizontal(|ui| {
                ui.label(lang.pick("材质预设", "Material"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    egui::ComboBox::from_id_salt("material_preset_combo")
                        .width(160.0)
                        .selected_text(&self.pricing.material_name)
                        .show_ui(ui, |ui| {
                            for preset in MATERIAL_PRESETS {
                                let label = if lang.is_en() {
                                    preset.name_en
                                } else {
                                    preset.name_zh
                                };
                                let selected = self.pricing.material_id == preset.id;
                                if ui.selectable_label(selected, label).clicked() {
                                    self.pricing.apply_preset(preset, lang.is_en());
                                    pricing_changed = true;
                                }
                            }
                        });
                });
            });
            ui.add_space(5.0);

            egui::Grid::new("grid_pricing_inputs")
                .num_columns(2)
                .spacing([10.0, 5.0])
                .show(ui, |ui| {
                    ui.label(lang.pick("密度 (g/cm³)", "Density (g/cm³)"));
                    pricing_changed |= ui
                        .add(
                            egui::DragValue::new(&mut self.pricing.density_g_cm3)
                                .speed(0.05)
                                .range(0.1..=25.0)
                                .fixed_decimals(2),
                        )
                        .changed();
                    ui.end_row();

                    ui.label(lang.pick("板厚 (mm)", "Thickness (mm)"));
                    pricing_changed |= ui
                        .add(
                            egui::DragValue::new(&mut self.pricing.thickness_mm)
                                .speed(0.1)
                                .range(0.1..=200.0)
                                .fixed_decimals(2),
                        )
                        .changed();
                    ui.end_row();

                    ui.label(lang.pick("板材单价 (元/kg)", "Material (CNY/kg)"));
                    pricing_changed |= ui
                        .add(
                            egui::DragValue::new(&mut self.pricing.material_price_per_kg)
                                .speed(0.2)
                                .range(0.0..=5000.0)
                                .fixed_decimals(2),
                        )
                        .changed();
                    ui.end_row();

                    ui.label(lang.pick("切割单价 (元/m)", "Cutting (CNY/m)"));
                    pricing_changed |= ui
                        .add(
                            egui::DragValue::new(&mut self.pricing.cut_price_per_m)
                                .speed(0.1)
                                .range(0.0..=500.0)
                                .fixed_decimals(2),
                        )
                        .changed();
                    ui.end_row();

                    ui.label(lang.pick("穿孔单价 (元/次)", "Pierce (CNY/ea)"));
                    pricing_changed |= ui
                        .add(
                            egui::DragValue::new(&mut self.pricing.pierce_price)
                                .speed(0.02)
                                .range(0.0..=100.0)
                                .fixed_decimals(2),
                        )
                        .changed();
                    ui.end_row();

                    ui.label(lang.pick("单件附加费 (元)", "Setup Fee (CNY)"));
                    pricing_changed |= ui
                        .add(
                            egui::DragValue::new(&mut self.pricing.setup_fee_per_part)
                                .speed(0.1)
                                .range(0.0..=1000.0)
                                .fixed_decimals(2),
                        )
                        .changed();
                    ui.end_row();
                });

            ui.add_space(6.0);
            // 毛重 / 净重计料切换
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(lang.pick("计料模式", "Weight Billing"))
                        .size(12.0)
                        .color(p.text_secondary),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .selectable_label(
                            self.pricing.billing_mode == WeightBillingMode::NetArea,
                            lang.pick("净重", "Net"),
                        )
                        .clicked()
                    {
                        self.pricing.billing_mode = WeightBillingMode::NetArea;
                        pricing_changed = true;
                    }
                    if ui
                        .selectable_label(
                            self.pricing.billing_mode == WeightBillingMode::GrossRect,
                            lang.pick("毛重(矩形)", "Gross"),
                        )
                        .clicked()
                    {
                        self.pricing.billing_mode = WeightBillingMode::GrossRect;
                        pricing_changed = true;
                    }
                });
            });
        });

        ui.add_space(8.0);

        // 质检容差高级折叠区
        egui::CollapsingHeader::new(
            egui::RichText::new(lang.pick("工艺质检容差设置", "Inspection Tolerances"))
                .size(12.0)
                .strong()
                .color(p.text_secondary),
        )
        .default_open(false)
        .show(ui, |ui| {
            card_frame(p).show(ui, |ui| {
                egui::Grid::new("grid_inspect_tol")
                    .num_columns(2)
                    .spacing([8.0, 5.0])
                    .show(ui, |ui| {
                        ui.label(lang.pick("微碎线阈值 (mm)", "Micro Thresh (mm)"));
                        inspect_changed |= ui
                            .add(
                                egui::DragValue::new(&mut self.inspect_cfg.micro_threshold_mm)
                                    .speed(0.01)
                                    .range(0.01..=5.0)
                                    .fixed_decimals(2),
                            )
                            .changed();
                        ui.end_row();

                        ui.label(lang.pick("重线距离容差 (mm)", "Dup Tol (mm)"));
                        inspect_changed |= ui
                            .add(
                                egui::DragValue::new(&mut self.inspect_cfg.dup_tol_mm)
                                    .speed(0.005)
                                    .range(0.001..=1.0)
                                    .fixed_decimals(3),
                            )
                            .changed();
                        ui.end_row();

                        ui.label(lang.pick("断口缝合容差 (mm)", "Gap Weld (mm)"));
                        inspect_changed |= ui
                            .add(
                                egui::DragValue::new(&mut self.inspect_cfg.gap_tol_mm)
                                    .speed(0.005)
                                    .range(0.001..=2.0)
                                    .fixed_decimals(3),
                            )
                            .changed();
                        ui.end_row();
                    });
                inspect_changed |= ui
                    .checkbox(
                        &mut self.inspect_cfg.dedup_for_pricing,
                        lang.pick("核价自动扣除重线重叠长度", "Auto-deduplicate overlap length"),
                    )
                    .changed();
            });
        });

        if inspect_changed {
            self.recompute_all_analysis();
        } else if pricing_changed {
            self.recompute_all_quotes();
        }

        ui.add_space(10.0);

        // 当前选中零件工艺算量明细
        if let Some(part) = self.selected_idx.and_then(|i| self.parts.get(i)) {
            let a = &part.analysis;
            let q = &part.quote;
            section_header(
                ui,
                p,
                lang.pick("当前零件工艺明细", "Selected Part Breakdown"),
                None,
            );
            ui.add_space(5.0);

            card_frame(p).show(ui, |ui| {
                kv_row(
                    ui,
                    p,
                    lang.pick("外包尺寸", "Bounding Box"),
                    &format!("{:.1} × {:.1} mm", a.bbox_w_mm, a.bbox_h_mm),
                );
                kv_row(
                    ui,
                    p,
                    lang.pick("净面积 / 毛坯面积", "Net / Gross Area"),
                    &format!(
                        "{:.0} / {:.0} mm²",
                        a.net_area_mm2, a.gross_area_mm2
                    ),
                );
                kv_row(
                    ui,
                    p,
                    lang.pick("有效切割总长", "Effective Cut Len"),
                    &format!("{:.3} m", a.effective_cut_length_mm / 1000.0),
                );
                if a.duplicate_overlap_length_mm > 0.01 {
                    kv_row_colored(
                        ui,
                        p,
                        lang.pick("已检出重线重叠", "Duplicate Overlap"),
                        &format!("-{:.1} mm", a.duplicate_overlap_length_mm),
                        p.warning,
                    );
                }
                kv_row(
                    ui,
                    p,
                    lang.pick("穿孔数 (外/内/开放)", "Pierces (Out/In/Open)"),
                    &format!(
                        "{} ({}/{}/{})",
                        a.pierce_count,
                        a.outer_loop_count,
                        a.inner_hole_count,
                        a.open_chains.len()
                    ),
                );
                kv_row(
                    ui,
                    p,
                    lang.pick("单件净重 / 毛重", "Net / Gross Wt"),
                    &format!("{:.3} / {:.3} kg", q.net_weight_kg, q.gross_weight_kg),
                );

                ui.separator();
                kv_row(
                    ui,
                    p,
                    lang.pick("材料费 / 切割费", "Mat / Cut Cost"),
                    &format!("{:.2} / {:.2} 元", q.material_cost, q.cutting_cost),
                );
                kv_row(
                    ui,
                    p,
                    lang.pick("穿孔费 / 附加费", "Pierce / Setup"),
                    &format!("{:.2} / {:.2} 元", q.pierce_cost, q.setup_cost),
                );
                ui.add_space(3.0);
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(lang.pick("单件预估价", "Unit Price"))
                            .size(12.5)
                            .strong()
                            .color(p.text_primary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(format!("¥ {:.2}", q.unit_price))
                                .size(15.0)
                                .strong()
                                .color(p.accent),
                        );
                    });
                });
                kv_row(
                    ui,
                    p,
                    &format!("{} (×{})", lang.pick("本件小计", "Subtotal"), q.qty),
                    &format!("¥ {:.2}", q.batch_total),
                );
            });
            ui.add_space(10.0);
        }

        // 全批报价总览卡
        section_header(ui, p, lang.pick("全批报价总览", "Batch Quote Summary"), None);
        ui.add_space(5.0);

        let sum = self.batch_summary.clone();
        egui::Frame::new()
            .fill(if p.dark {
                Color32::from_rgb(33, 30, 24)
            } else {
                Color32::from_rgb(255, 251, 235)
            })
            .stroke(Stroke::new(1.0, p.accent_border))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::same(11))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(lang.pick("批量预估总价", "Grand Total"))
                            .size(12.5)
                            .strong()
                            .color(p.text_primary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(format!("¥ {:.2}", sum.grand_total))
                                .size(20.0)
                                .strong()
                                .color(p.accent),
                        );
                    });
                });
                ui.add_space(4.0);
                kv_row(
                    ui,
                    p,
                    lang.pick("总件数 / 种类", "Total Qty / Types"),
                    &format!("{} / {}", sum.total_qty, sum.part_types),
                );
                kv_row(
                    ui,
                    p,
                    lang.pick("总切长 / 总穿孔", "Total Cut / Pierces"),
                    &format!("{:.2} m / {}", sum.total_cut_length_m, sum.total_pierces),
                );
                kv_row(
                    ui,
                    p,
                    lang.pick("总净重 / 总毛重", "Total Net / Gross"),
                    &format!(
                        "{:.2} / {:.2} kg",
                        sum.total_net_weight_kg, sum.total_gross_weight_kg
                    ),
                );
                ui.add_space(6.0);
                if ui
                    .add_enabled(
                        !self.parts.is_empty(),
                        egui::Button::new(
                            egui::RichText::new(lang.pick("复制报价摘要", "Copy Quote Summary"))
                                .size(12.0),
                        )
                        .min_size(Vec2::new(ui.available_width(), 26.0)),
                    )
                    .clicked()
                {
                    self.copy_quote_summary_to_clipboard();
                }
            });
    }

    fn draw_about_dialog(&mut self, ctx: &egui::Context, p: &ThemePalette) {
        if !self.show_about {
            return;
        }
        let lang = self.lang;
        let backdrop = if self.dark_theme {
            Color32::from_rgba_unmultiplied(0, 0, 0, 128)
        } else {
            Color32::from_rgba_unmultiplied(15, 23, 42, 72)
        };
        let card_shadow = egui::epaint::Shadow {
            offset: [0, 12],
            blur: 32,
            spread: 0,
            color: Color32::from_rgba_unmultiplied(0, 0, 0, if self.dark_theme { 150 } else { 42 }),
        };
        let modal_frame = egui::Frame::new()
            .fill(p.surface_elevated)
            .stroke(Stroke::new(1.0, p.border_strong))
            .corner_radius(CornerRadius::same(12))
            .shadow(card_shadow)
            .inner_margin(Margin::same(18));

        let mut close_now = false;
        let mut trigger_check = false;
        let mut open_url: Option<(String, String)> = None;
        let mut copy_repo = false;

        let modal = egui::Modal::new(egui::Id::new("about_zennest_modal"))
            .frame(modal_frame)
            .backdrop_color(backdrop)
            .show(ctx, |ui| {
                ui.set_width(430.0);

                // 顶栏：左侧「关于 / 快捷键」双标签胶囊，右侧极简关闭按钮
                ui.horizontal(|ui| {
                    egui::Frame::new()
                        .fill(p.surface_subtle)
                        .corner_radius(CornerRadius::same(7))
                        .inner_margin(Margin::symmetric(3, 2))
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            if segment_tab(
                                ui,
                                p,
                                self.about_tab == AboutTab::About,
                                lang.pick("关于", "About"),
                            )
                            .clicked()
                            {
                                self.about_tab = AboutTab::About;
                            }
                            if segment_tab(
                                ui,
                                p,
                                self.about_tab == AboutTab::Shortcuts,
                                lang.pick("快捷键", "Shortcuts"),
                            )
                            .clicked()
                            {
                                self.about_tab = AboutTab::Shortcuts;
                            }
                        });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if mini_icon_btn(
                            ui,
                            p,
                            "×",
                            false,
                            lang.pick("关闭 (Esc)", "Close (Esc)"),
                        )
                        .clicked()
                        {
                            close_now = true;
                        }
                    });
                });

                ui.add_space(14.0);

                match self.about_tab {
                    AboutTab::About => {
                        // 1. 品牌标识头：52x52 真实图标 + ZenNest + 版本/协议胶囊 + 一句话产品定位
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 14.0;
                            self.paint_brand_icon(ui, 52.0);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 5.0;
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 7.0;
                                    ui.label(
                                        egui::RichText::new("ZenNest")
                                            .size(20.0)
                                            .strong()
                                            .color(p.text_primary),
                                    );
                                    paint_pill(
                                        ui,
                                        p.accent_soft,
                                        Some(p.accent_border),
                                        p.accent_text,
                                        APP_VERSION,
                                    );
                                    paint_pill(
                                        ui,
                                        p.surface_subtle,
                                        Some(p.border),
                                        p.text_secondary,
                                        APP_LICENSE,
                                    );
                                });
                                ui.label(
                                    egui::RichText::new(lang.pick(
                                        "轻量原生 DXF/DWG 激光钣金审图核价与 1D 下料工具",
                                        "Minimalist Native DXF/DWG Sheet Quote & 1D Cutting Tool",
                                    ))
                                    .size(13.0)
                                    .color(p.text_secondary),
                                );
                            });
                        });

                        ui.add_space(16.0);

                        // 2. 开源仓库、问题反馈与手动版本检查信息卡片（3 行标准栏）
                        egui::Frame::new()
                            .fill(p.surface_subtle)
                            .stroke(Stroke::new(1.0, p.border))
                            .corner_radius(CornerRadius::same(9))
                            .inner_margin(Margin::symmetric(12, 10))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.spacing_mut().item_spacing.y = 8.0;

                                // 行 1：开源仓库 + 复制按钮
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(lang.pick("开源仓库", "Repository"))
                                            .size(12.0)
                                            .color(p.text_muted),
                                    );
                                    ui.add_space(6.0);
                                    let link = ui
                                        .add(
                                            egui::Label::new(
                                                egui::RichText::new("github.com/alaonx/ZenNest")
                                                    .size(12.5)
                                                    .color(p.accent_text),
                                            )
                                            .sense(Sense::click()),
                                        )
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .on_hover_text(format!(
                                            "{} {}",
                                            lang.pick("在浏览器中打开", "Open in browser:"),
                                            GITHUB_REPO_URL
                                        ));
                                    if link.clicked() {
                                        open_url = Some((
                                            GITHUB_REPO_URL.to_string(),
                                            lang.pick(
                                                "正在浏览器打开 GitHub 开源仓库",
                                                "Opening GitHub repository in browser",
                                            )
                                            .to_string(),
                                        ));
                                    }
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        egui::RichText::new(
                                                            lang.pick("复制", "Copy"),
                                                        )
                                                        .size(11.5)
                                                        .color(p.text_secondary),
                                                    )
                                                    .min_size(Vec2::new(46.0, 22.0)),
                                                )
                                                .on_hover_text(lang.pick(
                                                    "复制 GitHub 仓库地址",
                                                    "Copy repository URL",
                                                ))
                                                .clicked()
                                            {
                                                copy_repo = true;
                                            }
                                        },
                                    );
                                });

                                ui.separator();

                                // 行 2：问题反馈 (GitHub Issues)
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(lang.pick("问题反馈", "Feedback"))
                                            .size(12.0)
                                            .color(p.text_muted),
                                    );
                                    ui.add_space(6.0);
                                    let issue_link = ui
                                        .add(
                                            egui::Label::new(
                                                egui::RichText::new(lang.pick(
                                                    "GitHub Issues · 反馈图纸质检或核价建议",
                                                    "GitHub Issues · Report bugs or quote feedback",
                                                ))
                                                .size(12.5)
                                                .color(p.accent_text),
                                            )
                                            .sense(Sense::click()),
                                        )
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .on_hover_text(format!(
                                            "{} {}",
                                            lang.pick("在浏览器中打开", "Open in browser:"),
                                            GITHUB_ISSUES_URL
                                        ));
                                    if issue_link.clicked() {
                                        open_url = Some((
                                            GITHUB_ISSUES_URL.to_string(),
                                            lang.pick(
                                                "正在浏览器打开 GitHub Issues",
                                                "Opening GitHub Issues in browser",
                                            )
                                            .to_string(),
                                        ));
                                    }
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.label(
                                                egui::RichText::new("↗")
                                                    .size(12.0)
                                                    .color(p.text_muted),
                                            );
                                        },
                                    );
                                });

                                ui.separator();

                                // 行 3：纯手动检查更新（5 态，日常零后台联网）
                                let mut release_summary: Option<String> = None;

                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(lang.pick("版本更新", "Updates"))
                                            .size(12.0)
                                            .color(p.text_muted),
                                    );
                                    ui.add_space(6.0);
                                    match &self.update_state {
                                        UpdateState::Idle => {
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "{} {}",
                                                    lang.pick("当前", "Current"),
                                                    APP_VERSION
                                                ))
                                                .size(12.0)
                                                .color(p.text_secondary),
                                            );
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if ui
                                                        .add(
                                                            egui::Button::new(
                                                                egui::RichText::new(lang.pick(
                                                                    "检查更新",
                                                                    "Check",
                                                                ))
                                                                .size(11.5)
                                                                .color(p.text_primary),
                                                            )
                                                            .min_size(Vec2::new(64.0, 22.0)),
                                                        )
                                                        .on_hover_text(lang.pick(
                                                            "手动查询 GitHub Releases 是否有新版本（不会在后台自动联网）",
                                                            "Manually check GitHub Releases (no background network calls)",
                                                        ))
                                                        .clicked()
                                                    {
                                                        trigger_check = true;
                                                    }
                                                },
                                            );
                                        }
                                        UpdateState::Checking(_) => {
                                            ui.spinner();
                                            ui.label(
                                                egui::RichText::new(lang.pick(
                                                    "正在检查 GitHub 最新版本...",
                                                    "Checking GitHub Releases...",
                                                ))
                                                .size(12.0)
                                                .color(p.text_secondary),
                                            );
                                        }
                                        UpdateState::Done(UpdateCheckResult::UpToDate {
                                            latest_tag,
                                        }) => {
                                            let msg = match latest_tag {
                                                Some(tag) => format!(
                                                    "{} ({})",
                                                    lang.pick("已是最新版本", "Up to date"),
                                                    tag
                                                ),
                                                None => lang
                                                    .pick("已是最新版本", "Up to date")
                                                    .to_string(),
                                            };
                                            ui.label(
                                                egui::RichText::new(msg)
                                                    .size(12.0)
                                                    .color(p.success),
                                            );
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if ui
                                                        .add(
                                                            egui::Button::new(
                                                                egui::RichText::new(lang.pick(
                                                                    "重新检查",
                                                                    "Recheck",
                                                                ))
                                                                .size(11.5)
                                                                .color(p.text_secondary),
                                                            )
                                                            .min_size(Vec2::new(64.0, 22.0)),
                                                        )
                                                        .clicked()
                                                    {
                                                        trigger_check = true;
                                                    }
                                                },
                                            );
                                        }
                                        UpdateState::Done(UpdateCheckResult::Available(info)) => {
                                            release_summary = info.summary.clone();
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "{} {}",
                                                    lang.pick("发现新版本", "Update available"),
                                                    info.tag_name
                                                ))
                                                .size(12.5)
                                                .strong()
                                                .color(p.accent_text),
                                            );
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if ui
                                                        .add(
                                                            egui::Button::new(
                                                                egui::RichText::new(lang.pick(
                                                                    "前往下载 ↗",
                                                                    "Download ↗",
                                                                ))
                                                                .size(11.5)
                                                                .strong()
                                                                .color(p.accent_text),
                                                            )
                                                            .fill(p.accent_soft)
                                                            .stroke(Stroke::new(
                                                                1.0,
                                                                p.accent_border,
                                                            ))
                                                            .min_size(Vec2::new(76.0, 22.0)),
                                                        )
                                                        .on_hover_text(&info.html_url)
                                                        .clicked()
                                                    {
                                                        open_url = Some((
                                                            info.html_url.clone(),
                                                            lang.pick(
                                                                "正在浏览器打开 GitHub Releases 下载页",
                                                                "Opening GitHub Releases download page",
                                                            )
                                                            .to_string(),
                                                        ));
                                                    }
                                                },
                                            );
                                        }
                                        UpdateState::Done(UpdateCheckResult::Failed(err)) => {
                                            let err_w = (ui.available_width() - 62.0).max(80.0);
                                            ui.allocate_ui_with_layout(
                                                Vec2::new(err_w, 20.0),
                                                egui::Layout::left_to_right(egui::Align::Center),
                                                |ui| {
                                                    ui.add(
                                                        egui::Label::new(
                                                            egui::RichText::new(err)
                                                                .size(11.5)
                                                                .color(p.danger),
                                                        )
                                                        .truncate(),
                                                    )
                                                    .on_hover_text(err);
                                                },
                                            );
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if ui
                                                        .add(
                                                            egui::Button::new(
                                                                egui::RichText::new(lang.pick(
                                                                    "重试",
                                                                    "Retry",
                                                                ))
                                                                .size(11.5)
                                                                .color(p.text_secondary),
                                                            )
                                                            .min_size(Vec2::new(46.0, 22.0)),
                                                        )
                                                        .clicked()
                                                    {
                                                        trigger_check = true;
                                                    }
                                                },
                                            );
                                        }
                                    }
                                });

                                if let Some(summary) = release_summary {
                                    ui.add_space(4.0);
                                    egui::Frame::new()
                                        .fill(p.surface_elevated)
                                        .stroke(Stroke::new(1.0, p.border))
                                        .corner_radius(CornerRadius::same(6))
                                        .inner_margin(Margin::symmetric(9, 6))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.label(
                                                egui::RichText::new(summary)
                                                    .size(11.5)
                                                    .color(p.text_secondary),
                                            );
                                        });
                                }
                            });

                        ui.add_space(14.0);

                        // 3. 底栏绿色圆点本地离线隐私承诺
                        ui.horizontal(|ui| {
                            let (dot_rect, _) =
                                ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                            ui.painter().circle_filled(dot_rect.center(), 3.2, p.success);
                            ui.label(
                                egui::RichText::new(lang.pick(
                                    "完全本地离线 · 图纸与核价数据不上传",
                                    "100% offline · Drawings and quotes never leave your device",
                                ))
                                .size(12.0)
                                .color(p.text_secondary),
                            );
                        });
                    }
                    AboutTab::Shortcuts => {
                        let sections_zh: &[(&str, &[(&str, &str)])] = &[
                            (
                                "审图画布与视图",
                                &[
                                    ("左键 / 中键拖拽", "平移审图画布（滚轮以光标为中心缩放）"),
                                    ("双击画布 / F", "自适应居中显示当前零件"),
                                    ("L / B", "显隐切割图层浮窗 / 显隐毛坯外包尺寸框"),
                                ],
                            ),
                            (
                                "缺陷定位与模式切换",
                                &[
                                    ("N / Space", "一键居中放大定位下一处工艺缺陷"),
                                    ("↑ / ↓", "切换批量零件队列中的上一件 / 下一件"),
                                    ("1 / 2", "切换 DXF/DWG 审图核价 / 1D 型材下料优化"),
                                ],
                            ),
                            (
                                "工程存取与导出",
                                &[
                                    ("Ctrl+O / Ctrl+S", "导入图纸或打开工程 / 保存 .zennest 工程"),
                                    ("Ctrl+E / Ctrl+Shift+E", "导出当前 Excel (.xlsx) / CSV 报表"),
                                    ("Esc", "关闭图层浮窗或当前弹窗"),
                                ],
                            ),
                        ];
                        let sections_en: &[(&str, &[(&str, &str)])] = &[
                            (
                                "Canvas & View",
                                &[
                                    ("Drag LMB / MMB", "Pan canvas (Scroll wheel zooms at cursor)"),
                                    ("Double-Click / F", "Fit active part to viewport"),
                                    ("L / B", "Toggle cutting layers / bounding box"),
                                ],
                            ),
                            (
                                "Inspection & Modes",
                                &[
                                    ("N / Space", "Jump & zoom to next process defect"),
                                    ("↑ / ↓", "Select previous / next part in queue"),
                                    ("1 / 2", "Switch Sheet Quote / 1D Stock Cutting"),
                                ],
                            ),
                            (
                                "Project & Export",
                                &[
                                    ("Ctrl+O / Ctrl+S", "Import CAD or open / Save .zennest"),
                                    ("Ctrl+E / Ctrl+Shift+E", "Export Excel (.xlsx) / CSV report"),
                                    ("Esc", "Close layers popover or active modal"),
                                ],
                            ),
                        ];
                        let sections = if lang.is_en() {
                            sections_en
                        } else {
                            sections_zh
                        };

                        ui.spacing_mut().item_spacing.y = 10.0;
                        for (title, rows) in sections {
                            ui.label(
                                egui::RichText::new(*title)
                                    .size(12.0)
                                    .strong()
                                    .color(p.text_secondary),
                            );
                            egui::Frame::new()
                                .fill(p.surface_subtle)
                                .stroke(Stroke::new(1.0, p.border))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::symmetric(10, 7))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.spacing_mut().item_spacing.y = 5.0;
                                    for (keys, desc) in *rows {
                                        ui.horizontal(|ui| {
                                            paint_keycap(ui, p, keys);
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    ui.label(
                                                        egui::RichText::new(*desc)
                                                            .size(12.0)
                                                            .color(p.text_primary),
                                                    );
                                                },
                                            );
                                        });
                                    }
                                });
                        }
                    }
                }
            });

        if trigger_check {
            self.trigger_update_check(ctx.clone());
        }
        if let Some((url, toast)) = open_url {
            open_external_url(&url);
            self.set_toast(toast, false);
        }
        if copy_repo {
            if let Ok(mut cb) = arboard::Clipboard::new() {
                if cb.set_text(GITHUB_REPO_URL.to_string()).is_ok() {
                    self.set_toast(
                        format!(
                            "{}: {}",
                            lang.pick("已复制仓库地址", "Copied repository URL"),
                            GITHUB_REPO_URL
                        ),
                        false,
                    );
                }
            }
        }
        if close_now || modal.should_close() {
            self.show_about = false;
        }
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if !dropped.is_empty() {
            self.import_paths(&dropped);
        }
    }

    fn show_toast(&mut self, ctx: &egui::Context, p: &ThemePalette) {
        let Some((msg, is_err, mut ttl)) = self.toast_msg.clone() else {
            return;
        };
        let dt = ctx.input(|i| i.unstable_dt).min(0.1);
        ttl -= dt;
        if ttl <= 0.0 {
            self.toast_msg = None;
            return;
        }
        self.toast_msg = Some((msg.clone(), is_err, ttl));
        ctx.request_repaint();

        egui::Area::new(egui::Id::new("zennest_toast"))
            .anchor(egui::Align2::CENTER_BOTTOM, Vec2::new(0.0, -52.0))
            .order(egui::Order::Tooltip)
            .show(ctx, |ui| {
                let (bg, fg) = if is_err {
                    (p.danger_soft, p.danger)
                } else {
                    (p.surface_elevated, p.text_primary)
                };
                egui::Frame::new()
                    .fill(bg)
                    .stroke(Stroke::new(1.0, if is_err { p.danger } else { p.accent_border }))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(14, 7))
                    .show(ui, |ui| {
                        ui.label(egui::RichText::new(msg).size(12.0).color(fg));
                    });
            });
    }
}

impl eframe::App for ZenNestApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if !self.titlebar_synced {
            if sync_native_titlebar_theme(self.dark_theme) {
                self.titlebar_synced = true;
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(80));
            }
        }
        self.poll_ipc_requests(&ctx);
        self.poll_update_check();
        self.handle_shortcuts(&ctx);
        self.handle_dropped_files(&ctx);

        let p = ThemePalette::for_mode(self.dark_theme);
        self.show_top_bar(ui, &p);

        match self.mode {
            WorkMode::SheetQuote => self.show_sheet_quote_workspace(ui, &p),
            WorkMode::Cutting1D => {
                let acts = show_1d_workspace(
                    ui,
                    &p,
                    self.lang,
                    &mut self.cfg_1d,
                    &mut self.demands_1d,
                    &self.result_1d,
                );
                if acts.load_demo {
                    self.demands_1d = builtin_demo_1d_demands();
                    self.recompute_1d();
                } else if acts.changed {
                    self.recompute_1d();
                }
                if acts.export_xlsx {
                    self.export_current_xlsx();
                }
                if acts.export_csv {
                    self.export_current_csv();
                }
            }
        }

        self.draw_about_dialog(&ctx, &p);
        self.show_toast(&ctx, &p);
    }
}

fn apply_theme(ctx: &egui::Context, dark: bool) {
    apply_zennest_theme(ctx, dark);
    let _ = sync_native_titlebar_theme(dark);
}

fn paint_pill(
    ui: &mut egui::Ui,
    fill: Color32,
    border: Option<Color32>,
    fg: Color32,
    text: &str,
) {
    let mut frame = egui::Frame::new()
        .fill(fill)
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(7, 2));
    if let Some(b) = border {
        frame = frame.stroke(Stroke::new(1.0, b));
    }
    frame.show(ui, |ui| {
        ui.label(egui::RichText::new(text).size(11.0).strong().color(fg));
    });
}

fn paint_keycap(ui: &mut egui::Ui, p: &ThemePalette, text: &str) {
    egui::Frame::new()
        .fill(p.surface_elevated)
        .stroke(Stroke::new(1.0, p.border_strong))
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(text)
                    .size(11.0)
                    .monospace()
                    .color(p.text_primary),
            );
        });
}

fn kv_row(ui: &mut egui::Ui, p: &ThemePalette, k: &str, v: &str) {
    kv_row_colored(ui, p, k, v, p.text_primary);
}

fn kv_row_colored(ui: &mut egui::Ui, p: &ThemePalette, k: &str, v: &str, val_color: Color32) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(k).size(11.5).color(p.text_secondary));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                egui::RichText::new(v)
                    .font(FontId::monospace(11.5))
                    .color(val_color),
            );
        });
    });
}

fn collect_cad_files_in_dir(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
    if depth > 4 || out.len() >= 200 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_cad_files_in_dir(&p, out, depth + 1);
        } else if let Some(ext) = p.extension().and_then(|s| s.to_str()) {
            if matches!(ext.to_ascii_lowercase().as_str(), "dxf" | "dwg") {
                out.push(p);
                if out.len() >= 200 {
                    break;
                }
            }
        }
    }
}
