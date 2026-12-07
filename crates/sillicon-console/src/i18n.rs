//! Complete Simplified Chinese (`ZhCn`) & English (`EnUs`) i18n localization layer
//! with platform-authentic macOS vs Windows terminology.

#[cfg(target_os = "macos")]
use std::process::Command;

use crate::theme::PlatformUi;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    ZhCn,
    EnUs,
}

impl Language {
    pub fn detect_system() -> Self {
        for var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
            if let Ok(val) = std::env::var(var)
                && val.to_ascii_lowercase().starts_with("zh")
            {
                return Self::ZhCn;
            }
        }

        #[cfg(target_os = "macos")]
        {
            if let Ok(out) = Command::new("defaults")
                .args(["read", "-g", "AppleLanguages"])
                .output()
                && out.status.success()
            {
                let text = String::from_utf8_lossy(&out.stdout).to_ascii_lowercase();
                if text.contains("zh") {
                    return Self::ZhCn;
                }
            }
        }

        #[cfg(target_os = "windows")]
        {
            #[link(name = "kernel32")]
            unsafe extern "system" {
                fn GetUserDefaultUILanguage() -> u16;
            }
            // SAFETY: Win32 `GetUserDefaultUILanguage` takes no arguments and returns a LANGID.
            let lang_id = unsafe { GetUserDefaultUILanguage() };
            if (lang_id & 0x03FF) == 0x0004 {
                return Self::ZhCn;
            }
        }

        Self::EnUs
    }
}

#[derive(Debug, Clone, Copy)]
pub struct I18n {
    // Window titles
    pub win_hub_title: &'static str,
    pub win_settings_title: &'static str,

    // Sidebar / NavigationView
    pub nav_my_macs: &'static str,
    pub nav_nearby: &'static str,
    pub nav_add_by_address: &'static str,
    pub nav_settings: &'static str,
    pub status_connected: &'static str,
    pub status_offline: &'static str,
    pub action_pair: &'static str,
    pub action_connect: &'static str,
    pub action_disconnect: &'static str,
    pub action_cancel: &'static str,
    pub action_remove: &'static str,

    // Empty / Add-by-address / Pairing
    pub empty_no_macs: &'static str,
    pub add_sheet_title: &'static str,
    pub field_address: &'static str,
    pub field_pairing_code: &'static str,
    pub field_name_optional: &'static str,
    pub field_port: &'static str,
    pub disclosure_advanced: &'static str,
    pub pair_sheet_prompt: &'static str,
    pub infobar_found_prefix: &'static str,
    pub infobar_enter_code: &'static str,

    // Remote Windows & Apps page
    pub section_windows: &'static str,
    pub section_windows_hint: &'static str,
    pub section_apps: &'static str,
    pub section_apps_hint: &'static str,
    pub search_windows_placeholder: &'static str,
    pub btn_launch_app: &'static str,
    pub app_all_apps: &'static str,
    pub search_apps_placeholder: &'static str,
    pub no_matching_windows: &'static str,
    pub ctx_hide_keepalive: &'static str,
    pub ctx_restore_window: &'static str,
    pub ctx_close_window: &'static str,
    pub tooltip_audio_on: &'static str,
    pub tooltip_audio_off: &'static str,
    pub tooltip_settings: &'static str,

    // Settings (common + platform-authentic)
    pub settings_tab_general: &'static str,
    pub settings_appearance: &'static str,
    pub theme_auto: &'static str,
    pub theme_light: &'static str,
    pub theme_dark: &'static str,
    pub settings_language: &'static str,
    pub settings_launch_at_login: &'static str,
    pub settings_group_video_audio: &'static str,
    pub settings_quality: &'static str,
    pub quality_auto: &'static str,
    pub quality_444: &'static str,
    pub quality_420: &'static str,
    pub quality_sub_444: &'static str,
    pub quality_sub_420: &'static str,
    pub settings_play_audio: &'static str,
    pub settings_tcp_fallback: &'static str,
    pub settings_tcp_fallback_sub: &'static str,
    pub settings_group_clipboard: &'static str,
    pub settings_sync_clipboard: &'static str,
    pub settings_sync_clipboard_sub: &'static str,
    pub settings_drag_drop: &'static str,
    pub settings_remote_folder: &'static str,

    // Windows Keyboard & Toggle labels
    pub settings_group_keyboard: &'static str,
    pub settings_ctrl_to_cmd: &'static str,
    pub settings_ctrl_to_cmd_sub: &'static str,
    pub rule_keep_ctrl: &'static str,
    pub rule_map_cmd: &'static str,
    pub rule_other_apps: &'static str,
    pub rule_default: &'static str,
    pub btn_add_app_rule: &'static str,
    pub settings_group_about: &'static str,
    pub toggle_on: &'static str,
    pub toggle_off: &'static str,

    // Diagnostics disclosure (6 metrics)
    pub diag_title: &'static str,
    pub diag_not_connected: &'static str,
    pub diag_latency: &'static str,
    pub diag_fps: &'static str,
    pub diag_loss: &'static str,
    pub diag_codec: &'static str,
    pub diag_window_quality: &'static str,
    pub diag_zero_copy: &'static str,
    pub diag_zero_copy_ok: &'static str,
    pub diag_zero_copy_warn: &'static str,
    pub diag_quality_retina: &'static str,
    pub diag_quality_standard: &'static str,
    pub btn_copy_diag: &'static str,
    pub btn_show_logs: &'static str,
    pub toast_copied: &'static str,

