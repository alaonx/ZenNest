use eframe::egui::{
    self, Color32, CornerRadius, FontId, Margin, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2,
};
use nest_core::{DefectFocusItem, DefectKind, DrawingUnit, PartAnalysis, RawPartGeometry};

use crate::i18n::Lang;
use crate::theme::{ThemePalette, layer_check, paint_dot_grid, pill_toggle};

/// 2D 审图画布相机（世界坐标为 mm，Y 向上）
#[derive(Debug, Clone)]
pub struct CanvasCamera {
    pub center: [f64; 2],
    pub zoom: f64,
    pub fitted_for_part_id: Option<u64>,
    pub highlight_pos: Option<[f64; 2]>,
    pub highlight_timer: f32,
}

impl Default for CanvasCamera {
    fn default() -> Self {
        Self {
            center: [0.0, 0.0],
            zoom: 2.0,
            fitted_for_part_id: None,
            highlight_pos: None,
            highlight_timer: 0.0,
        }
    }
}

impl CanvasCamera {
    #[inline]
    pub fn world_to_screen(&self, p: [f64; 2], viewport: Rect) -> Pos2 {
        let sx = viewport.center().x as f64 + (p[0] - self.center[0]) * self.zoom;
        let sy = viewport.center().y as f64 - (p[1] - self.center[1]) * self.zoom;
        Pos2::new(sx as f32, sy as f32)
    }

    #[inline]
    pub fn screen_to_world(&self, sp: Pos2, viewport: Rect) -> [f64; 2] {
        let wx = self.center[0] + (sp.x as f64 - viewport.center().x as f64) / self.zoom;
        let wy = self.center[1] - (sp.y as f64 - viewport.center().y as f64) / self.zoom;
        [wx, wy]
    }

    pub fn fit_analysis(&mut self, analysis: &PartAnalysis, viewport: Rect) {
        if analysis.active_segment_count == 0 {
            self.center = [0.0, 0.0];
            self.zoom = 2.0;
            return;
        }
        let cx = 0.5 * (analysis.bbox_min[0] + analysis.bbox_max[0]);
        let cy = 0.5 * (analysis.bbox_min[1] + analysis.bbox_max[1]);
        let w = analysis.bbox_w_mm.max(1.0);
        let h = analysis.bbox_h_mm.max(1.0);
        // 为上方悬浮诊断条、下方快捷栏与右/上外包尺寸标注留足呼吸留白
        let avail_w = (viewport.width() as f64 - 165.0).max(120.0);
        let avail_h = (viewport.height() as f64 - 185.0).max(120.0);
        let zoom = (avail_w / w).min(avail_h / h).clamp(0.02, 400.0);
        // 视觉中心略微下移，避让顶部诊断浮条
        self.center = [cx + 10.0 / zoom, cy + 8.0 / zoom];
        self.zoom = zoom;
    }

    pub fn focus_point(&mut self, pos: [f64; 2], analysis: &PartAnalysis, viewport: Rect) {
        let diag = analysis.bbox_w_mm.hypot(analysis.bbox_h_mm).max(20.0);
        let target_span = (diag * 0.14).clamp(6.0, 45.0);
        let min_dim = (viewport.width().min(viewport.height()) as f64).max(200.0);
        let zoom = (min_dim * 0.55 / target_span).clamp(2.5, 180.0);
        self.center = pos;
        self.zoom = zoom;
        self.highlight_pos = Some(pos);
        self.highlight_timer = 2.6;
    }
}

/// 画布显示开关与交互状态
#[derive(Debug, Clone)]
pub struct CanvasOptions {
    pub show_open_endpoints: bool,
    pub show_duplicates: bool,
    pub show_micros: bool,
    pub show_bbox: bool,
    pub show_layers_popup: bool,
    pub defect_cursor: usize,
}

impl Default for CanvasOptions {
    fn default() -> Self {
        Self {
            show_open_endpoints: true,
            show_duplicates: true,
            show_micros: true,
            show_bbox: true,
            show_layers_popup: false,
            defect_cursor: 0,
        }
    }
}

