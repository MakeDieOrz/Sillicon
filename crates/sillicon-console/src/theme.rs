//! Dual Platform-Native Design Systems:
//! - macOS HIG (Sequoia/Tahoe Light & Dark)
//! - Windows 11 Fluent 2 / WinUI 3 (Mica Light & Dark)
//! plus crisp geometric vector icons and native-feeling egui widgets.

use std::collections::BTreeMap;

use egui::{
    Align2, Color32, CornerRadius, FontId, Id, Margin, PopupCloseBehavior, Rect, Response,
    RichText, Sense, Shape, Stroke, StrokeKind, TextStyle, Ui, Visuals, pos2, vec2,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatformUi {
    MacOs,
    Windows,
}

impl PlatformUi {
    pub fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::MacOs
        } else {
            Self::Windows
        }
    }

    pub fn from_arg(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "macos" | "mac" | "darwin" => Some(Self::MacOs),
            "windows" | "win" | "win11" | "fluent" => Some(Self::Windows),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StudioThemeMode {
    FollowSystem,
    ObsidianDark,
    DaylightStudio,
}

/// Resolves whether the UI should render in Dark mode for the given setting.
pub fn resolve_is_dark(ctx: &egui::Context, mode: StudioThemeMode) -> bool {
    match mode {
        StudioThemeMode::ObsidianDark => true,
        StudioThemeMode::DaylightStudio => false,
        StudioThemeMode::FollowSystem => match ctx.system_theme() {
            Some(egui::Theme::Dark) => true,
            Some(egui::Theme::Light) => false,
            None => detect_os_dark_cached(),
        },
    }
}

fn detect_os_dark_cached() -> bool {
    use std::sync::OnceLock;
    static OS_DARK: OnceLock<bool> = OnceLock::new();
    *OS_DARK.get_or_init(|| {
        #[cfg(target_os = "macos")]
        {
            if let Ok(out) = std::process::Command::new("defaults")
                .args(["read", "-g", "AppleInterfaceStyle"])
                .output()
                && out.status.success()
            {
                return String::from_utf8_lossy(&out.stdout)
                    .trim()
                    .eq_ignore_ascii_case("Dark");
            }
            false
        }
        #[cfg(not(target_os = "macos"))]
        {
            true
        }
    })
}

/// macOS HIG (Sequoia / Tahoe) visual token set.
#[derive(Debug, Clone, Copy)]
pub struct MacTokens {
    pub window_bg: Color32,
    pub sidebar_bg: Color32,
    pub group_fill: Color32,
    pub group_stroke: Color32,
    pub separator: Color32,
    pub sidebar_selected: Color32,
    pub sidebar_hover: Color32,
    pub control_fill: Color32,
    pub control_hover: Color32,
    pub control_stroke: Color32,
    pub input_fill: Color32,
    pub label_primary: Color32,
    pub label_secondary: Color32,
    pub label_tertiary: Color32,
    pub accent: Color32,
    pub accent_fg: Color32,
    pub status_green: Color32,
    pub status_orange: Color32,
    pub status_red: Color32,
    pub switch_off_track: Color32,
    pub segmented_bg: Color32,
    pub segmented_active: Color32,
}

impl MacTokens {
    pub fn for_dark(is_dark: bool) -> Self {
        if is_dark {
            Self {
                window_bg: Color32::from_rgb(30, 30, 31),
                sidebar_bg: Color32::from_rgb(37, 37, 39),
                group_fill: Color32::from_rgb(41, 41, 43),
                group_stroke: Color32::from_rgba_unmultiplied(255, 255, 255, 16),
                separator: Color32::from_rgba_unmultiplied(255, 255, 255, 20),
                sidebar_selected: Color32::from_rgba_unmultiplied(255, 255, 255, 25),
                sidebar_hover: Color32::from_rgba_unmultiplied(255, 255, 255, 12),
                control_fill: Color32::from_rgb(56, 56, 60),
                control_hover: Color32::from_rgb(68, 68, 72),
                control_stroke: Color32::from_rgba_unmultiplied(255, 255, 255, 28),
                input_fill: Color32::from_rgb(46, 46, 49),
                label_primary: Color32::from_rgb(235, 235, 240),
                label_secondary: Color32::from_rgb(152, 152, 158),
                label_tertiary: Color32::from_rgb(104, 104, 110),
                accent: Color32::from_rgb(10, 132, 255),
                accent_fg: Color32::WHITE,
                status_green: Color32::from_rgb(50, 215, 75),
                status_orange: Color32::from_rgb(255, 159, 10),
                status_red: Color32::from_rgb(255, 69, 58),
                switch_off_track: Color32::from_rgb(72, 72, 76),
                segmented_bg: Color32::from_rgb(48, 48, 52),
                segmented_active: Color32::from_rgb(92, 92, 98),
            }
        } else {
            Self {
                window_bg: Color32::WHITE,
                sidebar_bg: Color32::from_rgb(236, 237, 240),
                group_fill: Color32::from_rgb(247, 247, 248),
                group_stroke: Color32::from_rgba_unmultiplied(0, 0, 0, 15),
                separator: Color32::from_rgba_unmultiplied(0, 0, 0, 20),
                sidebar_selected: Color32::from_rgba_unmultiplied(0, 0, 0, 18),
                sidebar_hover: Color32::from_rgba_unmultiplied(0, 0, 0, 9),
                control_fill: Color32::WHITE,
                control_hover: Color32::from_rgb(242, 242, 246),
                control_stroke: Color32::from_rgba_unmultiplied(0, 0, 0, 28),
                input_fill: Color32::from_rgb(242, 242, 245),
                label_primary: Color32::from_rgb(32, 32, 35),
                label_secondary: Color32::from_rgb(122, 122, 128),
                label_tertiary: Color32::from_rgb(166, 166, 173),
                accent: Color32::from_rgb(0, 122, 255),
                accent_fg: Color32::WHITE,
                status_green: Color32::from_rgb(40, 200, 64),
                status_orange: Color32::from_rgb(255, 149, 0),
                status_red: Color32::from_rgb(255, 59, 48),
                switch_off_track: Color32::from_rgb(216, 216, 220),
                segmented_bg: Color32::from_rgb(232, 232, 236),
                segmented_active: Color32::WHITE,
            }
        }
    }
}

/// Windows 11 Fluent 2 / WinUI 3 visual token set.
#[derive(Debug, Clone, Copy)]
pub struct FluentTokens {
    pub mica_bg: Color32,
    pub content_layer_bg: Color32,
    pub content_layer_stroke: Color32,
    pub card_bg: Color32,
    pub card_hover: Color32,
    pub card_stroke: Color32,
    pub nested_row_bg: Color32,
    pub control_bg: Color32,
    pub control_hover: Color32,
    pub control_stroke: Color32,
    pub nav_selected: Color32,
    pub nav_hover: Color32,
    pub divider: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_tertiary: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_fg: Color32,
    pub status_green: Color32,
    pub status_amber: Color32,
    pub status_red: Color32,
    pub infobar_bg: Color32,
    pub infobar_stroke: Color32,
}

impl FluentTokens {
    pub fn for_dark(is_dark: bool) -> Self {
        if is_dark {
            Self {
                mica_bg: Color32::from_rgb(28, 30, 36),
                content_layer_bg: Color32::from_rgb(38, 40, 46),
                content_layer_stroke: Color32::from_rgba_unmultiplied(255, 255, 255, 16),
                card_bg: Color32::from_rgb(45, 47, 53),
                card_hover: Color32::from_rgb(53, 55, 62),
                card_stroke: Color32::from_rgba_unmultiplied(255, 255, 255, 16),
                nested_row_bg: Color32::from_rgb(40, 42, 48),
                control_bg: Color32::from_rgb(54, 56, 62),
                control_hover: Color32::from_rgb(63, 66, 73),
                control_stroke: Color32::from_rgba_unmultiplied(255, 255, 255, 24),
                nav_selected: Color32::from_rgba_unmultiplied(255, 255, 255, 16),
                nav_hover: Color32::from_rgba_unmultiplied(255, 255, 255, 10),
                divider: Color32::from_rgba_unmultiplied(255, 255, 255, 21),
                text_primary: Color32::WHITE,
                text_secondary: Color32::from_rgb(200, 200, 205),
                text_tertiary: Color32::from_rgb(138, 138, 146),
                accent: Color32::from_rgb(96, 205, 255),
                accent_hover: Color32::from_rgb(118, 214, 255),
                accent_fg: Color32::from_rgb(0, 0, 0),
                status_green: Color32::from_rgb(108, 203, 95),
                status_amber: Color32::from_rgb(252, 225, 0),
                status_red: Color32::from_rgb(255, 153, 164),
                infobar_bg: Color32::from_rgb(44, 46, 52),
                infobar_stroke: Color32::from_rgba_unmultiplied(255, 255, 255, 20),
            }
        } else {
            Self {
                mica_bg: Color32::from_rgb(241, 243, 247),
                content_layer_bg: Color32::from_rgb(249, 250, 252),
                content_layer_stroke: Color32::from_rgba_unmultiplied(0, 0, 0, 16),
                card_bg: Color32::WHITE,
                card_hover: Color32::from_rgb(246, 247, 250),
                card_stroke: Color32::from_rgba_unmultiplied(0, 0, 0, 16),
                nested_row_bg: Color32::from_rgb(249, 250, 252),
                control_bg: Color32::from_rgb(253, 253, 254),
                control_hover: Color32::from_rgb(244, 245, 248),
                control_stroke: Color32::from_rgba_unmultiplied(0, 0, 0, 26),
                nav_selected: Color32::from_rgba_unmultiplied(0, 0, 0, 10),
                nav_hover: Color32::from_rgba_unmultiplied(0, 0, 0, 7),
                divider: Color32::from_rgba_unmultiplied(0, 0, 0, 20),
                text_primary: Color32::from_rgb(26, 26, 28),
                text_secondary: Color32::from_rgb(98, 98, 105),
                text_tertiary: Color32::from_rgb(140, 140, 148),
                accent: Color32::from_rgb(0, 95, 184),
                accent_hover: Color32::from_rgb(20, 108, 194),
                accent_fg: Color32::WHITE,
                status_green: Color32::from_rgb(15, 123, 15),
                status_amber: Color32::from_rgb(157, 93, 0),
                status_red: Color32::from_rgb(196, 43, 28),
                infobar_bg: Color32::from_rgb(244, 246, 250),
                infobar_stroke: Color32::from_rgba_unmultiplied(0, 0, 0, 16),
            }
        }
    }
}

pub fn apply_mac_visuals(ctx: &egui::Context, is_dark: bool) -> MacTokens {
    let tok = MacTokens::for_dark(is_dark);
    let mut visuals = if is_dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    visuals.window_fill = tok.window_bg;
    visuals.panel_fill = tok.window_bg;
    visuals.faint_bg_color = tok.group_fill;
    visuals.extreme_bg_color = tok.input_fill;
    visuals.override_text_color = Some(tok.label_primary);
    visuals.window_corner_radius = CornerRadius::same(12);
    visuals.menu_corner_radius = CornerRadius::same(8);

    visuals.widgets.noninteractive.bg_fill = tok.group_fill;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(0.5_f32, tok.group_stroke);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, tok.label_primary);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(6);

    visuals.widgets.inactive.bg_fill = tok.control_fill;
    visuals.widgets.inactive.weak_bg_fill = tok.control_fill;
    visuals.widgets.inactive.bg_stroke = Stroke::new(0.5_f32, tok.control_stroke);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, tok.label_primary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(6);

    visuals.widgets.hovered.bg_fill = tok.control_hover;
    visuals.widgets.hovered.weak_bg_fill = tok.control_hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(0.5_f32, tok.control_stroke);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, tok.label_primary);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(6);

    visuals.widgets.active.bg_fill = tok.accent;
    visuals.widgets.active.weak_bg_fill = tok.accent;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, tok.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, tok.accent_fg);
    visuals.widgets.active.corner_radius = CornerRadius::same(6);

    visuals.selection.bg_fill = tint(tok.accent, 48);
    visuals.selection.stroke = Stroke::new(1.0_f32, tok.accent);
    ctx.set_visuals(visuals);

    ctx.style_mut(|style| {
        style.spacing.item_spacing = vec2(8.0, 8.0);
        style.spacing.button_padding = vec2(10.0, 5.0);
        style.spacing.interact_size = vec2(32.0, 26.0);
        style.spacing.scroll = egui::style::ScrollStyle::floating();
        style.text_styles = BTreeMap::from([
            (TextStyle::Heading, FontId::proportional(15.0)),
            (TextStyle::Body, FontId::proportional(13.0)),
            (TextStyle::Button, FontId::proportional(13.0)),
            (TextStyle::Small, FontId::proportional(11.0)),
            (TextStyle::Monospace, FontId::monospace(12.5)),
        ]);
    });

    tok
}