    // macOS Host Sharing ("共享此 Mac") — compiled ONLY on macOS!
    #[cfg(target_os = "macos")]
    pub nav_this_mac: &'static str,
    #[cfg(target_os = "macos")]
    pub share_title: &'static str,
    #[cfg(target_os = "macos")]
    pub settings_tab_sharing: &'static str,
    #[cfg(target_os = "macos")]
    pub share_master_label: &'static str,
    #[cfg(target_os = "macos")]
    pub share_status_live: &'static str,
    #[cfg(target_os = "macos")]
    pub share_status_off: &'static str,
    #[cfg(target_os = "macos")]
    pub share_status_needs_perm: &'static str,
    #[cfg(target_os = "macos")]
    pub share_code_section: &'static str,
    #[cfg(target_os = "macos")]
    pub share_code_hint: &'static str,
    #[cfg(target_os = "macos")]
    pub share_connected_section: &'static str,
    #[cfg(target_os = "macos")]
    pub share_waiting_clients: &'static str,
    #[cfg(target_os = "macos")]
    pub share_perm_section: &'static str,
    #[cfg(target_os = "macos")]
    pub perm_ax_label: &'static str,
    #[cfg(target_os = "macos")]
    pub perm_ax_desc: &'static str,
    #[cfg(target_os = "macos")]
    pub perm_sc_label: &'static str,
    #[cfg(target_os = "macos")]
    pub perm_sc_desc: &'static str,
    #[cfg(target_os = "macos")]
    pub perm_granted: &'static str,
    #[cfg(target_os = "macos")]
    pub btn_open_system_settings: &'static str,
    #[cfg(target_os = "macos")]
    pub share_options_section: &'static str,
    #[cfg(target_os = "macos")]
    pub share_headless_vd: &'static str,
    #[cfg(target_os = "macos")]
    pub share_headless_vd_sub: &'static str,
    #[cfg(target_os = "macos")]
    pub share_show_menubar: &'static str,
    #[cfg(target_os = "macos")]
    pub tooltip_copy_code: &'static str,
    #[cfg(target_os = "macos")]
    pub tooltip_regen_code: &'static str,
    #[cfg(target_os = "macos")]
    pub tooltip_refresh_perms: &'static str,
    #[cfg(target_os = "macos")]
    pub share_touch_section: &'static str,

    // macOS Software Updates (Sparkle) & Plan C Local Code Signing
    #[cfg(target_os = "macos")]
    pub updates_group: &'static str,
    #[cfg(target_os = "macos")]
    pub updates_auto_check: &'static str,
    #[cfg(target_os = "macos")]
    pub updates_status_sparkle_ok: &'static str,
    #[cfg(target_os = "macos")]
    pub updates_status_homebrew: &'static str,
    #[cfg(target_os = "macos")]
    pub updates_status_adhoc: &'static str,
    #[cfg(target_os = "macos")]
    pub updates_btn_check: &'static str,
    #[cfg(target_os = "macos")]
    pub updates_homebrew_hint: &'static str,
    #[cfg(target_os = "macos")]
    pub updates_err_prefix: &'static str,
    #[cfg(target_os = "macos")]
    pub local_sign_group: &'static str,
    #[cfg(target_os = "macos")]
    pub local_sign_status_active: &'static str,
    #[cfg(target_os = "macos")]
    pub local_sign_status_needs_resign: &'static str,
    #[cfg(target_os = "macos")]
    pub local_sign_status_not_configured: &'static str,
    #[cfg(target_os = "macos")]
    pub local_sign_desc: &'static str,
    #[cfg(target_os = "macos")]
    pub local_sign_btn_enable: &'static str,
    #[cfg(target_os = "macos")]
    pub local_sign_btn_resign: &'static str,
    #[cfg(target_os = "macos")]
    pub local_sign_btn_remove: &'static str,
    #[cfg(target_os = "macos")]
    pub local_sign_msg_enabled: &'static str,
    #[cfg(target_os = "macos")]
    pub local_sign_msg_resigned: &'static str,
    #[cfg(target_os = "macos")]
    pub local_sign_msg_removed: &'static str,
    #[cfg(target_os = "macos")]
    pub local_sign_relaunch_hint: &'static str,
    #[cfg(target_os = "macos")]
    pub local_sign_remove_title: &'static str,
    #[cfg(target_os = "macos")]
    pub local_sign_remove_body: &'static str,
    #[cfg(target_os = "macos")]
    pub local_sign_remove_confirm: &'static str,

