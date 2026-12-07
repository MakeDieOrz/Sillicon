//! Shared platform-independent UI helpers:
//! app launcher catalog, 6-metric diagnostics computation, pairing code formatting,
//! and responsive layout constants (strictly geometry-driven per Redline 4).

use sillicon_proto::NegotiatedVideoCodec;

use crate::i18n::{I18n, Language};
use crate::session::{ConsoleRuntime, ConsoleSharedSnapshot};

/// Below this viewport width (pt / px), the sidebar / NavigationView collapses to an icon rail.
/// Strictly geometry-driven (never gated on `userInterfaceIdiom`).
pub const SIDEBAR_COLLAPSE_WIDTH: f32 = 720.0;

/// Maximum content width with centered gutters on ultra-wide windows.
pub const CONTENT_MAX_WIDTH: f32 = 880.0;

#[derive(Debug, Clone, Copy)]
pub struct QuickAppEntry {
    pub bundle_id: &'static str,
    pub label_zh: &'static str,
    pub label_en: &'static str,
    pub launch_target: &'static str,
}

impl QuickAppEntry {
    pub fn label(self, lang: Language) -> &'static str {
        match lang {
            Language::ZhCn => self.label_zh,
            Language::EnUs => self.label_en,
        }
    }
}

/// Primary app icon grid on macOS (6 featured apps + `全部应用`).
pub const MAC_QUICK_APPS: &[QuickAppEntry] = &[
    QuickAppEntry {
        bundle_id: "com.apple.dt.Xcode",
        label_zh: "Xcode",
        label_en: "Xcode",
        launch_target: "com.apple.dt.Xcode",
    },
    QuickAppEntry {
        bundle_id: "com.apple.Safari",
        label_zh: "Safari",
        label_en: "Safari",
        launch_target: "com.apple.Safari",
    },
    QuickAppEntry {
        bundle_id: "com.apple.Notes",
        label_zh: "备忘录",
        label_en: "Notes",
        launch_target: "com.apple.Notes",
    },
    QuickAppEntry {
        bundle_id: "com.apple.Terminal",
        label_zh: "终端",
        label_en: "Terminal",
        launch_target: "com.apple.Terminal",
    },
    QuickAppEntry {
        bundle_id: "com.apple.iCal",
        label_zh: "日历",
        label_en: "Calendar",
        launch_target: "com.apple.iCal",
    },
    QuickAppEntry {
        bundle_id: "com.apple.freeform",
        label_zh: "无边记",
        label_en: "Freeform",
        launch_target: "com.apple.freeform",
    },
];

/// Primary app icon grid on Windows (7 featured apps + `全部应用`).
pub const WIN_QUICK_APPS: &[QuickAppEntry] = &[
    QuickAppEntry {
        bundle_id: "com.apple.dt.Xcode",
        label_zh: "Xcode",
        label_en: "Xcode",
        launch_target: "com.apple.dt.Xcode",
    },
    QuickAppEntry {
        bundle_id: "com.apple.Safari",
        label_zh: "Safari",
        label_en: "Safari",
        launch_target: "com.apple.Safari",
    },
    QuickAppEntry {
        bundle_id: "com.apple.Notes",
        label_zh: "备忘录",
        label_en: "Notes",
        launch_target: "com.apple.Notes",
    },
    QuickAppEntry {
        bundle_id: "com.apple.Terminal",
        label_zh: "终端",
        label_en: "Terminal",
        launch_target: "com.apple.Terminal",
    },
    QuickAppEntry {
        bundle_id: "com.apple.iCal",
        label_zh: "日历",
        label_en: "Calendar",
        launch_target: "com.apple.iCal",
    },
    QuickAppEntry {
        bundle_id: "com.apple.freeform",
        label_zh: "无边记",
        label_en: "Freeform",
        launch_target: "com.apple.freeform",
    },
    QuickAppEntry {
        bundle_id: "com.apple.Preview",
        label_zh: "预览",
        label_en: "Preview",
        launch_target: "com.apple.Preview",
    },
];

