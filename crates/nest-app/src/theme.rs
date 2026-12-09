use eframe::egui::{
    self, Color32, CornerRadius, FontId, Margin, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2,
};

/// ZenNest 工业极简视觉色板（深碳黑 + 暖琥珀激光橙，Studio Light / Carbon Dark 双主题）
#[derive(Debug, Clone, Copy)]
pub struct ThemePalette {
    pub dark: bool,
    pub surface_bar: Color32,
    pub surface_panel: Color32,
    pub surface_elevated: Color32,
    pub surface_subtle: Color32,
    pub surface_hover: Color32,
    pub canvas_bg: Color32,
    pub canvas_dot: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub accent_border: Color32,
    pub accent_text: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub success: Color32,
    pub success_soft: Color32,
    pub warning: Color32,
    pub warning_soft: Color32,
    pub danger: Color32,
    pub danger_soft: Color32,
    pub outer_contour: Color32,
    pub inner_hole: Color32,
    pub open_chain: Color32,
    pub micro_defect: Color32,
}

impl ThemePalette {
    pub fn for_mode(dark: bool) -> Self {
        if dark {
            Self::dark()
        } else {
            Self::light()
        }
    }

    pub fn light() -> Self {
        Self {
            dark: false,
            surface_bar: Color32::from_rgb(255, 255, 255),
            surface_panel: Color32::from_rgb(248, 250, 252),
            surface_elevated: Color32::from_rgb(255, 255, 255),
            surface_subtle: Color32::from_rgb(241, 245, 249),
            surface_hover: Color32::from_rgb(229, 235, 243),
            canvas_bg: Color32::from_rgb(241, 244, 249),
            canvas_dot: Color32::from_rgba_unmultiplied(100, 116, 139, 52),
            border: Color32::from_rgb(226, 232, 240),
            border_strong: Color32::from_rgb(203, 213, 225),
            accent: Color32::from_rgb(217, 119, 6),
            accent_soft: Color32::from_rgb(254, 243, 199),
            accent_border: Color32::from_rgb(251, 191, 36),
            accent_text: Color32::from_rgb(180, 83, 9),
            text_primary: Color32::from_rgb(15, 23, 42),
            text_secondary: Color32::from_rgb(71, 85, 105),
            text_muted: Color32::from_rgb(148, 163, 184),
            success: Color32::from_rgb(16, 163, 112),
            success_soft: Color32::from_rgb(220, 252, 231),
            warning: Color32::from_rgb(217, 119, 6),
            warning_soft: Color32::from_rgb(254, 243, 199),
            danger: Color32::from_rgb(220, 38, 38),
            danger_soft: Color32::from_rgb(254, 226, 226),
            outer_contour: Color32::from_rgb(37, 99, 235),
            inner_hole: Color32::from_rgb(13, 148, 136),
            open_chain: Color32::from_rgb(234, 88, 12),
            micro_defect: Color32::from_rgb(219, 39, 119),
        }
    }

    pub fn dark() -> Self {
        Self {
            dark: true,
            surface_bar: Color32::from_rgb(20, 23, 30),
            surface_panel: Color32::from_rgb(23, 27, 35),
            surface_elevated: Color32::from_rgb(30, 35, 46),
            surface_subtle: Color32::from_rgb(15, 18, 24),
            surface_hover: Color32::from_rgb(41, 47, 62),
            canvas_bg: Color32::from_rgb(13, 16, 22),
            canvas_dot: Color32::from_rgba_unmultiplied(148, 163, 184, 34),
            border: Color32::from_rgb(38, 45, 58),
            border_strong: Color32::from_rgb(56, 65, 84),
            accent: Color32::from_rgb(245, 158, 11),
            accent_soft: Color32::from_rgba_unmultiplied(245, 158, 11, 40),
            accent_border: Color32::from_rgba_unmultiplied(251, 191, 36, 130),
            accent_text: Color32::from_rgb(252, 211, 77),
            text_primary: Color32::from_rgb(241, 245, 249),
            text_secondary: Color32::from_rgb(156, 168, 188),
            text_muted: Color32::from_rgb(100, 116, 139),
            success: Color32::from_rgb(52, 211, 153),
            success_soft: Color32::from_rgba_unmultiplied(16, 185, 129, 38),
            warning: Color32::from_rgb(251, 191, 36),
            warning_soft: Color32::from_rgba_unmultiplied(245, 158, 11, 38),
            danger: Color32::from_rgb(248, 113, 113),
            danger_soft: Color32::from_rgba_unmultiplied(239, 68, 68, 42),
            outer_contour: Color32::from_rgb(56, 189, 248),
            inner_hole: Color32::from_rgb(45, 212, 191),
            open_chain: Color32::from_rgb(251, 146, 60),
            micro_defect: Color32::from_rgb(244, 114, 182),
        }
    }
}

