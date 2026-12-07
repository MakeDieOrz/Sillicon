//! Sillicon Studio visual design system (Obsidian Graphite & Daylight Studio)
//! plus crisp vector icons and reusable desktop UI primitives.

use std::collections::BTreeMap;

use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Layout, Margin, Rect, Response, RichText,
    Sense, Shape, Stroke, StrokeKind, TextStyle, Ui, Visuals, pos2, vec2,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StudioThemeMode {
    ObsidianDark,
    DaylightStudio,
}

#[derive(Debug, Clone, Copy)]
pub struct StudioPalette {
    pub bg_canvas: Color32,
    pub bg_sidebar: Color32,
    pub bg_panel: Color32,
    pub bg_card: Color32,
    pub bg_card_hover: Color32,
    pub bg_input: Color32,
    pub border_subtle: Color32,
    pub border_strong: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub accent_cyan: Color32,
    pub accent_on_primary: Color32,
    pub accent_emerald: Color32,
    pub accent_amber: Color32,
    pub accent_rose: Color32,
    pub accent_violet: Color32,
}

impl StudioPalette {
    pub fn for_mode(mode: StudioThemeMode) -> Self {
        match mode {
            StudioThemeMode::ObsidianDark => Self {
                bg_canvas: Color32::from_rgb(17, 19, 23),
                bg_sidebar: Color32::from_rgb(22, 25, 31),
                bg_panel: Color32::from_rgb(27, 31, 39),
                bg_card: Color32::from_rgb(32, 37, 47),
                bg_card_hover: Color32::from_rgb(39, 45, 57),
                bg_input: Color32::from_rgb(20, 23, 29),
                border_subtle: Color32::from_rgb(44, 51, 64),
                border_strong: Color32::from_rgb(62, 72, 92),
                text_primary: Color32::from_rgb(243, 245, 248),
                text_secondary: Color32::from_rgb(166, 176, 194),
                text_muted: Color32::from_rgb(112, 122, 142),
                accent_cyan: Color32::from_rgb(47, 140, 255),
                accent_on_primary: Color32::WHITE,
                accent_emerald: Color32::from_rgb(48, 209, 88),
                accent_amber: Color32::from_rgb(255, 159, 10),
                accent_rose: Color32::from_rgb(255, 69, 58),
                accent_violet: Color32::from_rgb(191, 90, 242),
            },
            StudioThemeMode::DaylightStudio => Self {
                bg_canvas: Color32::from_rgb(245, 246, 248),
                bg_sidebar: Color32::from_rgb(236, 238, 242),
                bg_panel: Color32::from_rgb(249, 250, 251),
                bg_card: Color32::from_rgb(255, 255, 255),
                bg_card_hover: Color32::from_rgb(242, 245, 250),
                bg_input: Color32::from_rgb(241, 243, 247),
                border_subtle: Color32::from_rgb(225, 229, 236),
                border_strong: Color32::from_rgb(199, 207, 217),
                text_primary: Color32::from_rgb(17, 24, 39),
                text_secondary: Color32::from_rgb(75, 85, 99),
                text_muted: Color32::from_rgb(124, 134, 152),
                accent_cyan: Color32::from_rgb(0, 122, 255),
                accent_on_primary: Color32::WHITE,
                accent_emerald: Color32::from_rgb(36, 161, 72),
                accent_amber: Color32::from_rgb(217, 119, 6),
                accent_rose: Color32::from_rgb(220, 38, 38),
                accent_violet: Color32::from_rgb(124, 58, 237),
            },
        }
    }

    pub fn card_frame(&self) -> egui::Frame {
        egui::Frame::new()
            .fill(self.bg_card)
            .stroke(Stroke::new(1.0_f32, self.border_subtle))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::same(16))
    }

    pub fn inset_frame(&self) -> egui::Frame {
        egui::Frame::new()
            .fill(self.bg_input)
            .stroke(Stroke::new(1.0_f32, self.border_subtle))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::same(14))
    }
}

