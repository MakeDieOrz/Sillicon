pub mod host_policy;
pub mod hub;
pub mod slot_inspector;
pub mod telemetry_monitor;

use eframe::egui;
use sillicon_proto::AuthMechanism;
use sillicon_proto::discovery::DiscoveredHost;

use crate::config::{PersistedBundleRule, PersistedConsoleConfig};
use crate::i18n::{Language, strings};
use crate::session::{BundleRemapRule, ConsoleRuntime, HostProfile, detect_local_lan_ipv4};
use crate::theme::{StudioThemeMode, apply_studio_visuals};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MainTab {
    ConnectMac,
    ShareThisMac,
    Settings,
}

/// Main `eframe::App` hosting the redesigned Sillicon Studio + 3 detached OS windows.
pub struct SilliconConsoleApp {
    pub lang: Language,
    pub active_tab: MainTab,
    pub runtime: ConsoleRuntime,
    pub theme_mode: StudioThemeMode,
    pub profiles: Vec<HostProfile>,
    pub selected_profile_idx: usize,
    pub auth_mech: AuthMechanism,
    pub password_input: String,
    pub host_port_input: u16,
    pub host_password_input: String,
    pub lan_ipv4: String,
    pub copied_toast_msg: Option<(String, std::time::Instant)>,
    pub window_search_query: String,
    pub show_advanced_connect: bool,
    pub show_advanced_share: bool,
    pub show_launch_app_drawer: bool,
    pub launch_app_input: String,
    pub selected_discovered_host_id: Option<String>,
    pub quick_pair_code: String,
    pub focus_quick_pair: bool,
    pub new_window_title: String,
    pub new_window_bundle: String,
    pub selected_window_id: Option<u64>,
    pub wire_log_priority_filter: Option<sillicon_bus::PriorityClass>,
    pub open_slot_inspector: bool,
    pub open_telemetry_monitor: bool,
    pub open_host_policy: bool,
    pub app_icon_textures: std::collections::HashMap<String, egui::TextureHandle>,
    last_title_lang: Option<Language>,
    last_tick: std::time::Instant,
    last_saved_config: PersistedConsoleConfig,
    config_dirty_since: Option<std::time::Instant>,
}

impl std::fmt::Debug for SilliconConsoleApp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SilliconConsoleApp")
            .field("lang", &self.lang)
            .field("active_tab", &self.active_tab)
            .finish()
    }
}