/// 画布内触发的回调动作
#[derive(Debug, Default)]
pub struct CanvasActions {
    pub layers_changed: bool,
    pub unit_changed: Option<Option<DrawingUnit>>,
    pub load_demo_clicked: bool,
    pub import_clicked: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn show_part_canvas(
    ui: &mut egui::Ui,
    p: &ThemePalette,
    lang: Lang,
    part_id: Option<u64>,
    raw: Option<&RawPartGeometry>,
    active_layers: Option<&mut Vec<bool>>,
    unit_override: Option<DrawingUnit>,
    analysis: Option<&PartAnalysis>,
    camera: &mut CanvasCamera,
    opts: &mut CanvasOptions,
) -> CanvasActions {
    let mut actions = CanvasActions::default();
    let viewport = ui.available_rect_before_wrap();

    // 画布底色
    ui.painter().rect_filled(viewport, CornerRadius::ZERO, p.canvas_bg);

    // 若无零件，显示清爽居中的欢迎引导卡
    let (Some(part_id), Some(raw), Some(analysis)) = (part_id, raw, analysis) else {
        paint_dot_grid(ui.painter(), viewport, [0.0, 0.0], 1.5, p);
        show_empty_canvas_card(ui, viewport, p, lang, &mut actions);
        return actions;
    };

    // 切换零件时自动自适应居中缩放
    if camera.fitted_for_part_id != Some(part_id) && viewport.width() > 60.0 {
        camera.fit_analysis(analysis, viewport);
        camera.fitted_for_part_id = Some(part_id);
        camera.highlight_pos = None;
        opts.defect_cursor = 0;
    }

    // 交互区域（拖拽平移、滚轮缩放、双击适应）
    let resp = ui.allocate_rect(viewport, Sense::click_and_drag());

    if resp.double_clicked() {
        camera.fit_analysis(analysis, viewport);
        camera.highlight_pos = None;
    }

    if resp.dragged_by(egui::PointerButton::Primary) || resp.dragged_by(egui::PointerButton::Middle)
    {
        let delta = resp.drag_delta();
        camera.center[0] -= (delta.x as f64) / camera.zoom;
        camera.center[1] += (delta.y as f64) / camera.zoom;
    }

    if resp.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll.abs() > 0.1 {
            let factor = (1.0 + (scroll as f64) * 0.0022).clamp(0.75, 1.35);
            if let Some(hover_pos) = resp.hover_pos() {
                let before = camera.screen_to_world(hover_pos, viewport);
                camera.zoom = (camera.zoom * factor).clamp(0.01, 2000.0);
                let after = camera.screen_to_world(hover_pos, viewport);
                camera.center[0] += before[0] - after[0];
                camera.center[1] += before[1] - after[1];
            } else {
                camera.zoom = (camera.zoom * factor).clamp(0.01, 2000.0);
            }
        }
    }

    // 精密背景点阵
    let painter = ui.painter_at(viewport);
    paint_dot_grid(&painter, viewport, camera.center, camera.zoom, p);

    // 1. 可选绘制毛坯外包矩形虚线框与尺寸标注
    if opts.show_bbox && analysis.active_segment_count > 0 {
        draw_bbox_overlay(&painter, viewport, camera, analysis, p);
    }

    // 2. 绘制封闭轮廓（外轮廓蓝色，内孔青色）
    for lp in &analysis.closed_loops {
        if lp.points.len() < 2 {
            continue;
        }
        let color = if lp.is_outer {
            p.outer_contour
        } else {
            p.inner_hole
        };
        let width = if lp.is_outer { 2.0 } else { 1.65 };
        let stroke = Stroke::new(width, color);
        let screen_pts: Vec<Pos2> = lp
            .points
            .iter()
            .map(|&pt| camera.world_to_screen(pt, viewport))
            .collect();
        for i in 0..screen_pts.len() {
            let a = screen_pts[i];
            let b = screen_pts[(i + 1) % screen_pts.len()];
            painter.line_segment([a, b], stroke);
        }
    }