pub fn apply_studio_visuals(ctx: &egui::Context, mode: StudioThemeMode) -> StudioPalette {
    let pal = StudioPalette::for_mode(mode);
    let mut visuals = match mode {
        StudioThemeMode::ObsidianDark => Visuals::dark(),
        StudioThemeMode::DaylightStudio => Visuals::light(),
    };
    visuals.window_fill = pal.bg_panel;
    visuals.panel_fill = pal.bg_canvas;
    visuals.faint_bg_color = pal.bg_panel;
    visuals.extreme_bg_color = pal.bg_input;
    visuals.override_text_color = Some(pal.text_primary);

    visuals.widgets.noninteractive.bg_fill = pal.bg_card;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, pal.border_subtle);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, pal.text_primary);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(8);

    visuals.widgets.inactive.bg_fill = pal.bg_panel;
    visuals.widgets.inactive.weak_bg_fill = pal.bg_panel;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, pal.border_subtle);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, pal.text_primary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(8);

    visuals.widgets.hovered.bg_fill = pal.bg_card_hover;
    visuals.widgets.hovered.weak_bg_fill = pal.bg_card_hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, pal.border_strong);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.2_f32, pal.text_primary);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(8);

    visuals.widgets.active.bg_fill = pal.accent_cyan.linear_multiply(0.22);
    visuals.widgets.active.weak_bg_fill = pal.accent_cyan.linear_multiply(0.22);
    visuals.widgets.active.bg_stroke = Stroke::new(1.2_f32, pal.accent_cyan);
    visuals.widgets.active.fg_stroke = Stroke::new(1.2_f32, pal.text_primary);
    visuals.widgets.active.corner_radius = CornerRadius::same(8);

    visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(
        pal.accent_cyan.r(),
        pal.accent_cyan.g(),
        pal.accent_cyan.b(),
        42,
    );
    visuals.selection.stroke = Stroke::new(1.2_f32, pal.accent_cyan);
    ctx.set_visuals(visuals);

    ctx.style_mut(|style| {
        style.spacing.item_spacing = vec2(10.0, 10.0);
        style.spacing.button_padding = vec2(14.0, 7.0);
        style.spacing.interact_size = vec2(36.0, 30.0);
        style.spacing.scroll = egui::style::ScrollStyle::floating();

        style.text_styles = BTreeMap::from([
            (TextStyle::Heading, FontId::proportional(20.0)),
            (TextStyle::Body, FontId::proportional(14.0)),
            (TextStyle::Button, FontId::proportional(13.5)),
            (TextStyle::Small, FontId::proportional(12.0)),
            (TextStyle::Monospace, FontId::monospace(13.0)),
        ]);
    });

    pal
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavIcon {
    BrandLogo,
    Connect,
    Share,
    Settings,
    Topology,
    Telemetry,
    Check,
    Alert,
    Search,
    Laptop,
}