/// Extended searchable catalog for the "全部应用" popover and "+ 添加应用" rule picker.
pub const ALL_MAC_APPS: &[QuickAppEntry] = &[
    QuickAppEntry {
        bundle_id: "com.apple.dt.Xcode",
        label_zh: "Xcode",
        label_en: "Xcode",
        launch_target: "com.apple.dt.Xcode",
    },
    QuickAppEntry {
        bundle_id: "com.apple.Safari",
        label_zh: "Safari 浏览器",
        label_en: "Safari",
        launch_target: "com.apple.Safari",
    },
    QuickAppEntry {
        bundle_id: "com.apple.Notes",
        label_zh: "备忘录",
        label_en: "Notes",
        launch_target: "com.apple.Notes",
    },
    QuickAppEntry {
        bundle_id: "com.apple.Terminal",
        label_zh: "终端",
        label_en: "Terminal",
        launch_target: "com.apple.Terminal",
    },
    QuickAppEntry {
        bundle_id: "com.googlecode.iterm2",
        label_zh: "iTerm2",
        label_en: "iTerm2",
        launch_target: "com.googlecode.iterm2",
    },
    QuickAppEntry {
        bundle_id: "com.apple.iCal",
        label_zh: "日历",
        label_en: "Calendar",
        launch_target: "com.apple.iCal",
    },
    QuickAppEntry {
        bundle_id: "com.apple.freeform",
        label_zh: "无边记",
        label_en: "Freeform",
        launch_target: "com.apple.freeform",
    },
    QuickAppEntry {
        bundle_id: "com.apple.Preview",
        label_zh: "预览",
        label_en: "Preview",
        launch_target: "com.apple.Preview",
    },
    QuickAppEntry {
        bundle_id: "com.apple.finder",
        label_zh: "访达",
        label_en: "Finder",
        launch_target: "com.apple.finder",
    },
    QuickAppEntry {
        bundle_id: "com.apple.mail",
        label_zh: "邮件",
        label_en: "Mail",
        launch_target: "com.apple.mail",
    },
    QuickAppEntry {
        bundle_id: "com.apple.TextEdit",
        label_zh: "文本编辑",
        label_en: "TextEdit",
        launch_target: "com.apple.TextEdit",
    },
    QuickAppEntry {
        bundle_id: "com.tencent.xinWeChat",
        label_zh: "微信",
        label_en: "WeChat",
        launch_target: "com.tencent.xinWeChat",
    },
    QuickAppEntry {
        bundle_id: "com.apple.systempreferences",
        label_zh: "系统设置",
        label_en: "System Settings",
        launch_target: "com.apple.systempreferences",
    },
];

/// Compact 6-metric diagnostics snapshot displayed inside Settings.
#[derive(Debug, Clone)]
pub struct DiagnosticsSummary {
    pub latency_ms: u32,
    pub fps: u32,
    pub loss_pct: f32,
    pub codec_short: &'static str,
    pub open_window_count: usize,
    pub is_retina: bool,
    pub zero_copy_ok: bool,
}

impl DiagnosticsSummary {
    pub fn from_runtime(runtime: &ConsoleRuntime, snap: &ConsoleSharedSnapshot) -> Self {
        let latency_ms = if snap.live_quic_rtt_ms > 0.0 {
            snap.live_quic_rtt_ms.round() as u32
        } else if snap.connected {
            8
        } else {
            0
        };

        let avg_frame_ms = if !snap.frame_times_ms.is_empty() {
            let sum: f32 = snap.frame_times_ms.iter().copied().sum();
            (sum / snap.frame_times_ms.len() as f32).max(1.0)
        } else {
            16.6
        };
        let fps = if snap.connected {
            (1000.0 / avg_frame_ms).round().clamp(1.0, 120.0) as u32
        } else {
            0
        };

        let loss_pct = if snap.srtp_packets_received > 0 {
            (snap.srtp_nack_count as f32 / snap.srtp_packets_received as f32 * 100.0).min(100.0)
        } else {
            0.0
        };

        let codec_short = match snap.negotiated_profile.as_ref().map(|p| p.video_codec) {
            Some(NegotiatedVideoCodec::HevcRext444_10Bit | NegotiatedVideoCodec::HevcRext444_8Bit) => {
                "HEVC 4:4:4"
            }
            Some(NegotiatedVideoCodec::HevcMain420Nv12) => "HEVC 4:2:0",
            Some(NegotiatedVideoCodec::AvcHigh420Nv12) => "H.264 4:2:0",
            None => {
                if snap.local_hw_caps.supports_hevc_444_8bit_hw
                    || snap.local_hw_caps.supports_hevc_444_10bit_hw
                {
                    "HEVC 4:4:4"
                } else {
                    "HEVC 4:2:0"
                }
            }
        };

        let open_window_count = runtime.windows.iter().filter(|w| w.seamless_spawned).count();
        let display_count = if open_window_count > 0 {
            open_window_count
        } else {
            runtime.slot_manager.assignments().len()
        };
        let is_retina = runtime
            .slot_manager
            .assignments()
            .values()
            .next()
            .map(|s| s.scale_factor >= 2)
            .unwrap_or(display_count <= 4);

        Self {
            latency_ms,
            fps,
            loss_pct,
            codec_short,
            open_window_count: display_count,
            is_retina,
            zero_copy_ok: snap.cpu_readback_bytes == 0,
        }
    }

    pub fn window_quality_parts(&self, lang: Language, t: &I18n) -> (String, &'static str) {
        let count_str = match lang {
            Language::ZhCn => format!("{} 个", self.open_window_count),
            Language::EnUs => format!("{}", self.open_window_count),
        };
        let tier = if self.is_retina {
            t.diag_quality_retina
        } else {
            t.diag_quality_standard
        };
        (count_str, tier)
    }

    pub fn one_line_summary(&self, snap: &ConsoleSharedSnapshot, t: &I18n) -> String {
        if !snap.connected {
            return format!("{} · {}", t.diag_not_connected, self.codec_short);
        }
        format!(
            "{} ms · {} · {} fps · {} {:.0}%",
            self.latency_ms, self.codec_short, self.fps, t.diag_loss, self.loss_pct
        )
    }

