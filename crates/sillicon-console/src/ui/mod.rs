pub mod common;
pub mod fluent_view;
pub mod mac_view;

#[cfg(feature = "dev-tools")]
pub mod host_policy;
#[cfg(feature = "dev-tools")]
pub mod slot_inspector;
#[cfg(feature = "dev-tools")]
pub mod telemetry_monitor;

use eframe::egui;
use sillicon_proto::AuthMechanism;
use sillicon_proto::discovery::DiscoveredHost;

use crate::config::{PersistedBundleRule, PersistedConsoleConfig, PersistedQualityMode};
use crate::i18n::{Language, strings_for};
use crate::session::{BundleRemapRule, ConsoleRuntime, ConsoleSharedSnapshot, HostProfile};
#[cfg(target_os = "macos")]
use crate::local_signing::{
    self, LiveCommandExecutor, LocalSigningStatusSnapshot, default_login_keychain_path,
    inspect_status, is_managed_by_homebrew, remove_local_certificate, resign_app,
    resolve_current_app_bundle_path, setup_local_certificate,
};
#[cfg(target_os = "macos")]
use crate::session::detect_local_lan_ipv4;
#[cfg(feature = "dev-tools")]
use crate::theme::StudioPalette;
use crate::theme::{
    PlatformUi, StudioThemeMode, apply_fluent_visuals, apply_mac_visuals, resolve_is_dark,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MainTab {
    ConnectMac,
    #[cfg(target_os = "macos")]
    ShareThisMac,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MacSettingsTab {
    General,
    #[cfg(target_os = "macos")]
    Sharing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewScreen {
    Connect,
    Connected,
    Share,
    Settings,
}

impl PreviewScreen {
    pub fn from_arg(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "connect" => Some(Self::Connect),
            "connected" => Some(Self::Connected),
            "share" | "host" => Some(Self::Share),
            "settings" | "prefs" => Some(Self::Settings),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ConsoleLaunchOptions {
    pub platform_ui: PlatformUi,
    pub demo_mode: bool,
    pub preview_theme: Option<StudioThemeMode>,
    pub preview_screen: Option<PreviewScreen>,
}

#[cfg(target_os = "macos")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalSigningSuccessKind {
    Refreshed,
    Enabled,
    Resigned,
    Removed,
}

#[cfg(target_os = "macos")]
#[derive(Debug)]
pub struct LocalSigningTaskResult {
    pub snapshot: LocalSigningStatusSnapshot,
    pub success_kind: Option<LocalSigningSuccessKind>,
    pub error_msg: Option<String>,
    pub requires_relaunch: bool,
}

/// Main `eframe::App` hosting the redesigned macOS HIG & Windows 11 Fluent 2 UI.
pub struct SilliconConsoleApp {
    pub platform_ui: PlatformUi,
    pub demo_mode: bool,
    pub lang: Language,
    pub active_tab: MainTab,
    pub runtime: ConsoleRuntime,
    pub theme_mode: StudioThemeMode,
    pub quality_mode: PersistedQualityMode,
    pub launch_at_login: bool,
    pub show_in_menu_bar: bool,
    pub remap_ctrl_to_cmd_enabled: bool,
    pub default_other_apps_remap: bool,
    pub profiles: Vec<HostProfile>,
    pub selected_profile_idx: usize,
    pub auth_mech: AuthMechanism,
    pub password_input: String,
    pub host_port_input: u16,
    pub host_password_input: String,
    #[cfg(target_os = "macos")]
    pub lan_ipv4: String,
    #[cfg(target_os = "macos")]
    pub local_computer_name: String,
    pub copied_toast_msg: Option<(String, std::time::Instant)>,
    pub window_search_query: String,
    pub quick_pair_code: String,
    pub focus_quick_pair: bool,

    // Modals & platform-specific UI disclosure state
    pub show_add_address_modal: bool,
    pub add_address_input: String,
    pub add_code_input: String,
    pub add_name_input: String,
    pub add_port_input: u16,
    pub add_advanced_open: bool,
    pub pairing_modal_host: Option<DiscoveredHost>,
    pub show_all_apps_modal: bool,
    pub all_apps_query: String,
    pub show_add_rule_modal: bool,

    // macOS `⌘,` Settings viewport & disclosure
    pub open_macos_settings: bool,
    pub preview_settings_inline: bool,
    pub skip_config_save: bool,
    pub macos_settings_tab: MacSettingsTab,
    pub mac_diag_expanded: bool,

    // macOS Sparkle & Plan C Local Code Signing state
    #[cfg(target_os = "macos")]
    pub sparkle_status: sillicon_desktop_shell::sparkle::SparkleStatus,
    #[cfg(target_os = "macos")]
    pub updates_status_error: Option<String>,
    #[cfg(target_os = "macos")]
    pub local_signing_status: LocalSigningStatusSnapshot,
    #[cfg(target_os = "macos")]
    pub local_signing_busy: bool,
    #[cfg(target_os = "macos")]
    pub local_signing_message: Option<(String, bool)>,
    #[cfg(target_os = "macos")]
    pub local_signing_requires_relaunch: bool,
    #[cfg(target_os = "macos")]
    pub show_remove_local_cert_confirm: bool,
    #[cfg(target_os = "macos")]
    pub local_signing_rx: Option<std::sync::mpsc::Receiver<LocalSigningTaskResult>>,

    // Windows InfoBar & SettingsExpander state
    pub win_infobar_host_id: Option<String>,
    pub win_infobar_dismissed_id: Option<String>,
    pub win_keyboard_expanded: bool,
    pub win_diag_expanded: bool,

    pub app_icon_textures: std::collections::HashMap<String, egui::TextureHandle>,

    // Dev-tools only state (not compiled in default release builds)
    #[cfg(feature = "dev-tools")]
    pub new_window_title: String,
    #[cfg(feature = "dev-tools")]
    pub new_window_bundle: String,
    #[cfg(feature = "dev-tools")]
    pub selected_window_id: Option<u64>,
    #[cfg(feature = "dev-tools")]
    pub wire_log_priority_filter: Option<sillicon_bus::PriorityClass>,
    #[cfg(feature = "dev-tools")]
    pub open_slot_inspector: bool,
    #[cfg(feature = "dev-tools")]
    pub open_telemetry_monitor: bool,
    #[cfg(feature = "dev-tools")]
    pub open_host_policy: bool,

    last_title_lang: Option<Language>,
    last_tick: std::time::Instant,
    last_saved_config: PersistedConsoleConfig,
    config_dirty_since: Option<std::time::Instant>,
}

impl std::fmt::Debug for SilliconConsoleApp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SilliconConsoleApp")
            .field("platform_ui", &self.platform_ui)
            .field("lang", &self.lang)
            .field("active_tab", &self.active_tab)
            .finish()
    }
}

impl SilliconConsoleApp {
    pub fn new(cc: &eframe::CreationContext<'_>, opts: ConsoleLaunchOptions) -> Self {
        crate::fonts::install_cjk_fonts(&cc.egui_ctx);
        let cfg = PersistedConsoleConfig::load_default();
        let lang = cfg
            .language
            .map(Into::into)
            .unwrap_or_else(Language::detect_system);
        let theme_mode = opts.preview_theme.unwrap_or_else(|| {
            cfg.theme_mode
                .map(Into::into)
                .unwrap_or(StudioThemeMode::FollowSystem)
        });

        let mut runtime = ConsoleRuntime::new();
        runtime.touch_tier = cfg.touch_tier;
        runtime.gesture_guard_pt = cfg.gesture_guard_pt.clamp(8.0, 28.0);
        runtime.clipboard_lazy_pull = cfg.clipboard_lazy_pull;
        runtime.drag_enter_prestage = cfg.drag_enter_prestage;
        runtime.virtual_smb_drive = cfg.virtual_smb_drive;
        runtime.audio_enabled = cfg.audio_enabled;
        runtime.allow_tcp_fallback = cfg.allow_tcp_fallback;
        runtime.headless_virtual_display = cfg.headless_virtual_display;
        if !cfg.bundle_rules.is_empty() {
            runtime.bundle_rules = cfg
                .bundle_rules
                .iter()
                .cloned()
                .map(BundleRemapRule::from)
                .collect();
        }

        #[cfg(feature = "dev-tools")]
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

        let show_demo = opts.demo_mode || cfg!(feature = "dev-tools");
        let is_preview = opts.preview_screen.is_some();
        let mut profiles: Vec<HostProfile> = if is_preview && opts.demo_mode {
            vec![
                HostProfile {
                    id: "demo-mac-studio".into(),
                    label: "Mac Studio".into(),
                    address: "192.168.1.24".into(),
                    port: 5950,
                    username: "sillicon".into(),
                    track_hint: sillicon_proto::HostTrack::AppleSiliconNative,
                    is_local_loopback: false,
                },
                HostProfile {
                    id: "demo-macbook-pro".into(),
                    label: "MacBook Pro".into(),
                    address: "192.168.1.48".into(),
                    port: 5950,
                    username: "sillicon".into(),
                    track_hint: sillicon_proto::HostTrack::AppleSiliconNative,
                    is_local_loopback: false,
                },
            ]
        } else {
            cfg.profiles
                .into_iter()
                .filter(|p| !p.is_local_loopback || show_demo)
                .collect()
        };
        if show_demo && !is_preview && !profiles.iter().any(|p| p.is_local_loopback) {
            let defaults = HostProfile::default_profiles(lang);
            if let Some(loop_prof) = defaults.into_iter().find(|p| p.is_local_loopback) {
                profiles.insert(0, loop_prof);
            }
        }

        let selected_profile_idx = if is_preview && opts.demo_mode {
            0
        } else {
            cfg.selected_profile_id
                .as_deref()
                .and_then(|id| profiles.iter().position(|p| p.id == id))
                .or_else(|| profiles.iter().position(|p| !p.is_local_loopback))
                .unwrap_or(0)
        };

        #[cfg(target_os = "macos")]
        let (sparkle_status, initial_app_path) = {
            let app_path = resolve_current_app_bundle_path();
            let managed_by_brew = is_managed_by_homebrew(&app_path);
            let start_sparkle = !opts.demo_mode && opts.preview_screen.is_none();
            let status = sillicon_desktop_shell::sparkle::init(start_sparkle, managed_by_brew);
            (status, app_path)
        };

        let mut app = Self {
            platform_ui: opts.platform_ui,
            demo_mode: opts.demo_mode,
            lang,
            active_tab: MainTab::ConnectMac,
            runtime,
            theme_mode,
            quality_mode: cfg.quality_mode,
            launch_at_login: cfg.launch_at_login,
            show_in_menu_bar: cfg.show_in_menu_bar,
            remap_ctrl_to_cmd_enabled: cfg.remap_ctrl_to_cmd_enabled,
            default_other_apps_remap: cfg.default_other_apps_remap,
            profiles,
            selected_profile_idx,
            auth_mech: cfg.auth_mech,
            password_input: String::new(),
            host_port_input,
            host_password_input: initial_code,
            #[cfg(target_os = "macos")]
            lan_ipv4: detect_local_lan_ipv4(),
            #[cfg(target_os = "macos")]
            local_computer_name: common::detect_local_computer_name(),
            copied_toast_msg: None,
            window_search_query: String::new(),
            quick_pair_code: String::new(),
            focus_quick_pair: false,

            show_add_address_modal: false,
            add_address_input: String::new(),
            add_code_input: String::new(),
            add_name_input: String::new(),
            add_port_input: 5950,
            add_advanced_open: false,
            pairing_modal_host: None,
            show_all_apps_modal: false,
            all_apps_query: String::new(),
            show_add_rule_modal: false,

            open_macos_settings: false,
            preview_settings_inline: false,
            skip_config_save: opts.demo_mode || opts.preview_screen.is_some() || opts.preview_theme.is_some(),
            macos_settings_tab: MacSettingsTab::General,
            mac_diag_expanded: false,

            #[cfg(target_os = "macos")]
            sparkle_status,
            #[cfg(target_os = "macos")]
            updates_status_error: None,
            #[cfg(target_os = "macos")]
            local_signing_status: LocalSigningStatusSnapshot {
                app_path: initial_app_path,
                ..LocalSigningStatusSnapshot::default()
            },
            #[cfg(target_os = "macos")]
            local_signing_busy: false,
            #[cfg(target_os = "macos")]
            local_signing_message: None,
            #[cfg(target_os = "macos")]
            local_signing_requires_relaunch: false,
            #[cfg(target_os = "macos")]
            show_remove_local_cert_confirm: false,
            #[cfg(target_os = "macos")]
            local_signing_rx: None,

            win_infobar_host_id: None,
            win_infobar_dismissed_id: None,
            win_keyboard_expanded: true,
            win_diag_expanded: false,

            app_icon_textures: std::collections::HashMap::new(),

            #[cfg(feature = "dev-tools")]
            new_window_title: "Xcode 27 — Sillicon".into(),
            #[cfg(feature = "dev-tools")]
            new_window_bundle: "com.apple.dt.Xcode".into(),
            #[cfg(feature = "dev-tools")]
            selected_window_id: first_wid,
            #[cfg(feature = "dev-tools")]
            wire_log_priority_filter: None,
            #[cfg(feature = "dev-tools")]
            open_slot_inspector: false,
            #[cfg(feature = "dev-tools")]
            open_telemetry_monitor: false,
            #[cfg(feature = "dev-tools")]
            open_host_policy: false,

            last_title_lang: None,
            last_tick: std::time::Instant::now(),
            last_saved_config: PersistedConsoleConfig::default(),
            config_dirty_since: None,
        };
        app.last_saved_config = app.to_persisted_config();
        if let Some(screen) = opts.preview_screen {
            app.apply_preview_screen(screen);
        }
        #[cfg(target_os = "macos")]
        if !opts.demo_mode && opts.preview_screen.is_none() {
            app.refresh_local_signing_status();
        }
        app
    }

    fn apply_preview_screen(&mut self, screen: PreviewScreen) {
        use std::net::{IpAddr, Ipv4Addr};
        use sillicon_proto::discovery::HostDiscoveryBeacon;
        use sillicon_proto::{HostTrack, NegotiatedMediaProfile, NegotiatedVideoCodec};
        use sillicon_wm::RectPt;

        let nearby_mba = DiscoveredHost {
            beacon: HostDiscoveryBeacon::new(
                "demo-mba-01",
                "MacBook Air",
                "arm64",
                HostTrack::AppleSiliconNative,
                5950,
                5951,
                true,
            ),
            source_ip: IpAddr::V4(Ipv4Addr::new(192, 168, 1, 56)),
            seen_at_ms: 0,
        };

        if matches!(screen, PreviewScreen::Connected | PreviewScreen::Settings | PreviewScreen::Share)
        {
            self.runtime.windows = vec![
                crate::session::ManagedRemoteWindow {
                    window_id: 2001,
                    bundle_id: "com.apple.dt.Xcode".into(),
                    title: "sillicon — hub.rs".into(),
                    bounds_pt: RectPt { x: 80.0, y: 80.0, width: 1080.0, height: 720.0 },
                    fake_minimized: false,
                    seamless_spawned: true,
                    hit_rects: crate::session::default_hit_rects(),
                },
                crate::session::ManagedRemoteWindow {
                    window_id: 2002,
                    bundle_id: "com.apple.Safari".into(),
                    title: "Apple Developer Documentation".into(),
                    bounds_pt: RectPt { x: 120.0, y: 100.0, width: 1020.0, height: 680.0 },
                    fake_minimized: false,
                    seamless_spawned: true,
                    hit_rects: crate::session::default_hit_rects(),
                },
                crate::session::ManagedRemoteWindow {
                    window_id: 2003,
                    bundle_id: "com.apple.Notes".into(),
                    title: "发布清单".into(),
                    bounds_pt: RectPt { x: 160.0, y: 120.0, width: 780.0, height: 560.0 },
                    fake_minimized: false,
                    seamless_spawned: true,
                    hit_rects: crate::session::default_hit_rects(),
                },
                crate::session::ManagedRemoteWindow {
                    window_id: 2004,
                    bundle_id: "com.apple.Terminal".into(),
                    title: "zsh — 120×36".into(),
                    bounds_pt: RectPt { x: 200.0, y: 140.0, width: 740.0, height: 480.0 },
                    fake_minimized: false,
                    seamless_spawned: false,
                    hit_rects: crate::session::default_hit_rects(),
                },
                crate::session::ManagedRemoteWindow {
                    window_id: 2005,
                    bundle_id: "com.apple.mail".into(),
                    title: "收件箱".into(),
                    bounds_pt: RectPt { x: 240.0, y: 160.0, width: 900.0, height: 600.0 },
                    fake_minimized: false,
                    seamless_spawned: false,
                    hit_rects: crate::session::default_hit_rects(),
                },
            ];
            let mut s = self.runtime.shared.blocking_lock();
            s.connected = true;
            s.connected_remote_addr = Some("192.168.1.24:5950".into());
            s.live_quic_rtt_ms = if self.platform_ui == PlatformUi::Windows { 12.0 } else { 8.0 };
            s.negotiated_profile = Some(NegotiatedMediaProfile {
                video_codec: NegotiatedVideoCodec::HevcRext444_10Bit,
                max_virtual_displays: 2,
                paravirt_single_canvas_lock: false,
                audio_pt: 101,
            });
            s.discovered_hosts = vec![nearby_mba.clone()];
            s.host_accessibility_trusted = true;
            s.host_screen_recording_trusted = true;
            s.host_server_running = screen == PreviewScreen::Share;
            s.host_connected_clients = if screen == PreviewScreen::Share { 1 } else { 0 };
        }

        match screen {
            PreviewScreen::Connect => {}
            PreviewScreen::Connected => {
                self.active_tab = MainTab::ConnectMac;
                if self.platform_ui == PlatformUi::Windows {
                    self.win_infobar_host_id = Some(nearby_mba.beacon.host_id);
                    self.quick_pair_code = "48291".into();
                }
            }
            PreviewScreen::Share => {
                self.host_password_input = "482-913".into();
                #[cfg(target_os = "macos")]
                {
                    self.active_tab = MainTab::ShareThisMac;
                }
            }
            PreviewScreen::Settings => {
                if self.platform_ui == PlatformUi::MacOs {
                    self.preview_settings_inline = true;
                    self.mac_diag_expanded = true;
                } else {
                    self.active_tab = MainTab::Settings;
                    self.win_keyboard_expanded = true;
                    self.win_diag_expanded = false;
                }
            }
        }
    }

    pub fn visible_profile_indices(&self) -> Vec<usize> {
        let show_demo = self.demo_mode || cfg!(feature = "dev-tools");
        self.profiles
            .iter()
            .enumerate()
            .filter(|(_, p)| !p.is_local_loopback || show_demo)
            .map(|(i, _)| i)
            .collect()
    }

    pub fn current_selected_profile(&self) -> Option<&HostProfile> {
        let show_demo = self.demo_mode || cfg!(feature = "dev-tools");
        self.profiles
            .get(self.selected_profile_idx)
            .filter(|p| !p.is_local_loopback || show_demo)
            .or_else(|| {
                self.profiles
                    .iter()
                    .find(|p| !p.is_local_loopback || show_demo)
            })
    }

    pub fn active_mac_display_name(&self, snap: &ConsoleSharedSnapshot) -> String {
        if let Some(p) = self.current_selected_profile() {
            return p.label.clone();
        }
        if let Some(addr) = &snap.connected_remote_addr {
            return addr.clone();
        }
        "Sillicon".to_owned()
    }

    pub fn open_add_address_sheet(&mut self) {
        self.show_add_address_modal = true;
        self.add_address_input.clear();
        self.add_code_input.clear();
        self.add_name_input.clear();
        self.add_port_input = 5950;
        self.add_advanced_open = false;
    }

    pub fn submit_add_by_address(&mut self) {
        let raw_addr = self.add_address_input.trim();
        if raw_addr.is_empty() {
            return;
        }
        let (addr, port) =
            crate::session::normalize_host_and_port(raw_addr, self.add_port_input.max(1));
        let label = if self.add_name_input.trim().is_empty() {
            addr.clone()
        } else {
            self.add_name_input.trim().to_owned()
        };
        let id = format!("manual-{addr}-{port}");
        let prof = if let Some(pos) = self.profiles.iter().position(|p| p.id == id) {
            self.profiles[pos].label = label;
            self.profiles[pos].address = addr;
            self.profiles[pos].port = port;
            self.selected_profile_idx = pos;
            self.profiles[pos].clone()
        } else {
            let p = HostProfile {
                id,
                label,
                address: addr,
                port,
                username: "sillicon".into(),
                track_hint: sillicon_proto::HostTrack::AppleSiliconNative,
                is_local_loopback: false,
            };
            self.profiles.push(p.clone());
            self.selected_profile_idx = self.profiles.len() - 1;
            p
        };
        self.active_tab = MainTab::ConnectMac;
        let code = self.add_code_input.trim().to_owned();
        self.password_input = code.clone();
        self.show_add_address_modal = false;
        if !code.is_empty() {
            self.runtime.connect_session(&prof, self.auth_mech, &code);
        }
    }

    pub fn remove_profile(&mut self, idx: usize) {
        if idx < self.profiles.len() {
            self.profiles.remove(idx);
            if self.selected_profile_idx >= self.profiles.len() {
                self.selected_profile_idx = self.profiles.len().saturating_sub(1);
            }
        }
    }

    pub fn to_persisted_config(&self) -> PersistedConsoleConfig {
        PersistedConsoleConfig {
            version: 1,
            language: Some(self.lang.into()),
            theme_mode: Some(self.theme_mode.into()),
            profiles: self
                .profiles
                .iter()
                .filter(|p| !p.is_local_loopback)
                .cloned()
                .collect(),
            selected_profile_id: self
                .current_selected_profile()
                .filter(|p| !p.is_local_loopback)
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
            allow_tcp_fallback: self.runtime.allow_tcp_fallback,
            headless_virtual_display: self.runtime.headless_virtual_display,
            launch_at_login: self.launch_at_login,
            show_in_menu_bar: self.show_in_menu_bar,
            quality_mode: self.quality_mode,
            remap_ctrl_to_cmd_enabled: self.remap_ctrl_to_cmd_enabled,
            default_other_apps_remap: self.default_other_apps_remap,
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
                    "本机演示 (Demo)".into()
                } else {
                    "Local Demo".into()
                };
            }
        }
    }

    /// Inserts or updates a saved profile for an auto-discovered LAN Mac and selects it.
    pub fn upsert_discovered_profile(&mut self, d: &DiscoveredHost) -> HostProfile {
        let ip_str = d.source_ip.to_string();
        let host_id = format!("lan-{}", d.beacon.host_id);
        let profile = if let Some(pos) = self.profiles.iter().position(|p| p.id == host_id) {
            self.profiles[pos].label = d.beacon.host_name.clone();
            self.profiles[pos].address = ip_str;
            self.profiles[pos].port = d.beacon.tcp_port;
            self.profiles[pos].track_hint = d.beacon.host_track;
            self.selected_profile_idx = pos;
            self.profiles[pos].clone()
        } else {
            let p = HostProfile {
                id: host_id,
                label: d.beacon.host_name.clone(),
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

    #[cfg(target_os = "macos")]
    fn spawn_local_signing_task(
        &mut self,
        work: impl FnOnce(&str, &str) -> Result<LocalSigningSuccessKind, local_signing::LocalSigningError>
            + Send
            + 'static,
    ) {
        if self.local_signing_busy {
            return;
        }
        self.local_signing_busy = true;
        let app_path = resolve_current_app_bundle_path();
        let keychain = default_login_keychain_path();
        let (tx, rx) = std::sync::mpsc::channel();
        self.local_signing_rx = Some(rx);
        std::thread::spawn(move || {
            let exec = LiveCommandExecutor;
            let outcome = work(&app_path, &keychain);
            let snapshot = inspect_status(&app_path, Some(&keychain), true, &exec);
            let msg = match outcome {
                Ok(kind) => LocalSigningTaskResult {
                    requires_relaunch: matches!(
                        kind,
                        LocalSigningSuccessKind::Enabled | LocalSigningSuccessKind::Resigned
                    ) && snapshot.is_app_signed_with_local_cert,
                    snapshot,
                    success_kind: Some(kind),
                    error_msg: None,
                },
                Err(err) => LocalSigningTaskResult {
                    snapshot,
                    success_kind: None,
                    error_msg: Some(err.to_string()),
                    requires_relaunch: false,
                },
            };
            let _ = tx.send(msg);
        });
    }

    #[cfg(target_os = "macos")]
    pub fn refresh_local_signing_status(&mut self) {
        self.spawn_local_signing_task(|_, _| Ok(LocalSigningSuccessKind::Refreshed));
    }

    #[cfg(target_os = "macos")]
    pub fn trigger_local_signing_setup(&mut self) {
        self.local_signing_message = None;
        self.spawn_local_signing_task(|app_path, keychain| {
            let exec = LiveCommandExecutor;
            let id = setup_local_certificate(keychain, true, &exec)?;
            if std::path::Path::new(app_path).exists() {
                resign_app(app_path, Some(&id.sha1), Some(keychain), &exec)?;
            }
            Ok(LocalSigningSuccessKind::Enabled)
        });
    }

    #[cfg(target_os = "macos")]
    pub fn trigger_local_signing_apply(&mut self) {
        self.local_signing_message = None;
        self.spawn_local_signing_task(|app_path, keychain| {
            let exec = LiveCommandExecutor;
            resign_app(app_path, None, Some(keychain), &exec)?;
            Ok(LocalSigningSuccessKind::Resigned)
        });
    }

    #[cfg(target_os = "macos")]
    pub fn trigger_local_signing_remove(&mut self) {
        self.local_signing_message = None;
        self.spawn_local_signing_task(|_, keychain| {
            let exec = LiveCommandExecutor;
            remove_local_certificate(keychain, &exec)?;
            Ok(LocalSigningSuccessKind::Removed)
        });
    }

    #[cfg(target_os = "macos")]
    fn poll_local_signing_task(&mut self, t: &crate::i18n::I18n) {
        let Some(rx) = &self.local_signing_rx else {
            return;
        };
        match rx.try_recv() {
            Ok(res) => {
                self.local_signing_rx = None;
                self.local_signing_busy = false;
                self.local_signing_status = res.snapshot;
                if let Some(err) = res.error_msg {
                    self.local_signing_message = Some((err, true));
                    self.local_signing_requires_relaunch = false;
                } else if let Some(kind) = res.success_kind {
                    match kind {
                        LocalSigningSuccessKind::Refreshed => {}
                        LocalSigningSuccessKind::Enabled => {
                            self.local_signing_message =
                                Some((t.local_sign_msg_enabled.to_owned(), false));
                            self.local_signing_requires_relaunch = res.requires_relaunch;
                        }
                        LocalSigningSuccessKind::Resigned => {
                            self.local_signing_message =
                                Some((t.local_sign_msg_resigned.to_owned(), false));
                            self.local_signing_requires_relaunch = res.requires_relaunch;
                        }
                        LocalSigningSuccessKind::Removed => {
                            self.local_signing_message =
                                Some((t.local_sign_msg_removed.to_owned(), false));
                            self.local_signing_requires_relaunch = false;
                        }
                    }
                }
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.local_signing_rx = None;
                self.local_signing_busy = false;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
    }
}

impl Drop for SilliconConsoleApp {
    fn drop(&mut self) {
        if self.skip_config_save {
            return;
        }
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

        let t = strings_for(self.lang, self.platform_ui);
        #[cfg(target_os = "macos")]
        {
            self.poll_local_signing_task(t);
            if self.open_macos_settings && !self.demo_mode {
                self.sparkle_status = sillicon_desktop_shell::sparkle::status();
            }
        }
        if self.last_title_lang != Some(self.lang) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(t.win_hub_title.to_owned()));
            self.last_title_lang = Some(self.lang);
        }

        // Standard macOS `⌘,` opens the separate Settings viewport
        if self.platform_ui == PlatformUi::MacOs
            && ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Comma))
        {
            self.open_macos_settings = true;
        }

        let is_dark = resolve_is_dark(ctx, self.theme_mode);
        let snap = self.runtime.snapshot();

        #[cfg(target_os = "macos")]
        let busy_local_sign = self.local_signing_busy;
        #[cfg(not(target_os = "macos"))]
        let busy_local_sign = false;

        if snap.connected || self.runtime.viewport_debounce_pending || busy_local_sign {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }

        match self.platform_ui {
            PlatformUi::MacOs => {
                let tok = apply_mac_visuals(ctx, is_dark);
                mac_view::render_macos_main_window(self, ctx, &tok, &snap, t);

                if self.open_macos_settings {
                    let mut keep_open = true;
                    let vp_id = egui::ViewportId::from_hash_of("sillicon_macos_settings_vp");
                    let builder = egui::ViewportBuilder::default()
                        .with_title(t.win_settings_title)
                        .with_inner_size([520.0, 620.0])
                        .with_min_inner_size([460.0, 500.0]);
                    ctx.show_viewport_immediate(vp_id, builder, |vp_ctx, class| {
                        let vp_tok = apply_mac_visuals(vp_ctx, is_dark);
                        if vp_ctx.input(|i| i.viewport().close_requested()) {
                            keep_open = false;
                        }
                        if class == egui::ViewportClass::Embedded {
                            egui::Window::new(t.win_settings_title)
                                .open(&mut keep_open)
                                .show(vp_ctx, |ui| {
                                    mac_view::render_macos_settings_contents(
                                        self, ui, &vp_tok, &snap, t,
                                    );
                                });
                        } else {
                            let frame = egui::Frame::new()
                                .fill(vp_tok.window_bg)
                                .inner_margin(egui::Margin::ZERO);
                            egui::CentralPanel::default()
                                .frame(frame)
                                .show(vp_ctx, |ui| {
                                    mac_view::render_macos_settings_contents(
                                        self, ui, &vp_tok, &snap, t,
                                    );
                                });
                        }
                    });
                    if !keep_open {
                        self.open_macos_settings = false;
                    }
                }
            }
            PlatformUi::Windows => {
                let tok = apply_fluent_visuals(ctx, is_dark);
                fluent_view::render_fluent_main_window(self, ctx, &tok, &snap, t);
            }
        }

        #[cfg(feature = "dev-tools")]
        render_dev_tools_viewports(self, ctx, is_dark, &snap, t);

        if !self.skip_config_save {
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
}

#[cfg(feature = "dev-tools")]
fn render_dev_tools_viewports(
    app: &mut SilliconConsoleApp,
    ctx: &egui::Context,
    is_dark: bool,
    snap: &ConsoleSharedSnapshot,
    t: &crate::i18n::I18n,
) {
    let pal = StudioPalette::for_dark(is_dark);

    if app.open_slot_inspector {
        let mut keep_open = true;
        let vp_id = egui::ViewportId::from_hash_of("sillicon_slot_topology_inspector");
        let builder = egui::ViewportBuilder::default()
            .with_title(t.win_slot_title)
            .with_inner_size([920.0, 680.0])
            .with_min_inner_size([680.0, 500.0]);
        ctx.show_viewport_immediate(vp_id, builder, |vp_ctx, class| {
            let _ = apply_mac_visuals(vp_ctx, is_dark);
            if vp_ctx.input(|i| i.viewport().close_requested()) {
                keep_open = false;
            }
            if class == egui::ViewportClass::Embedded {
                egui::Window::new(t.win_slot_title)
                    .open(&mut keep_open)
                    .show(vp_ctx, |ui| {
                        slot_inspector::render_contents(app, ui, &pal, snap, t);
                    });
            } else {
                egui::CentralPanel::default().show(vp_ctx, |ui| {
                    slot_inspector::render_contents(app, ui, &pal, snap, t);
                });
            }
        });
        if !keep_open {
            app.open_slot_inspector = false;
        }
    }

    if app.open_telemetry_monitor {
        let mut keep_open = true;
        let vp_id = egui::ViewportId::from_hash_of("sillicon_quic_vram_monitor");
        let builder = egui::ViewportBuilder::default()
            .with_title(t.win_telemetry_title)
            .with_inner_size([840.0, 620.0])
            .with_min_inner_size([620.0, 440.0]);
        ctx.show_viewport_immediate(vp_id, builder, |vp_ctx, class| {
            let _ = apply_mac_visuals(vp_ctx, is_dark);
            if vp_ctx.input(|i| i.viewport().close_requested()) {
                keep_open = false;
            }
            if class == egui::ViewportClass::Embedded {
                egui::Window::new(t.win_telemetry_title)
                    .open(&mut keep_open)
                    .show(vp_ctx, |ui| {
                        telemetry_monitor::render_contents(app, ui, &pal, snap, t);
                    });
            } else {
                egui::CentralPanel::default().show(vp_ctx, |ui| {
                    telemetry_monitor::render_contents(app, ui, &pal, snap, t);
                });
            }
        });
        if !keep_open {
            app.open_telemetry_monitor = false;
        }
    }

    if app.open_host_policy {
        let mut keep_open = true;
        let vp_id = egui::ViewportId::from_hash_of("sillicon_host_input_policy");
        let builder = egui::ViewportBuilder::default()
            .with_title(t.win_policy_title)
            .with_inner_size([780.0, 600.0])
            .with_min_inner_size([580.0, 440.0]);
        ctx.show_viewport_immediate(vp_id, builder, |vp_ctx, class| {
            let _ = apply_mac_visuals(vp_ctx, is_dark);
            if vp_ctx.input(|i| i.viewport().close_requested()) {
                keep_open = false;
            }
            if class == egui::ViewportClass::Embedded {
                egui::Window::new(t.win_policy_title)
                    .open(&mut keep_open)
                    .show(vp_ctx, |ui| {
                        host_policy::render_contents(app, ui, &pal, snap, t);
                    });
            } else {
                egui::CentralPanel::default().show(vp_ctx, |ui| {
                    host_policy::render_contents(app, ui, &pal, snap, t);
                });
            }
        });
        if !keep_open {
            app.open_host_policy = false;
        }
    }
}