/// Paints crisp geometric vector icons using `egui::Painter` so UI glyphs
/// never depend on host Unicode fallback fonts.
pub fn paint_icon(painter: &egui::Painter, rect: Rect, icon: NavIcon, color: Color32) {
    let w = rect.width().min(rect.height());
    let c = rect.center();
    let sw = (w * 0.11).clamp(1.2, 2.2);
    let stroke = Stroke::new(sw, color);

    match icon {
        NavIcon::BrandLogo => {
            let back = Rect::from_min_max(
                pos2(rect.left() + w * 0.12, rect.top() + w * 0.12),
                pos2(rect.left() + w * 0.68, rect.top() + w * 0.68),
            );
            let front = Rect::from_min_max(
                pos2(rect.left() + w * 0.32, rect.top() + w * 0.32),
                pos2(rect.right() - w * 0.10, rect.bottom() - w * 0.10),
            );
            painter.rect_filled(back, CornerRadius::same(4), color.linear_multiply(0.35));
            painter.rect_stroke(back, CornerRadius::same(4), stroke, StrokeKind::Inside);
            painter.rect_filled(front, CornerRadius::same(4), color);
        }
        NavIcon::Connect | NavIcon::Laptop => {
            let screen = Rect::from_min_max(
                pos2(rect.left() + w * 0.14, rect.top() + w * 0.18),
                pos2(rect.right() - w * 0.14, rect.top() + w * 0.68),
            );
            painter.rect_stroke(screen, CornerRadius::same(3), stroke, StrokeKind::Inside);
            painter.line_segment(
                [
                    pos2(rect.left() + w * 0.08, rect.top() + w * 0.78),
                    pos2(rect.right() - w * 0.08, rect.top() + w * 0.78),
                ],
                Stroke::new(sw * 1.1, color),
            );
        }
        NavIcon::Share => {
            let origin = pos2(rect.left() + w * 0.24, rect.bottom() - w * 0.24);
            painter.circle_filled(origin, w * 0.10, color);
            for frac in [0.36_f32, 0.58_f32] {
                let r = w * frac;
                let mut pts = Vec::with_capacity(12);
                for step in 0..=10 {
                    let ang = -std::f32::consts::FRAC_PI_2 * (step as f32 / 10.0);
                    pts.push(pos2(origin.x + r * ang.cos(), origin.y + r * ang.sin()));
                }
                painter.add(Shape::line(pts, stroke));
            }
        }
        NavIcon::Settings => {
            for (row_y, knob_x) in [0.30_f32, 0.52_f32, 0.74_f32].into_iter().zip([0.38, 0.68, 0.48]) {
                let y = rect.top() + w * row_y;
                painter.line_segment(
                    [pos2(rect.left() + w * 0.14, y), pos2(rect.right() - w * 0.14, y)],
                    stroke,
                );
                painter.circle_filled(pos2(rect.left() + w * knob_x, y), w * 0.10, color);
            }
        }
        NavIcon::Topology => {
            let gap = w * 0.10;
            let cell = w * 0.31;
            let ox = rect.left() + w * 0.14;
            let oy = rect.top() + w * 0.14;
            for gx in 0..2 {
                for gy in 0..2 {
                    let cr = Rect::from_min_size(
                        pos2(ox + gx as f32 * (cell + gap), oy + gy as f32 * (cell + gap)),
                        vec2(cell, cell),
                    );
                    painter.rect_stroke(cr, CornerRadius::same(2), stroke, StrokeKind::Inside);
                }
            }
        }
        NavIcon::Telemetry => {
            let pts = vec![
                pos2(rect.left() + w * 0.10, c.y),
                pos2(rect.left() + w * 0.30, c.y),
                pos2(rect.left() + w * 0.42, rect.top() + w * 0.20),
                pos2(rect.left() + w * 0.56, rect.bottom() - w * 0.20),
                pos2(rect.left() + w * 0.68, c.y),
                pos2(rect.right() - w * 0.10, c.y),
            ];
            painter.add(Shape::line(pts, stroke));
        }
        NavIcon::Check => {
            painter.circle_filled(c, w * 0.44, color.linear_multiply(0.18));
            painter.circle_stroke(c, w * 0.44, stroke);
            let pts = vec![
                pos2(rect.left() + w * 0.28, rect.top() + w * 0.52),
                pos2(rect.left() + w * 0.44, rect.top() + w * 0.68),
                pos2(rect.left() + w * 0.72, rect.top() + w * 0.34),
            ];
            painter.add(Shape::line(pts, Stroke::new(sw * 1.15, color)));
        }
        NavIcon::Alert => {
            painter.circle_filled(c, w * 0.44, color.linear_multiply(0.18));
            painter.circle_stroke(c, w * 0.44, stroke);
            painter.line_segment(
                [
                    pos2(c.x, rect.top() + w * 0.26),
                    pos2(c.x, rect.top() + w * 0.56),
                ],
                Stroke::new(sw * 1.15, color),
            );
            painter.circle_filled(pos2(c.x, rect.top() + w * 0.70), sw * 0.75, color);
        }
        NavIcon::Search => {
            let r = w * 0.28;
            let lens_c = pos2(rect.left() + w * 0.43, rect.top() + w * 0.43);
            painter.circle_stroke(lens_c, r, stroke);
            painter.line_segment(
                [
                    pos2(lens_c.x + r * 0.70, lens_c.y + r * 0.70),
                    pos2(rect.right() - w * 0.14, rect.bottom() - w * 0.14),
                ],
                Stroke::new(sw * 1.15, color),
            );
        }
    }
}