impl SilliconConsoleApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        crate::fonts::install_cjk_fonts(&cc.egui_ctx);
        let cfg = PersistedConsoleConfig::load_default();
        let lang = cfg
            .language
            .map(Into::into)
            .unwrap_or_else(Language::detect_system);
        let theme_mode = cfg
            .theme_mode
            .map(Into::into)
            .unwrap_or(StudioThemeMode::ObsidianDark);

        let mut runtime = ConsoleRuntime::new();
        runtime.touch_tier = cfg.touch_tier;
        runtime.gesture_guard_pt = cfg.gesture_guard_pt.clamp(8.0, 28.0);
        runtime.clipboard_lazy_pull = cfg.clipboard_lazy_pull;
        runtime.drag_enter_prestage = cfg.drag_enter_prestage;
        runtime.virtual_smb_drive = cfg.virtual_smb_drive;
        runtime.audio_enabled = cfg.audio_enabled;
        runtime.headless_virtual_display = cfg.headless_virtual_display;
        if !cfg.bundle_rules.is_empty() {
            runtime.bundle_rules = cfg
                .bundle_rules
                .iter()
                .cloned()
                .map(BundleRemapRule::from)
                .collect();
        }

        let first_wid = runtime.windows.first().map(|w| w.window_id);
        let initial_code = cfg
            .fixed_pairing_code
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| runtime.snapshot().host_pairing_code);
        let host_port_input = if cfg.host_port >= 1024 {
            cfg.host_port
        } else {
            5950
        };

        let mut profiles = if cfg.profiles.is_empty() {
            HostProfile::default_profiles(lang)
        } else {
            cfg.profiles.clone()
        };
        if !profiles.iter().any(|p| p.is_local_loopback) {
            let defaults = HostProfile::default_profiles(lang);
            if let Some(loop_prof) = defaults.into_iter().find(|p| p.is_local_loopback) {
                profiles.insert(0, loop_prof);
            }
        }
        let selected_profile_idx = cfg
            .selected_profile_id
            .as_deref()
            .and_then(|id| profiles.iter().position(|p| p.id == id))
            .or_else(|| profiles.iter().position(|p| !p.is_local_loopback))
            .unwrap_or(0);

        let mut app = Self {
            lang,
            active_tab: MainTab::ConnectMac,
            runtime,
            theme_mode,
            profiles,
            selected_profile_idx,
            auth_mech: cfg.auth_mech,
            password_input: String::new(),
            host_port_input,
            host_password_input: initial_code,
            lan_ipv4: detect_local_lan_ipv4(),
            copied_toast_msg: None,
            window_search_query: String::new(),
            show_advanced_connect: false,
            show_advanced_share: false,
            show_launch_app_drawer: false,
            launch_app_input: String::new(),
            selected_discovered_host_id: None,
            quick_pair_code: String::new(),
            focus_quick_pair: false,
            new_window_title: "Xcode 27 — Sillicon".into(),
            new_window_bundle: "com.apple.dt.Xcode".into(),
            selected_window_id: first_wid,
            wire_log_priority_filter: None,
            open_slot_inspector: false,
            open_telemetry_monitor: false,
            open_host_policy: false,
            app_icon_textures: std::collections::HashMap::new(),
            last_title_lang: None,
            last_tick: std::time::Instant::now(),
            last_saved_config: PersistedConsoleConfig::default(),
            config_dirty_since: None,
        };
        app.last_saved_config = app.to_persisted_config();
        app
    }

    pub fn to_persisted_config(&self) -> PersistedConsoleConfig {
        PersistedConsoleConfig {
            version: 1,
            language: Some(self.lang.into()),
            theme_mode: Some(self.theme_mode.into()),
            profiles: self.profiles.clone(),
            selected_profile_id: self
                .profiles
                .get(self.selected_profile_idx)
                .map(|p| p.id.clone()),
            auth_mech: self.auth_mech,
            host_port: self.host_port_input,
            fixed_pairing_code: Some(self.host_password_input.clone()),
            bundle_rules: self
                .runtime
                .bundle_rules
                .iter()
                .map(PersistedBundleRule::from)
                .collect(),
            touch_tier: self.runtime.touch_tier,
            gesture_guard_pt: self.runtime.gesture_guard_pt,
            clipboard_lazy_pull: self.runtime.clipboard_lazy_pull,
            drag_enter_prestage: self.runtime.drag_enter_prestage,
            virtual_smb_drive: self.runtime.virtual_smb_drive,
            audio_enabled: self.runtime.audio_enabled,
            headless_virtual_display: self.runtime.headless_virtual_display,
        }
    }

    pub fn set_language(&mut self, new_lang: Language) {
        if self.lang == new_lang {
            return;
        }
        self.lang = new_lang;
        let is_zh = new_lang == Language::ZhCn;
        for prof in &mut self.profiles {
            if prof.id == "local-loopback" {
                prof.label = if is_zh {
                    "本机单机体验（无需第二台 Mac）".into()
                } else {
                    "Local Demo (This Mac)".into()
                };
            } else if prof.id == "mac-lan" {
                prof.label = if is_zh {
                    "我的局域网 Mac".into()
                } else {
                    "My Mac (LAN)".into()
                };
            }
        }
    }

    /// Inserts or updates a saved profile for an auto-discovered LAN Mac and selects it.
    pub fn upsert_discovered_profile(&mut self, d: &DiscoveredHost) -> HostProfile {
        let ip_str = d.source_ip.to_string();
        let host_id = format!("lan-{}", d.beacon.host_id);
        let profile = if let Some(pos) = self.profiles.iter().position(|p| p.id == host_id) {
            self.profiles[pos].address = ip_str;
            self.profiles[pos].port = d.beacon.tcp_port;
            self.profiles[pos].track_hint = d.beacon.host_track;
            self.selected_profile_idx = pos;
            self.profiles[pos].clone()
        } else {
            let p = HostProfile {
                id: host_id,
                label: format!("{} ({})", d.beacon.host_name, ip_str),
                address: ip_str,
                port: d.beacon.tcp_port,
                username: "sillicon".into(),
                track_hint: d.beacon.host_track,
                is_local_loopback: false,
            };
            self.profiles.push(p.clone());
            self.selected_profile_idx = self.profiles.len() - 1;
            p
        };
        self.runtime.apply_host_track_policy(d.beacon.host_track);
        profile
    }
}