    // 3. 绘制开放切割链（醒目亮橙红）
    let open_stroke = Stroke::new(2.1, p.open_chain);
    for ch in &analysis.open_chains {
        if ch.points.len() < 2 {
            continue;
        }
        let screen_pts: Vec<Pos2> = ch
            .points
            .iter()
            .map(|&pt| camera.world_to_screen(pt, viewport))
            .collect();
        for w in screen_pts.windows(2) {
            painter.line_segment([w[0], w[1]], open_stroke);
        }
    }

    // 4. 高亮重复线段（亮琥珀橙加粗发光双层）
    if opts.show_duplicates {
        let glow_stroke = Stroke::new(
            6.0,
            Color32::from_rgba_unmultiplied(245, 158, 11, if p.dark { 105 } else { 90 }),
        );
        let core_stroke = Stroke::new(2.6, Color32::from_rgb(245, 158, 11));
        for dup in &analysis.duplicate_defects {
            let a = camera.world_to_screen(dup.p0, viewport);
            let b = camera.world_to_screen(dup.p1, viewport);
            painter.line_segment([a, b], glow_stroke);
            painter.line_segment([a, b], core_stroke);
            // 中点标记提示
            let mid = Pos2::new(0.5 * (a.x + b.x), 0.5 * (a.y + b.y));
            painter.circle_filled(mid, 3.2, Color32::from_rgb(245, 158, 11));
        }
    }

    // 5. 高亮微碎线（洋红标记 + 菱形外标，即使极小在全局视图也一目了然）
    if opts.show_micros {
        let micro_col = p.micro_defect;
        for m in &analysis.micro_defects {
            let a = camera.world_to_screen(m.p0, viewport);
            let b = camera.world_to_screen(m.p1, viewport);
            let c = camera.world_to_screen(m.center, viewport);
            painter.line_segment([a, b], Stroke::new(3.2, micro_col));
            let r = 8.5;
            let diamond = [
                Pos2::new(c.x, c.y - r),
                Pos2::new(c.x + r, c.y),
                Pos2::new(c.x, c.y + r),
                Pos2::new(c.x - r, c.y),
            ];
            for i in 0..4 {
                painter.line_segment([diamond[i], diamond[(i + 1) % 4]], Stroke::new(1.7, micro_col));
            }
            painter.circle_filled(c, 2.5, micro_col);
        }
    }

    // 6. 高亮开放轮廓断点（猩红双层大圆环 + 十字中心）
    if opts.show_open_endpoints {
        let red = Color32::from_rgb(239, 68, 68);
        let halo = Color32::from_rgba_unmultiplied(239, 68, 68, 52);
        for ep in &analysis.open_endpoints {
            let sp = camera.world_to_screen(ep.pos, viewport);
            painter.circle_filled(sp, 11.0, halo);
            painter.circle_stroke(sp, 10.5, Stroke::new(2.0, red));
            painter.circle_stroke(sp, 4.0, Stroke::new(1.5, Color32::WHITE));
            painter.line_segment(
                [Pos2::new(sp.x - 14.0, sp.y), Pos2::new(sp.x - 6.0, sp.y)],
                Stroke::new(1.4, red),
            );
            painter.line_segment(
                [Pos2::new(sp.x + 6.0, sp.y), Pos2::new(sp.x + 14.0, sp.y)],
                Stroke::new(1.4, red),
            );
            painter.line_segment(
                [Pos2::new(sp.x, sp.y - 14.0), Pos2::new(sp.x, sp.y - 6.0)],
                Stroke::new(1.4, red),
            );
            painter.line_segment(
                [Pos2::new(sp.x, sp.y + 6.0), Pos2::new(sp.x, sp.y + 14.0)],
                Stroke::new(1.4, red),
            );
        }
    }