/// 严格按 egui 0.35 API (`set_theme` + `style_mut_of`) 应用 ZenNest 主题
pub fn apply_zennest_theme(ctx: &egui::Context, dark: bool) {
    let p = ThemePalette::for_mode(dark);
    let mut visuals = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };

    visuals.panel_fill = p.surface_panel;
    visuals.window_fill = p.surface_elevated;
    visuals.faint_bg_color = p.surface_subtle;
    visuals.extreme_bg_color = if dark {
        Color32::from_rgb(13, 16, 22)
    } else {
        Color32::from_rgb(255, 255, 255)
    };
    visuals.window_corner_radius = CornerRadius::same(10);
    visuals.menu_corner_radius = CornerRadius::same(8);
    visuals.window_stroke = Stroke::new(1.0, p.border_strong);
    visuals.popup_shadow = egui::epaint::Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: Color32::from_rgba_unmultiplied(0, 0, 0, if dark { 115 } else { 26 }),
    };
    visuals.window_shadow = visuals.popup_shadow;

    visuals.selection.bg_fill = p.accent_soft;
    visuals.selection.stroke = Stroke::new(1.0, p.accent);

    let r6 = CornerRadius::same(6);
    visuals.widgets.noninteractive.bg_fill = p.surface_panel;
    visuals.widgets.noninteractive.weak_bg_fill = p.surface_subtle;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.text_primary);
    visuals.widgets.noninteractive.corner_radius = r6;

    visuals.widgets.inactive.bg_fill = if dark {
        Color32::from_rgb(33, 39, 51)
    } else {
        Color32::from_rgb(241, 245, 249)
    };
    visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, p.border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, p.text_primary);
    visuals.widgets.inactive.corner_radius = r6;

    visuals.widgets.hovered.bg_fill = p.surface_hover;
    visuals.widgets.hovered.weak_bg_fill = p.surface_hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, p.border_strong);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, p.text_primary);
    visuals.widgets.hovered.corner_radius = r6;
    visuals.widgets.hovered.expansion = 0.0;

    visuals.widgets.active.bg_fill = p.accent_soft;
    visuals.widgets.active.weak_bg_fill = p.accent_soft;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, p.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, p.accent_text);
    visuals.widgets.active.corner_radius = r6;
    visuals.widgets.active.expansion = 0.0;

    visuals.widgets.open.bg_fill = p.surface_hover;
    visuals.widgets.open.weak_bg_fill = p.surface_hover;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, p.accent_border);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0, p.text_primary);
    visuals.widgets.open.corner_radius = r6;

    let egui_theme = if dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    };
    ctx.set_theme(egui_theme);
    ctx.style_mut_of(egui_theme, |s| {
        s.visuals = visuals;
        s.spacing.item_spacing = Vec2::new(6.0, 5.0);
        s.spacing.button_padding = Vec2::new(9.0, 4.5);
        s.spacing.interact_size.y = 26.0;
        s.spacing.scroll.bar_width = 7.0;
        s.spacing.scroll.floating = true;
        s.visuals.button_frame = true;
    });
}

/// 顶栏扁平按钮
pub fn toolbar_btn(
    ui: &mut egui::Ui,
    p: &ThemePalette,
    text: &str,
    enabled: bool,
) -> egui::Response {
    let btn = egui::Button::new(
        egui::RichText::new(text)
            .size(12.5)
            .color(if enabled { p.text_primary } else { p.text_muted }),
    )
    .fill(Color32::TRANSPARENT)
    .stroke(Stroke::NONE)
    .corner_radius(CornerRadius::same(6))
    .min_size(Vec2::new(0.0, 26.0));
    ui.add_enabled(enabled, btn)
}

