use eframe::egui;
use sillicon_bus::TouchCompatibilityTier;
use sillicon_proto::HostTrack;

use crate::i18n::{I18n, Language};
use crate::session::ConsoleSharedSnapshot;
use crate::theme::{
    StudioPalette, StudioThemeMode, pill_badge, secondary_button, subtle_divider,
};
use crate::ui::SilliconConsoleApp;

pub fn render_contents(
    app: &mut SilliconConsoleApp,
    ui: &mut egui::Ui,
    pal: &StudioPalette,
    snap: &ConsoleSharedSnapshot,
    t: &I18n,
) {
    egui::ScrollArea::vertical().show(ui, |ui| {
        render_inner_cards(app, ui, pal, snap, t);
    });
}

pub fn render_inner_cards(
    app: &mut SilliconConsoleApp,
    ui: &mut egui::Ui,
    pal: &StudioPalette,
    snap: &ConsoleSharedSnapshot,
    t: &I18n,
) {
    let is_zh = app.lang == Language::ZhCn;

    pal.card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(egui::RichText::new(t.pol_general_heading).size(15.5).strong());
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new(t.pol_language_label).color(pal.text_secondary));
            if ui
                .selectable_label(app.lang == Language::ZhCn, "简体中文")
                .clicked()
            {
                app.set_language(Language::ZhCn);
            }
            if ui
                .selectable_label(app.lang == Language::EnUs, "English")
                .clicked()
            {
                app.set_language(Language::EnUs);
            }
            ui.add_space(12.0);
            ui.label(egui::RichText::new(t.pol_theme_label).color(pal.text_secondary));
            if ui
                .selectable_label(
                    app.theme_mode == StudioThemeMode::ObsidianDark,
                    if is_zh { "深色" } else { "Dark" },
                )
                .clicked()
            {
                app.theme_mode = StudioThemeMode::ObsidianDark;
            }
            if ui
                .selectable_label(
                    app.theme_mode == StudioThemeMode::DaylightStudio,
                    if is_zh { "浅色" } else { "Light" },
                )
                .clicked()
            {
                app.theme_mode = StudioThemeMode::DaylightStudio;
            }
        });
    });

    ui.add_space(12.0);
    pal.card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(t.pol_daemon_heading).size(15.5).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if secondary_button(ui, pal, t.btn_reprobe_agent).clicked() {
                    app.runtime.refresh_live_agent_probe();
                }
            });
        });
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new(format!("GPU: {}", snap.host_gpu_display_name)).color(pal.text_secondary),
        );
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            pill_badge(
                ui,
                &format!(
                    "{}: {}",
                    if is_zh { "辅助功能" } else { "Accessibility" },
                    if snap.host_accessibility_trusted { t.dev_perm_granted } else { t.dev_perm_missing }
                ),
                if snap.host_accessibility_trusted { pal.accent_emerald } else { pal.accent_amber },
            );
            pill_badge(
                ui,
                &format!(
                    "{}: {}",
                    if is_zh { "屏幕录制" } else { "Screen Recording" },
                    if snap.host_screen_recording_trusted { t.dev_perm_granted } else { t.dev_perm_missing }
                ),
                if snap.host_screen_recording_trusted { pal.accent_emerald } else { pal.accent_amber },
            );
        });
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                egui::RichText::new(if is_zh { "切换模拟轨道:" } else { "Simulate Host Track:" })
                    .small()
                    .color(pal.text_secondary),
            );
            if secondary_button(
                ui,
                pal,
                if is_zh { "轨道 A (Apple Silicon)" } else { "Track A (Apple Silicon)" },
            )
            .clicked()
            {
                app.runtime.apply_host_track_policy(HostTrack::AppleSiliconNative);
            }
            if secondary_button(
                ui,
                pal,
                if is_zh { "轨道 B (x86_64 硬编)" } else { "Track B-HW (x86_64)" },
            )
            .clicked()
            {
                app.runtime.apply_host_track_policy(HostTrack::X86HardwareVideoToolbox);
            }
            if secondary_button(
                ui,
                pal,
                if is_zh { "轨道 B (Paravirt 限4窗)" } else { "Track B-Paravirt (4-Slot)" },
            )
            .clicked()
            {
                app.runtime.apply_host_track_policy(HostTrack::ParavirtSoftwareX264);
            }
        });
    });

    ui.add_space(12.0);
    pal.card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(egui::RichText::new(t.pol_keymap_heading).size(15.5).strong());
        ui.add_space(2.0);
        ui.label(egui::RichText::new(t.pol_keymap_desc).small().color(pal.text_muted));
        ui.add_space(8.0);
        for rule in &mut app.runtime.bundle_rules {
            ui.horizontal(|ui| {
                ui.checkbox(&mut rule.remap_ctrl_to_cmd, "Ctrl -> Cmd");
                ui.label(egui::RichText::new(&rule.bundle_id).monospace());
                ui.label(egui::RichText::new(&rule.label).small().color(pal.text_muted));
            });
        }
    });

    ui.add_space(12.0);
    pal.card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new(t.pol_touch_heading).size(15.5).strong());
            if snap.driverkit_connected {
                pill_badge(ui, t.touch_driverkit_connected, pal.accent_emerald);
            } else {
                pill_badge(ui, t.touch_driverkit_fallback, pal.accent_amber);
            }
        });
        ui.add_space(6.0);
        ui.radio_value(
            &mut app.runtime.touch_tier,
            TouchCompatibilityTier::Tier1HidDigitizer,
            if is_zh {
                "第 1 层: HIDDriverKit 虚拟多点触控屏 (0x0D/0x04 -> 唤醒 macOS 27 原生 36pt 触控热区)"
            } else {
                "Tier 1: HIDDriverKit Digitizer (0x0D/0x04 -> 36pt Native macOS 27 Targets)"
            },
        );
        ui.radio_value(
            &mut app.runtime.touch_tier,
            TouchCompatibilityTier::Tier2CgEventGestureSynth,
            if is_zh {
                "第 2 层: 免驱动 CGEvent 手势合成（轻点 / 滚屏 / 150ms 拖拽 / 400ms 长按右键）"
            } else {
                "Tier 2: Driverless CGEvent Gesture Synth (Tap / Scroll / 150ms Drag / 400ms Right)"
            },
        );
        ui.radio_value(
            &mut app.runtime.touch_tier,
            TouchCompatibilityTier::Tier3TrackpadHoverAndStylus,
            if is_zh {
                "第 3 层: 虚拟触控板 Hover + Apple Pencil / S-Pen 压感倾角直通"
            } else {
                "Tier 3: Virtual Trackpad Hover + Apple Pencil / S-Pen Pressure & Tilt"
            },
        );
        ui.add_space(4.0);
        ui.add(
            egui::Slider::new(&mut app.runtime.gesture_guard_pt, 8.0..=28.0).text(if is_zh {
                "宿主边缘手势防误触留白 (pt)"
            } else {
                "Host System Gesture Guard Inset (pt)"
            }),
        );
        subtle_divider(ui, pal);
        ui.label(egui::RichText::new(t.pol_bridge_heading).size(15.5).strong());
        ui.add_space(4.0);
        ui.checkbox(
            &mut app.runtime.clipboard_lazy_pull,
            if is_zh {
                "剪贴板图片按需懒拉取（P2 传元数据 -> P3 后台拉取原图）"
            } else {
                "Clipboard Lazy Image Pull (P2 Metadata -> P3 Pull)"
            },
        );
        ui.checkbox(
            &mut app.runtime.drag_enter_prestage,
            if is_zh {
                "跨系统拖拽文件流式预传（DragEnter 触发 P3 提前传输）"
            } else {
                "Cross-OS DragEnter Streaming Pre-Stage (P3)"
            },
        );
        ui.checkbox(
            &mut app.runtime.virtual_smb_drive,
            if is_zh {
                "挂载 FSKit / 本地回环虚拟 SMB 共享盘"
            } else {
                "Mount FSKit / Loopback Virtual SMB Drive"
            },
        );
        ui.checkbox(
            &mut app.runtime.audio_enabled,
            if is_zh {
                "实时低延迟系统音频串流（AudioToolbox / WASAPI）"
            } else {
                "Realtime Low-Latency System Audio (AudioToolbox / WASAPI)"
            },
        );
        let mut headless_vd = app.runtime.headless_virtual_display;
        if ui
            .checkbox(
                &mut headless_vd,
                if is_zh {
                    "合盖 / 无屏状态自动启用 CGVirtualDisplay 虚拟屏"
                } else {
                    "Enable Headless CGVirtualDisplay Virtual Monitor"
                },
            )
            .changed()
        {
            app.runtime.set_headless_virtual_display(headless_vd);
        }
    });
}