pub fn primary_button(ui: &mut Ui, pal: &StudioPalette, text: &str) -> Response {
    ui.add(
        egui::Button::new(RichText::new(text).strong().color(pal.accent_on_primary))
            .fill(pal.accent_cyan)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(8))
            .min_size(vec2(0.0, 34.0)),
    )
}

pub fn success_button(ui: &mut Ui, pal: &StudioPalette, text: &str) -> Response {
    ui.add(
        egui::Button::new(RichText::new(text).strong().color(Color32::WHITE))
            .fill(pal.accent_emerald)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(8))
            .min_size(vec2(0.0, 34.0)),
    )
}

pub fn danger_button(ui: &mut Ui, pal: &StudioPalette, text: &str) -> Response {
    ui.add(
        egui::Button::new(RichText::new(text).strong().color(pal.accent_rose))
            .fill(pal.accent_rose.linear_multiply(0.14))
            .stroke(Stroke::new(1.0_f32, pal.accent_rose.linear_multiply(0.50)))
            .corner_radius(CornerRadius::same(8))
            .min_size(vec2(0.0, 34.0)),
    )
}

pub fn secondary_button(ui: &mut Ui, pal: &StudioPalette, text: &str) -> Response {
    ui.add(
        egui::Button::new(RichText::new(text).color(pal.text_primary))
            .fill(pal.bg_panel)
            .stroke(Stroke::new(1.0_f32, pal.border_strong))
            .corner_radius(CornerRadius::same(8))
            .min_size(vec2(0.0, 32.0)),
    )
}

pub fn ghost_button(ui: &mut Ui, pal: &StudioPalette, text: &str) -> Response {
    ui.add(
        egui::Button::new(RichText::new(text).small().color(pal.text_secondary))
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::new(1.0_f32, pal.border_subtle))
            .corner_radius(CornerRadius::same(7))
            .min_size(vec2(0.0, 28.0)),
    )
}

pub fn sidebar_nav_item(
    ui: &mut Ui,
    pal: &StudioPalette,
    icon: NavIcon,
    label: &str,
    badge: Option<(&str, Color32)>,
    active: bool,
) -> Response {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 40.0), Sense::click());

    let fill = if active {
        pal.accent_cyan.linear_multiply(0.16)
    } else if resp.hovered() {
        pal.bg_card_hover
    } else {
        Color32::TRANSPARENT
    };
    let border = if active {
        Stroke::new(1.0_f32, pal.accent_cyan.linear_multiply(0.40))
    } else {
        Stroke::NONE
    };
    ui.painter()
        .rect_filled(rect, CornerRadius::same(9), fill);
    if border != Stroke::NONE {
        ui.painter()
            .rect_stroke(rect, CornerRadius::same(9), border, StrokeKind::Inside);
    }

    if active {
        let bar = Rect::from_min_size(
            pos2(rect.left() + 3.0, rect.top() + 9.0),
            vec2(3.0, rect.height() - 18.0),
        );
        ui.painter()
            .rect_filled(bar, CornerRadius::same(2), pal.accent_cyan);
    }

    let fg = if active {
        pal.text_primary
    } else if resp.hovered() {
        pal.text_primary
    } else {
        pal.text_secondary
    };
    let icon_col = if active { pal.accent_cyan } else { fg };
    let icon_rect = Rect::from_center_size(pos2(rect.left() + 22.0, rect.center().y), vec2(16.0, 16.0));
    paint_icon(ui.painter(), icon_rect, icon, icon_col);

    ui.painter().text(
        pos2(rect.left() + 39.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(14.0),
        fg,
    );

    if let Some((badge_txt, badge_col)) = badge {
        let galley = ui.painter().layout_no_wrap(
            badge_txt.to_owned(),
            FontId::proportional(11.0),
            badge_col,
        );
        let bw = galley.size().x + 12.0;
        let bh = 18.0;
        let br = Rect::from_center_size(
            pos2(rect.right() - bw * 0.5 - 10.0, rect.center().y),
            vec2(bw, bh),
        );
        ui.painter()
            .rect_filled(br, CornerRadius::same(9), badge_col.linear_multiply(0.18));
        ui.painter().galley(
            pos2(br.left() + 6.0, br.center().y - galley.size().y * 0.5),
            galley,
            badge_col,
        );
    }

    resp
}