pub fn apply_fluent_visuals(ctx: &egui::Context, is_dark: bool) -> FluentTokens {
    let tok = FluentTokens::for_dark(is_dark);
    let mut visuals = if is_dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    visuals.window_fill = tok.content_layer_bg;
    visuals.panel_fill = tok.mica_bg;
    visuals.faint_bg_color = tok.card_bg;
    visuals.extreme_bg_color = tok.control_bg;
    visuals.override_text_color = Some(tok.text_primary);
    visuals.window_corner_radius = CornerRadius::same(8);
    visuals.menu_corner_radius = CornerRadius::same(8);

    visuals.widgets.noninteractive.bg_fill = tok.card_bg;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, tok.card_stroke);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, tok.text_primary);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(4);

    visuals.widgets.inactive.bg_fill = tok.control_bg;
    visuals.widgets.inactive.weak_bg_fill = tok.control_bg;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, tok.control_stroke);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, tok.text_primary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(4);

    visuals.widgets.hovered.bg_fill = tok.control_hover;
    visuals.widgets.hovered.weak_bg_fill = tok.control_hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, tok.control_stroke);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, tok.text_primary);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(4);

    visuals.widgets.active.bg_fill = tok.accent;
    visuals.widgets.active.weak_bg_fill = tok.accent;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, tok.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, tok.accent_fg);
    visuals.widgets.active.corner_radius = CornerRadius::same(4);

    visuals.selection.bg_fill = tint(tok.accent, 52);
    visuals.selection.stroke = Stroke::new(1.0_f32, tok.accent);
    ctx.set_visuals(visuals);

    ctx.style_mut(|style| {
        style.spacing.item_spacing = vec2(8.0, 8.0);
        style.spacing.button_padding = vec2(12.0, 6.0);
        style.spacing.interact_size = vec2(34.0, 30.0);
        style.spacing.scroll = egui::style::ScrollStyle::floating();
        style.text_styles = BTreeMap::from([
            (TextStyle::Heading, FontId::proportional(20.0)),
            (TextStyle::Body, FontId::proportional(14.0)),
            (TextStyle::Button, FontId::proportional(13.5)),
            (TextStyle::Small, FontId::proportional(12.0)),
            (TextStyle::Monospace, FontId::monospace(13.0)),
        ]);
    });

    tok
}