    // 7. 缺陷聚焦脉冲靶框
    if let Some(target) = camera.highlight_pos {
        if camera.highlight_timer > 0.0 {
            let dt = ui.input(|i| i.unstable_dt).min(0.1);
            camera.highlight_timer = (camera.highlight_timer - dt).max(0.0);
            let sp = camera.world_to_screen(target, viewport);
            let pulse = (camera.highlight_timer * 6.0).sin().abs();
            let rad = 18.0 + pulse * 6.0;
            let box_rect = Rect::from_center_size(sp, Vec2::splat(rad * 2.0));
            painter.rect_stroke(
                box_rect,
                CornerRadius::same(6),
                Stroke::new(2.2, p.accent),
                StrokeKind::Outside,
            );
            ui.ctx().request_repaint();
        }
    }

    // 8. 顶部悬浮工艺诊断与缺陷定位条
    let focus_items = analysis.defect_focus_items();
    show_top_hud(
        ui,
        viewport,
        p,
        lang,
        raw,
        analysis,
        &focus_items,
        camera,
        opts,
    );

    // 9. 图层勾选浮窗
    if opts.show_layers_popup {
        if let Some(flags) = active_layers {
            show_layers_popover(ui, viewport, p, lang, raw, flags, opts, &mut actions);
        }
    }

    // 10. 底部坐标 + 单位切换 + 比例尺 + 适应视口按钮
    show_bottom_hud(
        ui,
        viewport,
        p,
        lang,
        raw,
        unit_override,
        analysis,
        camera,
        resp.hover_pos(),
        &mut actions,
    );

    actions
}