pub fn pill_badge(ui: &mut Ui, text: &str, color: Color32) {
    let frame = egui::Frame::new()
        .fill(color.linear_multiply(0.14))
        .stroke(Stroke::new(1.0_f32, color.linear_multiply(0.38)))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(9, 3));
    frame.show(ui, |ui| {
        ui.label(RichText::new(text).small().strong().color(color));
    });
}

pub fn status_dot_badge(ui: &mut Ui, text: &str, color: Color32) {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), FontId::proportional(12.0), color);
    let desired = vec2(galley.size().x + 32.0, 24.0);
    let (rect, _) = ui.allocate_exact_size(desired, Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(12), tint(color, 34));
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(12),
        Stroke::new(1.0_f32, tint(color, 95)),
        StrokeKind::Inside,
    );
    ui.painter()
        .circle_filled(pos2(rect.left() + 13.0, rect.center().y), 3.6, color);
    ui.painter().galley(
        pos2(rect.left() + 22.0, rect.center().y - galley.size().y * 0.5),
        galley,
        color,
    );
}

pub fn app_monogram_color(bundle_id: &str) -> Color32 {
    let lower = bundle_id.to_ascii_lowercase();
    if lower.contains("finder") {
        Color32::from_rgb(38, 132, 255)
    } else if lower.contains("wechat") || lower.contains("xinwechat") {
        Color32::from_rgb(26, 173, 25)
    } else if lower.contains("xcode") {
        Color32::from_rgb(24, 114, 240)
    } else if lower.contains("safari") || lower.contains("chrome") {
        Color32::from_rgb(14, 165, 233)
    } else if lower.contains("terminal") || lower.contains("iterm") {
        Color32::from_rgb(68, 76, 92)
    } else if lower.contains("textedit") || lower.contains("notes") {
        Color32::from_rgb(235, 145, 18)
    } else if lower.contains("systempreferences") || lower.contains("settings") {
        Color32::from_rgb(100, 116, 139)
    } else {
        const PALETTE: [Color32; 6] = [
            Color32::from_rgb(59, 130, 246),
            Color32::from_rgb(16, 185, 129),
            Color32::from_rgb(139, 92, 246),
            Color32::from_rgb(245, 158, 11),
            Color32::from_rgb(236, 72, 153),
            Color32::from_rgb(6, 182, 212),
        ];
        let hash = lower.bytes().fold(0usize, |acc, b| acc.wrapping_add(b as usize));
        PALETTE[hash % PALETTE.len()]
    }
}

pub fn friendly_app_name(bundle_id: &str, title: &str) -> String {
    let lower = bundle_id.to_ascii_lowercase();
    if lower.contains("finder") {
        return "Finder".into();
    }
    if lower.contains("xinwechat") || lower.contains("wechat") {
        return "WeChat".into();
    }
    if lower.contains("textedit") {
        return "TextEdit".into();
    }
    if lower.contains("xcode") {
        return "Xcode".into();
    }
    if lower.contains("chrome") {
        return "Chrome".into();
    }
    if lower.contains("safari") {
        return "Safari".into();
    }
    if lower.contains("systempreferences") {
        return "System Settings".into();
    }
    if lower.contains("terminal") {
        return "Terminal".into();
    }
    if lower.contains("iterm") {
        return "iTerm2".into();
    }
    if let Some(last) = bundle_id.rsplit('.').next()
        && !last.is_empty()
    {
        return last.to_owned();
    }
    title.to_owned()
}

