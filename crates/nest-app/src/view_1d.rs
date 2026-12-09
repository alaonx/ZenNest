use eframe::egui::{
    self, Color32, CornerRadius, FontId, Margin, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2,
};
use nest_core::{BarDemand, Cutting1DConfig, Cutting1DResult, StockBarPlan};

use crate::i18n::Lang;
use crate::theme::{
    ThemePalette, card_frame, demand_palette_color, primary_btn, section_header,
};

#[derive(Debug, Default)]
pub struct View1DActions {
    pub changed: bool,
    pub load_demo: bool,
    pub export_xlsx: bool,
    pub export_csv: bool,
}

pub fn show_1d_workspace(
    ui: &mut egui::Ui,
    p: &ThemePalette,
    lang: Lang,
    cfg: &mut Cutting1DConfig,
    demands: &mut Vec<BarDemand>,
    result: &Cutting1DResult,
) -> View1DActions {
    let mut actions = View1DActions::default();

    // 左侧面板：原材参数 + 需求长度编辑表
    egui::Panel::left("panel_1d_left")
        .resizable(true)
        .default_size(330.0)
        .min_size(280.0)
        .max_size(450.0)
        .frame(
            egui::Frame::new()
                .fill(p.surface_panel)
                .stroke(Stroke::new(1.0, p.border))
                .inner_margin(Margin::same(12)),
        )
        .show(ui, |ui| {
            section_header(ui, p, lang.pick("原材与锯切工艺参数", "Stock & Saw Parameters"), None);
            ui.add_space(6.0);

            card_frame(p).show(ui, |ui| {
                // 常用定尺快捷预设
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(lang.pick("原材定尺", "Stock Len"))
                            .size(12.0)
                            .color(p.text_secondary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        for preset in [6000.0, 4000.0, 3000.0] {
                            let active = (cfg.stock_length_mm - preset).abs() < 0.5;
                            let btn = egui::Button::new(
                                egui::RichText::new(format!("{:.0}", preset))
                                    .size(11.0)
                                    .color(if active {
                                        p.accent_text
                                    } else {
                                        p.text_secondary
                                    }),
                            )
                            .fill(if active {
                                p.accent_soft
                            } else {
                                p.surface_subtle
                            })
                            .stroke(Stroke::new(
                                1.0,
                                if active { p.accent_border } else { p.border },
                            ))
                            .corner_radius(CornerRadius::same(4));
                            if ui.add(btn).clicked() {
                                cfg.stock_length_mm = preset;
                                actions.changed = true;
                            }
                        }
                    });
                });

                ui.add_space(4.0);
                egui::Grid::new("grid_1d_cfg")
                    .num_columns(2)
                    .spacing([8.0, 6.0])
                    .show(ui, |ui| {
                        ui.label(lang.pick("定尺长度 (mm)", "Stock Length (mm)"));
                        if ui
                            .add(
                                egui::DragValue::new(&mut cfg.stock_length_mm)
                                    .speed(10.0)
                                    .range(100.0..=24000.0)
                                    .fixed_decimals(1),
                            )
                            .changed()
                        {
                            actions.changed = true;
                        }
                        ui.end_row();

                        ui.label(lang.pick("锯缝宽度 (mm)", "Saw Kerf (mm)"));
                        if ui
                            .add(
                                egui::DragValue::new(&mut cfg.kerf_mm)
                                    .speed(0.1)
                                    .range(0.0..=30.0)
                                    .fixed_decimals(2),
                            )
                            .changed()
                        {
                            actions.changed = true;
                        }
                        ui.end_row();

                        ui.label(lang.pick("料头+料尾余量 (mm)", "End Trim Total (mm)"));
                        if ui
                            .add(
                                egui::DragValue::new(&mut cfg.trim_mm)
                                    .speed(1.0)
                                    .range(0.0..=500.0)
                                    .fixed_decimals(1),
                            )
                            .changed()
                        {
                            actions.changed = true;
                        }
                        ui.end_row();
                    });

                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(format!(
                        "{}: {:.1} mm",
                        lang.pick("单根可用有效长", "Usable Stock Length"),
                        cfg.usable_length_mm()
                    ))
                    .size(11.5)
                    .color(p.accent_text),
                );
            });

            ui.add_space(12.0);
            let badge = format!("{}", demands.len());
            section_header(
                ui,
                p,
                lang.pick("下料零件需求清单", "Cut Demand List"),
                Some(&badge),
            );
            ui.add_space(6.0);

            ui.horizontal(|ui| {
                if primary_btn(ui, p, lang.pick("+ 添加规格", "+ Add Row"), true).clicked() {
                    let next_idx = demands.len() + 1;
                    demands.push(BarDemand {
                        label: format!("Part-{}", next_idx),
                        length_mm: 1000.0,
                        qty: 4,
                    });
                    actions.changed = true;
                }
                if ui
                    .button(lang.pick("示例数据", "Demo"))
                    .clicked()
                {
                    actions.load_demo = true;
                }
                if ui
                    .button(lang.pick("清空", "Clear"))
                    .clicked()
                {
                    demands.clear();
                    actions.changed = true;
                }
            });

            ui.add_space(6.0);
            // 表头
            ui.horizontal(|ui| {
                ui.add_space(16.0);
                ui.label(
                    egui::RichText::new(lang.pick("零件名称", "Label"))
                        .size(11.0)
                        .color(p.text_muted),
                );
                ui.add_space(56.0);
                ui.label(
                    egui::RichText::new(lang.pick("长度(mm)", "Len(mm)"))
                        .size(11.0)
                        .color(p.text_muted),
                );
                ui.add_space(18.0);
                ui.label(
                    egui::RichText::new(lang.pick("件数", "Qty"))
                        .size(11.0)
                        .color(p.text_muted),
                );
            });
            ui.separator();

            let mut remove_idx: Option<usize> = None;
            egui::ScrollArea::vertical()
                .id_salt("scroll_1d_demands")
                .show(ui, |ui| {
                    for (idx, d) in demands.iter_mut().enumerate() {
                        let dot_col = demand_palette_color(idx, p.dark);
                        ui.horizontal(|ui| {
                            let (dot_rect, _) =
                                ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                            ui.painter().circle_filled(dot_rect.center(), 4.5, dot_col);

                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut d.label)
                                        .desired_width(105.0),
                                )
                                .changed()
                            {
                                actions.changed = true;
                            }
                            if ui
                                .add(
                                    egui::DragValue::new(&mut d.length_mm)
                                        .speed(5.0)
                                        .range(1.0..=24000.0)
                                        .fixed_decimals(1),
                                )
                                .changed()
                            {
                                actions.changed = true;
                            }
                            if ui
                                .add(egui::DragValue::new(&mut d.qty).speed(0.2).range(0..=5000))
                                .changed()
                            {
                                actions.changed = true;
                            }
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new("×").size(13.0).color(p.text_muted),
                                    )
                                    .fill(Color32::TRANSPARENT)
                                    .stroke(Stroke::NONE),
                                )
                                .on_hover_text(lang.pick("删除此行", "Remove"))
                                .clicked()
                            {
                                remove_idx = Some(idx);
                            }
                        });
                        ui.add_space(2.0);
                    }
                });

            if let Some(rm) = remove_idx {
                demands.remove(rm);
                actions.changed = true;
            }
        });

    // 右侧主区：KPI 汇总 + 彩色矢量排版条图
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(p.canvas_bg)
                .inner_margin(Margin::same(14)),
        )
        .show(ui, |ui| {
            // 超长件警示横幅
            if !result.oversized_warnings.is_empty() {
                egui::Frame::new()
                    .fill(p.danger_soft)
                    .stroke(Stroke::new(1.0, p.danger))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        for w in &result.oversized_warnings {
                            ui.label(
                                egui::RichText::new(format!("! {}", w))
                                    .size(12.0)
                                    .strong()
                                    .color(p.danger),
                            );
                        }
                    });
                ui.add_space(10.0);
            }

            // 顶部 4 张 KPI 卡片
            let avail_w = ui.available_width();
            let card_w = ((avail_w - 30.0) / 4.0).max(140.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                kpi_card(
                    ui,
                    p,
                    card_w,
                    lang.pick("总需原材根数", "Total Stock Bars"),
                    &format!("{} {}", result.total_bars, lang.pick("根", "bars")),
                    &format!(
                        "{}: {:.0} mm  ·  {} {}",
                        lang.pick("定尺", "Stock"),
                        cfg.stock_length_mm,
                        result.total_pieces,
                        lang.pick("件", "pcs")
                    ),
                    p.accent,
                );
                kpi_card(
                    ui,
                    p,
                    card_w,
                    lang.pick("综合材料利用率", "Material Utilization"),
                    &format!("{:.2}%", result.utilization_pct),
                    &format!(
                        "{}: {}",
                        lang.pick("引擎", "Solver"),
                        if result.algorithm_used.is_empty() {
                            "-"
                        } else {
                            &result.algorithm_used
                        }
                    ),
                    p.success,
                );
                kpi_card(
                    ui,
                    p,
                    card_w,
                    lang.pick("总有效零件长", "Total Parts Length"),
                    &format!("{:.2} m", result.total_parts_length_mm / 1000.0),
                    &format!(
                        "{}: {:.2} m",
                        lang.pick("投入原材总长", "Total Stock"),
                        result.total_stock_length_mm / 1000.0
                    ),
                    p.outer_contour,
                );
                kpi_card(
                    ui,
                    p,
                    card_w,
                    lang.pick("余料与锯缝损耗", "Remnant & Kerf Loss"),
                    &format!("{:.0} mm", result.total_remnant_mm),
                    &format!(
                        "{}: {:.1} mm  ·  {}: {:.0} mm",
                        lang.pick("锯缝", "Kerf"),
                        result.total_kerf_loss_mm,
                        lang.pick("端头", "Trim"),
                        result.total_trim_loss_mm
                    ),
                    p.text_primary,
                );
            });

            ui.add_space(12.0);

            // 排版视图标题栏与快捷导出
            ui.horizontal(|ui| {
                section_header(
                    ui,
                    p,
                    lang.pick("矢量下料排料条图（按实际长度比例绘制）", "1D Cutting Layout Diagram"),
                    Some(&format!("{} {}", result.bars.len(), lang.pick("根", "bars"))),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let has_bars = !result.bars.is_empty();
                    if ui
                        .add_enabled(
                            has_bars,
                            egui::Button::new(lang.pick("导出下料 CSV", "Export CSV")),
                        )
                        .clicked()
                    {
                        actions.export_csv = true;
                    }
                    if primary_btn(
                        ui,
                        p,
                        lang.pick("导出下料 Excel (.xlsx)", "Export Excel (.xlsx)"),
                        has_bars,
                    )
                    .clicked()
                    {
                        actions.export_xlsx = true;
                    }
                });
            });

            ui.add_space(8.0);

            if result.bars.is_empty() {
                card_frame(p).show(ui, |ui| {
                    ui.set_min_height(160.0);
                    ui.centered_and_justified(|ui| {
                        ui.label(
                            egui::RichText::new(lang.pick(
                                "请在左侧添加下料需求，或点击「示例数据」一键体验 1D 排料优化",
                                "Add demand rows on the left or click Demo to preview 1D nesting",
                            ))
                            .size(13.0)
                            .color(p.text_secondary),
                        );
                    });
                });
                return;
            }

            // 逐根矢量彩条排料图
            egui::ScrollArea::vertical()
                .id_salt("scroll_1d_bars")
                .show(ui, |ui| {
                    for bar in &result.bars {
                        draw_stock_bar_card(ui, p, lang, cfg, bar);
                        ui.add_space(7.0);
                    }
                });
        });

    actions
}