/// 顶栏强调主行动按钮（琥珀橙填充）
pub fn primary_btn(
    ui: &mut egui::Ui,
    p: &ThemePalette,
    text: &str,
    enabled: bool,
) -> egui::Response {
    let fill = if enabled {
        p.accent
    } else {
        p.surface_subtle
    };
    let fg = if enabled {
        Color32::WHITE
    } else {
        p.text_muted
    };
    let btn = egui::Button::new(egui::RichText::new(text).size(12.5).strong().color(fg))
        .fill(fill)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(6))
        .min_size(Vec2::new(0.0, 26.0));
    ui.add_enabled(enabled, btn)
}

/// 分段胶囊子选项按钮
pub fn segment_tab(
    ui: &mut egui::Ui,
    p: &ThemePalette,
    active: bool,
    text: &str,
) -> egui::Response {
    let (fill, stroke, fg) = if active {
        (
            p.surface_elevated,
            Stroke::new(1.0, if p.dark { p.accent_border } else { p.border_strong }),
            p.accent_text,
        )
    } else {
        (Color32::TRANSPARENT, Stroke::NONE, p.text_secondary)
    };
    let btn = egui::Button::new(egui::RichText::new(text).size(12.5).strong().color(fg))
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(5))
        .min_size(Vec2::new(0.0, 24.0));
    ui.add(btn)
}

/// 切换开关胶囊（如缺陷图层高亮开关）
pub fn pill_toggle(
    ui: &mut egui::Ui,
    p: &ThemePalette,
    active: bool,
    dot_color: Color32,
    text: &str,
) -> egui::Response {
    let (fill, stroke, fg) = if active {
        (
            Color32::from_rgba_unmultiplied(
                dot_color.r(),
                dot_color.g(),
                dot_color.b(),
                if p.dark { 42 } else { 26 },
            ),
            Stroke::new(1.0, dot_color.gamma_multiply(0.75)),
            p.text_primary,
        )
    } else {
        (p.surface_subtle, Stroke::new(1.0, p.border), p.text_muted)
    };
    let btn = egui::Button::new(egui::RichText::new(text).size(11.5).color(fg))
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(12))
        .min_size(Vec2::new(0.0, 22.0));
    ui.add(btn)
}

/// 竖向微分割线
pub fn subtle_vsep(ui: &mut egui::Ui, p: &ThemePalette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(8.0, 18.0), Sense::hover());
    let x = rect.center().x;
    ui.painter().line_segment(
        [Pos2::new(x, rect.min.y + 1.0), Pos2::new(x, rect.max.y - 1.0)],
        Stroke::new(1.0, p.border),
    );
}

/// 精致极简小图标按钮（固定 20x20，用于弹窗关闭等轻操作）
pub fn mini_icon_btn(
    ui: &mut egui::Ui,
    p: &ThemePalette,
    glyph: &str,
    danger_hover: bool,
    tooltip: &str,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
    let hovered = resp.hovered();
    if hovered {
        let bg = if danger_hover {
            Color32::from_rgba_unmultiplied(239, 68, 68, if p.dark { 52 } else { 32 })
        } else {
            p.surface_hover
        };
        ui.painter().rect_filled(rect, CornerRadius::same(4), bg);
    }
    let fg = if hovered && danger_hover {
        p.danger
    } else if hovered {
        p.text_primary
    } else {
        p.text_muted
    };
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        glyph,
        FontId::proportional(12.5),
        fg,
    );
    resp.on_hover_text(tooltip)
}

/// 分区小标题 + 计数徽标
pub fn section_header(ui: &mut egui::Ui, p: &ThemePalette, title: &str, badge: Option<&str>) {
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(title)
                .size(12.0)
                .strong()
                .color(p.text_secondary),
        );
        if let Some(b) = badge {
            egui::Frame::new()
                .fill(p.surface_subtle)
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(6, 1))
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(b)
                            .size(10.5)
                            .color(p.text_secondary),
                    );
                });
        }
    });
}