pub fn app_monogram_badge(ui: &mut Ui, bundle_id: &str, title: &str, size_px: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(size_px, size_px), Sense::hover());
    let bg = app_monogram_color(bundle_id);
    let corner = CornerRadius::same((size_px * 0.25).clamp(6.0, 12.0) as u8);
    ui.painter().rect_filled(rect, corner, bg);
    ui.painter().rect_stroke(
        rect,
        corner,
        Stroke::new(1.0_f32, Color32::WHITE.linear_multiply(0.18)),
        StrokeKind::Inside,
    );
    let ch = friendly_app_name(bundle_id, title)
        .chars()
        .next()
        .or_else(|| title.chars().next())
        .unwrap_or('A')
        .to_ascii_uppercase();
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        ch.to_string(),
        FontId::proportional(size_px * 0.46),
        Color32::WHITE,
    );
}

/// Renders a 6-digit pairing code (`007-667`) as 6 large, cleanly spaced digit tiles.
pub fn pairing_code_tiles(ui: &mut Ui, pal: &StudioPalette, code: &str) {
    let digits: Vec<char> = code.chars().filter(|c| c.is_ascii_alphanumeric()).take(6).collect();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for idx in 0..6 {
            if idx == 3 {
                ui.label(RichText::new("–").size(22.0).color(pal.text_muted));
            }
            let ch = digits.get(idx).copied().unwrap_or('•');
            let (rect, _) = ui.allocate_exact_size(vec2(38.0, 46.0), Sense::hover());
            ui.painter()
                .rect_filled(rect, CornerRadius::same(9), pal.bg_card);
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(9),
                Stroke::new(1.0_f32, pal.border_strong),
                StrokeKind::Inside,
            );
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                ch.to_string(),
                FontId::monospace(22.0),
                pal.accent_cyan,
            );
        }
    });
}

/// Draws a full-width subtle horizontal rule without egui's tight separator padding quirks.
pub fn subtle_divider(ui: &mut Ui, pal: &StudioPalette) {
    ui.add_space(4.0);
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, 1.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::ZERO, pal.border_subtle);
    ui.add_space(4.0);
}

/// Clean top-of-section label + optional right-side action slot.
pub fn section_header_row(
    ui: &mut Ui,
    title: &str,
    right: impl FnOnce(&mut Ui),
) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).size(15.5).strong());
        ui.with_layout(Layout::right_to_left(Align::Center), right);
    });
}

/// Single-line label clipped cleanly with ellipsis when space is tight, with hover tooltip.
pub fn truncated_label(ui: &mut Ui, text: RichText, hover_full: &str) -> Response {
    ui.add(egui::Label::new(text).truncate())
        .on_hover_text(hover_full)
}

/// Clickable disclosure toggle with a vector chevron (zero Unicode arrow font dependency).
pub fn disclosure_toggle(ui: &mut Ui, pal: &StudioPalette, label: &str, open: &mut bool) {
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        FontId::proportional(12.5),
        pal.text_secondary,
    );
    let desired = vec2(20.0 + galley.size().x + 6.0, 24.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    let col = if resp.hovered() {
        pal.text_primary
    } else {
        pal.text_secondary
    };
    let cx = rect.left() + 8.0;
    let cy = rect.center().y;
    let stroke = Stroke::new(1.5_f32, col);
    if *open {
        ui.painter().add(Shape::line(
            vec![
                pos2(cx - 4.0, cy - 2.0),
                pos2(cx, cy + 2.5),
                pos2(cx + 4.0, cy - 2.0),
            ],
            stroke,
        ));
    } else {
        ui.painter().add(Shape::line(
            vec![
                pos2(cx - 2.0, cy - 4.0),
                pos2(cx + 2.5, cy),
                pos2(cx - 2.0, cy + 4.0),
            ],
            stroke,
        ));
    }
    ui.painter().text(
        pos2(rect.left() + 18.0, cy),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.5),
        col,
    );
    if resp.clicked() {
        *open = !*open;
    }
}

pub fn tint(color: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}