    // Dev-tools only strings (not compiled in release builds)
    #[cfg(feature = "dev-tools")]
    pub win_slot_title: &'static str,
    #[cfg(feature = "dev-tools")]
    pub win_telemetry_title: &'static str,
    #[cfg(feature = "dev-tools")]
    pub win_policy_title: &'static str,
    #[cfg(feature = "dev-tools")]
    pub dev_tools_heading: &'static str,
    #[cfg(feature = "dev-tools")]
    pub btn_win_topology: &'static str,
    #[cfg(feature = "dev-tools")]
    pub btn_win_telemetry: &'static str,
    #[cfg(feature = "dev-tools")]
    pub btn_win_policy: &'static str,
    #[cfg(feature = "dev-tools")]
    pub topo_heading: &'static str,
    #[cfg(feature = "dev-tools")]
    pub topo_explain: &'static str,
    #[cfg(feature = "dev-tools")]
    pub topo_display_prefix: &'static str,
    #[cfg(feature = "dev-tools")]
    pub topo_52pt_heading: &'static str,
    #[cfg(feature = "dev-tools")]
    pub topo_52pt_explain: &'static str,
    #[cfg(feature = "dev-tools")]
    pub topo_advanced_lab: &'static str,
    #[cfg(feature = "dev-tools")]
    pub btn_add_sim_window: &'static str,
    #[cfg(feature = "dev-tools")]
    pub btn_add_overflow_popup: &'static str,
    #[cfg(feature = "dev-tools")]
    pub duo_lab_heading: &'static str,
    #[cfg(feature = "dev-tools")]
    pub duo_lab_note: &'static str,
    #[cfg(feature = "dev-tools")]
    pub tel_heading: &'static str,
    #[cfg(feature = "dev-tools")]
    pub tel_zero_copy_ok: &'static str,
    #[cfg(feature = "dev-tools")]
    pub btn_inject_burst: &'static str,
    #[cfg(feature = "dev-tools")]
    pub tel_vram_card: &'static str,
    #[cfg(feature = "dev-tools")]
    pub tel_quic_card: &'static str,
    #[cfg(feature = "dev-tools")]
    pub tel_wire_log: &'static str,
    #[cfg(feature = "dev-tools")]
    pub tel_filter_all: &'static str,
    #[cfg(feature = "dev-tools")]
    pub tel_live_rtt: &'static str,
    #[cfg(feature = "dev-tools")]
    pub pol_general_heading: &'static str,
    #[cfg(feature = "dev-tools")]
    pub pol_language_label: &'static str,
    #[cfg(feature = "dev-tools")]
    pub pol_theme_label: &'static str,
    #[cfg(feature = "dev-tools")]
    pub pol_daemon_heading: &'static str,
    #[cfg(feature = "dev-tools")]
    pub btn_reprobe_agent: &'static str,
    #[cfg(feature = "dev-tools")]
    pub pol_keymap_heading: &'static str,
    #[cfg(feature = "dev-tools")]
    pub pol_keymap_desc: &'static str,
    #[cfg(feature = "dev-tools")]
    pub pol_touch_heading: &'static str,
    #[cfg(feature = "dev-tools")]
    pub touch_driverkit_connected: &'static str,
    #[cfg(feature = "dev-tools")]
    pub touch_driverkit_fallback: &'static str,
    #[cfg(feature = "dev-tools")]
    pub pol_bridge_heading: &'static str,
    #[cfg(feature = "dev-tools")]
    pub dev_perm_granted: &'static str,
    #[cfg(feature = "dev-tools")]
    pub dev_perm_missing: &'static str,
}