/// 自绘精致 14x14 矢量勾选框
pub fn layer_check(ui: &mut egui::Ui, p: &ThemePalette, checked: &mut bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(15.0), Sense::click());
    if resp.clicked() {
        *checked = !*checked;
    }
    let painter = ui.painter();
    let box_rect = rect.shrink(0.5);
    if *checked {
        painter.rect_filled(box_rect, CornerRadius::same(4), p.accent);
        let c = box_rect.center();
        let tick = Stroke::new(1.6, Color32::WHITE);
        painter.line_segment([Pos2::new(c.x - 3.4, c.y + 0.1), Pos2::new(c.x - 0.9, c.y + 2.7)], tick);
        painter.line_segment([Pos2::new(c.x - 0.9, c.y + 2.7), Pos2::new(c.x + 3.6, c.y - 2.6)], tick);
    } else {
        let fill = if resp.hovered() {
            p.surface_hover
        } else {
            Color32::TRANSPARENT
        };
        painter.rect_filled(box_rect, CornerRadius::same(4), fill);
        painter.rect_stroke(
            box_rect,
            CornerRadius::same(4),
            Stroke::new(1.2, p.border_strong),
            StrokeKind::Inside,
        );
    }
    resp
}

/// 精致卡片容器
pub fn card_frame(p: &ThemePalette) -> egui::Frame {
    egui::Frame::new()
        .fill(p.surface_elevated)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(10))
}

/// 1D 下料彩条色板（高辨识度低疲劳工业色）
pub fn demand_palette_color(idx: usize, dark: bool) -> Color32 {
    const LIGHT_COLS: &[(u8, u8, u8)] = &[
        (37, 99, 235),   // 钴蓝
        (217, 119, 6),   // 琥珀橙
        (13, 148, 136),  // 工业青
        (124, 58, 237),  // 靛紫
        (225, 29, 72),   // 工业红
        (5, 150, 105),   // 翠绿
        (2, 132, 199),   // 天青蓝
        (194, 65, 12),   // 暖铜橙
    ];
    const DARK_COLS: &[(u8, u8, u8)] = &[
        (59, 130, 246),
        (245, 158, 11),
        (20, 184, 166),
        (139, 92, 246),
        (244, 63, 94),
        (16, 185, 129),
        (14, 165, 233),
        (234, 88, 12),
    ];
    let pal = if dark { DARK_COLS } else { LIGHT_COLS };
    let (r, g, b) = pal[idx % pal.len()];
    Color32::from_rgb(r, g, b)
}

/// 在 2D 审图画布底层绘制随缩放自适应的精密工程点阵
pub fn paint_dot_grid(
    painter: &egui::Painter,
    viewport: Rect,
    center: [f64; 2],
    zoom: f64,
    p: &ThemePalette,
) {
    let mut step_world = 10.0_f64;
    let mut step_px = step_world * zoom;
    while step_px < 22.0 {
        step_world *= 2.0;
        step_px = step_world * zoom;
    }
    while step_px > 48.0 {
        step_world *= 0.5;
        step_px = step_world * zoom;
    }
    if step_px < 12.0 {
        return;
    }

    let half_w = (viewport.width() as f64) * 0.5 / zoom;
    let half_h = (viewport.height() as f64) * 0.5 / zoom;
    let ix0 = ((center[0] - half_w) / step_world).floor() as i64;
    let ix1 = ((center[0] + half_w) / step_world).ceil() as i64;
    let iy0 = ((center[1] - half_h) / step_world).floor() as i64;
    let iy1 = ((center[1] + half_h) / step_world).ceil() as i64;

    if (ix1 - ix0).saturating_mul(iy1 - iy0) > 10_000 {
        return;
    }

    for ix in ix0..=ix1 {
        let wx = ix as f64 * step_world;
        let sx = (viewport.center().x as f64 + (wx - center[0]) * zoom) as f32;
        if sx < viewport.min.x - 2.0 || sx > viewport.max.x + 2.0 {
            continue;
        }
        for iy in iy0..=iy1 {
            let wy = iy as f64 * step_world;
            let sy = (viewport.center().y as f64 - (wy - center[1]) * zoom) as f32;
            if sy < viewport.min.y - 2.0 || sy > viewport.max.y + 2.0 {
                continue;
            }
            painter.circle_filled(Pos2::new(sx, sy), 1.05, p.canvas_dot);
        }
    }
}