pub fn tint(color: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub enum UiIcon {
    BrandLogo,
    DesktopMac,
    Laptop,
    Broadcast,
    PlusCircle,
    Plus,
    Gear,
    SpeakerOn,
    SpeakerOff,
    Search,
    CheckCircle,
    AlertCircle,
    Copy,
    Refresh,
    Keyboard,
    Palette,
    Globe,
    Video,
    Clipboard,
    DropFile,
    Folder,
    Activity,
    GridApps,
    InfoCircle,
    ChevronRight,
    ChevronDown,
    ChevronUp,
    Close,
    Accessibility,
    ScreenRecord,
    VirtualDisplay,
    MenuBar,
}

/// Paints crisp geometric vector icons using `egui::Painter` (zero font-fallback dependency).
pub fn paint_ui_icon(painter: &egui::Painter, rect: Rect, icon: UiIcon, color: Color32) {
    let w = rect.width().min(rect.height());
    let c = rect.center();
    let sw = (w * 0.10).clamp(1.15, 2.0);
    let stroke = Stroke::new(sw, color);

    match icon {
        UiIcon::BrandLogo => {
            let back = Rect::from_min_max(
                pos2(rect.left() + w * 0.10, rect.top() + w * 0.10),
                pos2(rect.left() + w * 0.66, rect.top() + w * 0.66),
            );
            let front = Rect::from_min_max(
                pos2(rect.left() + w * 0.34, rect.top() + w * 0.34),
                pos2(rect.right() - w * 0.10, rect.bottom() - w * 0.10),
            );
            painter.rect_stroke(back, CornerRadius::same(3), stroke, StrokeKind::Inside);
            painter.rect_filled(front, CornerRadius::same(3), color);
        }
        UiIcon::DesktopMac => {
            let screen = Rect::from_min_max(
                pos2(rect.left() + w * 0.12, rect.top() + w * 0.16),
                pos2(rect.right() - w * 0.12, rect.top() + w * 0.68),
            );
            painter.rect_stroke(screen, CornerRadius::same(2), stroke, StrokeKind::Inside);
            painter.line_segment(
                [pos2(c.x, rect.top() + w * 0.68), pos2(c.x, rect.top() + w * 0.84)],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(rect.left() + w * 0.30, rect.top() + w * 0.84),
                    pos2(rect.right() - w * 0.30, rect.top() + w * 0.84),
                ],
                stroke,
            );
        }
        UiIcon::Laptop => {
            let screen = Rect::from_min_max(
                pos2(rect.left() + w * 0.16, rect.top() + w * 0.20),
                pos2(rect.right() - w * 0.16, rect.top() + w * 0.70),
            );
            painter.rect_stroke(screen, CornerRadius::same(2), stroke, StrokeKind::Inside);
            painter.line_segment(
                [
                    pos2(rect.left() + w * 0.08, rect.top() + w * 0.78),
                    pos2(rect.right() - w * 0.08, rect.top() + w * 0.78),
                ],
                Stroke::new(sw * 1.15, color),
            );
        }
        UiIcon::Broadcast => {
            painter.circle_filled(c, w * 0.09, color);
            for (r_frac, deg_span) in [(0.24_f32, 0.75_f32), (0.40_f32, 0.85_f32)] {
                let r = w * r_frac;
                for side in [-1.0_f32, 1.0_f32] {
                    let mut pts = Vec::with_capacity(9);
                    for step in 0..=8 {
                        let t = -deg_span + (2.0 * deg_span) * (step as f32 / 8.0);
                        let ang = if side > 0.0 { t } else { std::f32::consts::PI + t };
                        pts.push(pos2(c.x + r * ang.cos(), c.y + r * ang.sin()));
                    }
                    painter.add(Shape::line(pts, stroke));
                }
            }
        }
        UiIcon::PlusCircle => {
            painter.circle_stroke(c, w * 0.42, stroke);
            let arm = w * 0.20;
            painter.line_segment([pos2(c.x - arm, c.y), pos2(c.x + arm, c.y)], stroke);
            painter.line_segment([pos2(c.x, c.y - arm), pos2(c.x, c.y + arm)], stroke);
        }
        UiIcon::Plus => {
            let arm = w * 0.30;
            painter.line_segment([pos2(c.x - arm, c.y), pos2(c.x + arm, c.y)], stroke);
            painter.line_segment([pos2(c.x, c.y - arm), pos2(c.x, c.y + arm)], stroke);
        }
        UiIcon::Gear => {
            painter.circle_stroke(c, w * 0.19, stroke);
            let r_in = w * 0.29;
            let r_out = w * 0.43;
            for i in 0..8 {
                let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
                painter.line_segment(
                    [
                        pos2(c.x + r_in * ang.cos(), c.y + r_in * ang.sin()),
                        pos2(c.x + r_out * ang.cos(), c.y + r_out * ang.sin()),
                    ],
                    Stroke::new(sw * 1.25, color),
                );
            }
        }
        UiIcon::SpeakerOn | UiIcon::SpeakerOff => {
            let pts = vec![
                pos2(rect.left() + w * 0.14, c.y - w * 0.13),
                pos2(rect.left() + w * 0.30, c.y - w * 0.13),
                pos2(rect.left() + w * 0.50, rect.top() + w * 0.20),
                pos2(rect.left() + w * 0.50, rect.bottom() - w * 0.20),
                pos2(rect.left() + w * 0.30, c.y + w * 0.13),
                pos2(rect.left() + w * 0.14, c.y + w * 0.13),
            ];
            painter.add(Shape::closed_line(pts, stroke));
            if icon == UiIcon::SpeakerOn {
                for r_frac in [0.16_f32, 0.28_f32] {
                    let r = w * r_frac;
                    let origin = pos2(rect.left() + w * 0.54, c.y);
                    let mut wave = Vec::with_capacity(7);
                    for step in 0..=6 {
                        let ang = -0.65 + 1.3 * (step as f32 / 6.0);
                        wave.push(pos2(origin.x + r * ang.cos(), origin.y + r * ang.sin()));
                    }
                    painter.add(Shape::line(wave, stroke));
                }
            } else {
                let x0 = rect.left() + w * 0.64;
                let x1 = rect.right() - w * 0.12;
                painter.line_segment([pos2(x0, c.y - w * 0.14), pos2(x1, c.y + w * 0.14)], stroke);
                painter.line_segment([pos2(x0, c.y + w * 0.14), pos2(x1, c.y - w * 0.14)], stroke);
            }
        }
        UiIcon::Search => {
            let r = w * 0.27;
            let lens = pos2(rect.left() + w * 0.43, rect.top() + w * 0.43);
            painter.circle_stroke(lens, r, stroke);
            painter.line_segment(
                [
                    pos2(lens.x + r * 0.72, lens.y + r * 0.72),
                    pos2(rect.right() - w * 0.14, rect.bottom() - w * 0.14),
                ],
                Stroke::new(sw * 1.15, color),
            );
        }
        UiIcon::CheckCircle => {
            painter.circle_filled(c, w * 0.44, color);
            let pts = vec![
                pos2(rect.left() + w * 0.28, rect.top() + w * 0.52),
                pos2(rect.left() + w * 0.44, rect.top() + w * 0.67),
                pos2(rect.left() + w * 0.73, rect.top() + w * 0.35),
            ];
            painter.add(Shape::line(pts, Stroke::new(sw * 1.3, Color32::WHITE)));
        }
        UiIcon::AlertCircle => {
            painter.circle_filled(c, w * 0.44, color);
            painter.line_segment(
                [pos2(c.x, rect.top() + w * 0.26), pos2(c.x, rect.top() + w * 0.56)],
                Stroke::new(sw * 1.3, Color32::WHITE),
            );
            painter.circle_filled(pos2(c.x, rect.top() + w * 0.71), sw * 0.7, Color32::WHITE);
        }
        UiIcon::InfoCircle => {
            painter.circle_filled(c, w * 0.44, color);
            painter.circle_filled(pos2(c.x, rect.top() + w * 0.31), sw * 0.7, Color32::WHITE);
            painter.line_segment(
                [pos2(c.x, rect.top() + w * 0.44), pos2(c.x, rect.top() + w * 0.72)],
                Stroke::new(sw * 1.25, Color32::WHITE),
            );
        }
        UiIcon::Copy => {
            let back = Rect::from_min_max(
                pos2(rect.left() + w * 0.16, rect.top() + w * 0.14),
                pos2(rect.left() + w * 0.66, rect.top() + w * 0.68),
            );
            let front = Rect::from_min_max(
                pos2(rect.left() + w * 0.34, rect.top() + w * 0.32),
                pos2(rect.right() - w * 0.16, rect.bottom() - w * 0.14),
            );
            painter.rect_stroke(back, CornerRadius::same(2), stroke, StrokeKind::Inside);
            painter.rect_stroke(front, CornerRadius::same(2), stroke, StrokeKind::Inside);
        }
        UiIcon::Refresh => {
            let r = w * 0.34;
            let mut pts = Vec::with_capacity(14);
            for step in 0..=12 {
                let ang = -0.3 + 4.8 * (step as f32 / 12.0);
                pts.push(pos2(c.x + r * ang.cos(), c.y + r * ang.sin()));
            }
            painter.add(Shape::line(pts, stroke));
            let tip = pos2(c.x + r * (-0.3_f32).cos(), c.y + r * (-0.3_f32).sin());
            painter.line_segment([tip, pos2(tip.x - w * 0.16, tip.y - w * 0.04)], stroke);
            painter.line_segment([tip, pos2(tip.x + w * 0.02, tip.y - w * 0.18)], stroke);
        }
        UiIcon::Keyboard => {
            let kb = Rect::from_min_max(
                pos2(rect.left() + w * 0.10, rect.top() + w * 0.26),
                pos2(rect.right() - w * 0.10, rect.bottom() - w * 0.24),
            );
            painter.rect_stroke(kb, CornerRadius::same(3), stroke, StrokeKind::Inside);
            for kx in [0.26_f32, 0.42, 0.58, 0.74] {
                painter.circle_filled(pos2(rect.left() + w * kx, rect.top() + w * 0.44), sw * 0.55, color);
            }
            painter.line_segment(
                [
                    pos2(rect.left() + w * 0.30, rect.bottom() - w * 0.36),
                    pos2(rect.right() - w * 0.30, rect.bottom() - w * 0.36),
                ],
                stroke,
            );
        }
        UiIcon::Palette => {
            painter.circle_stroke(c, w * 0.40, stroke);
            for (dx, dy) in [(-0.14, -0.10), (0.04, -0.16), (0.16, -0.02), (-0.10, 0.12)] {
                painter.circle_filled(pos2(c.x + w * dx, c.y + w * dy), sw * 0.7, color);
            }
        }
        UiIcon::Globe => {
            let r = w * 0.40;
            painter.circle_stroke(c, r, stroke);
            painter.line_segment([pos2(c.x - r, c.y), pos2(c.x + r, c.y)], stroke);
            painter.line_segment([pos2(c.x, c.y - r), pos2(c.x, c.y + r)], stroke);
        }
        UiIcon::Video => {
            let body = Rect::from_min_max(
                pos2(rect.left() + w * 0.10, rect.top() + w * 0.26),
                pos2(rect.left() + w * 0.66, rect.bottom() - w * 0.26),
            );
            painter.rect_stroke(body, CornerRadius::same(2), stroke, StrokeKind::Inside);
            let tri = vec![
                pos2(rect.left() + w * 0.68, c.y),
                pos2(rect.right() - w * 0.10, rect.top() + w * 0.30),
                pos2(rect.right() - w * 0.10, rect.bottom() - w * 0.30),
            ];
            painter.add(Shape::closed_line(tri, stroke));
        }
        UiIcon::Clipboard => {
            let board = Rect::from_min_max(
                pos2(rect.left() + w * 0.20, rect.top() + w * 0.20),
                pos2(rect.right() - w * 0.20, rect.bottom() - w * 0.12),
            );
            painter.rect_stroke(board, CornerRadius::same(2), stroke, StrokeKind::Inside);
            let clip = Rect::from_min_max(
                pos2(rect.left() + w * 0.36, rect.top() + w * 0.12),
                pos2(rect.right() - w * 0.36, rect.top() + w * 0.28),
            );
            painter.rect_stroke(clip, CornerRadius::same(1), stroke, StrokeKind::Inside);
        }
        UiIcon::DropFile => {
            painter.line_segment([pos2(c.x, rect.top() + w * 0.18), pos2(c.x, rect.top() + w * 0.64)], stroke);
            painter.add(Shape::line(
                vec![
                    pos2(c.x - w * 0.18, rect.top() + w * 0.48),
                    pos2(c.x, rect.top() + w * 0.66),
                    pos2(c.x + w * 0.18, rect.top() + w * 0.48),
                ],
                stroke,
            ));
            painter.line_segment(
                [
                    pos2(rect.left() + w * 0.18, rect.bottom() - w * 0.18),
                    pos2(rect.right() - w * 0.18, rect.bottom() - w * 0.18),
                ],
                stroke,
            );
        }
        UiIcon::Folder => {
            let pts = vec![
                pos2(rect.left() + w * 0.12, rect.top() + w * 0.24),
                pos2(rect.left() + w * 0.42, rect.top() + w * 0.24),
                pos2(rect.left() + w * 0.50, rect.top() + w * 0.34),
                pos2(rect.right() - w * 0.12, rect.top() + w * 0.34),
                pos2(rect.right() - w * 0.12, rect.bottom() - w * 0.20),
                pos2(rect.left() + w * 0.12, rect.bottom() - w * 0.20),
            ];
            painter.add(Shape::closed_line(pts, stroke));
        }
        UiIcon::Activity => {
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
        UiIcon::GridApps => {
            let gap = w * 0.12;
            let cell = w * 0.30;
            let ox = c.x - cell - gap * 0.5;
            let oy = c.y - cell - gap * 0.5;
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
        UiIcon::ChevronRight => {
            painter.add(Shape::line(
                vec![
                    pos2(c.x - w * 0.14, c.y - w * 0.26),
                    pos2(c.x + w * 0.16, c.y),
                    pos2(c.x - w * 0.14, c.y + w * 0.26),
                ],
                stroke,
            ));
        }
        UiIcon::ChevronDown => {
            painter.add(Shape::line(
                vec![
                    pos2(c.x - w * 0.26, c.y - w * 0.12),
                    pos2(c.x, c.y + w * 0.16),
                    pos2(c.x + w * 0.26, c.y - w * 0.12),
                ],
                stroke,
            ));
        }
        UiIcon::ChevronUp => {
            painter.add(Shape::line(
                vec![
                    pos2(c.x - w * 0.26, c.y + w * 0.14),
                    pos2(c.x, c.y - w * 0.14),
                    pos2(c.x + w * 0.26, c.y + w * 0.14),
                ],
                stroke,
            ));
        }
        UiIcon::Close => {
            let arm = w * 0.24;
            painter.line_segment([pos2(c.x - arm, c.y - arm), pos2(c.x + arm, c.y + arm)], stroke);
            painter.line_segment([pos2(c.x - arm, c.y + arm), pos2(c.x + arm, c.y - arm)], stroke);
        }
        UiIcon::Accessibility => {
            painter.circle_filled(pos2(c.x, rect.top() + w * 0.25), w * 0.09, color);
            painter.line_segment(
                [pos2(rect.left() + w * 0.22, rect.top() + w * 0.44), pos2(rect.right() - w * 0.22, rect.top() + w * 0.44)],
                stroke,
            );
            painter.line_segment([pos2(c.x, rect.top() + w * 0.44), pos2(c.x, rect.top() + w * 0.64)], stroke);
            painter.line_segment([pos2(c.x, rect.top() + w * 0.64), pos2(rect.left() + w * 0.32, rect.bottom() - w * 0.16)], stroke);
            painter.line_segment([pos2(c.x, rect.top() + w * 0.64), pos2(rect.right() - w * 0.32, rect.bottom() - w * 0.16)], stroke);
        }
        UiIcon::ScreenRecord => {
            let box_r = Rect::from_min_max(
                pos2(rect.left() + w * 0.16, rect.top() + w * 0.22),
                pos2(rect.right() - w * 0.16, rect.bottom() - w * 0.22),
            );
            painter.rect_stroke(box_r, CornerRadius::same(2), stroke, StrokeKind::Inside);
            painter.circle_filled(c, w * 0.13, color);
        }
        UiIcon::VirtualDisplay => {
            let screen = Rect::from_min_max(
                pos2(rect.left() + w * 0.14, rect.top() + w * 0.20),
                pos2(rect.right() - w * 0.14, rect.top() + w * 0.70),
            );
            painter.rect_stroke(screen, CornerRadius::same(2), stroke, StrokeKind::Inside);
            painter.line_segment([pos2(c.x, rect.top() + w * 0.70), pos2(c.x, rect.bottom() - w * 0.16)], stroke);
            painter.line_segment([pos2(c.x - w * 0.18, rect.bottom() - w * 0.16), pos2(c.x + w * 0.18, rect.bottom() - w * 0.16)], stroke);
        }
        UiIcon::MenuBar => {
            let frame = Rect::from_min_max(
                pos2(rect.left() + w * 0.14, rect.top() + w * 0.20),
                pos2(rect.right() - w * 0.14, rect.bottom() - w * 0.20),
            );
            painter.rect_stroke(frame, CornerRadius::same(2), stroke, StrokeKind::Inside);
            painter.line_segment(
                [
                    pos2(rect.left() + w * 0.14, rect.top() + w * 0.38),
                    pos2(rect.right() - w * 0.14, rect.top() + w * 0.38),
                ],
                stroke,
            );
        }
    }
}

/// Paints a macOS-style colorful rounded icon tile for well-known Mac apps.
pub fn paint_app_icon_tile(painter: &egui::Painter, rect: Rect, bundle_id: &str, title: &str) {
    let lower = bundle_id.to_ascii_lowercase();
    let s = rect.width().min(rect.height());
    let corner = CornerRadius::same((s * 0.24).clamp(6.0, 12.0) as u8);
    let c = rect.center();

    if lower == "__all_apps__" {
        painter.rect_filled(rect, corner, Color32::from_rgba_unmultiplied(128, 128, 138, 52));
        paint_ui_icon(
            painter,
            rect.shrink(s * 0.24),
            UiIcon::GridApps,
            Color32::from_rgb(176, 176, 184),
        );
        return;
    }

    if lower.contains("xcode") {
        painter.rect_filled(rect, corner, Color32::from_rgb(24, 125, 246));
        let sw = (s * 0.09).max(1.8);
        painter.line_segment(
            [pos2(rect.left() + s * 0.28, rect.bottom() - s * 0.24), pos2(rect.right() - s * 0.28, rect.top() + s * 0.32)],
            Stroke::new(sw, Color32::WHITE),
        );
        painter.line_segment(
            [pos2(rect.left() + s * 0.42, rect.top() + s * 0.26), pos2(rect.right() - s * 0.22, rect.top() + s * 0.42)],
            Stroke::new(sw * 1.3, Color32::from_rgb(220, 238, 255)),
        );
    } else if lower.contains("safari") {
        painter.rect_filled(rect, corner, Color32::WHITE);
        painter.circle_filled(c, s * 0.38, Color32::from_rgb(20, 140, 248));
        painter.line_segment(
            [pos2(c.x - s * 0.18, c.y + s * 0.18), pos2(c.x + s * 0.18, c.y - s * 0.18)],
            Stroke::new((s * 0.10).max(2.0), Color32::from_rgb(255, 72, 66)),
        );
        painter.circle_filled(c, s * 0.06, Color32::WHITE);
    } else if lower.contains("notes") {
        painter.rect_filled(rect, corner, Color32::from_rgb(248, 248, 244));
        let header = Rect::from_min_max(rect.left_top(), pos2(rect.right(), rect.top() + s * 0.30));
        painter.rect_filled(header, CornerRadius { nw: corner.nw, ne: corner.ne, sw: 0, se: 0 }, Color32::from_rgb(245, 198, 32));
        for y_frac in [0.50_f32, 0.68, 0.84] {
            let y = rect.top() + s * y_frac;
            painter.line_segment(
                [pos2(rect.left() + s * 0.16, y), pos2(rect.right() - s * 0.16, y)],
                Stroke::new(1.0_f32, Color32::from_rgb(214, 214, 210)),
            );
        }
    } else if lower.contains("terminal") || lower.contains("iterm") {
        painter.rect_filled(rect, corner, Color32::from_rgb(36, 38, 42));
        painter.rect_stroke(rect, corner, Stroke::new(1.0_f32, Color32::from_rgb(80, 82, 90)), StrokeKind::Inside);
        painter.text(
            pos2(rect.left() + s * 0.24, c.y),
            Align2::LEFT_CENTER,
            ">_",
            FontId::monospace(s * 0.38),
            Color32::from_rgb(230, 232, 236),
        );
    } else if lower.contains("ical") || lower.contains("calendar") {
        painter.rect_filled(rect, corner, Color32::WHITE);
        let top = Rect::from_min_max(rect.left_top(), pos2(rect.right(), rect.top() + s * 0.30));
        painter.rect_filled(top, CornerRadius { nw: corner.nw, ne: corner.ne, sw: 0, se: 0 }, Color32::from_rgb(235, 64, 52));
        painter.text(
            pos2(c.x, rect.top() + s * 0.65),
            Align2::CENTER_CENTER,
            "7",
            FontId::proportional(s * 0.44),
            Color32::from_rgb(36, 36, 40),
        );
    } else if lower.contains("freeform") {
        painter.rect_filled(rect, corner, Color32::from_rgb(16, 152, 178));
        let pts = vec![
            pos2(rect.left() + s * 0.20, c.y + s * 0.08),
            pos2(rect.left() + s * 0.38, c.y - s * 0.16),
            pos2(rect.left() + s * 0.58, c.y + s * 0.14),
            pos2(rect.right() - s * 0.18, c.y - s * 0.12),
        ];
        painter.add(Shape::line(pts, Stroke::new((s * 0.10).max(2.0), Color32::WHITE)));
    } else if lower.contains("preview") {
        painter.rect_filled(rect, corner, Color32::from_rgb(240, 244, 250));
        painter.circle_filled(pos2(c.x - s * 0.06, c.y - s * 0.04), s * 0.24, Color32::from_rgb(64, 156, 255));
        painter.circle_filled(pos2(c.x + s * 0.10, c.y + s * 0.08), s * 0.18, Color32::from_rgb(240, 92, 168));
    } else if lower.contains("mail") {
        painter.rect_filled(rect, corner, Color32::from_rgb(28, 134, 248));
        let env = rect.shrink(s * 0.20);
        painter.rect_filled(env, CornerRadius::same(2), Color32::WHITE);
        painter.add(Shape::line(
            vec![env.left_top(), pos2(c.x, c.y + s * 0.06), env.right_top()],
            Stroke::new(1.3_f32, Color32::from_rgb(28, 134, 248)),
        ));
    } else if lower.contains("finder") {
        painter.rect_filled(rect, corner, Color32::from_rgb(36, 136, 252));
        let right = Rect::from_min_max(pos2(c.x, rect.top()), rect.right_bottom());
        painter.rect_filled(right, CornerRadius { nw: 0, ne: corner.ne, sw: 0, se: corner.se }, Color32::from_rgb(228, 242, 255));
        painter.circle_filled(pos2(c.x - s * 0.16, c.y - s * 0.08), s * 0.05, Color32::WHITE);
        painter.circle_filled(pos2(c.x + s * 0.16, c.y - s * 0.08), s * 0.05, Color32::from_rgb(36, 136, 252));
    } else {
        let bg = app_monogram_color(bundle_id);
        painter.rect_filled(rect, corner, bg);
        let ch = friendly_app_name(bundle_id, title)
            .chars()
            .next()
            .unwrap_or('A')
            .to_ascii_uppercase();
        painter.text(
            c,
            Align2::CENTER_CENTER,
            ch.to_string(),
            FontId::proportional(s * 0.46),
            Color32::WHITE,
        );
    }

    painter.rect_stroke(
        rect,
        corner,
        Stroke::new(0.5_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 36)),
        StrokeKind::Inside,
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
        Color32::from_rgb(235, 165, 18)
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
    if lower.contains("notes") {
        return "Notes".into();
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
    if lower.contains("mail") {
        return "Mail".into();
    }
    if lower.contains("ical") || lower.contains("calendar") {
        return "Calendar".into();
    }
    if lower.contains("freeform") {
        return "Freeform".into();
    }
    if lower.contains("preview") {
        return "Preview".into();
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

pub fn localized_app_name(bundle_id: &str, title: &str, is_zh: bool) -> String {
    if !is_zh {
        return friendly_app_name(bundle_id, title);
    }
    let lower = bundle_id.to_ascii_lowercase();
    if lower.contains("finder") {
        return "访达".into();
    }
    if lower.contains("notes") {
        return "备忘录".into();
    }
    if lower.contains("terminal") {
        return "终端".into();
    }
    if lower.contains("safari") {
        return "Safari 浏览器".into();
    }
    if lower.contains("mail") {
        return "邮件".into();
    }
    if lower.contains("ical") || lower.contains("calendar") {
        return "日历".into();
    }
    if lower.contains("freeform") {
        return "无边记".into();
    }
    if lower.contains("preview") {
        return "预览".into();
    }
    if lower.contains("xinwechat") || lower.contains("wechat") {
        return "微信".into();
    }
    if lower.contains("systempreferences") {
        return "系统设置".into();
    }
    friendly_app_name(bundle_id, title)
}

/// Renders either the cached real remote app icon texture or the colorful native vector tile.
pub fn render_app_icon(
    ui: &mut Ui,
    bundle_id: &str,
    title: &str,
    size: f32,
    remote_app_icons: &std::collections::HashMap<String, (u32, u32, Vec<u8>)>,
    icon_textures: &mut std::collections::HashMap<String, egui::TextureHandle>,
) {
    if !icon_textures.contains_key(bundle_id)
        && let Some((w, h, rgba)) = remote_app_icons.get(bundle_id)
    {
        let need = (*w as usize).saturating_mul(*h as usize).saturating_mul(4);
        if *w > 0 && *h > 0 && rgba.len() >= need {
            let img = egui::ColorImage::from_rgba_unmultiplied([*w as usize, *h as usize], &rgba[..need]);
            let tex = ui.ctx().load_texture(
                format!("app_icon_{bundle_id}"),
                img,
                egui::TextureOptions::LINEAR,
            );
            icon_textures.insert(bundle_id.to_owned(), tex);
        }
    }

    if let Some(tex) = icon_textures.get(bundle_id) {
        let radius = (size * 0.24).clamp(6.0, 12.0) as u8;
        ui.add(
            egui::Image::new(tex)
                .fit_to_exact_size(vec2(size, size))
                .corner_radius(CornerRadius::same(radius)),
        );
    } else {
        let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
        paint_app_icon_tile(ui.painter(), rect, bundle_id, title);
    }
}

// ---------------------------------------------------------------------------
// macOS HIG Components
// ---------------------------------------------------------------------------

/// Trailing accessory shown on a sidebar row.
#[derive(Debug, Clone, Copy)]
pub enum SidebarTrailing<'a> {
    None,
    GreenDot,
    MutedText(&'a str),
    AccentText(&'a str),
}

/// macOS 28pt source-list sidebar row (radius 6, accent icon, gray selection pill).
pub fn mac_sidebar_row(
    ui: &mut Ui,
    tok: &MacTokens,
    icon: UiIcon,
    label: &str,
    trailing: SidebarTrailing<'_>,
    selected: bool,
    collapsed: bool,
) -> Response {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 28.0), Sense::click());

    let fill = if selected {
        tok.sidebar_selected
    } else if resp.hovered() {
        tok.sidebar_hover
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
    }

    let icon_rect = if collapsed {
        Rect::from_center_size(rect.center(), vec2(16.0, 16.0))
    } else {
        Rect::from_center_size(pos2(rect.left() + 16.0, rect.center().y), vec2(15.0, 15.0))
    };
    paint_ui_icon(ui.painter(), icon_rect, icon, tok.accent);

    if collapsed {
        if let SidebarTrailing::GreenDot = trailing {
            ui.painter().circle_filled(
                pos2(rect.right() - 8.0, rect.top() + 8.0),
                3.5,
                tok.status_green,
            );
        }
        return resp.on_hover_text(label);
    }

    let mut trailing_reserve = 8.0_f32;
    match trailing {
        SidebarTrailing::None => {}
        SidebarTrailing::GreenDot => {
            trailing_reserve = 20.0;
            ui.painter().circle_filled(
                pos2(rect.right() - 10.0, rect.center().y),
                3.5,
                tok.status_green,
            );
        }
        SidebarTrailing::MutedText(txt) => {
            let galley = ui.painter().layout_no_wrap(
                txt.to_owned(),
                FontId::proportional(11.5),
                tok.label_tertiary,
            );
            trailing_reserve = galley.size().x + 14.0;
            ui.painter().galley(
                pos2(rect.right() - 8.0 - galley.size().x, rect.center().y - galley.size().y * 0.5),
                galley,
                tok.label_tertiary,
            );
        }
        SidebarTrailing::AccentText(txt) => {
            let galley = ui.painter().layout_no_wrap(
                txt.to_owned(),
                FontId::proportional(11.5),
                tok.accent,
            );
            trailing_reserve = galley.size().x + 14.0;
            ui.painter().galley(
                pos2(rect.right() - 8.0 - galley.size().x, rect.center().y - galley.size().y * 0.5),
                galley,
                tok.accent,
            );
        }
    }

    let label_left = rect.left() + 31.0;
    let max_label_w = (rect.right() - trailing_reserve - label_left).max(16.0);
    if paint_elided_row_label(
        ui,
        label_left,
        rect.center().y,
        max_label_w,
        label,
        FontId::proportional(13.0),
        tok.label_primary,
    ) {
        return resp.on_hover_text(label);
    }

    resp
}

/// macOS 32×19 animated pill switch (`NSSwitch`, 160ms ease-out knob).
pub fn mac_switch(ui: &mut Ui, tok: &MacTokens, on: &mut bool, enabled: bool) -> Response {
    let desired = vec2(32.0, 19.0);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, mut resp) = ui.allocate_exact_size(desired, sense);
    if enabled && resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_with_time(resp.id, *on, 0.16);
    let radius = rect.height() * 0.5;
    let track_col = if !enabled {
        tok.switch_off_track.linear_multiply(0.55)
    } else {
        lerp_color(tok.switch_off_track, tok.accent, t)
    };
    ui.painter().rect_filled(rect, CornerRadius::same(radius as u8), track_col);

    let knob_r = 7.5;
    let x_off = rect.left() + radius;
    let x_on = rect.right() - radius;
    let knob_x = egui::lerp(x_off..=x_on, t);
    let knob_col = if enabled {
        Color32::WHITE
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 160)
    };
    ui.painter()
        .circle_filled(pos2(knob_x, rect.center().y), knob_r, knob_col);

    resp
}

/// macOS Inset Grouped Card (radius 10, 0.5pt border).
pub fn mac_inset_group(ui: &mut Ui, tok: &MacTokens, add_contents: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(tok.group_fill)
        .stroke(Stroke::new(0.5_f32, tok.group_stroke))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(0, 0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            add_contents(ui);
        });
}

/// macOS 0.5pt hairline separator with optional left inset (52pt when rows lead with an icon).
pub fn mac_hairline(ui: &mut Ui, tok: &MacTokens, inset_left: f32) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, 1.0), Sense::hover());
    ui.painter().line_segment(
        [
            pos2(rect.left() + inset_left, rect.center().y),
            pos2(rect.right(), rect.center().y),
        ],
        Stroke::new(0.5_f32, tok.separator),
    );
}