impl Drop for SilliconConsoleApp {
    fn drop(&mut self) {
        let cur = self.to_persisted_config();
        if cur != self.last_saved_config {
            let _ = cur.save_default();
        }
    }
}

impl eframe::App for SilliconConsoleApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let now = std::time::Instant::now();
        let dt_ms = now.duration_since(self.last_tick).as_millis() as u64;
        self.last_tick = now;
        if dt_ms > 0 {
            self.runtime.tick_viewport_debounce(dt_ms);
        }
        self.runtime.sync_remote_windows_if_updated();

        let t = strings(self.lang);
        if self.last_title_lang != Some(self.lang) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(t.win_hub_title.to_owned()));
            self.last_title_lang = Some(self.lang);
        }

        let pal = apply_studio_visuals(ctx, self.theme_mode);
        let snap = self.runtime.snapshot();

        if snap.connected || self.runtime.viewport_debounce_pending {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }

        hub::render_hub_window(self, ctx, &pal, &snap, t);

        if self.open_slot_inspector {
            let mut keep_open = true;
            let vp_id = egui::ViewportId::from_hash_of("sillicon_slot_topology_inspector");
            let builder = egui::ViewportBuilder::default()
                .with_title(t.win_slot_title)
                .with_inner_size([920.0, 680.0])
                .with_min_inner_size([680.0, 500.0]);
            ctx.show_viewport_immediate(vp_id, builder, |vp_ctx, class| {
                let _ = apply_studio_visuals(vp_ctx, self.theme_mode);
                if vp_ctx.input(|i| i.viewport().close_requested()) {
                    keep_open = false;
                }
                if class == egui::ViewportClass::Embedded {
                    egui::Window::new(t.win_slot_title)
                        .open(&mut keep_open)
                        .show(vp_ctx, |ui| {
                            slot_inspector::render_contents(self, ui, &pal, &snap, t);
                        });
                } else {
                    egui::CentralPanel::default().show(vp_ctx, |ui| {
                        slot_inspector::render_contents(self, ui, &pal, &snap, t);
                    });
                }
            });
            if !keep_open {
                self.open_slot_inspector = false;
            }
        }

        if self.open_telemetry_monitor {
            let mut keep_open = true;
            let vp_id = egui::ViewportId::from_hash_of("sillicon_quic_vram_monitor");
            let builder = egui::ViewportBuilder::default()
                .with_title(t.win_telemetry_title)
                .with_inner_size([840.0, 620.0])
                .with_min_inner_size([620.0, 440.0]);
            ctx.show_viewport_immediate(vp_id, builder, |vp_ctx, class| {
                let _ = apply_studio_visuals(vp_ctx, self.theme_mode);
                if vp_ctx.input(|i| i.viewport().close_requested()) {
                    keep_open = false;
                }
                if class == egui::ViewportClass::Embedded {
                    egui::Window::new(t.win_telemetry_title)
                        .open(&mut keep_open)
                        .show(vp_ctx, |ui| {
                            telemetry_monitor::render_contents(self, ui, &pal, &snap, t);
                        });
                } else {
                    egui::CentralPanel::default().show(vp_ctx, |ui| {
                        telemetry_monitor::render_contents(self, ui, &pal, &snap, t);
                    });
                }
            });
            if !keep_open {
                self.open_telemetry_monitor = false;
            }
        }

        if self.open_host_policy {
            let mut keep_open = true;
            let vp_id = egui::ViewportId::from_hash_of("sillicon_host_input_policy");
            let builder = egui::ViewportBuilder::default()
                .with_title(t.win_policy_title)
                .with_inner_size([780.0, 600.0])
                .with_min_inner_size([580.0, 440.0]);
            ctx.show_viewport_immediate(vp_id, builder, |vp_ctx, class| {
                let _ = apply_studio_visuals(vp_ctx, self.theme_mode);
                if vp_ctx.input(|i| i.viewport().close_requested()) {
                    keep_open = false;
                }
                if class == egui::ViewportClass::Embedded {
                    egui::Window::new(t.win_policy_title)
                        .open(&mut keep_open)
                        .show(vp_ctx, |ui| {
                            host_policy::render_contents(self, ui, &pal, &snap, t);
                        });
                } else {
                    egui::CentralPanel::default().show(vp_ctx, |ui| {
                        host_policy::render_contents(self, ui, &pal, &snap, t);
                    });
                }
            });
            if !keep_open {
                self.open_host_policy = false;
            }
        }

        let cur_cfg = self.to_persisted_config();
        if cur_cfg != self.last_saved_config {
            let since = *self.config_dirty_since.get_or_insert(now);
            if now.duration_since(since) >= std::time::Duration::from_millis(800) {
                if cur_cfg.save_default().is_ok() {
                    self.last_saved_config = cur_cfg;
                }
                self.config_dirty_since = None;
            }
        } else {
            self.config_dirty_since = None;
        }
    }
}