const ZH_CN_MAC: I18n = I18n {
    win_hub_title: "Sillicon",
    win_settings_title: "设置",

    nav_my_macs: "我的 Mac",
    nav_nearby: "附近",
    nav_add_by_address: "按地址添加…",
    nav_settings: "设置",
    status_connected: "已连接",
    status_offline: "离线",
    action_pair: "配对",
    action_connect: "连接",
    action_disconnect: "断开",
    action_cancel: "取消",
    action_remove: "移除",

    empty_no_macs: "未发现附近的 Mac",
    add_sheet_title: "按地址添加 Mac",
    field_address: "地址",
    field_pairing_code: "配对码",
    field_name_optional: "名称",
    field_port: "端口",
    disclosure_advanced: "高级",
    pair_sheet_prompt: "输入屏幕上的 6 位配对码",
    infobar_found_prefix: "发现",
    infobar_enter_code: "输入其屏幕上的配对码",

    section_windows: "窗口",
    section_windows_hint: "打开后作为本机独立窗口显示",
    section_apps: "应用",
    section_apps_hint: "点按即可在本机打开",
    search_windows_placeholder: "搜索窗口",
    btn_launch_app: "启动应用",
    app_all_apps: "全部应用",
    search_apps_placeholder: "搜索应用…",
    no_matching_windows: "没有匹配的窗口",
    ctx_hide_keepalive: "隐藏（后台保活）",
    ctx_restore_window: "恢复显示",
    ctx_close_window: "关闭窗口",
    tooltip_audio_on: "远程声音已开启",
    tooltip_audio_off: "远程声音已静音",
    tooltip_settings: "设置 (⌘,)",

    settings_tab_general: "通用",
    settings_appearance: "外观",
    theme_auto: "自动",
    theme_light: "浅色",
    theme_dark: "深色",
    settings_language: "语言",
    settings_launch_at_login: "登录时打开",
    settings_group_video_audio: "画面与声音",
    settings_quality: "画质",
    quality_auto: "自动",
    quality_444: "4:4:4 原画",
    quality_420: "4:2:0 流畅",
    quality_sub_444: "本机支持 4:4:4 原画硬件解码",
    quality_sub_420: "使用 4:2:0 硬件解码",
    settings_play_audio: "播放远程 Mac 的声音",
    settings_tcp_fallback: "允许加密 TCP 回退",
    settings_tcp_fallback_sub: "UDP/QUIC 不通时自动复用 TCP 5950（适配代理与防火墙）",
    settings_group_clipboard: "剪贴板与文件",
    settings_sync_clipboard: "同步剪贴板",
    settings_sync_clipboard_sub: "文本、图片与文件",
    settings_drag_drop: "拖放传输文件",
    settings_remote_folder: "在访达中显示远程文件夹",

    settings_group_keyboard: "键盘",
    settings_ctrl_to_cmd: "Ctrl 映射为 ⌘ Command",
    settings_ctrl_to_cmd_sub: "在 Mac 应用中沿用 Windows 快捷键习惯",
    rule_keep_ctrl: "保留 Ctrl",
    rule_map_cmd: "映射为 ⌘",
    rule_other_apps: "其他应用",
    rule_default: "默认规则",
    btn_add_app_rule: "+ 添加应用",
    settings_group_about: "关于",
    toggle_on: "开",
    toggle_off: "关",

    diag_title: "诊断",
    diag_not_connected: "未连接",
    diag_latency: "延迟",
    diag_fps: "帧率",
    diag_loss: "丢包",
    diag_codec: "编码",
    diag_window_quality: "窗口画质",
    diag_zero_copy: "显存零拷贝",
    diag_zero_copy_ok: "正常",
    diag_zero_copy_warn: "回退",
    diag_quality_retina: "Retina",
    diag_quality_standard: "标准",
    btn_copy_diag: "拷贝诊断信息",
    btn_show_logs: "显示日志…",
    toast_copied: "已拷贝",

    #[cfg(target_os = "macos")]
    nav_this_mac: "本机",
    #[cfg(target_os = "macos")]
    share_title: "共享此 Mac",
    #[cfg(target_os = "macos")]
    settings_tab_sharing: "共享",
    #[cfg(target_os = "macos")]
    share_master_label: "允许其他设备连接此 Mac",
    #[cfg(target_os = "macos")]
    share_status_live: "共享中",
    #[cfg(target_os = "macos")]
    share_status_off: "已关闭",
    #[cfg(target_os = "macos")]
    share_status_needs_perm: "需要权限",
    #[cfg(target_os = "macos")]
    share_code_section: "配对码",
    #[cfg(target_os = "macos")]
    share_code_hint: "在 Windows 或另一台 Mac 上输入",
    #[cfg(target_os = "macos")]
    share_connected_section: "已连接",
    #[cfg(target_os = "macos")]
    share_waiting_clients: "等待其他设备连接",
    #[cfg(target_os = "macos")]
    share_perm_section: "权限",
    #[cfg(target_os = "macos")]
    perm_ax_label: "辅助功能",
    #[cfg(target_os = "macos")]
    perm_ax_desc: "控制窗口与键鼠输入",
    #[cfg(target_os = "macos")]
    perm_sc_label: "屏幕录制",
    #[cfg(target_os = "macos")]
    perm_sc_desc: "捕获应用窗口画面",
    #[cfg(target_os = "macos")]
    perm_granted: "已允许",
    #[cfg(target_os = "macos")]
    btn_open_system_settings: "打开设置…",
    #[cfg(target_os = "macos")]
    share_options_section: "选项",
    #[cfg(target_os = "macos")]
    share_headless_vd: "无头虚拟显示器",
    #[cfg(target_os = "macos")]
    share_headless_vd_sub: "合盖或未接显示器时使用",
    #[cfg(target_os = "macos")]
    share_show_menubar: "在菜单栏中显示",
    #[cfg(target_os = "macos")]
    tooltip_copy_code: "拷贝",
    #[cfg(target_os = "macos")]
    tooltip_regen_code: "重新生成",
    #[cfg(target_os = "macos")]
    tooltip_refresh_perms: "刷新",
    #[cfg(target_os = "macos")]
    share_touch_section: "触控与高级",

    #[cfg(target_os = "macos")]
    updates_group: "软件更新",
    #[cfg(target_os = "macos")]
    updates_auto_check: "自动检查更新",
    #[cfg(target_os = "macos")]
    updates_status_sparkle_ok: "Sparkle EdDSA 已验证签名可用",
    #[cfg(target_os = "macos")]
    updates_status_homebrew: "由 Homebrew Cask 托管更新（已禁用应用内覆盖）",
    #[cfg(target_os = "macos")]
    updates_status_adhoc: "独立打包构建（可在 DMG Release 后通过 Sparkle 接收更新）",
    #[cfg(target_os = "macos")]
    updates_btn_check: "检查更新…",
    #[cfg(target_os = "macos")]
    updates_homebrew_hint: "终端执行: brew upgrade --cask MakeDieOrz/tap/sillicon",
    #[cfg(target_os = "macos")]
    updates_err_prefix: "无法打开更新检查",
    #[cfg(target_os = "macos")]
    local_sign_group: "本机权限保留签名",
    #[cfg(target_os = "macos")]
    local_sign_status_active: "已启用共用签名证书",
    #[cfg(target_os = "macos")]
    local_sign_status_needs_resign: "证书已就绪，需要重新签名应用",
    #[cfg(target_os = "macos")]
    local_sign_status_not_configured: "未配置（ad-hoc 签名，更新后会重问 TCC 权限）",
    #[cfg(target_os = "macos")]
    local_sign_desc: "与 MacOver 共用本机 MakeDieOrz Local Signer 证书就地重签，更新后保留屏幕录制与辅助功能授权。",
    #[cfg(target_os = "macos")]
    local_sign_btn_enable: "启用本机签名",
    #[cfg(target_os = "macos")]
    local_sign_btn_resign: "重新签名",
    #[cfg(target_os = "macos")]
    local_sign_btn_remove: "移除共用证书",
    #[cfg(target_os = "macos")]
    local_sign_msg_enabled: "已配置共用本机证书并完成 Sillicon.app 签名。",
    #[cfg(target_os = "macos")]
    local_sign_msg_resigned: "已使用共用本机证书重新签名 Sillicon.app。",
    #[cfg(target_os = "macos")]
    local_sign_msg_removed: "已从登录钥匙串移除共用本机签名证书。",
    #[cfg(target_os = "macos")]
    local_sign_relaunch_hint: "请退出并重新启动 Sillicon，使新的本机签名与 TCC 身份生效。",
    #[cfg(target_os = "macos")]
    local_sign_remove_title: "移除组织共用本机证书？",
    #[cfg(target_os = "macos")]
    local_sign_remove_body: "证书“MakeDieOrz Local Signer”由 Sillicon、MacOver 等 MakeDieOrz 应用共同使用。移除后不会改变当前应用已写入的签名，但后续更新将无法自动重签。",
    #[cfg(target_os = "macos")]
    local_sign_remove_confirm: "仍要移除",

    #[cfg(feature = "dev-tools")]
    win_slot_title: "Sillicon · 槽位拓扑",
    #[cfg(feature = "dev-tools")]
    win_telemetry_title: "Sillicon · 传输与显存",
    #[cfg(feature = "dev-tools")]
    win_policy_title: "Sillicon · 策略实验室",
    #[cfg(feature = "dev-tools")]
    dev_tools_heading: "开发者工具",
    #[cfg(feature = "dev-tools")]
    btn_win_topology: "屏幕与槽位",
    #[cfg(feature = "dev-tools")]
    btn_win_telemetry: "传输与显存",
    #[cfg(feature = "dev-tools")]
    btn_win_policy: "键鼠与轨道策略",
    #[cfg(feature = "dev-tools")]
    topo_heading: "双 4K 虚拟屏与 4/8 槽位调度",
    #[cfg(feature = "dev-tools")]
    topo_explain: "1~4 窗保持 @2x；第 5 窗降级 @1x；<=3 窗恢复 @2x。",
    #[cfg(feature = "dev-tools")]
    topo_display_prefix: "虚拟显示器",
    #[cfg(feature = "dev-tools")]
    topo_52pt_heading: "52pt 融合标题栏热区",
    #[cfg(feature = "dev-tools")]
    topo_52pt_explain: "绿色为本地拖动区，蓝色为远程控件透传区。",
    #[cfg(feature = "dev-tools")]
    topo_advanced_lab: "模拟器与 iPhone Duo 实验室",
    #[cfg(feature = "dev-tools")]
    btn_add_sim_window: "+ 添加模拟窗口",
    #[cfg(feature = "dev-tools")]
    btn_add_overflow_popup: "+ 模拟越界菜单",
    #[cfg(feature = "dev-tools")]
    duo_lab_heading: "iPhone Duo 视口自适应实验室",
    #[cfg(feature = "dev-tools")]
    duo_lab_note: "仅由实时几何、Size Class 与铰链角度驱动。",
    #[cfg(feature = "dev-tools")]
    tel_heading: "QUIC 通道与显存零拷贝监控",
    #[cfg(feature = "dev-tools")]
    tel_zero_copy_ok: "显存零拷贝正常",
    #[cfg(feature = "dev-tools")]
    btn_inject_burst: "发送 P0~P3 测试包",
    #[cfg(feature = "dev-tools")]
    tel_vram_card: "GPU 零拷贝与媒体状态",
    #[cfg(feature = "dev-tools")]
    tel_quic_card: "QUIC 四级优先级队列",
    #[cfg(feature = "dev-tools")]
    tel_wire_log: "控制帧日志",
    #[cfg(feature = "dev-tools")]
    tel_filter_all: "全部",
    #[cfg(feature = "dev-tools")]
    tel_live_rtt: "QUIC RTT",
    #[cfg(feature = "dev-tools")]
    pol_general_heading: "语言与外观",
    #[cfg(feature = "dev-tools")]
    pol_language_label: "语言:",
    #[cfg(feature = "dev-tools")]
    pol_theme_label: "外观:",
    #[cfg(feature = "dev-tools")]
    pol_daemon_heading: "宿主机轨道探测",
    #[cfg(feature = "dev-tools")]
    btn_reprobe_agent: "重新探测",
    #[cfg(feature = "dev-tools")]
    pol_keymap_heading: "按应用映射 Ctrl ↔ Cmd",
    #[cfg(feature = "dev-tools")]
    pol_keymap_desc: "终端保留 Ctrl，图形应用映射为 Cmd。",
    #[cfg(feature = "dev-tools")]
    pol_touch_heading: "三层触控策略",
    #[cfg(feature = "dev-tools")]
    touch_driverkit_connected: "DriverKit 已挂载",
    #[cfg(feature = "dev-tools")]
    touch_driverkit_fallback: "Tier 2 CGEvent",
    #[cfg(feature = "dev-tools")]
    pol_bridge_heading: "剪贴板与文件桥接",
    #[cfg(feature = "dev-tools")]
    dev_perm_granted: "已允许",
    #[cfg(feature = "dev-tools")]
    dev_perm_missing: "未允许",
};