/// macOS bordered push button (e.g. `断开`, `拷贝诊断信息`, `显示日志…`).
pub fn mac_bordered_button(ui: &mut Ui, tok: &MacTokens, text: &str) -> Response {
    ui.add(
        egui::Button::new(RichText::new(text).size(12.5).color(tok.label_primary))
            .fill(tok.control_fill)
            .stroke(Stroke::new(0.5_f32, tok.control_stroke))
            .corner_radius(CornerRadius::same(6))
            .min_size(vec2(0.0, 26.0)),
    )
}

/// macOS accent primary button.
pub fn mac_primary_button(ui: &mut Ui, tok: &MacTokens, text: &str, enabled: bool) -> Response {
    ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(text).size(12.5).strong().color(tok.accent_fg))
            .fill(tok.accent)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(6))
            .min_size(vec2(0.0, 26.0)),
    )
}

/// macOS toolbar / card icon button (30×28).
pub fn mac_icon_button(
    ui: &mut Ui,
    tok: &MacTokens,
    icon: UiIcon,
    accent_tinted: bool,
    bordered: bool,
    tooltip: &str,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(30.0, 26.0), Sense::click());
    let bg = if bordered {
        if resp.hovered() {
            tok.control_hover
        } else {
            tok.control_fill
        }
    } else if resp.hovered() {
        tok.sidebar_hover
    } else {
        Color32::TRANSPARENT
    };
    if bg != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, CornerRadius::same(6), bg);
    }
    if bordered {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(6),
            Stroke::new(0.5_f32, tok.control_stroke),
            StrokeKind::Inside,
        );
    }
    let col = if accent_tinted {
        tok.accent
    } else {
        tok.label_secondary
    };
    paint_ui_icon(ui.painter(), Rect::from_center_size(rect.center(), vec2(15.0, 15.0)), icon, col);
    resp.on_hover_text(tooltip)
}