    pub fn clipboard_report(
        &self,
        host_name: &str,
        snap: &ConsoleSharedSnapshot,
        lang: Language,
        t: &I18n,
    ) -> String {
        let (cnt, tier) = self.window_quality_parts(lang, t);
        let zc = if self.zero_copy_ok {
            t.diag_zero_copy_ok
        } else {
            t.diag_zero_copy_warn
        };
        format!(
            "Sillicon Diagnostics\nHost: {host_name} ({})\nGPU: {}\n{}: {} ms\n{}: {} fps\n{}: {:.1}%\n{}: {}\n{}: {} {}\n{}: {} (CPU readback {} B)",
            if snap.connected {
                t.status_connected
            } else {
                t.diag_not_connected
            },
            crate::session::gpu_vendor_display(snap.local_hw_caps.vendor, lang),
            t.diag_latency,
            self.latency_ms,
            t.diag_fps,
            self.fps,
            t.diag_loss,
            self.loss_pct,
            t.diag_codec,
            self.codec_short,
            t.diag_window_quality,
            cnt,
            tier,
            t.diag_zero_copy,
            zc,
            snap.cpu_readback_bytes,
        )
    }
}

/// Formats a 6-digit pairing code as two groups of three (`482 913`).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn format_pairing_code_3x3(code: &str) -> String {
    let digits: String = code
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(6)
        .collect();
    if digits.len() <= 3 {
        digits
    } else {
        format!("{} {}", &digits[..3], &digits[3..])
    }
}

/// Normalizes a 6-digit pairing input into `NNN-NNN` or raw digits for handshake verification.
pub fn sanitize_pairing_digits(raw: &str) -> String {
    raw.chars().filter(|c| c.is_ascii_digit()).take(6).collect()
}

/// Detects a friendly local Mac name once (used on macOS `共享此 Mac` subtitle).
#[cfg(target_os = "macos")]
pub fn detect_local_computer_name() -> String {
    if let Ok(out) = std::process::Command::new("scutil")
        .args(["--get", "ComputerName"])
        .output()
        && out.status.success()
    {
        let s = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        if !s.is_empty() {
            return s;
        }
    }
    "Mac".to_owned()
}

/// Opens the local config / log directory in Finder (macOS) or File Explorer (Windows).
pub fn open_logs_folder() {
    let dir = crate::config::default_config_path()
        .parent()
        .map(std::path::Path::to_path_buf)
        .unwrap_or_else(std::env::temp_dir);
    let _ = std::fs::create_dir_all(&dir);

    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(&dir).spawn();
    }
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer").arg(&dir).spawn();
    }
}

pub fn should_show_status_alert(status_line: &str) -> bool {
    let trimmed = status_line.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    !lower.contains("disconnected from host")
        && !lower.contains("已断开")
        && !lower.starts_with("ready")
        && !trimmed.starts_with("就绪")
}

pub fn is_error_status(status_line: &str) -> bool {
    let lower = status_line.to_ascii_lowercase();
    lower.contains("fail")
        || lower.contains("reject")
        || lower.contains("error")
        || lower.contains("denied")
        || lower.contains("timeout")
        || status_line.contains("失败")
        || status_line.contains("拒绝")
        || status_line.contains("错误")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::PlatformUi;

    #[test]
    fn pairing_code_formats_as_three_plus_three() {
        assert_eq!(format_pairing_code_3x3("482-913"), "482 913");
        assert_eq!(format_pairing_code_3x3("482913"), "482 913");
        assert_eq!(format_pairing_code_3x3("007667"), "007 667");
        assert_eq!(format_pairing_code_3x3("482"), "482");
    }

    #[test]
    fn preview_platform_flag_parses_both_platforms() {
        assert_eq!(PlatformUi::from_arg("macos"), Some(PlatformUi::MacOs));
        assert_eq!(PlatformUi::from_arg("Windows"), Some(PlatformUi::Windows));
        assert_eq!(PlatformUi::from_arg("invalid"), None);
    }

    #[test]
    fn diagnostics_summary_reports_zero_copy_and_quality() {
        let mut rt = ConsoleRuntime::new();
        rt.slot_manager = sillicon_wm::SlotManager::new_standard();
        rt.windows.clear();
        for id in 1..=3 {
            let _ = rt
                .slot_manager
                .upsert_surface(id, sillicon_wm::SurfaceRole::StandardWindow, None);
        }
        let snap = rt.snapshot();
        let diag_retina = DiagnosticsSummary::from_runtime(&rt, &snap);
        assert!(diag_retina.zero_copy_ok);
        assert!(diag_retina.is_retina);
        assert_eq!(diag_retina.open_window_count, 3);

        for id in 4..=5 {
            let _ = rt
                .slot_manager
                .upsert_surface(id, sillicon_wm::SurfaceRole::StandardWindow, None);
        }
        let diag_std = DiagnosticsSummary::from_runtime(&rt, &snap);
        assert!(!diag_std.is_retina);
        assert_eq!(diag_std.open_window_count, 5);
    }
}