fn draw_bbox_overlay(
    painter: &egui::Painter,
    viewport: Rect,
    camera: &CanvasCamera,
    analysis: &PartAnalysis,
    p: &ThemePalette,
) {
    let p_bl = camera.world_to_screen(analysis.bbox_min, viewport);
    let p_tr = camera.world_to_screen(analysis.bbox_max, viewport);
    let rect = Rect::from_two_pos(p_bl, p_tr);
    let col = p.text_muted.gamma_multiply(0.55);
    draw_dashed_rect(painter, rect, Stroke::new(1.0, col), 5.0, 4.0);

    // 顶部标注宽，右侧标注高
    if rect.width() > 36.0 {
        painter.text(
            Pos2::new(rect.center().x, rect.min.y - 10.0),
            egui::Align2::CENTER_BOTTOM,
            format!("{:.1} mm", analysis.bbox_w_mm),
            FontId::monospace(11.0),
            p.text_secondary,
        );
    }
    if rect.height() > 28.0 {
        painter.text(
            Pos2::new(rect.max.x + 8.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            format!("{:.1} mm", analysis.bbox_h_mm),
            FontId::monospace(11.0),
            p.text_secondary,
        );
    }
}

fn draw_dashed_rect(painter: &egui::Painter, r: Rect, stroke: Stroke, dash: f32, gap: f32) {
    let corners = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()];
    for i in 0..4 {
        let a = corners[i];
        let b = corners[(i + 1) % 4];
        let dv = b - a;
        let len = dv.length();
        if len < 1.0 {
            continue;
        }
        let dir = dv / len;
        let mut t = 0.0;
        while t < len {
            let t_end = (t + dash).min(len);
            painter.line_segment([a + dir * t, a + dir * t_end], stroke);
            t += dash + gap;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn show_top_hud(
    ui: &mut egui::Ui,
    viewport: Rect,
    p: &ThemePalette,
    lang: Lang,
    raw: &RawPartGeometry,
    analysis: &PartAnalysis,
    focus_items: &[DefectFocusItem],
    camera: &mut CanvasCamera,
    opts: &mut CanvasOptions,
) {
    let hud_pos = Pos2::new(viewport.min.x + 12.0, viewport.min.y + 10.0);
    egui::Area::new(egui::Id::new("canvas_top_hud"))
        .fixed_pos(hud_pos)
        .order(egui::Order::Foreground)
        .show(ui.ctx(), |ui| {
            ui.set_max_width((viewport.width() - 24.0).max(200.0));
            egui::Frame::new()
                .fill(p.surface_elevated.gamma_multiply(0.96))
                .stroke(Stroke::new(1.0, p.border_strong))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;

                        // 状态主徽标
                        if analysis.has_critical_open_gap() {
                            status_chip(
                                ui,
                                p.danger_soft,
                                p.danger,
                                &format!(
                                    "{} {}",
                                    lang.pick("发现断口", "Open Gaps"),
                                    analysis.open_endpoints.len()
                                ),
                            );
                        } else if analysis.has_issues() {
                            status_chip(
                                ui,
                                p.warning_soft,
                                p.warning,
                                &format!(
                                    "{} {}",
                                    lang.pick("工艺告警", "Warnings"),
                                    analysis.issue_count()
                                ),
                            );
                        } else {
                            status_chip(
                                ui,
                                p.success_soft,
                                p.success,
                                lang.pick("质检通过", "Clean"),
                            );
                        }

                        // 三类缺陷图层高亮快捷开关
                        let ep_lbl = format!(
                            "{} {}",
                            lang.pick("断点", "Gaps"),
                            analysis.open_endpoints.len()
                        );
                        if pill_toggle(
                            ui,
                            p,
                            opts.show_open_endpoints,
                            Color32::from_rgb(239, 68, 68),
                            &ep_lbl,
                        )
                        .clicked()
                        {
                            opts.show_open_endpoints = !opts.show_open_endpoints;
                        }

                        let dup_lbl = format!(
                            "{} {}",
                            lang.pick("重线", "Dups"),
                            analysis.duplicate_defects.len()
                        );
                        if pill_toggle(
                            ui,
                            p,
                            opts.show_duplicates,
                            Color32::from_rgb(245, 158, 11),
                            &dup_lbl,
                        )
                        .clicked()
                        {
                            opts.show_duplicates = !opts.show_duplicates;
                        }

                        let micro_lbl = format!(
                            "{} {}",
                            lang.pick("微碎", "Micro"),
                            analysis.micro_defects.len()
                        );
                        if pill_toggle(ui, p, opts.show_micros, p.micro_defect, &micro_lbl).clicked()
                        {
                            opts.show_micros = !opts.show_micros;
                        }

                        // 缺陷跳转定位按钮
                        if !focus_items.is_empty() {
                            if opts.defect_cursor >= focus_items.len() {
                                opts.defect_cursor = 0;
                            }
                            let cur = &focus_items[opts.defect_cursor];
                            let jump_text = format!(
                                "{} [{}/{}]",
                                lang.pick("定位缺陷", "Locate"),
                                opts.defect_cursor + 1,
                                focus_items.len()
                            );
                            let jump_col = match cur.kind {
                                DefectKind::OpenEndpoint => p.danger,
                                DefectKind::Duplicate => p.warning,
                                DefectKind::MicroSegment => p.micro_defect,
                            };
                            let btn = egui::Button::new(
                                egui::RichText::new(jump_text)
                                    .size(11.5)
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(jump_col)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(12))
                            .min_size(Vec2::new(0.0, 22.0));
                            if ui.add(btn).on_hover_text(&cur.summary).clicked() {
                                camera.focus_point(cur.pos, analysis, viewport);
                                opts.defect_cursor = (opts.defect_cursor + 1) % focus_items.len();
                            }
                        }

                        // 图层过滤按钮
                        let layers_btn = egui::Button::new(
                            egui::RichText::new(format!(
                                "{} ({})",
                                lang.pick("图层", "Layers"),
                                raw.layers.len()
                            ))
                            .size(11.5)
                            .color(if opts.show_layers_popup {
                                p.accent_text
                            } else {
                                p.text_secondary
                            }),
                        )
                        .fill(if opts.show_layers_popup {
                            p.accent_soft
                        } else {
                            p.surface_subtle
                        })
                        .stroke(Stroke::new(
                            1.0,
                            if opts.show_layers_popup {
                                p.accent_border
                            } else {
                                p.border
                            },
                        ))
                        .corner_radius(CornerRadius::same(12))
                        .min_size(Vec2::new(0.0, 22.0));
                        if ui.add(layers_btn).clicked() {
                            opts.show_layers_popup = !opts.show_layers_popup;
                        }
                    });
                });
        });
}