/// macOS segmented control (e.g. `自动 | 浅色 | 深色`).
pub fn mac_segmented<T: Copy + PartialEq>(
    ui: &mut Ui,
    tok: &MacTokens,
    options: &[(T, &str)],
    current: &mut T,
) {
    egui::Frame::new()
        .fill(tok.segmented_bg)
        .corner_radius(CornerRadius::same(7))
        .inner_margin(Margin::same(2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for &(val, lbl) in options {
                    let selected = *current == val;
                    let galley = ui.painter().layout_no_wrap(
                        lbl.to_owned(),
                        FontId::proportional(12.0),
                        tok.label_primary,
                    );
                    let w = (galley.size().x + 18.0).max(46.0);
                    let (rect, resp) = ui.allocate_exact_size(vec2(w, 22.0), Sense::click());
                    if selected {
                        ui.painter()
                            .rect_filled(rect, CornerRadius::same(5), tok.segmented_active);
                    } else if resp.hovered() {
                        ui.painter()
                            .rect_filled(rect, CornerRadius::same(5), tok.sidebar_hover);
                    }
                    ui.painter().text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        lbl,
                        FontId::proportional(12.0),
                        if selected {
                            tok.label_primary
                        } else {
                            tok.label_secondary
                        },
                    );
                    if resp.clicked() {
                        *current = val;
                    }
                }
            });
        });
}

