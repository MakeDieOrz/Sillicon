//! Complete Simplified Chinese (`ZhCn`) & English (`EnUs`) i18n localization layer.

#[cfg(target_os = "macos")]
use std::process::Command;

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

    pub fn toggle(self) -> Self {
        match self {
            Self::ZhCn => Self::EnUs,
            Self::EnUs => Self::ZhCn,
        }
    }

    pub fn toggle_label(self) -> &'static str {
        match self {
            Self::ZhCn => "EN",
            Self::EnUs => "中文",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct I18n {
    // Window titles
    pub win_hub_title: &'static str,
    pub win_slot_title: &'static str,
    pub win_telemetry_title: &'static str,
    pub win_policy_title: &'static str,

    // Sidebar navigation & theme
    pub tagline: &'static str,
    pub tab_connect: &'static str,
    pub tab_share: &'static str,
    pub tab_settings: &'static str,
    pub nav_diagnostics: &'static str,
    pub btn_win_topology: &'static str,
    pub btn_win_telemetry: &'static str,
    pub theme_light_label: &'static str,
    pub theme_dark_label: &'static str,

    // Status badges
    pub badge_online: &'static str,
    pub badge_hosting_live: &'static str,
    pub badge_hosting_idle: &'static str,
    pub status_readback_zero: &'static str,

    // Connect flow
    pub connect_page_title: &'static str,
    pub connect_page_subtitle: &'static str,
    pub nearby_macs_heading: &'static str,
    pub nearby_scanning: &'static str,
    pub nearby_scanning_hint: &'static str,
    pub btn_select_discovered: &'static str,
    pub quick_pair_hint: &'static str,
    pub manual_connect_heading: &'static str,
    pub btn_add_mac: &'static str,
    pub btn_delete: &'static str,
    pub btn_advanced_options: &'static str,
    pub label_device_name: &'static str,
    pub label_address: &'static str,
    pub label_port: &'static str,
    pub label_user: &'static str,
    pub label_password: &'static str,
    pub label_auth_method: &'static str,
    pub auth_33_label: &'static str,
    pub auth_36_label: &'static str,
    pub btn_connect_now: &'static str,
    pub btn_disconnect: &'static str,
    pub local_hw_heading: &'static str,
    pub hw_supports_444: &'static str,
    pub hw_fallback_420: &'static str,
    pub hw_zero_copy_vram: &'static str,

    // Subtle demo & share links
    pub cta_local_demo: &'static str,
    pub cta_switch_to_share: &'static str,

    // Connected remote app launcher
    pub connected_apps_heading: &'static str,
    pub search_windows_hint: &'static str,
    pub btn_refresh_windows: &'static str,
    pub btn_launch_app_drawer: &'static str,
    pub launch_app_hint: &'static str,
    pub btn_launch_app_go: &'static str,
    pub btn_open_seamless: &'static str,
    pub btn_hide_keepalive: &'static str,
    pub btn_restore_keepalive: &'static str,
    pub btn_close_window: &'static str,
    pub badge_window_open: &'static str,
    pub badge_window_hidden: &'static str,
    pub badge_retina_2x: &'static str,
    pub badge_std_1x: &'static str,
    pub no_matching_windows: &'static str,
    pub btn_audio_on: &'static str,
    pub btn_audio_off: &'static str,
    pub btn_mac_menu: &'static str,
    pub menu_loading: &'static str,
    pub menu_empty: &'static str,

    // Share This Mac (Host Mode)
    pub share_heading: &'static str,
    pub share_subtitle: &'static str,
    pub share_win_notice: &'static str,
    pub share_lan_addr_label: &'static str,
    pub share_pairing_code_label: &'static str,
    pub btn_copy_code: &'static str,
    pub btn_regen_code: &'static str,
    pub btn_start_host: &'static str,
    pub btn_stop_host: &'static str,
    pub btn_launch_menubar: &'static str,
    pub btn_advanced_share: &'static str,
    pub share_broadcast_active: &'static str,
    pub btn_copy_addr: &'static str,
    pub share_copied_code: &'static str,
    pub share_copied_addr: &'static str,
    pub share_track_label: &'static str,
    pub share_perm_heading: &'static str,
    pub perm_ax_label: &'static str,
    pub perm_ax_desc: &'static str,
    pub perm_sc_label: &'static str,
    pub perm_sc_desc: &'static str,
    pub perm_granted: &'static str,
    pub perm_missing: &'static str,
    pub btn_open_settings: &'static str,
    pub share_live_windows_heading: &'static str,
    pub share_vdisplay_toggle: &'static str,
    pub share_vdisplay_active: &'static str,
    pub share_vdisplay_idle: &'static str,

    // Settings tab
    pub settings_page_title: &'static str,
    pub settings_page_subtitle: &'static str,
    pub btn_open_detached_settings: &'static str,

    // Detached Window 2: Topology Inspector
    pub topo_heading: &'static str,
    pub topo_explain: &'static str,
    pub topo_display_prefix: &'static str,
    pub topo_52pt_heading: &'static str,
    pub topo_52pt_explain: &'static str,
    pub topo_advanced_lab: &'static str,
    pub btn_add_sim_window: &'static str,
    pub btn_add_overflow_popup: &'static str,
    pub duo_lab_heading: &'static str,
    pub duo_lab_note: &'static str,

    // Detached Window 3: QUIC & VRAM Monitor
    pub tel_heading: &'static str,
    pub tel_zero_copy_ok: &'static str,
    pub btn_inject_burst: &'static str,
    pub tel_vram_card: &'static str,
    pub tel_quic_card: &'static str,
    pub tel_wire_log: &'static str,
    pub tel_filter_all: &'static str,
    pub tel_live_rtt: &'static str,

    // Detached Window 4: Preferences & Input Policy
    pub pol_general_heading: &'static str,
    pub pol_language_label: &'static str,
    pub pol_theme_label: &'static str,
    pub pol_daemon_heading: &'static str,
    pub btn_reprobe_agent: &'static str,
    pub pol_keymap_heading: &'static str,
    pub pol_keymap_desc: &'static str,
    pub pol_touch_heading: &'static str,
    pub touch_driverkit_connected: &'static str,
    pub touch_driverkit_fallback: &'static str,
    pub pol_bridge_heading: &'static str,
}

pub const ZH_CN: I18n = I18n {
    win_hub_title: "Sillicon",
    win_slot_title: "Sillicon · 虚拟屏与窗口槽位",
    win_telemetry_title: "Sillicon · 传输与显存监控",
    win_policy_title: "Sillicon · 偏好与键鼠策略",

    tagline: "远程 Mac 独立窗口",
    tab_connect: "连接远程 Mac",
    tab_share: "共享这台 Mac",
    tab_settings: "偏好设置",
    nav_diagnostics: "诊断工具",
    btn_win_topology: "屏幕与槽位",
    btn_win_telemetry: "传输与显存",
    theme_light_label: "浅色",
    theme_dark_label: "深色",

    badge_online: "已连接",
    badge_hosting_live: "共享服务运行中",
    badge_hosting_idle: "未开启共享",
    status_readback_zero: "显存零拷贝 · CPU 回读 0 B",

    connect_page_title: "连接到你的 Mac",
    connect_page_subtitle: "自动发现同一局域网下的 Mac，输入 6 位配对码即可将应用以独立本地窗口打开。",
    nearby_macs_heading: "附近的 Mac",
    nearby_scanning: "正在局域网内搜索 Sillicon 主机（UDP 5953）…",
    nearby_scanning_hint: "请确认另一台 Mac 已开启「共享这台 Mac」，且处于同一局域网。",
    btn_select_discovered: "配对连接",
    quick_pair_hint: "如 007-667",
    manual_connect_heading: "手动连接",
    btn_add_mac: "+ 新增",
    btn_delete: "删除",
    btn_advanced_options: "高级连接选项",
    label_device_name: "设备名称",
    label_address: "主机地址",
    label_port: "端口",
    label_user: "用户名",
    label_password: "配对码",
    label_auth_method: "认证协议",
    auth_33_label: "ARD 33 (SRP)",
    auth_36_label: "ARD 36 (DH)",
    btn_connect_now: "立即连接",
    btn_disconnect: "断开连接",
    local_hw_heading: "本机图形硬件",
    hw_supports_444: "HEVC 4:4:4 原画硬解已就绪",
    hw_fallback_420: "通用 4:2:0 硬解已就绪",
    hw_zero_copy_vram: "显存零拷贝直出渲染",

    cta_local_demo: "仅体验本机窗口渲染管线（单机测试）",
    cta_switch_to_share: "共享当前这台 Mac",

    connected_apps_heading: "应用窗口",
    search_windows_hint: "搜索应用名称或窗口标题…",
    btn_refresh_windows: "刷新列表",
    btn_launch_app_drawer: "+ 启动应用",
    launch_app_hint: "输入应用名或 Bundle ID（如 微信 / TextEdit）",
    btn_launch_app_go: "启动",
    btn_open_seamless: "打开独立窗口",
    btn_hide_keepalive: "隐藏",
    btn_restore_keepalive: "恢复",
    btn_close_window: "关闭",
    badge_window_open: "独立窗口已打开",
    badge_window_hidden: "后台保活",
    badge_retina_2x: "Retina @2x",
    badge_std_1x: "多窗省流 @1x",
    no_matching_windows: "没有找到匹配的远程窗口",
    btn_audio_on: "声音: 开",
    btn_audio_off: "声音: 关",
    btn_mac_menu: "Mac 菜单",
    menu_loading: "正在读取远程 Mac 菜单栏…",
    menu_empty: "未获取到可用菜单项（请确认辅助功能权限）",

    share_heading: "共享这台 Mac",
    share_subtitle: "开启后，同一局域网内的 Windows 或另一台 Mac 可通过下方地址与 6 位配对码连接本机应用。",
    share_win_notice: "当前运行在 Windows 客户端：请切换到「连接远程 Mac」以打开远程 Mac 上的应用窗口。",
    share_lan_addr_label: "局域网连接地址",
    share_pairing_code_label: "6 位快速配对码",
    btn_copy_code: "复制配对码",
    btn_regen_code: "换一个",
    btn_start_host: "启动共享服务",
    btn_stop_host: "停止共享服务",
    btn_launch_menubar: "常驻顶部菜单栏",
    btn_advanced_share: "自定义端口与固定配对码",
    share_broadcast_active: "局域网自动发现广播已开启（UDP 5953）",
    btn_copy_addr: "复制地址",
    share_copied_code: "已复制配对码",
    share_copied_addr: "已复制局域网地址",
    share_track_label: "采集与编码轨道",
    share_perm_heading: "系统权限检查",
    perm_ax_label: "辅助功能",
    perm_ax_desc: "读取窗口标题栏与键鼠注入",
    perm_sc_label: "屏幕录制",
    perm_sc_desc: "零拷贝采集应用窗口画面",
    perm_granted: "已授权",
    perm_missing: "未授权",
    btn_open_settings: "去开启",
    share_live_windows_heading: "可共享的当前窗口",
    share_vdisplay_toggle: "合盖/无屏虚拟显示器（CGVirtualDisplay）",
    share_vdisplay_active: "虚拟屏已激活",
    share_vdisplay_idle: "跟随物理显示器",

    settings_page_title: "偏好设置",
    settings_page_subtitle: "配置界面外观、Ctrl ↔ Cmd 快捷键映射、触控手势与跨系统剪贴板/文件桥接。",
    btn_open_detached_settings: "在独立窗口打开",

    topo_heading: "双 4K 虚拟屏与 4/8 槽位自动调度视图",
    topo_explain: "打开 1~4 个应用窗口时保持 Retina @2x 超清画质；开到第 5 个主窗口时自动降级为 @1x（最多 8 个 1080p 槽位）；关闭回 <=3 个窗口后自动恢复 @2x（迟滞防抖，避免在 4 窗反复闪烁）。",
    topo_display_prefix: "虚拟显示器",
    topo_52pt_heading: "顶部 52pt 融合标题栏热区（WM_NCHITTEST 零延迟拖动）",
    topo_52pt_explain: "绿色区域在本地直接触发零延迟拖动与分屏贴靠；蓝色按钮区域点击透传回远程 Mac。",
    topo_advanced_lab: "高级测试与 iPhone Duo 折叠屏模拟器（开发者工具）",
    btn_add_sim_window: "+ 添加模拟窗口",
    btn_add_overflow_popup: "+ 模拟越界右键菜单",
    duo_lab_heading: "iPhone Duo / 移动端视口自适应实验室（禁止 idiom 门控）",
    duo_lab_note: "根据实时宽高、Size Class、铰链开合角度（90°~130° 半折悬停切换上下分舱虚拟触控板）及 80ms 防抖驱动布局。",

    tel_heading: "传输通道与显存零拷贝监控",
    tel_zero_copy_ok: "GPU 显存零拷贝正常（CPU 回读 = 0 字节）",
    btn_inject_burst: "发送 P0~P3 测试包",
    tel_vram_card: "GPU 零拷贝与 SRTP 媒体状态",
    tel_quic_card: "QUIC 控制总线四级优先级队列（消除队头阻塞）",
    tel_wire_log: "实时控制帧日志",
    tel_filter_all: "全部",
    tel_live_rtt: "QUIC 实时往返延迟",

    pol_general_heading: "界面语言与外观",
    pol_language_label: "界面语言:",
    pol_theme_label: "主题外观:",
    pol_daemon_heading: "宿主机轨道与守护服务状态",
    btn_reprobe_agent: "重新探测本机",
    pol_keymap_heading: "按应用 Bundle ID 智能映射 Ctrl ↔ Cmd",
    pol_keymap_desc: "终端软件保留 Ctrl+C/Z；浏览器、Xcode 等图形软件自动把 Windows Ctrl 快捷键映射为 macOS Cmd。",
    pol_touch_heading: "macOS 27 三层触控兼容策略",
    touch_driverkit_connected: "DriverKit 0x0D/0x04 已挂载",
    touch_driverkit_fallback: "当前使用 Tier 2 CGEvent 兜底",
    pol_bridge_heading: "剪贴板、跨系统拖拽与虚拟盘桥接",
};

pub const EN_US: I18n = I18n {
    win_hub_title: "Sillicon",
    win_slot_title: "Sillicon · Virtual Displays & Slots",
    win_telemetry_title: "Sillicon · Transport & VRAM Monitor",
    win_policy_title: "Sillicon · Preferences & Input Policy",

    tagline: "Seamless Remote Mac Apps",
    tab_connect: "Connect",
    tab_share: "Share This Mac",
    tab_settings: "Settings",
    nav_diagnostics: "Diagnostics",
    btn_win_topology: "Displays & Slots",
    btn_win_telemetry: "Transport & VRAM",
    theme_light_label: "Light",
    theme_dark_label: "Dark",

    badge_online: "Connected",
    badge_hosting_live: "Host Live",
    badge_hosting_idle: "Host Stopped",
    status_readback_zero: "Zero-Copy VRAM · CPU Readback 0 B",

    connect_page_title: "Connect to Your Mac",
    connect_page_subtitle: "Pick a Mac on your local network and enter its 6-digit pairing code to launch apps in native windows.",
    nearby_macs_heading: "Nearby Macs",
    nearby_scanning: "Scanning for Sillicon Macs on LAN (UDP 5953)...",
    nearby_scanning_hint: "Make sure Share This Mac is started on the host Mac on the same network.",
    btn_select_discovered: "Pair",
    quick_pair_hint: "e.g. 007-667",
    manual_connect_heading: "Manual Connect",
    btn_add_mac: "+ Add",
    btn_delete: "Remove",
    btn_advanced_options: "Advanced Options",
    label_device_name: "Name",
    label_address: "Host",
    label_port: "Port",
    label_user: "User",
    label_password: "Pairing Code",
    label_auth_method: "Auth",
    auth_33_label: "ARD 33 (SRP)",
    auth_36_label: "ARD 36 (DH)",
    btn_connect_now: "Connect",
    btn_disconnect: "Disconnect",
    local_hw_heading: "Local Graphics",
    hw_supports_444: "HEVC 4:4:4 HW decode ready",
    hw_fallback_420: "Universal 4:2:0 HW decode ready",
    hw_zero_copy_vram: "Zero-copy VRAM presentation",

    cta_local_demo: "Try Local Window Mirror (Single-Mac Demo)",
    cta_switch_to_share: "Share This Mac",

    connected_apps_heading: "Remote Windows",
    search_windows_hint: "Search apps or window titles...",
    btn_refresh_windows: "Refresh",
    btn_launch_app_drawer: "+ Launch App",
    launch_app_hint: "App name or Bundle ID (e.g. TextEdit)",
    btn_launch_app_go: "Launch",
    btn_open_seamless: "Open Window",
    btn_hide_keepalive: "Hide",
    btn_restore_keepalive: "Show",
    btn_close_window: "Close",
    badge_window_open: "Open",
    badge_window_hidden: "Hidden",
    badge_retina_2x: "Retina @2x",
    badge_std_1x: "Multi @1x",
    no_matching_windows: "No matching remote windows found",
    btn_audio_on: "Audio: On",
    btn_audio_off: "Audio: Off",
    btn_mac_menu: "Mac Menu",
    menu_loading: "Loading remote Mac menu bar…",
    menu_empty: "No menu items returned (verify Accessibility permission)",

    share_heading: "Share This Mac",
    share_subtitle: "Connect from Windows or another Mac using the LAN address and 6-digit pairing code below.",
    share_win_notice: "Running on Windows: switch to Connect to open remote Mac app windows.",
    share_lan_addr_label: "Host LAN Address",
    share_pairing_code_label: "6-Digit Pairing Code",
    btn_copy_code: "Copy Code",
    btn_regen_code: "New Code",
    btn_start_host: "Start Sharing",
    btn_stop_host: "Stop Sharing",
    btn_launch_menubar: "Pin to Menu Bar",
    btn_advanced_share: "Custom Port & Fixed Code",
    share_broadcast_active: "LAN Auto-Discovery Active (UDP 5953)",
    btn_copy_addr: "Copy Address",
    share_copied_code: "Pairing code copied",
    share_copied_addr: "LAN address copied",
    share_track_label: "Capture & Encode Track",
    share_perm_heading: "macOS Permissions",
    perm_ax_label: "Accessibility",
    perm_ax_desc: "Titlebar hit-rects & input control",
    perm_sc_label: "Screen Recording",
    perm_sc_desc: "Zero-copy window capture",
    perm_granted: "Granted",
    perm_missing: "Missing",
    btn_open_settings: "Open Settings",
    share_live_windows_heading: "Shareable Windows",
    share_vdisplay_toggle: "Headless Virtual Display (CGVirtualDisplay)",
    share_vdisplay_active: "Virtual Display Active",
    share_vdisplay_idle: "Using Physical Display",

    settings_page_title: "Settings",
    settings_page_subtitle: "Configure appearance, per-app Ctrl to Cmd shortcuts, touch policy, and clipboard/file bridging.",
    btn_open_detached_settings: "Pop Out Window",

    topo_heading: "Dual-4K Virtual Displays & 4/8 Slot Topology",
    topo_explain: "1–4 windows stay in crisp @2x HiDPI; opening a 5th demotes to @1x (8 slots); closing down to <=3 restores @2x with hysteresis.",
    topo_display_prefix: "Virtual Display",
    topo_52pt_heading: "52pt Unified Titlebar Hit-Test Map (WM_NCHITTEST)",
    topo_52pt_explain: "Green blank chrome drags locally in 0ms; blue controls forward clicks over QUIC P0.",
    topo_advanced_lab: "Developer Simulator & iPhone Duo Posture Lab",
    btn_add_sim_window: "+ Add Simulated Window",
    btn_add_overflow_popup: "+ Simulate Overflow Menu",
    duo_lab_heading: "iPhone Duo / Mobile Viewport Coordinator (Zero userInterfaceIdiom)",
    duo_lab_note: "Drives layout strictly from live geometry, Size Classes, hinge angle (90°~130° laptop clamshell), and 80ms debounce.",

    tel_heading: "QUIC P0~P3 Bus & Zero-Copy VRAM Monitor",
    tel_zero_copy_ok: "Zero-Copy VRAM Verified (CPU Readback = 0 Bytes)",
    btn_inject_burst: "Send Test P0~P3 Burst",
    tel_vram_card: "Zero-Copy GPU & SRTP Media Pipeline",
    tel_quic_card: "quinn QUIC Four-Tier Priority Queues",
    tel_wire_log: "Live Control Frame Log",
    tel_filter_all: "All",
    tel_live_rtt: "Live QUIC RTT",

    pol_general_heading: "Language & Appearance",
    pol_language_label: "Language:",
    pol_theme_label: "Theme:",
    pol_daemon_heading: "Host Track & Daemon Probe",
    btn_reprobe_agent: "Re-Probe Host",
    pol_keymap_heading: "Per-Bundle-ID Ctrl ↔ Cmd Remapping",
    pol_keymap_desc: "Terminals keep Ctrl+C/Z; GUI apps map Windows Ctrl shortcuts to macOS Cmd.",
    pol_touch_heading: "macOS 27 Three-Tier Touch Policy",
    touch_driverkit_connected: "DriverKit 0x0D/0x04 Active",
    touch_driverkit_fallback: "Tier 2 CGEvent Active",
    pol_bridge_heading: "Clipboard, Drag-and-Drop & Virtual SMB Bridge",
};

pub fn strings(lang: Language) -> &'static I18n {
    match lang {
        Language::ZhCn => &ZH_CN,
        Language::EnUs => &EN_US,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn i18n_strings_complete_and_distinct() {
        let zh = strings(Language::ZhCn);
        let en = strings(Language::EnUs);
        assert!(!zh.win_hub_title.is_empty());
        assert!(!en.win_hub_title.is_empty());
        assert_ne!(zh.tab_connect, en.tab_connect);
        assert_ne!(zh.connect_page_title, en.connect_page_title);
    }
}
