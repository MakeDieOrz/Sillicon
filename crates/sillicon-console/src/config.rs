//! Persistent user configuration & saved host profiles stored atomically as JSON.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sillicon_bus::TouchCompatibilityTier;
use sillicon_proto::AuthMechanism;

use crate::i18n::Language;
use crate::session::{BundleRemapRule, HostProfile};
use crate::theme::StudioThemeMode;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PersistedLanguage {
    ZhCn,
    EnUs,
}

impl From<Language> for PersistedLanguage {
    fn from(value: Language) -> Self {
        match value {
            Language::ZhCn => Self::ZhCn,
            Language::EnUs => Self::EnUs,
        }
    }
}

impl From<PersistedLanguage> for Language {
    fn from(value: PersistedLanguage) -> Self {
        match value {
            PersistedLanguage::ZhCn => Self::ZhCn,
            PersistedLanguage::EnUs => Self::EnUs,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PersistedThemeMode {
    FollowSystem,
    ObsidianDark,
    DaylightStudio,
}

impl From<StudioThemeMode> for PersistedThemeMode {
    fn from(value: StudioThemeMode) -> Self {
        match value {
            StudioThemeMode::FollowSystem => Self::FollowSystem,
            StudioThemeMode::ObsidianDark => Self::ObsidianDark,
            StudioThemeMode::DaylightStudio => Self::DaylightStudio,
        }
    }
}

impl From<PersistedThemeMode> for StudioThemeMode {
    fn from(value: PersistedThemeMode) -> Self {
        match value {
            PersistedThemeMode::FollowSystem => Self::FollowSystem,
            PersistedThemeMode::ObsidianDark => Self::ObsidianDark,
            PersistedThemeMode::DaylightStudio => Self::DaylightStudio,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PersistedQualityMode {
    #[default]
    Auto,
    High444,
    Balanced420,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersistedBundleRule {
    pub bundle_id: String,
    pub label: String,
    pub remap_ctrl_to_cmd: bool,
}

impl From<&BundleRemapRule> for PersistedBundleRule {
    fn from(r: &BundleRemapRule) -> Self {
        Self {
            bundle_id: r.bundle_id.clone(),
            label: r.label.clone(),
            remap_ctrl_to_cmd: r.remap_ctrl_to_cmd,
        }
    }
}

impl From<PersistedBundleRule> for BundleRemapRule {
    fn from(r: PersistedBundleRule) -> Self {
        Self {
            bundle_id: r.bundle_id,
            label: r.label,
            remap_ctrl_to_cmd: r.remap_ctrl_to_cmd,
        }
    }
}

fn default_version() -> u32 {
    1
}

fn default_host_port() -> u16 {
    5950
}

fn default_auth_mech() -> AuthMechanism {
    AuthMechanism::ArdSrpMutual33
}

fn default_touch_tier() -> TouchCompatibilityTier {
    TouchCompatibilityTier::Tier2CgEventGestureSynth
}

fn default_gesture_guard_pt() -> f32 {
    16.0
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PersistedConsoleConfig {
    #[serde(default = "default_version")]
    pub version: u32,
    pub language: Option<PersistedLanguage>,
    pub theme_mode: Option<PersistedThemeMode>,
    pub profiles: Vec<HostProfile>,
    pub selected_profile_id: Option<String>,
    #[serde(default = "default_auth_mech")]
    pub auth_mech: AuthMechanism,
    #[serde(default = "default_host_port")]
    pub host_port: u16,
    pub fixed_pairing_code: Option<String>,
    pub bundle_rules: Vec<PersistedBundleRule>,
    #[serde(default = "default_touch_tier")]
    pub touch_tier: TouchCompatibilityTier,
    #[serde(default = "default_gesture_guard_pt")]
    pub gesture_guard_pt: f32,
    #[serde(default = "default_true")]
    pub clipboard_lazy_pull: bool,
    #[serde(default = "default_true")]
    pub drag_enter_prestage: bool,
    #[serde(default = "default_true")]
    pub virtual_smb_drive: bool,
    #[serde(default = "default_true")]
    pub audio_enabled: bool,
    #[serde(default)]
    pub allow_tcp_fallback: bool,
    #[serde(default)]
    pub headless_virtual_display: bool,
    #[serde(default)]
    pub launch_at_login: bool,
    #[serde(default = "default_true")]
    pub show_in_menu_bar: bool,
    #[serde(default)]
    pub quality_mode: PersistedQualityMode,
    #[serde(default = "default_true")]
    pub remap_ctrl_to_cmd_enabled: bool,
    #[serde(default = "default_true")]
    pub default_other_apps_remap: bool,
}

impl Default for PersistedConsoleConfig {
    fn default() -> Self {
        Self {
            version: default_version(),
            language: None,
            theme_mode: Some(PersistedThemeMode::FollowSystem),
            profiles: Vec::new(),
            selected_profile_id: None,
            auth_mech: default_auth_mech(),
            host_port: default_host_port(),
            fixed_pairing_code: None,
            bundle_rules: Vec::new(),
            touch_tier: default_touch_tier(),
            gesture_guard_pt: default_gesture_guard_pt(),
            clipboard_lazy_pull: true,
            drag_enter_prestage: true,
            virtual_smb_drive: true,
            audio_enabled: true,
            allow_tcp_fallback: false,
            headless_virtual_display: false,
            launch_at_login: false,
            show_in_menu_bar: true,
            quality_mode: PersistedQualityMode::Auto,
            remap_ctrl_to_cmd_enabled: true,
            default_other_apps_remap: true,
        }
    }
}

pub fn default_config_path() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("Sillicon")
                .join("config.json");
        }
    }

    #[cfg(target_os = "windows")]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            return PathBuf::from(appdata).join("Sillicon").join("config.json");
        }
    }

    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
        return PathBuf::from(xdg).join("sillicon").join("config.json");
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home)
            .join(".config")
            .join("sillicon")
            .join("config.json");
    }
    PathBuf::from("sillicon-config.json")
}

impl PersistedConsoleConfig {
    pub fn load_from_path(path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn save_to_path(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        let tmp_path = path.with_extension("json.tmp");
        fs::write(&tmp_path, json.as_bytes())?;
        fs::rename(&tmp_path, path)?;
        Ok(())
    }

    pub fn load_default() -> Self {
        Self::load_from_path(&default_config_path())
    }

    pub fn save_default(&self) -> std::io::Result<()> {
        self.save_to_path(&default_config_path())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sillicon_proto::HostTrack;

    #[test]
    fn roundtrip_save_and_load_preserves_fields() {
        let dir = std::env::temp_dir().join(format!(
            "sillicon-cfg-test-{}-{}",
            std::process::id(),
            sillicon_proto::discovery::unix_now_ms()
        ));
        let path = dir.join("config.json");

        let cfg = PersistedConsoleConfig {
            version: 1,
            language: Some(PersistedLanguage::EnUs),
            theme_mode: Some(PersistedThemeMode::DaylightStudio),
            profiles: vec![HostProfile {
                id: "studio-mac".into(),
                label: "Studio M4 Max".into(),
                address: "192.168.2.50".into(),
                port: 5950,
                username: "sillicon".into(),
                track_hint: HostTrack::AppleSiliconNative,
                is_local_loopback: false,
            }],
            selected_profile_id: Some("studio-mac".into()),
            auth_mech: AuthMechanism::ArdDhKeyExchange36,
            host_port: 5960,
            fixed_pairing_code: Some("123-456".into()),
            bundle_rules: vec![PersistedBundleRule {
                bundle_id: "com.apple.Terminal".into(),
                label: "Terminal".into(),
                remap_ctrl_to_cmd: false,
            }],
            touch_tier: TouchCompatibilityTier::Tier3TrackpadHoverAndStylus,
            gesture_guard_pt: 20.0,
            clipboard_lazy_pull: false,
            drag_enter_prestage: true,
            virtual_smb_drive: false,
            audio_enabled: false,
            allow_tcp_fallback: true,
            headless_virtual_display: true,
            launch_at_login: true,
            show_in_menu_bar: false,
            quality_mode: PersistedQualityMode::High444,
            remap_ctrl_to_cmd_enabled: true,
            default_other_apps_remap: false,
        };

        cfg.save_to_path(&path).expect("save config atomically");
        let loaded = PersistedConsoleConfig::load_from_path(&path);
        assert_eq!(loaded, cfg);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_json_falls_back_to_sane_defaults() {
        let parsed: PersistedConsoleConfig = serde_json::from_str("{}").unwrap();
        assert_eq!(parsed.version, 1);
        assert_eq!(parsed.host_port, 5950);
        assert_eq!(parsed.auth_mech, AuthMechanism::ArdSrpMutual33);
        assert_eq!(parsed.gesture_guard_pt, 16.0);
        assert!(parsed.clipboard_lazy_pull);
        assert!(parsed.drag_enter_prestage);
        assert!(parsed.virtual_smb_drive);
        assert!(parsed.audio_enabled);
        assert!(!parsed.allow_tcp_fallback);
        assert!(!parsed.headless_virtual_display);
        assert_eq!(parsed.theme_mode, Some(PersistedThemeMode::FollowSystem));
        assert!(parsed.show_in_menu_bar);
        assert!(parsed.remap_ctrl_to_cmd_enabled);
    }

    #[test]
    fn legacy_v1_config_without_new_fields_deserializes_cleanly() {
        let legacy = r#"{
            "version": 1,
            "language": "ZhCn",
            "theme_mode": "ObsidianDark",
            "host_port": 5955,
            "audio_enabled": false
        }"#;
        let parsed: PersistedConsoleConfig = serde_json::from_str(legacy).unwrap();
        assert_eq!(parsed.language, Some(PersistedLanguage::ZhCn));
        assert_eq!(parsed.theme_mode, Some(PersistedThemeMode::ObsidianDark));
        assert_eq!(parsed.host_port, 5955);
        assert!(!parsed.audio_enabled);
        assert!(!parsed.allow_tcp_fallback);
        assert_eq!(parsed.quality_mode, PersistedQualityMode::Auto);
        assert!(parsed.remap_ctrl_to_cmd_enabled);
        assert!(parsed.default_other_apps_remap);
    }
}