#[allow(clippy::too_many_arguments)]
fn show_layers_popover(
    ui: &mut egui::Ui,
    viewport: Rect,
    p: &ThemePalette,
    lang: Lang,
    raw: &RawPartGeometry,
    active_layers: &mut [bool],
    opts: &mut CanvasOptions,
    actions: &mut CanvasActions,
) {
    let pos = Pos2::new(viewport.min.x + 12.0, viewport.min.y + 52.0);
    egui::Area::new(egui::Id::new("canvas_layers_popover"))
        .fixed_pos(pos)
        .order(egui::Order::Tooltip)
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(p.surface_elevated)
                .stroke(Stroke::new(1.0, p.border_strong))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(240.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(lang.pick("参与切割计算的图层", "Active Cutting Layers"))
                                .size(12.0)
                                .strong()
                                .color(p.text_primary),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new("×").size(13.0).color(p.text_secondary),
                                    )
                                    .fill(Color32::TRANSPARENT)
                                    .stroke(Stroke::NONE),
                                )
                                .clicked()
                            {
                                opts.show_layers_popup = false;
                            }
                        });
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if ui
                            .small_button(lang.pick("全选", "All"))
                            .clicked()
                        {
                            for f in active_layers.iter_mut() {
                                *f = true;
                            }
                            actions.layers_changed = true;
                        }
                        if ui
                            .small_button(lang.pick("仅切割层", "Cut Only"))
                            .clicked()
                        {
                            for (i, f) in active_layers.iter_mut().enumerate() {
                                *f = raw.layers.get(i).map(|l| l.default_included).unwrap_or(true);
                            }
                            actions.layers_changed = true;
                        }
                    });
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .max_height(220.0)
                        .show(ui, |ui| {
                            for (i, layer) in raw.layers.iter().enumerate() {
                                if let Some(checked) = active_layers.get_mut(i) {
                                    ui.horizontal(|ui| {
                                        if layer_check(ui, p, checked).clicked() {
                                            actions.layers_changed = true;
                                        }
                                        ui.label(
                                            egui::RichText::new(&layer.name)
                                                .size(12.0)
                                                .color(if *checked {
                                                    p.text_primary
                                                } else {
                                                    p.text_muted
                                                }),
                                        );
                                        if layer.is_auxiliary {
                                            egui::Frame::new()
                                                .fill(p.surface_subtle)
                                                .corner_radius(CornerRadius::same(4))
                                                .inner_margin(Margin::symmetric(4, 0))
                                                .show(ui, |ui| {
                                                    ui.label(
                                                        egui::RichText::new(lang.pick("辅助", "Aux"))
                                                            .size(10.0)
                                                            .color(p.text_muted),
                                                    );
                                                });
                                        }
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.label(
                                                    egui::RichText::new(format!(
                                                        "{}",
                                                        layer.entity_count
                                                    ))
                                                    .size(11.0)
                                                    .color(p.text_muted),
                                                );
                                            },
                                        );
                                    });
                                }
                            }
                        });
                });
        });
}