const ZH_CN_WIN: I18n = I18n {
    nav_add_by_address: "按地址添加",
    action_disconnect: "断开连接",
    section_windows_hint: "打开后作为独立 Windows 窗口显示",
    settings_appearance: "应用主题",
    theme_auto: "跟随系统",
    quality_sub_444: "本机显卡支持 4:4:4 原画硬件解码",
    settings_play_audio: "播放 Mac 的声音",
    settings_group_clipboard: "声音与剪贴板",
    settings_drag_drop: "拖放文件到 Mac",
    settings_remote_folder: "在资源管理器中显示远程文件夹",
    btn_copy_diag: "复制诊断信息",
    toast_copied: "已复制",
    tooltip_settings: "设置",
    ..ZH_CN_MAC
};

const EN_US_MAC: I18n = I18n {
    win_hub_title: "Sillicon",
    win_settings_title: "Settings",

    nav_my_macs: "My Macs",
    nav_nearby: "Nearby",
    nav_add_by_address: "Add by Address…",
    nav_settings: "Settings",
    status_connected: "Connected",
    status_offline: "Offline",
    action_pair: "Pair",
    action_connect: "Connect",
    action_disconnect: "Disconnect",
    action_cancel: "Cancel",
    action_remove: "Remove",

    empty_no_macs: "No Nearby Macs Found",
    add_sheet_title: "Add Mac by Address",
    field_address: "Address",
    field_pairing_code: "Pairing Code",
    field_name_optional: "Name",
    field_port: "Port",
    disclosure_advanced: "Advanced",
    pair_sheet_prompt: "Enter the 6-digit code shown on screen",
    infobar_found_prefix: "Found",
    infobar_enter_code: "Enter the pairing code on its screen",

    section_windows: "Windows",
    section_windows_hint: "Opens as a native window on this device",
    section_apps: "Apps",
    section_apps_hint: "Click to open locally",
    search_windows_placeholder: "Search windows",
    btn_launch_app: "Launch App",
    app_all_apps: "All Apps",
    search_apps_placeholder: "Search apps…",
    no_matching_windows: "No matching windows",
    ctx_hide_keepalive: "Hide (Keep Alive)",
    ctx_restore_window: "Restore Window",
    ctx_close_window: "Close Window",
    tooltip_audio_on: "Remote audio on",
    tooltip_audio_off: "Remote audio muted",
    tooltip_settings: "Settings (⌘,)",

    settings_tab_general: "General",
    settings_appearance: "Appearance",
    theme_auto: "Auto",
    theme_light: "Light",
    theme_dark: "Dark",
    settings_language: "Language",
    settings_launch_at_login: "Open at Login",
    settings_group_video_audio: "Video & Audio",
    settings_quality: "Quality",
    quality_auto: "Auto",
    quality_444: "4:4:4 Native",
    quality_420: "4:2:0 Smooth",
    quality_sub_444: "Hardware 4:4:4 decode supported",
    quality_sub_420: "Using hardware 4:2:0 decode",
    settings_play_audio: "Play audio from remote Mac",
    settings_tcp_fallback: "Allow Encrypted TCP Fallback",
    settings_tcp_fallback_sub: "Reuse TCP 5950 with AEAD encryption when UDP/QUIC is blocked",
    settings_group_clipboard: "Clipboard & Files",
    settings_sync_clipboard: "Sync Clipboard",
    settings_sync_clipboard_sub: "Text, images, and files",
    settings_drag_drop: "Drag and drop files",
    settings_remote_folder: "Show remote folder in Finder",

    settings_group_keyboard: "Keyboard",
    settings_ctrl_to_cmd: "Map Ctrl to ⌘ Command",
    settings_ctrl_to_cmd_sub: "Use Windows shortcut habits in Mac apps",
    rule_keep_ctrl: "Keep Ctrl",
    rule_map_cmd: "Map to ⌘",
    rule_other_apps: "Other Apps",
    rule_default: "Default rule",
    btn_add_app_rule: "+ Add App",
    settings_group_about: "About",
    toggle_on: "On",
    toggle_off: "Off",

    diag_title: "Diagnostics",
    diag_not_connected: "Disconnected",
    diag_latency: "Latency",
    diag_fps: "Frame Rate",
    diag_loss: "Packet Loss",
    diag_codec: "Codec",
    diag_window_quality: "Window Quality",
    diag_zero_copy: "Zero-Copy VRAM",
    diag_zero_copy_ok: "Healthy",
    diag_zero_copy_warn: "Fallback",
    diag_quality_retina: "Retina",
    diag_quality_standard: "Standard",
    btn_copy_diag: "Copy Diagnostics",
    btn_show_logs: "Show Logs…",
    toast_copied: "Copied",

    #[cfg(target_os = "macos")]
    nav_this_mac: "This Mac",
    #[cfg(target_os = "macos")]
    share_title: "Share This Mac",
    #[cfg(target_os = "macos")]
    settings_tab_sharing: "Sharing",
    #[cfg(target_os = "macos")]
    share_master_label: "Allow other devices to connect to this Mac",
    #[cfg(target_os = "macos")]
    share_status_live: "Sharing",
    #[cfg(target_os = "macos")]
    share_status_off: "Off",
    #[cfg(target_os = "macos")]
    share_status_needs_perm: "Permissions Needed",
    #[cfg(target_os = "macos")]
    share_code_section: "Pairing Code",
    #[cfg(target_os = "macos")]
    share_code_hint: "Enter on Windows or another Mac",
    #[cfg(target_os = "macos")]
    share_connected_section: "Connected",
    #[cfg(target_os = "macos")]
    share_waiting_clients: "Waiting for connections",
    #[cfg(target_os = "macos")]
    share_perm_section: "Permissions",
    #[cfg(target_os = "macos")]
    perm_ax_label: "Accessibility",
    #[cfg(target_os = "macos")]
    perm_ax_desc: "Control windows and input",
    #[cfg(target_os = "macos")]
    perm_sc_label: "Screen Recording",
    #[cfg(target_os = "macos")]
    perm_sc_desc: "Capture app window content",
    #[cfg(target_os = "macos")]
    perm_granted: "Allowed",
    #[cfg(target_os = "macos")]
    btn_open_system_settings: "Open Settings…",
    #[cfg(target_os = "macos")]
    share_options_section: "Options",
    #[cfg(target_os = "macos")]
    share_headless_vd: "Headless Virtual Display",
    #[cfg(target_os = "macos")]
    share_headless_vd_sub: "Use when closed or without a monitor",
    #[cfg(target_os = "macos")]
    share_show_menubar: "Show in Menu Bar",
    #[cfg(target_os = "macos")]
    tooltip_copy_code: "Copy",
    #[cfg(target_os = "macos")]
    tooltip_regen_code: "Regenerate",
    #[cfg(target_os = "macos")]
    tooltip_refresh_perms: "Refresh",
    #[cfg(target_os = "macos")]
    share_touch_section: "Touch & Advanced",

    #[cfg(target_os = "macos")]
    updates_group: "Software Updates",
    #[cfg(target_os = "macos")]
    updates_auto_check: "Automatically check for updates",
    #[cfg(target_os = "macos")]
    updates_status_sparkle_ok: "Sparkle EdDSA update verification active",
    #[cfg(target_os = "macos")]
    updates_status_homebrew: "Managed by Homebrew Cask (in-app Sparkle disabled)",
    #[cfg(target_os = "macos")]
    updates_status_adhoc: "Standalone build (Sparkle initializes inside packaged .app)",
    #[cfg(target_os = "macos")]
    updates_btn_check: "Check for Updates…",
    #[cfg(target_os = "macos")]
    updates_homebrew_hint: "Run in Terminal: brew upgrade --cask MakeDieOrz/tap/sillicon",
    #[cfg(target_os = "macos")]
    updates_err_prefix: "Update check unavailable",
    #[cfg(target_os = "macos")]
    local_sign_group: "Local Code Signing",
    #[cfg(target_os = "macos")]
    local_sign_status_active: "Shared Local Signer Active",
    #[cfg(target_os = "macos")]
    local_sign_status_needs_resign: "Certificate Ready — Re-Sign Required",
    #[cfg(target_os = "macos")]
    local_sign_status_not_configured: "Not Configured (ad-hoc updates re-prompt TCC)",
    #[cfg(target_os = "macos")]
    local_sign_desc: "Shares the machine-local MakeDieOrz Local Signer certificate with MacOver to keep Screen Recording & Accessibility permissions across updates.",
    #[cfg(target_os = "macos")]
    local_sign_btn_enable: "Enable Local Signing",
    #[cfg(target_os = "macos")]
    local_sign_btn_resign: "Re-Sign App",
    #[cfg(target_os = "macos")]
    local_sign_btn_remove: "Remove Shared Certificate",
    #[cfg(target_os = "macos")]
    local_sign_msg_enabled: "Configured shared local certificate and signed Sillicon.app.",
    #[cfg(target_os = "macos")]
    local_sign_msg_resigned: "Re-signed Sillicon.app with the shared local certificate.",
    #[cfg(target_os = "macos")]
    local_sign_msg_removed: "Removed shared local signing certificate from login keychain.",
    #[cfg(target_os = "macos")]
    local_sign_relaunch_hint: "Relaunch Sillicon for the updated signature and TCC identity to take effect.",
    #[cfg(target_os = "macos")]
    local_sign_remove_title: "Remove Shared Local Certificate?",
    #[cfg(target_os = "macos")]
    local_sign_remove_body: "\"MakeDieOrz Local Signer\" is shared by Sillicon, MacOver, and other MakeDieOrz apps. Removing it leaves current signatures intact, but future updates cannot auto re-sign.",
    #[cfg(target_os = "macos")]
    local_sign_remove_confirm: "Remove Certificate",

    #[cfg(feature = "dev-tools")]
    win_slot_title: "Sillicon · Slot Topology",
    #[cfg(feature = "dev-tools")]
    win_telemetry_title: "Sillicon · Transport & VRAM",
    #[cfg(feature = "dev-tools")]
    win_policy_title: "Sillicon · Policy Lab",
    #[cfg(feature = "dev-tools")]
    dev_tools_heading: "Developer Tools",
    #[cfg(feature = "dev-tools")]
    btn_win_topology: "Displays & Slots",
    #[cfg(feature = "dev-tools")]
    btn_win_telemetry: "Transport & VRAM",
    #[cfg(feature = "dev-tools")]
    btn_win_policy: "Input & Track Policy",
    #[cfg(feature = "dev-tools")]
    topo_heading: "Dual-4K Virtual Displays & 4/8 Slot Topology",
    #[cfg(feature = "dev-tools")]
    topo_explain: "1-4 windows stay @2x; 5th demotes to @1x; <=3 restores @2x.",
    #[cfg(feature = "dev-tools")]
    topo_display_prefix: "Virtual Display",
    #[cfg(feature = "dev-tools")]
    topo_52pt_heading: "52pt Unified Titlebar Hit-Test Map",
    #[cfg(feature = "dev-tools")]
    topo_52pt_explain: "Green drags locally; blue forwards clicks over QUIC P0.",
    #[cfg(feature = "dev-tools")]
    topo_advanced_lab: "Developer Simulator & iPhone Duo Lab",
    #[cfg(feature = "dev-tools")]
    btn_add_sim_window: "+ Add Simulated Window",
    #[cfg(feature = "dev-tools")]
    btn_add_overflow_popup: "+ Simulate Overflow Menu",
    #[cfg(feature = "dev-tools")]
    duo_lab_heading: "iPhone Duo Viewport Coordinator",
    #[cfg(feature = "dev-tools")]
    duo_lab_note: "Driven strictly by live geometry, Size Classes, and hinge angle.",
    #[cfg(feature = "dev-tools")]
    tel_heading: "QUIC P0~P3 Bus & Zero-Copy VRAM Monitor",
    #[cfg(feature = "dev-tools")]
    tel_zero_copy_ok: "Zero-Copy VRAM Healthy",
    #[cfg(feature = "dev-tools")]
    btn_inject_burst: "Send Test P0~P3 Burst",
    #[cfg(feature = "dev-tools")]
    tel_vram_card: "Zero-Copy GPU & Media Pipeline",
    #[cfg(feature = "dev-tools")]
    tel_quic_card: "QUIC Priority Queues",
    #[cfg(feature = "dev-tools")]
    tel_wire_log: "Control Frame Log",
    #[cfg(feature = "dev-tools")]
    tel_filter_all: "All",
    #[cfg(feature = "dev-tools")]
    tel_live_rtt: "QUIC RTT",
    #[cfg(feature = "dev-tools")]
    pol_general_heading: "Language & Appearance",
    #[cfg(feature = "dev-tools")]
    pol_language_label: "Language:",
    #[cfg(feature = "dev-tools")]
    pol_theme_label: "Theme:",
    #[cfg(feature = "dev-tools")]
    pol_daemon_heading: "Host Track Probe",
    #[cfg(feature = "dev-tools")]
    btn_reprobe_agent: "Re-Probe",
    #[cfg(feature = "dev-tools")]
    pol_keymap_heading: "Per-App Ctrl ↔ Cmd Remapping",
    #[cfg(feature = "dev-tools")]
    pol_keymap_desc: "Terminals keep Ctrl; GUI apps map Ctrl to Cmd.",
    #[cfg(feature = "dev-tools")]
    pol_touch_heading: "Three-Tier Touch Policy",
    #[cfg(feature = "dev-tools")]
    touch_driverkit_connected: "DriverKit Active",
    #[cfg(feature = "dev-tools")]
    touch_driverkit_fallback: "Tier 2 CGEvent",
    #[cfg(feature = "dev-tools")]
    pol_bridge_heading: "Clipboard & File Bridge",
    #[cfg(feature = "dev-tools")]
    dev_perm_granted: "Allowed",
    #[cfg(feature = "dev-tools")]
    dev_perm_missing: "Missing",
};