/// macOS popup button with trailing blue chevron capsule.
pub fn mac_popup_button<T: Copy + PartialEq>(
    ui: &mut Ui,
    tok: &MacTokens,
    id: Id,
    options: &[(T, &str)],
    current: &mut T,
) {
    let active_label = options
        .iter()
        .find(|(v, _)| v == current)
        .map(|(_, l)| *l)
        .unwrap_or("");
    let galley = ui.painter().layout_no_wrap(
        active_label.to_owned(),
        FontId::proportional(12.5),
        tok.label_primary,
    );
    let w = (galley.size().x + 36.0).max(76.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 24.0), Sense::click());

    let fill = if resp.hovered() {
        tok.control_hover
    } else {
        tok.control_fill
    };
    ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(0.5_f32, tok.control_stroke),
        StrokeKind::Inside,
    );
    ui.painter().text(
        pos2(rect.left() + 10.0, rect.center().y),
        Align2::LEFT_CENTER,
        active_label,
        FontId::proportional(12.5),
        tok.label_primary,
    );

    // Trailing blue chevron capsule
    let cap = Rect::from_min_max(
        pos2(rect.right() - 18.0, rect.top() + 3.0),
        pos2(rect.right() - 3.0, rect.bottom() - 3.0),
    );
    ui.painter().rect_filled(cap, CornerRadius::same(4), tok.accent);
    let cc = cap.center();
    let chev_stroke = Stroke::new(1.2_f32, Color32::WHITE);
    ui.painter().add(Shape::line(
        vec![
            pos2(cc.x - 2.6, cc.y - 1.5),
            pos2(cc.x, cc.y - 4.0),
            pos2(cc.x + 2.6, cc.y - 1.5),
        ],
        chev_stroke,
    ));
    ui.painter().add(Shape::line(
        vec![
            pos2(cc.x - 2.6, cc.y + 1.5),
            pos2(cc.x, cc.y + 4.0),
            pos2(cc.x + 2.6, cc.y + 1.5),
        ],
        chev_stroke,
    ));

    let popup_id = id.with("popup");
    if resp.clicked() {
        ui.memory_mut(|m| m.toggle_popup(popup_id));
    }
    egui::popup_below_widget(
        ui,
        popup_id,
        &resp,
        PopupCloseBehavior::CloseOnClick,
        |ui| {
            ui.set_min_width(w.max(110.0));
            for &(val, lbl) in options {
                let sel = *current == val;
                if ui.selectable_label(sel, lbl).clicked() {
                    *current = val;
                }
            }
        },
    );
}

/// macOS disclosure header row (e.g. `⌄ 诊断` with right-aligned status caption).
pub fn mac_disclosure_header(
    ui: &mut Ui,
    tok: &MacTokens,
    label: &str,
    right_caption: &str,
    open: &mut bool,
) {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 26.0), Sense::click());
    let chev_rect = Rect::from_center_size(pos2(rect.left() + 8.0, rect.center().y), vec2(12.0, 12.0));
    paint_ui_icon(
        ui.painter(),
        chev_rect,
        if *open { UiIcon::ChevronDown } else { UiIcon::ChevronRight },
        tok.label_secondary,
    );
    ui.painter().text(
        pos2(rect.left() + 20.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.0),
        tok.label_primary,
    );
    if !right_caption.is_empty() {
        ui.painter().text(
            pos2(rect.right(), rect.center().y),
            Align2::RIGHT_CENTER,
            right_caption,
            FontId::proportional(11.5),
            tok.label_secondary,
        );
    }
    if resp.clicked() {
        *open = !*open;
    }
}

// ---------------------------------------------------------------------------
// Windows 11 Fluent 2 / WinUI 3 Components
// ---------------------------------------------------------------------------