#[allow(clippy::too_many_arguments)]
fn show_bottom_hud(
    ui: &mut egui::Ui,
    viewport: Rect,
    p: &ThemePalette,
    lang: Lang,
    raw: &RawPartGeometry,
    unit_override: Option<DrawingUnit>,
    analysis: &PartAnalysis,
    camera: &mut CanvasCamera,
    hover_pos: Option<Pos2>,
    actions: &mut CanvasActions,
) {
    let hud_pos = Pos2::new(viewport.min.x + 12.0, viewport.max.y - 36.0);
    egui::Area::new(egui::Id::new("canvas_bottom_hud"))
        .fixed_pos(hud_pos)
        .order(egui::Order::Foreground)
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(p.surface_elevated.gamma_multiply(0.94))
                .stroke(Stroke::new(1.0, p.border))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(9, 4))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;

                        let coord_str = if let Some(hp) = hover_pos {
                            let w = camera.screen_to_world(hp, viewport);
                            format!("X: {:.2}  Y: {:.2} mm", w[0], w[1])
                        } else {
                            format!(
                                "{} {:.1} × {:.1} mm",
                                lang.pick("外包", "Box"),
                                analysis.bbox_w_mm,
                                analysis.bbox_h_mm
                            )
                        };
                        ui.label(
                            egui::RichText::new(coord_str)
                                .font(FontId::monospace(11.0))
                                .color(p.text_secondary),
                        );

                        // 单位一键切换
                        let effective_unit = unit_override.unwrap_or(raw.detected_unit);
                        egui::ComboBox::from_id_salt("part_unit_override")
                            .width(58.0)
                            .selected_text(effective_unit.code())
                            .show_ui(ui, |ui| {
                                for u in DrawingUnit::ALL {
                                    let selected = effective_unit == u;
                                    if ui.selectable_label(selected, u.code()).clicked() {
                                        let next = if u == raw.detected_unit {
                                            None
                                        } else {
                                            Some(u)
                                        };
                                        actions.unit_changed = Some(next);
                                    }
                                }
                            });

                        if ui
                            .small_button(lang.pick("居中适应", "Fit"))
                            .clicked()
                        {
                            camera.fit_analysis(analysis, viewport);
                            camera.highlight_pos = None;
                        }
                    });
                });
        });
}

fn status_chip(ui: &mut egui::Ui, bg: Color32, fg: Color32, text: &str) {
    egui::Frame::new()
        .fill(bg)
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).size(11.5).strong().color(fg));
        });
}

fn show_empty_canvas_card(
    ui: &mut egui::Ui,
    viewport: Rect,
    p: &ThemePalette,
    lang: Lang,
    actions: &mut CanvasActions,
) {
    let card_size = Vec2::new(390.0, 185.0);
    let card_rect = Rect::from_center_size(viewport.center(), card_size);
    egui::Area::new(egui::Id::new("empty_canvas_welcome"))
        .fixed_pos(card_rect.min)
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(p.surface_elevated)
                .stroke(Stroke::new(1.0, p.border_strong))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::same(22))
                .show(ui, |ui| {
                    ui.set_width(346.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            egui::RichText::new(lang.pick(
                                "拖入 DXF / DWG 激光钣金图纸",
                                "Drop DXF / DWG Sheet Metal Drawings",
                            ))
                            .size(16.0)
                            .strong()
                            .color(p.text_primary),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            egui::RichText::new(lang.pick(
                                "毫秒级自动检出开放断点、重复线段与微碎线\n精准计算净面积、有效切割路径、穿孔数与批量报价",
                                "Instant inspection for open gaps, duplicates & micro-segments\nAccurate net area, cut length, pierces & batch quoting",
                            ))
                            .size(12.0)
                            .color(p.text_secondary),
                        );
                        ui.add_space(16.0);
                        ui.horizontal(|ui| {
                            ui.add_space(28.0);
                            if crate::theme::primary_btn(
                                ui,
                                p,
                                lang.pick("加载示例零件", "Load Demo Parts"),
                                true,
                            )
                            .clicked()
                            {
                                actions.load_demo_clicked = true;
                            }
                            ui.add_space(8.0);
                            let import_btn = egui::Button::new(
                                egui::RichText::new(lang.pick("导入 DXF/DWG", "Import Files"))
                                    .size(12.5)
                                    .color(p.text_primary),
                            )
                            .fill(p.surface_subtle)
                            .stroke(Stroke::new(1.0, p.border_strong))
                            .corner_radius(CornerRadius::same(6))
                            .min_size(Vec2::new(0.0, 26.0));
                            if ui.add(import_btn).clicked() {
                                actions.import_clicked = true;
                            }
                        });
                    });
                });
        });
}