const EN_US_WIN: I18n = I18n {
    nav_add_by_address: "Add by Address",
    section_windows_hint: "Opens as an independent Windows window",
    settings_appearance: "App Theme",
    theme_auto: "Follow System",
    quality_sub_444: "GPU supports hardware 4:4:4 decode",
    settings_play_audio: "Play Mac audio",
    settings_group_clipboard: "Sound & Clipboard",
    settings_drag_drop: "Drag and drop files to Mac",
    settings_remote_folder: "Show remote folder in File Explorer",
    tooltip_settings: "Settings",
    ..EN_US_MAC
};

pub fn strings_for(lang: Language, platform: PlatformUi) -> &'static I18n {
    match (lang, platform) {
        (Language::ZhCn, PlatformUi::MacOs) => &ZH_CN_MAC,
        (Language::ZhCn, PlatformUi::Windows) => &ZH_CN_WIN,
        (Language::EnUs, PlatformUi::MacOs) => &EN_US_MAC,
        (Language::EnUs, PlatformUi::Windows) => &EN_US_WIN,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn i18n_strings_complete_and_distinct() {
        let zh_mac = strings_for(Language::ZhCn, PlatformUi::MacOs);
        let en_mac = strings_for(Language::EnUs, PlatformUi::MacOs);
        let zh_win = strings_for(Language::ZhCn, PlatformUi::Windows);
        let en_win = strings_for(Language::EnUs, PlatformUi::Windows);

        assert!(!zh_mac.win_hub_title.is_empty());
        assert!(!en_mac.win_hub_title.is_empty());
        assert_ne!(zh_mac.nav_my_macs, en_mac.nav_my_macs);
        assert_ne!(zh_mac.section_windows, en_mac.section_windows);

        // Platform-authentic ZH terminology checks
        assert!(zh_mac.btn_copy_diag.contains("拷贝"));
        assert!(zh_win.btn_copy_diag.contains("复制"));
        assert!(zh_mac.settings_remote_folder.contains("访达"));
        assert!(zh_win.settings_remote_folder.contains("资源管理器"));
        assert_ne!(en_mac.settings_remote_folder, en_win.settings_remote_folder);
    }
}