/// Fluent 2 `NavigationView` item (36px height, radius 4, **3×18px vertical accent pill**).
pub fn fluent_nav_item(
    ui: &mut Ui,
    tok: &FluentTokens,
    icon: UiIcon,
    label: &str,
    trailing: SidebarTrailing<'_>,
    selected: bool,
    collapsed: bool,
) -> Response {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 36.0), Sense::click());

    let fill = if selected {
        tok.nav_selected
    } else if resp.hovered() {
        tok.nav_hover
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, CornerRadius::same(4), fill);
    }

    if selected {
        let pill = Rect::from_min_size(
            pos2(rect.left() + 1.0, rect.center().y - 9.0),
            vec2(3.0, 18.0),
        );
        ui.painter()
            .rect_filled(pill, CornerRadius::same(2), tok.accent);
    }

    let icon_col = if selected {
        tok.text_primary
    } else {
        tok.text_secondary
    };
    let icon_rect = if collapsed {
        Rect::from_center_size(rect.center(), vec2(16.0, 16.0))
    } else {
        Rect::from_center_size(pos2(rect.left() + 20.0, rect.center().y), vec2(16.0, 16.0))
    };
    paint_ui_icon(ui.painter(), icon_rect, icon, icon_col);

    if collapsed {
        if let SidebarTrailing::GreenDot = trailing {
            ui.painter().circle_filled(
                pos2(rect.right() - 7.0, rect.top() + 8.0),
                3.5,
                tok.status_green,
            );
        }
        return resp.on_hover_text(label);
    }

    let mut trailing_reserve = 10.0_f32;
    match trailing {
        SidebarTrailing::None => {}
        SidebarTrailing::GreenDot => {
            trailing_reserve = 22.0;
            ui.painter().circle_filled(
                pos2(rect.right() - 12.0, rect.center().y),
                3.5,
                tok.status_green,
            );
        }
        SidebarTrailing::MutedText(txt) => {
            let galley = ui.painter().layout_no_wrap(
                txt.to_owned(),
                FontId::proportional(12.0),
                tok.text_tertiary,
            );
            trailing_reserve = galley.size().x + 16.0;
            ui.painter().galley(
                pos2(rect.right() - 10.0 - galley.size().x, rect.center().y - galley.size().y * 0.5),
                galley,
                tok.text_tertiary,
            );
        }
        SidebarTrailing::AccentText(txt) => {
            let galley = ui.painter().layout_no_wrap(
                txt.to_owned(),
                FontId::proportional(12.0),
                tok.accent,
            );
            trailing_reserve = galley.size().x + 16.0;
            ui.painter().galley(
                pos2(rect.right() - 10.0 - galley.size().x, rect.center().y - galley.size().y * 0.5),
                galley,
                tok.accent,
            );
        }
    }

    let label_left = rect.left() + 38.0;
    let max_label_w = (rect.right() - trailing_reserve - label_left).max(16.0);
    if paint_elided_row_label(
        ui,
        label_left,
        rect.center().y,
        max_label_w,
        label,
        FontId::proportional(13.5),
        tok.text_primary,
    ) {
        return resp.on_hover_text(label);
    }

    resp
}

/// Fluent 2 `ToggleSwitch` (40×20) with leading `开`/`关` content label.
pub fn fluent_toggle_switch(
    ui: &mut Ui,
    tok: &FluentTokens,
    on: &mut bool,
    on_label: &str,
    off_label: &str,
    enabled: bool,
) -> Response {
    let mut changed = false;
    let resp = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let state_txt = if *on { on_label } else { off_label };
            ui.label(
                RichText::new(state_txt)
                    .size(13.0)
                    .color(tok.text_secondary),
            );
            let desired = vec2(40.0, 20.0);
            let sense = if enabled { Sense::click() } else { Sense::hover() };
            let (rect, sw_resp) = ui.allocate_exact_size(desired, sense);
            if enabled && sw_resp.clicked() {
                *on = !*on;
                changed = true;
            }
            let t = ui.ctx().animate_bool_with_time(sw_resp.id, *on, 0.16);
            let radius = rect.height() * 0.5;
            if *on {
                ui.painter().rect_filled(rect, CornerRadius::same(radius as u8), tok.accent);
            } else {
                ui.painter().rect_filled(rect, CornerRadius::same(radius as u8), Color32::TRANSPARENT);
                ui.painter().rect_stroke(
                    rect,
                    CornerRadius::same(radius as u8),
                    Stroke::new(1.0_f32, tok.text_secondary),
                    StrokeKind::Inside,
                );
            }
            let knob_r = if sw_resp.hovered() { 6.5 } else { 6.0 };
            let x_off = rect.left() + radius;
            let x_on = rect.right() - radius;
            let knob_x = egui::lerp(x_off..=x_on, t);
            let knob_col = if *on {
                tok.accent_fg
            } else {
                tok.text_secondary
            };
            ui.painter()
                .circle_filled(pos2(knob_x, rect.center().y), knob_r, knob_col);
            sw_resp
        })
        .inner;
    let mut out = resp;
    if changed {
        out.mark_changed();
    }
    out
}

/// Fluent 2 accent primary button (`#005FB8` white text in Light, `#60CDFF` black text in Dark).
pub fn fluent_accent_button(
    ui: &mut Ui,
    tok: &FluentTokens,
    icon: Option<UiIcon>,
    text: &str,
    enabled: bool,
) -> Response {
    let galley = ui.painter().layout_no_wrap(
        text.to_owned(),
        FontId::proportional(13.0),
        tok.accent_fg,
    );
    let icon_pad = if icon.is_some() { 20.0 } else { 0.0 };
    let w = galley.size().x + icon_pad + 26.0;
    let (rect, resp) = ui.allocate_exact_size(
        vec2(w, 32.0),
        if enabled { Sense::click() } else { Sense::hover() },
    );

    let bg = if !enabled {
        tok.control_bg
    } else if resp.hovered() {
        tok.accent_hover
    } else {
        tok.accent
    };
    let fg = if enabled {
        tok.accent_fg
    } else {
        tok.text_tertiary
    };
    ui.painter().rect_filled(rect, CornerRadius::same(4), bg);
    if !enabled {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(4),
            Stroke::new(1.0_f32, tok.control_stroke),
            StrokeKind::Inside,
        );
    }

    let content_w = galley.size().x + icon_pad;
    let start_x = rect.center().x - content_w * 0.5;
    if let Some(ic) = icon {
        let ir = Rect::from_center_size(pos2(start_x + 7.0, rect.center().y), vec2(14.0, 14.0));
        paint_ui_icon(ui.painter(), ir, ic, fg);
    }
    ui.painter().text(
        pos2(start_x + icon_pad, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(13.0),
        fg,
    );
    resp
}

/// Fluent 2 standard secondary button (radius 4, 1px stroke).
pub fn fluent_standard_button(ui: &mut Ui, tok: &FluentTokens, text: &str) -> Response {
    ui.add(
        egui::Button::new(RichText::new(text).size(13.0).color(tok.text_primary))
            .fill(tok.control_bg)
            .stroke(Stroke::new(1.0_f32, tok.control_stroke))
            .corner_radius(CornerRadius::same(4))
            .min_size(vec2(0.0, 32.0)),
    )
}

/// Fluent 2 square icon button (32×32, radius 4).
pub fn fluent_icon_button(
    ui: &mut Ui,
    tok: &FluentTokens,
    icon: UiIcon,
    accent_tinted: bool,
    tooltip: &str,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(34.0, 32.0), Sense::click());
    let bg = if resp.hovered() {
        tok.control_hover
    } else {
        tok.control_bg
    };
    ui.painter().rect_filled(rect, CornerRadius::same(4), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0_f32, tok.control_stroke),
        StrokeKind::Inside,
    );
    let col = if accent_tinted {
        tok.accent
    } else {
        tok.text_secondary
    };
    paint_ui_icon(ui.painter(), Rect::from_center_size(rect.center(), vec2(16.0, 16.0)), icon, col);
    resp.on_hover_text(tooltip)
}

/// Fluent 2 accent hyperlink button (e.g. `复制诊断信息`).
pub fn fluent_hyperlink_button(ui: &mut Ui, tok: &FluentTokens, text: &str) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), FontId::proportional(13.0), tok.accent);
    let (rect, resp) = ui.allocate_exact_size(galley.size() + vec2(8.0, 6.0), Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), tok.nav_hover);
    }
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(13.0),
        tok.accent,
    );
    resp
}

/// Fluent 2 `SettingsCard` container (radius 6, 1px stroke).
pub fn fluent_settings_card(ui: &mut Ui, tok: &FluentTokens, add_contents: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(tok.card_bg)
        .stroke(Stroke::new(1.0_f32, tok.card_stroke))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add_contents(ui);
        });
}