pub fn format_codec_label(
    snap: &crate::session::ConsoleSharedSnapshot,
    lang: Language,
) -> &'static str {
    let is_zh = lang == Language::ZhCn;
    match snap.negotiated_profile.as_ref().map(|p| p.video_codec) {
        Some(sillicon_proto::NegotiatedVideoCodec::HevcRext444_10Bit) => {
            if is_zh { "HEVC 4:4:4 原画 (10-bit)" } else { "HEVC 4:4:4 (10-bit)" }
        }
        Some(sillicon_proto::NegotiatedVideoCodec::HevcRext444_8Bit) => {
            if is_zh { "HEVC 4:4:4 原画" } else { "HEVC 4:4:4 (8-bit)" }
        }
        Some(sillicon_proto::NegotiatedVideoCodec::HevcMain420Nv12) => {
            if is_zh { "HEVC 4:2:0 硬解" } else { "HEVC 4:2:0 (NV12)" }
        }
        Some(sillicon_proto::NegotiatedVideoCodec::AvcHigh420Nv12) => {
            if is_zh { "H.264 4:2:0 硬解" } else { "H.264 4:2:0" }
        }
        None => {
            if is_zh { "等待协商" } else { "Pending" }
        }
    }
}

pub fn format_track_label(track: sillicon_proto::HostTrack, lang: Language) -> &'static str {
    let is_zh = lang == Language::ZhCn;
    match track {
        sillicon_proto::HostTrack::AppleSiliconNative => {
            if is_zh { "Apple Silicon 原生" } else { "Apple Silicon Native" }
        }
        sillicon_proto::HostTrack::X86HardwareVideoToolbox => {
            if is_zh { "x86 VideoToolbox 硬编" } else { "x86 VideoToolbox" }
        }
        sillicon_proto::HostTrack::ParavirtSoftwareX264 => {
            if is_zh { "虚拟显卡（限 4 窗）" } else { "Paravirt (4-Slot)" }
        }
    }
}