fn kpi_card(
    ui: &mut egui::Ui,
    p: &ThemePalette,
    width: f32,
    title: &str,
    big_val: &str,
    sub: &str,
    accent_color: Color32,
) {
    let inner_w = (width - 24.0).max(96.0);
    card_frame(p).show(ui, |ui| {
        ui.allocate_ui_with_layout(
            Vec2::new(inner_w, 64.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_max_width(inner_w);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(title)
                            .size(11.2)
                            .color(p.text_secondary),
                    )
                    .truncate(),
                );
                ui.add_space(3.0);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(big_val)
                            .size(20.0)
                            .strong()
                            .color(accent_color),
                    )
                    .truncate(),
                );
                ui.add_space(2.0);
                ui.add(
                    egui::Label::new(egui::RichText::new(sub).size(10.8).color(p.text_muted))
                        .truncate(),
                );
            },
        );
    });
}

fn draw_stock_bar_card(
    ui: &mut egui::Ui,
    p: &ThemePalette,
    lang: Lang,
    cfg: &Cutting1DConfig,
    bar: &StockBarPlan,
) {
    card_frame(p).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(format!("#{}", bar.bar_index))
                    .size(13.0)
                    .strong()
                    .color(p.text_primary),
            );
            let util_col = if bar.utilization_pct >= 90.0 {
                p.success
            } else if bar.utilization_pct >= 75.0 {
                p.accent
            } else {
                p.text_secondary
            };
            egui::Frame::new()
                .fill(p.surface_subtle)
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::symmetric(6, 1))
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(format!("{:.1}%", bar.utilization_pct))
                            .size(11.0)
                            .strong()
                            .color(util_col),
                    );
                });

            ui.label(
                egui::RichText::new(format!(
                    "{} {}  ·  {}: {:.1} mm  ·  {}: {:.1} mm  ·  {}: {:.1} mm",
                    bar.pieces.len(),
                    lang.pick("件", "pcs"),
                    lang.pick("零件", "Parts"),
                    bar.parts_length_mm,
                    lang.pick("锯缝", "Kerf"),
                    bar.kerf_loss_mm,
                    lang.pick("余料", "Remnant"),
                    bar.remnant_mm
                ))
                .size(11.5)
                .color(p.text_secondary),
            );
        });

        ui.add_space(6.0);

        let bar_h = 34.0;
        let full_w = ui.available_width().max(220.0);
        let (track_rect, resp) =
            ui.allocate_exact_size(Vec2::new(full_w, bar_h), Sense::hover());
        let painter = ui.painter();

        // 底层轨道背景
        painter.rect_filled(track_rect, CornerRadius::same(5), p.surface_subtle);
        painter.rect_stroke(
            track_rect,
            CornerRadius::same(5),
            Stroke::new(1.0, p.border_strong),
            StrokeKind::Inside,
        );

        let stock = cfg.stock_length_mm.max(1.0);
        let mut cursor_x = track_rect.min.x;
        let mut hover_tip: Option<String> = None;
        let mouse_pos = resp.hover_pos();

        // 1. 左侧端头料头区（按 trim_mm 比例）
        if bar.trim_mm > 0.1 {
            let trim_w = ((bar.trim_mm / stock) as f32 * full_w).max(3.0);
            let r = Rect::from_min_size(
                Pos2::new(cursor_x, track_rect.min.y + 1.0),
                Vec2::new(trim_w, bar_h - 2.0),
            );
            painter.rect_filled(r, CornerRadius::same(3), p.border_strong);
            if mouse_pos.is_some_and(|mp| r.contains(mp)) {
                hover_tip = Some(format!(
                    "{}: {:.1} mm",
                    lang.pick("料头+料尾不可用端头余量", "Unusable End Trim"),
                    bar.trim_mm
                ));
            }
            cursor_x += trim_w;
        }

        // 2. 逐段彩色切割件 + 灰色锯缝
        let kerf_px = ((cfg.kerf_mm / stock) as f32 * full_w).max(if cfg.kerf_mm > 0.0 {
            1.5
        } else {
            0.0
        });

        for (i, piece) in bar.pieces.iter().enumerate() {
            let seg_w = ((piece.length_mm / stock) as f32 * full_w).max(3.0);
            let max_x = track_rect.max.x;
            let draw_w = (seg_w).min((max_x - cursor_x).max(0.0));
            if draw_w <= 0.5 {
                break;
            }
            let r = Rect::from_min_size(
                Pos2::new(cursor_x, track_rect.min.y + 2.0),
                Vec2::new(draw_w, bar_h - 4.0),
            );
            let fill = demand_palette_color(piece.demand_idx, p.dark);
            painter.rect_filled(r, CornerRadius::same(4), fill);

            // 自适应展示文字（避免溢出重叠）
            if draw_w >= 86.0 {
                let txt = format!("{}  {:.0}", short_label(&piece.label, 8), piece.length_mm);
                painter.text(
                    r.center(),
                    egui::Align2::CENTER_CENTER,
                    txt,
                    FontId::proportional(11.0),
                    Color32::WHITE,
                );
            } else if draw_w >= 38.0 {
                painter.text(
                    r.center(),
                    egui::Align2::CENTER_CENTER,
                    format!("{:.0}", piece.length_mm),
                    FontId::monospace(10.5),
                    Color32::WHITE,
                );
            }

            if mouse_pos.is_some_and(|mp| r.contains(mp)) {
                hover_tip = Some(format!(
                    "{} — {:.1} mm ({:.1}%)",
                    piece.label,
                    piece.length_mm,
                    piece.length_mm / stock * 100.0
                ));
            }

            cursor_x += draw_w;

            // 绘制锯缝分隔线（段间以及有余料时末段之后）
            let has_kerf_after = i + 1 < bar.pieces.len() || bar.remnant_mm > 0.1;
            if has_kerf_after && kerf_px > 0.1 && cursor_x < max_x {
                let kw = kerf_px.min(max_x - cursor_x);
                let kr = Rect::from_min_size(
                    Pos2::new(cursor_x, track_rect.min.y + 2.0),
                    Vec2::new(kw, bar_h - 4.0),
                );
                painter.rect_filled(kr, CornerRadius::ZERO, Color32::from_rgb(71, 85, 105));
                cursor_x += kw;
            }
        }

        // 3. 末尾可二次利用余料段（虚线边框 + 文字）
        let rem_w = (track_rect.max.x - cursor_x - 2.0).max(0.0);
        if bar.remnant_mm > 0.1 && rem_w > 6.0 {
            let rem_rect = Rect::from_min_size(
                Pos2::new(cursor_x + 1.0, track_rect.min.y + 3.0),
                Vec2::new(rem_w, bar_h - 6.0),
            );
            let rem_stroke = Stroke::new(1.0, p.text_muted);
            painter.rect_stroke(rem_rect, CornerRadius::same(3), rem_stroke, StrokeKind::Inside);
            if rem_w >= 56.0 {
                painter.text(
                    rem_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    format!("{} {:.0}", lang.pick("余", "Rem"), bar.remnant_mm),
                    FontId::monospace(10.5),
                    p.text_secondary,
                );
            }
            if mouse_pos.is_some_and(|mp| rem_rect.contains(mp)) {
                hover_tip = Some(format!(
                    "{}: {:.1} mm ({:.1}%)",
                    lang.pick("剩余可用余料", "Reusable Remnant"),
                    bar.remnant_mm,
                    bar.remnant_mm / stock * 100.0
                ));
            }
        }

        if let Some(tip) = hover_tip {
            resp.on_hover_text(tip);
        }
    });
}

fn short_label(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut t: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        t.push('…');
        t
    }
}