/// Fluent 2 `ComboBox` (min width 140px, radius 4, trailing subtle chevron).
pub fn fluent_combo_box<T: Copy + PartialEq>(
    ui: &mut Ui,
    tok: &FluentTokens,
    id: Id,
    min_width: f32,
    options: &[(T, &str)],
    current: &mut T,
) {
    let active_label = options
        .iter()
        .find(|(v, _)| v == current)
        .map(|(_, l)| *l)
        .unwrap_or("");
    let (rect, resp) = ui.allocate_exact_size(vec2(min_width, 32.0), Sense::click());
    let bg = if resp.hovered() {
        tok.control_hover
    } else {
        tok.control_bg
    };
    ui.painter().rect_filled(rect, CornerRadius::same(4), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0_f32, tok.control_stroke),
        StrokeKind::Inside,
    );
    ui.painter().text(
        pos2(rect.left() + 12.0, rect.center().y),
        Align2::LEFT_CENTER,
        active_label,
        FontId::proportional(13.0),
        tok.text_primary,
    );
    paint_ui_icon(
        ui.painter(),
        Rect::from_center_size(pos2(rect.right() - 15.0, rect.center().y), vec2(11.0, 11.0)),
        UiIcon::ChevronDown,
        tok.text_secondary,
    );

    let popup_id = id.with("combo");
    if resp.clicked() {
        ui.memory_mut(|m| m.toggle_popup(popup_id));
    }
    egui::popup_below_widget(
        ui,
        popup_id,
        &resp,
        PopupCloseBehavior::CloseOnClick,
        |ui| {
            ui.set_min_width(min_width);
            for &(val, lbl) in options {
                let sel = *current == val;
                if ui.selectable_label(sel, lbl).clicked() {
                    *current = val;
                }
            }
        },
    );
}

/// Fluent 2 inline 6-digit pairing boxes (30×32 each, grouped 3 + 3, 2px accent bottom border on focus).
/// Returns `true` when Enter is pressed with 6 digits entered.
pub fn fluent_digit_boxes(
    ui: &mut Ui,
    tok: &FluentTokens,
    code: &mut String,
    id_salt: &str,
) -> bool {
    // Keep only up to 6 ASCII digits.
    let mut digits: String = code
        .chars()
        .filter(|c| c.is_ascii_digit())
        .take(6)
        .collect();

    let box_id = ui.make_persistent_id(id_salt);
    let total_w = 6.0 * 30.0 + 4.0 * 5.0 + 14.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(total_w, 32.0), Sense::click());
    if resp.clicked() {
        ui.memory_mut(|m| m.request_focus(box_id));
    }

    let has_focus = ui.memory(|m| m.has_focus(box_id));
    let mut submitted = false;
    if has_focus {
        ui.input(|i| {
            for ev in &i.events {
                match ev {
                    egui::Event::Text(txt) => {
                        for ch in txt.chars().filter(|c| c.is_ascii_digit()) {
                            if digits.len() < 6 {
                                digits.push(ch);
                            }
                        }
                    }
                    egui::Event::Paste(txt) => {
                        for ch in txt.chars().filter(|c| c.is_ascii_digit()) {
                            if digits.len() < 6 {
                                digits.push(ch);
                            }
                        }
                    }
                    egui::Event::Key {
                        key: egui::Key::Backspace,
                        pressed: true,
                        ..
                    } => {
                        digits.pop();
                    }
                    egui::Event::Key {
                        key: egui::Key::Enter,
                        pressed: true,
                        ..
                    } if digits.len() == 6 => {
                        submitted = true;
                    }
                    _ => {}
                }
            }
        });
    }

    let chars: Vec<char> = digits.chars().collect();
    let active_idx = chars.len().min(5);
    let mut cursor_x = rect.left();

    for idx in 0..6 {
        if idx == 3 {
            cursor_x += 9.0; // Extra gap between 3 + 3 groups
        }
        let cell = Rect::from_min_size(pos2(cursor_x, rect.top()), vec2(30.0, 32.0));
        let is_focused_cell = has_focus && idx == active_idx;

        ui.painter()
            .rect_filled(cell, CornerRadius::same(4), tok.control_bg);
        ui.painter().rect_stroke(
            cell,
            CornerRadius::same(4),
            Stroke::new(1.0_f32, tok.control_stroke),
            StrokeKind::Inside,
        );
        if is_focused_cell {
            ui.painter().line_segment(
                [
                    pos2(cell.left() + 2.0, cell.bottom() - 1.0),
                    pos2(cell.right() - 2.0, cell.bottom() - 1.0),
                ],
                Stroke::new(2.0_f32, tok.accent),
            );
        }
        if let Some(&ch) = chars.get(idx) {
            ui.painter().text(
                cell.center(),
                Align2::CENTER_CENTER,
                ch.to_string(),
                FontId::monospace(14.0),
                tok.text_primary,
            );
        }
        cursor_x += 35.0;
    }

    *code = digits;
    submitted
}

/// Draws a subtle Fluent 1px horizontal divider.
pub fn fluent_divider(ui: &mut Ui, tok: &FluentTokens) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, 1.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::ZERO, tok.divider);
}

/// Single-line label clipped cleanly with ellipsis when space is tight, with hover tooltip.
pub fn truncated_label(ui: &mut Ui, text: RichText, hover_full: &str) -> Response {
    ui.add(egui::Label::new(text).truncate())
        .on_hover_text(hover_full)
}

fn paint_elided_row_label(
    ui: &Ui,
    left_x: f32,
    center_y: f32,
    max_w: f32,
    text: &str,
    font: FontId,
    color: Color32,
) -> bool {
    let full = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font.clone(), color);
    if full.size().x <= max_w {
        ui.painter().galley(
            pos2(left_x, center_y - full.size().y * 0.5),
            full,
            color,
        );
        return false;
    }

    let mut chars: Vec<char> = text.chars().collect();
    while !chars.is_empty() {
        chars.pop();
        let candidate: String = chars.iter().collect::<String>() + "…";
        let galley = ui
            .painter()
            .layout_no_wrap(candidate, font.clone(), color);
        if galley.size().x <= max_w || chars.is_empty() {
            ui.painter().galley(
                pos2(left_x, center_y - galley.size().y * 0.5),
                galley,
                color,
            );
            return true;
        }
    }
    true
}

/// Centers content with max width `max_w` (per spec §5: max width 880 with centered gutters).
pub fn centered_max_width(ui: &mut Ui, max_w: f32, add_contents: impl FnOnce(&mut Ui)) {
    let avail = ui.available_width();
    let pad = ((avail - max_w) * 0.5).max(0.0);
    if pad > 1.0 {
        ui.horizontal(|ui| {
            ui.add_space(pad);
            ui.vertical(|ui| {
                ui.set_width(max_w);
                add_contents(ui);
            });
        });
    } else {
        ui.vertical(|ui| {
            ui.set_width(avail);
            add_contents(ui);
        });
    }
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    Color32::from_rgba_unmultiplied(
        (a.r() as f32 + (b.r() as f32 - a.r() as f32) * t).round() as u8,
        (a.g() as f32 + (b.g() as f32 - a.g() as f32) * t).round() as u8,
        (a.b() as f32 + (b.b() as f32 - a.b() as f32) * t).round() as u8,
        (a.a() as f32 + (b.a() as f32 - a.a() as f32) * t).round() as u8,
    )
}

// ---------------------------------------------------------------------------
// Dev-Tools Palette Compatibility Layer (`--features dev-tools` only)
// ---------------------------------------------------------------------------

#[cfg(feature = "dev-tools")]
#[derive(Debug, Clone, Copy)]
pub struct StudioPalette {
    pub bg_canvas: Color32,
    pub bg_panel: Color32,
    pub bg_card: Color32,
    pub border_subtle: Color32,
    pub border_strong: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub accent_cyan: Color32,
    pub accent_emerald: Color32,
    pub accent_amber: Color32,
    pub accent_rose: Color32,
}

#[cfg(feature = "dev-tools")]
impl StudioPalette {
    pub fn for_dark(is_dark: bool) -> Self {
        let mac = MacTokens::for_dark(is_dark);
        Self {
            bg_canvas: mac.window_bg,
            bg_panel: mac.sidebar_bg,
            bg_card: mac.group_fill,
            border_subtle: mac.group_stroke,
            border_strong: mac.control_stroke,
            text_primary: mac.label_primary,
            text_secondary: mac.label_secondary,
            text_muted: mac.label_tertiary,
            accent_cyan: mac.accent,
            accent_emerald: mac.status_green,
            accent_amber: mac.status_orange,
            accent_rose: mac.status_red,
        }
    }

    pub fn card_frame(&self) -> egui::Frame {
        egui::Frame::new()
            .fill(self.bg_card)
            .stroke(Stroke::new(1.0_f32, self.border_subtle))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::same(14))
    }
}

#[cfg(feature = "dev-tools")]
pub fn pill_badge(ui: &mut Ui, text: &str, color: Color32) {
    egui::Frame::new()
        .fill(color.linear_multiply(0.14))
        .stroke(Stroke::new(1.0_f32, color.linear_multiply(0.38)))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(9, 3))
        .show(ui, |ui| {
            ui.label(RichText::new(text).small().strong().color(color));
        });
}

#[cfg(feature = "dev-tools")]
pub fn secondary_button(ui: &mut Ui, pal: &StudioPalette, text: &str) -> Response {
    ui.add(
        egui::Button::new(RichText::new(text).color(pal.text_primary))
            .fill(pal.bg_panel)
            .stroke(Stroke::new(1.0_f32, pal.border_strong))
            .corner_radius(CornerRadius::same(6))
            .min_size(vec2(0.0, 28.0)),
    )
}

#[cfg(feature = "dev-tools")]
pub fn subtle_divider(ui: &mut Ui, pal: &StudioPalette) {
    ui.add_space(4.0);
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, 1.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::ZERO, pal.border_subtle);
    ui.add_space(4.0);
}
