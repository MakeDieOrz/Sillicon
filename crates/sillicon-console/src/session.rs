//! Live Session Engine: Real Clean-Room Handshake + QUIC P0~P3 Bus + SRTP Video Pipeline
//! + SlotManager + ViewportCoordinator + Seamless Shell & Self-Test Runners.

use std::collections::{HashMap, HashSet, VecDeque};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde::{Deserialize, Serialize};
use sillicon_bus::endpoint::{
    BusTelemetryCounters, BusTelemetrySnapshot, CloseEndpointsOnDrop,
    build_dual_stack_server_endpoints, build_server_endpoint, connect_client_bus,
    spawn_incoming_dispatch, spawn_incoming_dispatch_with_media,
    spawn_incoming_dispatch_with_video,
};
use socket2::{Domain, Protocol, Socket, Type};
use sillicon_bus::tcp_transport::{
    TcpRole, client_upgrade_tcp_stream, server_wait_tcp_upgrade, spawn_tcp_bus,
    spawn_tcp_bus_with_media,
};
use sillicon_bus::{
    AudioCodecKind, ControlMessage, InteractiveHitRect, MouseActionKind, P0InputMessage,
    P1WindowMessage, P2BridgeMessage, P3BulkMessage, PriorityClass, QuinnControlBus,
    RawAudioFrame, RawVideoFrame, RemoteCursorKind, RemoteWindowSummary, SessionBus,
    TouchCompatibilityTier,
};
#[cfg(any(target_os = "macos", target_os = "windows"))]
use sillicon_desktop_shell::{
    poll_local_clipboard, set_local_clipboard_png, set_local_clipboard_text,
};
use sillicon_desktop_shell::{
    DesktopWindowShell, NativeDesktopShell, NativeInputKind, TitlebarHitTester,
    WindowShellMetadata, ZeroCopySurfaceLease,
};
#[cfg(any(target_os = "macos", target_os = "windows"))]
use sillicon_native_codec::{AudioPlayer, SystemAudioDecoder};
use sillicon_native_codec::{
    SILLICON_CODEC_ABI_VERSION, probe_local_hardware_caps, sillicon_gpu_surface_desc_t,
    sillicon_gpu_vendor_t, sillicon_hw_caps_t, sillicon_status_t, sillicon_video_codec_t,
    sillicon_video_decoder_config_t, sillicon_video_decoder_create,
    sillicon_video_decoder_destroy, sillicon_video_decoder_flush,
    sillicon_video_decoder_submit_au,
};
use sillicon_proto::discovery::{
    DEFAULT_DISCOVERY_UDP_PORT, DISCOVERY_MULTICAST_V4, DiscoveredHost, HostDiscoveryBeacon,
    generate_pairing_code, normalize_pairing_code, spawn_beacon_advertiser_with_targets,
    spawn_beacon_listener, unix_now_ms,
};
use sillicon_proto::handshake::{ClientCredentials, run_client_handshake, run_server_handshake};
use sillicon_proto::rtp_video::{SrtpMediaReceiver, VideoRtpFormat, VideoRtpPacketizer};
use sillicon_proto::srtp::SrtpContext;
use sillicon_proto::{
    AuthMechanism, ClientDecodeCaps, ClientPlatform, GpuVendor, HostEncodeCaps, HostTrack,
    MediaTransport, NegotiatedMediaProfile, NegotiatedVideoCodec,
};
use sillicon_wm::{
    DerivedViewportLayout, FoldablePosture, LayoutSizeClass, MacWindowId, RectPt, SlotManager,
    SurfaceRole, UvRect, ViewportCoordinator, ViewportMetrics, WmNotification,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::{Mutex, broadcast, mpsc};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostProfile {
    pub id: String,
    pub label: String,
    pub address: String,
    pub port: u16,
    pub username: String,
    pub track_hint: HostTrack,
    pub is_local_loopback: bool,
}

impl HostProfile {
    pub fn default_profiles(lang: crate::i18n::Language) -> Vec<Self> {
        let is_zh = lang == crate::i18n::Language::ZhCn;
        vec![
            Self {
                id: "local-loopback".into(),
                label: if is_zh {
                    "本机单机体验（无需第二台 Mac）".into()
                } else {
                    "Local Demo (This Mac)".into()
                },
                address: "127.0.0.1".into(),
                port: 5900,
                username: "sillicon".into(),
                track_hint: HostTrack::AppleSiliconNative,
                is_local_loopback: true,
            },
            Self {
                id: "mac-lan".into(),
                label: if is_zh {
                    "我的局域网 Mac".into()
                } else {
                    "My Mac (LAN)".into()
                },
                address: "192.168.1.42".into(),
                port: 5950,
                username: "sillicon".into(),
                track_hint: HostTrack::AppleSiliconNative,
                is_local_loopback: false,
            },
        ]
    }
}

fn is_usable_lan_ipv4(ip: Ipv4Addr) -> bool {
    if ip.is_loopback()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_multicast()
        || ip.is_broadcast()
    {
        return false;
    }
    let [a, b, _, _] = ip.octets();
    // Skip 198.18.0.0/15 used by Surge/Clash/TUN fake-IP pools & RFC2544 benchmarks.
    if a == 198 && (b == 18 || b == 19) {
        return false;
    }
    true
}

/// Unwraps IPv4-mapped IPv6 addresses (`::ffff:a.b.c.d`) back to plain IPv4.
pub fn normalize_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(IpAddr::V6(v6), IpAddr::V4),
        v4 @ IpAddr::V4(_) => v4,
    }
}

/// Normalizes user-entered host targets (`host`, `host:port`, `[ipv6]:port`, bare `ipv6`,
/// or `scheme://host:port/`) into `(host, port)`.
pub fn normalize_host_and_port(raw: &str, default_port: u16) -> (String, u16) {
    let mut s = raw.trim();
    for prefix in [
        "sillicon://",
        "vnc://",
        "tcp://",
        "https://",
        "http://",
    ] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest;
            break;
        }
    }
    s = s.trim().trim_end_matches('/');

    if s.is_empty() {
        return (String::new(), default_port);
    }

    if let Some(rest) = s.strip_prefix('[')
        && let Some((host, tail)) = rest.split_once(']')
    {
        let port = tail
            .strip_prefix(':')
            .and_then(|p| p.parse::<u16>().ok())
            .filter(|&p| p > 0)
            .unwrap_or(default_port);
        return (host.trim().to_owned(), port);
    }

    if let Ok(v6) = s.parse::<Ipv6Addr>() {
        return (v6.to_string(), default_port);
    }

    if let Some((host, port_str)) = s.rsplit_once(':')
        && !host.contains(':')
        && !host.is_empty()
        && let Ok(port) = port_str.parse::<u16>()
        && port > 0
    {
        return (host.trim().to_owned(), port);
    }

    (s.to_owned(), default_port)
}

/// Formats `(host, port)` safely for socket lookup, bracketing bare IPv6 literals.
pub fn format_host_port(host: &str, port: u16) -> String {
    let h = host.trim();
    if h.contains(':') && !h.starts_with('[') {
        format!("[{h}]:{port}")
    } else {
        format!("{h}:{port}")
    }
}

fn bind_ipv6_only_tcp_listener(port: u16) -> std::io::Result<TcpListener> {
    let sock = Socket::new(Domain::IPV6, Type::STREAM, Some(Protocol::TCP))?;
    sock.set_only_v6(true)?;
    #[cfg(not(windows))]
    sock.set_reuse_address(true)?;
    sock.set_nonblocking(true)?;
    let addr = SocketAddr::new(IpAddr::V6(Ipv6Addr::UNSPECIFIED), port);
    sock.bind(&addr.into())?;
    sock.listen(128)?;
    let std_listener = std::net::TcpListener::from(sock);
    TcpListener::from_std(std_listener)
}

#[cfg(target_os = "macos")]
fn detect_macos_physical_lan_iface_and_ipv4() -> Option<(&'static str, Ipv4Addr)> {
    const IFACES: [&str; 7] = ["en0", "en1", "en2", "en3", "en4", "en5", "bridge0"];
    let mut fallback: Option<(&'static str, Ipv4Addr)> = None;
    for iface in IFACES {
        if let Ok(out) = Command::new("ipconfig").args(["getifaddr", iface]).output()
            && out.status.success()
            && let Ok(ip) = String::from_utf8_lossy(&out.stdout).trim().parse::<Ipv4Addr>()
            && is_usable_lan_ipv4(ip)
        {
            if ip.is_private() {
                return Some((iface, ip));
            }
            if fallback.is_none() {
                fallback = Some((iface, ip));
            }
        }
    }
    fallback
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn detect_local_lan_ipv4() -> String {
    #[cfg(target_os = "macos")]
    if let Some((_, ip)) = detect_macos_physical_lan_iface_and_ipv4() {
        return ip.to_string();
    }
    if let Ok(sock) = std::net::UdpSocket::bind("0.0.0.0:0")
        && sock.connect("8.8.8.8:80").is_ok()
        && let Ok(addr) = sock.local_addr()
        && let IpAddr::V4(v4) = addr.ip()
        && is_usable_lan_ipv4(v4)
    {
        return v4.to_string();
    }
    "127.0.0.1".to_string()
}

fn discovered_ip_priority(ip: IpAddr) -> u8 {
    match ip {
        IpAddr::V4(v4) => {
            if is_usable_lan_ipv4(v4) && v4.is_private() {
                3
            } else if is_usable_lan_ipv4(v4) {
                2
            } else if v4.is_loopback() {
                1
            } else {
                // Drop Surge/Clash 198.18.0.0/15 TUN fake-IPs, link-local 169.254.x.x, etc.
                0
            }
        }
        IpAddr::V6(v6) => {
            if !v6.is_loopback() && !v6.is_unspecified() && !v6.is_multicast() {
                2
            } else {
                0
            }
        }
    }
}

fn upsert_discovered_host(
    hosts: &mut Vec<DiscoveredHost>,
    incoming: DiscoveredHost,
    now_ms: u64,
) {
    let incoming_prio = discovered_ip_priority(incoming.source_ip);
    if incoming_prio == 0 {
        return;
    }

    if let Some(existing) = hosts
        .iter_mut()
        .find(|d| d.beacon.host_id == incoming.beacon.host_id)
    {
        let existing_prio = discovered_ip_priority(existing.source_ip);
        if incoming_prio >= existing_prio || now_ms.saturating_sub(existing.seen_at_ms) > 6_000 {
            *existing = incoming;
        } else {
            existing.seen_at_ms = existing.seen_at_ms.max(incoming.seen_at_ms);
        }
    } else {
        hosts.push(incoming);
    }

    hosts.retain(|d| now_ms.saturating_sub(d.seen_at_ms) <= 12_000);
    hosts.sort_by(|a, b| {
        a.beacon
            .host_name
            .cmp(&b.beacon.host_name)
            .then_with(|| a.beacon.host_id.cmp(&b.beacon.host_id))
    });
}

fn detect_local_lan_broadcast_ipv4() -> Option<Ipv4Addr> {
    #[cfg(target_os = "macos")]
    if let Some((iface, ip)) = detect_macos_physical_lan_iface_and_ipv4() {
        let mask = Command::new("ipconfig")
            .args(["getoption", iface, "subnet_mask"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .trim()
                    .parse::<Ipv4Addr>()
                    .ok()
            })
            .unwrap_or(Ipv4Addr::new(255, 255, 255, 0));
        let bcast = Ipv4Addr::from((u32::from(ip) & u32::from(mask)) | !u32::from(mask));
        return Some(bcast);
    }
    None
}

pub fn gpu_vendor_display(vendor: sillicon_gpu_vendor_t, lang: crate::i18n::Language) -> &'static str {
    let is_zh = lang == crate::i18n::Language::ZhCn;
    match vendor {
        sillicon_gpu_vendor_t::SILLICON_GPU_VENDOR_APPLE => "Apple Silicon GPU (Metal)",
        sillicon_gpu_vendor_t::SILLICON_GPU_VENDOR_NVIDIA => "NVIDIA GPU (NVDEC)",
        sillicon_gpu_vendor_t::SILLICON_GPU_VENDOR_INTEL => "Intel GPU (OneVPL / QuickSync)",
        sillicon_gpu_vendor_t::SILLICON_GPU_VENDOR_AMD => "AMD Radeon GPU (VCN 4:2:0)",
        sillicon_gpu_vendor_t::SILLICON_GPU_VENDOR_QUALCOMM => "Qualcomm Adreno GPU",
        sillicon_gpu_vendor_t::SILLICON_GPU_VENDOR_MEDIATEK => "MediaTek GPU",
        sillicon_gpu_vendor_t::SILLICON_GPU_VENDOR_UNKNOWN => {
            if is_zh { "标准图形适配器" } else { "Standard Graphics Adapter" }
        }
    }
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn open_macos_privacy_settings(pane: &str) {
    #[cfg(target_os = "macos")]
    {
        let url = format!("x-apple.systempreferences:com.apple.preference.security?{pane}");
        let _ = Command::new("open").arg(url).spawn();
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = pane;
    }
}

#[derive(Debug, Clone)]
pub struct ManagedRemoteWindow {
    pub window_id: MacWindowId,
    pub bundle_id: String,
    pub title: String,
    pub bounds_pt: RectPt,
    pub fake_minimized: bool,
    pub seamless_spawned: bool,
    #[cfg_attr(not(feature = "dev-tools"), allow(dead_code))]
    pub hit_rects: Vec<InteractiveHitRect>,
}

#[derive(Debug, Clone)]
#[cfg_attr(not(feature = "dev-tools"), allow(dead_code))]
pub struct WireEventRecord {
    pub seq: u64,
    pub priority: PriorityClass,
    pub summary: String,
}

#[derive(Debug, Clone)]
pub struct BundleRemapRule {
    pub bundle_id: String,
    pub label: String,
    pub remap_ctrl_to_cmd: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteMenuItem {
    pub title: String,
    #[serde(default = "menu_item_default_enabled")]
    pub enabled: bool,
    #[serde(default)]
    pub shortcut: Option<String>,
    #[serde(default)]
    pub children: Vec<RemoteMenuItem>,
}

fn menu_item_default_enabled() -> bool {
    true
}

#[derive(Debug, Clone)]
pub struct ConsoleSharedSnapshot {
    pub connected: bool,
    pub status_line: String,
    pub active_track: HostTrack,
    pub negotiated_profile: Option<NegotiatedMediaProfile>,
    pub local_hw_caps: sillicon_hw_caps_t,
    pub bus_telemetry: BusTelemetrySnapshot,
    pub live_quic_rtt_ms: f32,
    pub srtp_packets_received: u64,
    pub srtp_nack_count: u64,
    pub cpu_readback_bytes: u64,
    #[cfg_attr(not(feature = "dev-tools"), allow(dead_code))]
    pub active_vram_handle: String,
    pub frame_times_ms: VecDeque<f32>,
    pub wire_log: VecDeque<WireEventRecord>,
    pub notifications: VecDeque<String>,
    pub host_accessibility_trusted: bool,
    pub host_screen_recording_trusted: bool,
    pub host_gpu_display_name: String,
    pub driverkit_connected: bool,
    pub active_touch_tier: TouchCompatibilityTier,
    pub host_server_running: bool,
    pub host_server_port: u16,
    pub host_connected_clients: u64,
    pub host_server_status: String,
    pub host_pairing_code: String,
    pub discovered_hosts: Vec<DiscoveredHost>,
    pub connected_remote_addr: Option<String>,
    pub connected_pairing_code: Option<String>,
    pub using_tcp_fallback: bool,
    pub remote_catalog_windows: Option<Vec<RemoteWindowSummary>>,
    pub remote_app_icons: HashMap<String, (u32, u32, Vec<u8>)>,
    pub remote_menu_bar: Option<(MacWindowId, String, Vec<RemoteMenuItem>)>,
    pub pending_remote_menu_window_id: Option<MacWindowId>,
    pub virtual_display_active: bool,
    pub virtual_display_id: u32,
    pub virtual_display_summary: String,
    pub headless_detected: bool,
}

impl Default for ConsoleSharedSnapshot {
    fn default() -> Self {
        let local_hw_caps = probe_local_hardware_caps().unwrap_or_default();
        let active_vram_handle = if cfg!(target_os = "windows") {
            "DXGI NT HANDLE (ID3D11Texture2D, 0 CPU Readback)".to_string()
        } else {
            "IOSurfaceID -> MTLTexture (0 CPU Readback)".to_string()
        };
        Self {
            connected: false,
            status_line: String::new(),
            active_track: HostTrack::AppleSiliconNative,
            negotiated_profile: None,
            local_hw_caps,
            bus_telemetry: BusTelemetrySnapshot::default(),
            live_quic_rtt_ms: 0.0,
            srtp_packets_received: 0,
            srtp_nack_count: 0,
            cpu_readback_bytes: 0,
            active_vram_handle,
            frame_times_ms: VecDeque::from(vec![8.2, 8.4, 7.9, 8.1, 8.0, 8.3]),
            wire_log: VecDeque::new(),
            notifications: VecDeque::new(),
            host_accessibility_trusted: false,
            host_screen_recording_trusted: false,
            host_gpu_display_name: "Probing local GPU...".into(),
            driverkit_connected: false,
            active_touch_tier: TouchCompatibilityTier::Tier2CgEventGestureSynth,
            host_server_running: false,
            host_server_port: 5950,
            host_connected_clients: 0,
            host_server_status: String::new(),
            host_pairing_code: generate_pairing_code(),
            discovered_hosts: Vec::new(),
            connected_remote_addr: None,
            connected_pairing_code: None,
            using_tcp_fallback: false,
            remote_catalog_windows: None,
            remote_app_icons: HashMap::new(),
            remote_menu_bar: None,
            pending_remote_menu_window_id: None,
            virtual_display_active: false,
            virtual_display_id: 0,
            virtual_display_summary: String::new(),
            headless_detected: false,
        }
    }
}

pub fn find_sillicon_agent_binary() -> Option<std::path::PathBuf> {
    let sibling = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("sillicon-agent")));
    let ws_debug =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mac-host/SilliconAgent/.build/debug/sillicon-agent");
    let ws_release =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mac-host/SilliconAgent/.build/release/sillicon-agent");
    let candidates: [Option<std::path::PathBuf>; 6] = if cfg!(debug_assertions) {
        [
            sibling,
            Some(std::path::PathBuf::from(
                "mac-host/SilliconAgent/.build/debug/sillicon-agent",
            )),
            Some(ws_debug),
            Some(std::path::PathBuf::from(
                "mac-host/SilliconAgent/.build/release/sillicon-agent",
            )),
            Some(ws_release),
            Some(std::path::PathBuf::from(
                "/Applications/Sillicon.app/Contents/MacOS/sillicon-agent",
            )),
        ]
    } else {
        [
            sibling,
            Some(std::path::PathBuf::from(
                "mac-host/SilliconAgent/.build/release/sillicon-agent",
            )),
            Some(ws_release),
            Some(std::path::PathBuf::from(
                "mac-host/SilliconAgent/.build/debug/sillicon-agent",
            )),
            Some(ws_debug),
            Some(std::path::PathBuf::from(
                "/Applications/Sillicon.app/Contents/MacOS/sillicon-agent",
            )),
        ]
    };
    candidates.into_iter().flatten().find(|p| p.exists())
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn launch_menu_bar_host(port: u16, pairing_code: &str, spawn_daemon: bool) -> Result<(), String> {
    let bin = find_sillicon_agent_binary()
        .ok_or_else(|| "sillicon-agent binary not found".to_string())?;
    let mut cmd = Command::new(bin);
    cmd.arg("--menu-bar")
        .arg("--port")
        .arg(port.to_string())
        .arg("--pairing-code")
        .arg(pairing_code);
    if !spawn_daemon {
        cmd.arg("--no-spawn-daemon");
    }
    cmd.spawn().map(|_| ()).map_err(|e| e.to_string())
}

pub fn local_client_decode_caps(hw: &sillicon_hw_caps_t) -> ClientDecodeCaps {
    let platform = if cfg!(target_os = "windows") {
        ClientPlatform::Windows
    } else if cfg!(target_os = "ios") {
        ClientPlatform::IosOrIpadOs
    } else if cfg!(target_os = "android") {
        ClientPlatform::Android
    } else {
        ClientPlatform::MacOs
    };

    let gpu_vendor = match hw.vendor {
        sillicon_gpu_vendor_t::SILLICON_GPU_VENDOR_APPLE => GpuVendor::Apple,
        sillicon_gpu_vendor_t::SILLICON_GPU_VENDOR_NVIDIA => GpuVendor::Nvidia,
        sillicon_gpu_vendor_t::SILLICON_GPU_VENDOR_INTEL => GpuVendor::Intel,
        sillicon_gpu_vendor_t::SILLICON_GPU_VENDOR_AMD => GpuVendor::Amd,
        sillicon_gpu_vendor_t::SILLICON_GPU_VENDOR_QUALCOMM => GpuVendor::Qualcomm,
        sillicon_gpu_vendor_t::SILLICON_GPU_VENDOR_MEDIATEK => GpuVendor::MediaTek,
        sillicon_gpu_vendor_t::SILLICON_GPU_VENDOR_UNKNOWN => GpuVendor::Unknown,
    };

    ClientDecodeCaps {
        platform,
        gpu_vendor,
        supports_avc_420_hw: hw.supports_avc_420_hw,
        supports_hevc_420_hw: hw.supports_hevc_420_hw,
        supports_hevc_444_8bit_hw: hw.supports_hevc_444_8bit_hw,
        supports_hevc_444_10bit_hw: hw.supports_hevc_444_10bit_hw,
        max_displays: 2,
    }
}

/// Interactive Console Controller owning the Tokio runtime, live QUIC bus, WM state, and policy.
pub struct ConsoleRuntime {
    pub tokio_runtime: tokio::runtime::Runtime,
    pub shared: Arc<Mutex<ConsoleSharedSnapshot>>,
    pub active_bus: Arc<Mutex<Option<SessionBus>>>,
    pub slot_manager: SlotManager,
    pub windows: Vec<ManagedRemoteWindow>,
    pub overflow_popups: Vec<(MacWindowId, MacWindowId, UvRect)>,
    pub viewport_coord: ViewportCoordinator,
    pub viewport_metrics: ViewportMetrics,
    pub derived_viewport_layout: DerivedViewportLayout,
    pub viewport_debounce_pending: bool,
    #[cfg_attr(not(feature = "dev-tools"), allow(dead_code))]
    pub viewport_last_change_ms: u64,
    pub now_sim_ms: u64,
    pub touch_tier: TouchCompatibilityTier,
    pub gesture_guard_pt: f32,
    pub clipboard_lazy_pull: bool,
    pub drag_enter_prestage: bool,
    pub virtual_smb_drive: bool,
    pub audio_enabled: bool,
    pub allow_tcp_fallback: bool,
    pub headless_virtual_display: bool,
    pub bundle_rules: Vec<BundleRemapRule>,
    #[cfg_attr(not(feature = "dev-tools"), allow(dead_code))]
    pub next_window_id: u64,
    pub next_wire_sequence: u64,
    host_server_task: Option<tokio::task::JoinHandle<()>>,
    host_agent_stdin: Arc<Mutex<Option<tokio::process::ChildStdin>>>,
    client_session_task: Option<tokio::task::JoinHandle<()>>,
}

impl Drop for ConsoleRuntime {
    fn drop(&mut self) {
        self.stop_host_server();
        if let Some(h) = self.client_session_task.take() {
            h.abort();
        }
    }
}

impl std::fmt::Debug for ConsoleRuntime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConsoleRuntime")
            .field("windows", &self.windows.len())
            .finish()
    }
}

impl Default for ConsoleRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl ConsoleRuntime {
    pub fn new() -> Self {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .worker_threads(2)
            .build()
            .expect("tokio multi-thread runtime");

        let mut slot_manager = SlotManager::new_standard();
        let initial_windows = vec![
            ManagedRemoteWindow {
                window_id: 1001,
                bundle_id: "com.apple.Finder".into(),
                title: "Macintosh HD — Finder".into(),
                bounds_pt: RectPt {
                    x: 80.0,
                    y: 70.0,
                    width: 980.0,
                    height: 640.0,
                },
                fake_minimized: false,
                seamless_spawned: false,
                hit_rects: default_hit_rects(),
            },
            ManagedRemoteWindow {
                window_id: 1002,
                bundle_id: "com.apple.Terminal".into(),
                title: "zsh — sillicon-workspace".into(),
                bounds_pt: RectPt {
                    x: 180.0,
                    y: 120.0,
                    width: 880.0,
                    height: 560.0,
                },
                fake_minimized: false,
                seamless_spawned: false,
                hit_rects: default_hit_rects(),
            },
        ];
        for w in &initial_windows {
            let _ = slot_manager.upsert_surface(w.window_id, SurfaceRole::StandardWindow, None);
        }

        let viewport_metrics = ViewportMetrics {
            width_pt: 951.0,
            height_pt: 669.0,
            scale_factor: 3.0,
            horizontal_size_class: LayoutSizeClass::Regular,
            vertical_size_class: LayoutSizeClass::Regular,
            posture: FoldablePosture::FlatUnfolded,
            hinge_reserved_region: None,
            remote_app_min_width_pt: Some(640.0),
        };
        let mut viewport_coord = ViewportCoordinator::new();
        let derived_viewport_layout = viewport_coord
            .on_viewport_changed(0, viewport_metrics.clone())
            .expect("initial viewport commits immediately");

        let mut runtime = Self {
            tokio_runtime: rt,
            shared: Arc::new(Mutex::new(ConsoleSharedSnapshot::default())),
            active_bus: Arc::new(Mutex::new(None)),
            slot_manager,
            windows: initial_windows,
            overflow_popups: Vec::new(),
            viewport_coord,
            viewport_metrics,
            derived_viewport_layout,
            viewport_debounce_pending: false,
            viewport_last_change_ms: 0,
            now_sim_ms: 0,
            touch_tier: TouchCompatibilityTier::Tier2CgEventGestureSynth,
            gesture_guard_pt: sillicon_wm::HOST_GESTURE_GUARD_INSET_PT,
            clipboard_lazy_pull: true,
            drag_enter_prestage: true,
            virtual_smb_drive: false,
            audio_enabled: true,
            allow_tcp_fallback: false,
            headless_virtual_display: false,
            bundle_rules: vec![
                BundleRemapRule {
                    bundle_id: "com.apple.Terminal".into(),
                    label: "Terminal.app (Keep Ctrl)".into(),
                    remap_ctrl_to_cmd: false,
                },
                BundleRemapRule {
                    bundle_id: "com.googlecode.iterm2".into(),
                    label: "iTerm2 (Keep Ctrl)".into(),
                    remap_ctrl_to_cmd: false,
                },
                BundleRemapRule {
                    bundle_id: "com.apple.Safari".into(),
                    label: "Safari (Ctrl -> Cmd)".into(),
                    remap_ctrl_to_cmd: true,
                },
                BundleRemapRule {
                    bundle_id: "com.apple.dt.Xcode".into(),
                    label: "Xcode 27 (Ctrl -> Cmd)".into(),
                    remap_ctrl_to_cmd: true,
                },
            ],
            next_window_id: 1003,
            next_wire_sequence: 1,
            host_server_task: None,
            host_agent_stdin: Arc::new(Mutex::new(None)),
            client_session_task: None,
        };

        runtime.refresh_live_agent_probe();
        runtime.start_lan_discovery_listener();
        runtime
    }

    pub fn snapshot(&self) -> ConsoleSharedSnapshot {
        self.shared.blocking_lock().clone()
    }

    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn regenerate_pairing_code(&mut self) -> String {
        let code = generate_pairing_code();
        if let Ok(mut s) = self.shared.try_lock() {
            s.host_pairing_code = code.clone();
        }
        code
    }

    fn start_lan_discovery_listener(&self) {
        let shared = self.shared.clone();
        self.tokio_runtime.spawn(async move {
            let Ok((_, mut rx, _handle)) = spawn_beacon_listener(DEFAULT_DISCOVERY_UDP_PORT).await
            else {
                return;
            };
            while let Some(host) = rx.recv().await {
                let now_ms = unix_now_ms();
                let mut s = shared.lock().await;
                upsert_discovered_host(&mut s.discovered_hosts, host, now_ms);
            }
        });
    }

    pub fn sync_remote_windows_if_updated(&mut self) {
        let maybe_catalog = {
            if let Ok(mut s) = self.shared.try_lock() {
                s.remote_catalog_windows.take()
            } else {
                None
            }
        };
        if let Some(catalog) = maybe_catalog
            && !catalog.is_empty()
        {
            let mut live = Vec::new();
            let mut new_sm = match self.slot_manager.mode() {
                sillicon_wm::DisplayTopologyMode::ParavirtSingleCanvas {
                    width_px,
                    height_px,
                } => SlotManager::new_paravirt_locked(width_px, height_px),
                _ => SlotManager::new_standard(),
            };
            for item in catalog.into_iter().take(new_sm.max_slots()) {
                if new_sm
                    .upsert_surface(item.window_id, SurfaceRole::StandardWindow, None)
                    .is_ok()
                {
                    live.push(ManagedRemoteWindow {
                        window_id: item.window_id,
                        bundle_id: item.bundle_id,
                        title: item.title,
                        bounds_pt: RectPt {
                            x: 100.0,
                            y: 80.0,
                            width: item.width_pt.max(480.0),
                            height: item.height_pt.max(360.0),
                        },
                        fake_minimized: false,
                        seamless_spawned: false,
                        hit_rects: default_hit_rects(),
                    });
                }
            }
            if !live.is_empty() {
                self.windows = live;
                self.slot_manager = new_sm;
            }
        }
    }

    /// Probes the local `SilliconAgent` binary (on macOS) for live standard windows & TCC state.
    pub fn refresh_live_agent_probe(&mut self) {
        if !cfg!(target_os = "macos") {
            if let Ok(mut s) = self.shared.try_lock() {
                s.host_gpu_display_name = format!(
                    "Client GPU Vendor {:?} (PCI {:04x}:{:04x})",
                    s.local_hw_caps.vendor,
                    s.local_hw_caps.pci_vendor_id,
                    s.local_hw_caps.pci_device_id
                );
            }
            return;
        }

        if let Some(cand) = find_sillicon_agent_binary()
            && let Ok(out) = Command::new(&cand).arg("--json").output()
            && out.status.success()
            && let Ok(val) = serde_json::from_slice::<serde_json::Value>(&out.stdout)
        {
                let ax = val
                    .get("accessibilityTrusted")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let sc = val
                    .get("screenRecordingTrusted")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let gpu = val
                    .pointer("/host/metalDeviceName")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Apple Metal GPU")
                    .to_string();

                if let Some(arr) = val.get("standardWindows").and_then(|v| v.as_array())
                    && !arr.is_empty()
                {
                    let mut live = Vec::new();
                    let mut new_sm = match self.slot_manager.mode() {
                        sillicon_wm::DisplayTopologyMode::ParavirtSingleCanvas {
                            width_px,
                            height_px,
                        } => SlotManager::new_paravirt_locked(width_px, height_px),
                        _ => SlotManager::new_standard(),
                    };
                    for item in arr.iter().take(new_sm.max_slots()) {
                        let wid = item.get("windowId").and_then(|v| v.as_u64()).unwrap_or(1);
                        let owner = item
                            .get("ownerName")
                            .and_then(|v| v.as_str())
                            .unwrap_or("macOS App");
                        let title = item
                            .get("title")
                            .and_then(|v| v.as_str())
                            .filter(|t| !t.is_empty())
                            .unwrap_or(owner);
                        let bundle = item
                            .get("bundleIdentifier")
                            .and_then(|v| v.as_str())
                            .unwrap_or("com.apple.app")
                            .to_string();
                        let bx = item
                            .pointer("/boundsPt/x")
                            .and_then(|v| v.as_f64())
                            .unwrap_or(80.0) as f32;
                        let by = item
                            .pointer("/boundsPt/y")
                            .and_then(|v| v.as_f64())
                            .unwrap_or(80.0) as f32;
                        let bw = item
                            .pointer("/boundsPt/width")
                            .and_then(|v| v.as_f64())
                            .unwrap_or(960.0) as f32;
                        let bh = item
                            .pointer("/boundsPt/height")
                            .and_then(|v| v.as_f64())
                            .unwrap_or(640.0) as f32;

                        let display_title = if title.is_empty() || title == owner {
                            owner.to_string()
                        } else {
                            format!("{owner} · {title}")
                        };

                        if new_sm
                            .upsert_surface(wid, SurfaceRole::StandardWindow, None)
                            .is_ok()
                        {
                            live.push(ManagedRemoteWindow {
                                window_id: wid,
                                bundle_id: bundle,
                                title: display_title,
                                bounds_pt: RectPt {
                                    x: bx,
                                    y: by,
                                    width: bw,
                                    height: bh,
                                },
                                fake_minimized: false,
                                seamless_spawned: false,
                                hit_rects: default_hit_rects(),
                            });
                        }
                    }
                    if !live.is_empty() {
                        self.windows = live;
                        self.slot_manager = new_sm;
                    }
                }

                let mut s = self.shared.blocking_lock();
                s.host_accessibility_trusted = ax;
                s.host_screen_recording_trusted = sc;
                s.host_gpu_display_name = gpu;
                return;
        }
    }

    #[allow(dead_code)]
    pub fn refresh_connected_windows(&mut self) {
        let is_remote = self
            .shared
            .try_lock()
            .is_ok_and(|s| s.connected && s.connected_remote_addr.is_some());
        if is_remote {
            self.dispatch_bus_message(ControlMessage::P1(
                P1WindowMessage::RefreshWindowCatalogRequest,
            ));
        } else {
            self.refresh_live_agent_probe();
        }
    }

    pub fn connect_session(&mut self, profile: &HostProfile, auth: AuthMechanism, password: &str) {
        if let Some(prev) = self.client_session_task.take() {
            prev.abort();
        }
        let track = profile.track_hint;
        self.apply_host_track_policy(track);

        let shared = self.shared.clone();
        let active_bus = self.active_bus.clone();
        let pass = password.to_string();
        let user = profile.username.clone();
        let is_loopback = profile.is_local_loopback;
        let allow_tcp_fallback = self.allow_tcp_fallback;
        let (norm_host, norm_port) = normalize_host_and_port(&profile.address, profile.port.max(1));
        let addr_str = format_host_port(&norm_host, norm_port);
        let quic_port = norm_port.saturating_add(1);
        let quic_host = format_host_port(&norm_host, quic_port);

        let handle = self.tokio_runtime.spawn(async move {
            {
                let mut s = shared.lock().await;
                s.connected = false;
                s.connected_remote_addr = None;
                s.connected_pairing_code = None;
                s.using_tcp_fallback = false;
                s.remote_catalog_windows = None;
                s.status_line = format!("Connecting via SPEC-001/002 ({auth:?})...");
            }

            let host_caps = match track {
                HostTrack::AppleSiliconNative => HostEncodeCaps {
                    track,
                    supports_hevc_444: true,
                    supports_hevc_420: true,
                    supports_avc_420: true,
                    max_virtual_displays: 2,
                },
                HostTrack::X86HardwareVideoToolbox => HostEncodeCaps {
                    track,
                    supports_hevc_444: false,
                    supports_hevc_420: true,
                    supports_avc_420: true,
                    max_virtual_displays: 2,
                },
                HostTrack::ParavirtSoftwareX264 => HostEncodeCaps {
                    track,
                    supports_hevc_444: false,
                    supports_hevc_420: false,
                    supports_avc_420: true,
                    max_virtual_displays: 1,
                },
            };

            let client_caps = {
                let s = shared.lock().await;
                local_client_decode_caps(&s.local_hw_caps)
            };

            if is_loopback {
                {
                    let mut s = shared.lock().await;
                    s.connected_remote_addr = None;
                    s.connected_pairing_code = None;
                }
                if let Err(err) = run_in_process_loopback_session(
                    shared.clone(),
                    active_bus.clone(),
                    host_caps,
                    client_caps,
                    ClientCredentials {
                        username: user,
                        password: pass,
                        preferred_auth: auth,
                    },
                )
                .await
                {
                    let mut s = shared.lock().await;
                    s.connected = false;
                    s.status_line = format!("Loopback session error: {err}");
                }
            } else {
                let tcp_res =
                    tokio::time::timeout(Duration::from_secs(10), TcpStream::connect(&addr_str))
                        .await;
                let mut stream = match tcp_res {
                    Ok(Ok(stream)) => {
                        let _ = stream.set_nodelay(true);
                        stream
                    }
                    Ok(Err(e)) => {
                        let mut s = shared.lock().await;
                        s.connected = false;
                        s.status_line = format!("TCP connect {addr_str} failed: {e}");
                        return;
                    }
                    Err(_) => {
                        let mut s = shared.lock().await;
                        s.connected = false;
                        s.status_line = format!("TCP connect {addr_str} timed out");
                        return;
                    }
                };
                let peer_quic_addr = stream
                    .peer_addr()
                    .ok()
                    .map(|p| SocketAddr::new(normalize_ip(p.ip()), quic_port));

                let creds = ClientCredentials {
                    username: user,
                    password: pass.clone(),
                    preferred_auth: auth,
                };
                let outcome = match run_client_handshake(&mut stream, &creds, &client_caps).await {
                    Ok(o) => o,
                    Err(e) => {
                        let mut s = shared.lock().await;
                        s.connected = false;
                        s.status_line = format!("Handshake / Pairing rejected: {e}");
                        return;
                    }
                };

                let mut stream_opt = if allow_tcp_fallback {
                    Some(stream)
                } else {
                    drop(stream);
                    None
                };

                let qaddr = match peer_quic_addr {
                    Some(addr) => addr,
                    None => {
                        let Some(resolved) = tokio::net::lookup_host(&quic_host)
                            .await
                            .ok()
                            .and_then(|mut it| it.next())
                        else {
                            let mut s = shared.lock().await;
                            s.connected = false;
                            s.status_line = format!("QUIC address resolve failed: {quic_host}");
                            return;
                        };
                        resolved
                    }
                };

                let tel = Arc::new(BusTelemetryCounters::default());
                let quic_timeout = if allow_tcp_fallback {
                    Duration::from_secs(5)
                } else {
                    Duration::from_secs(12)
                };
                let quic_attempt =
                    tokio::time::timeout(quic_timeout, connect_client_bus(qaddr, None)).await;
                let quic_res = match quic_attempt {
                    Ok(Ok(pair)) => Ok(pair),
                    Ok(Err(e)) => Err(format!("QUIC {qaddr} connect failed: {e}")),
                    Err(_) => Err(format!("QUIC {qaddr} connect timed out")),
                };

                let mut _keep_ep_alive = None;
                let mut _keep_tcp_guard = None;
                let (bus, mut ctrl_rx) = match quic_res {
                    Ok((cli_ep, cli_conn)) => {
                        drop(stream_opt.take());
                        _keep_ep_alive = Some(cli_ep);
                        let qbus = QuinnControlBus::with_telemetry(cli_conn.clone(), tel.clone());
                        let (ctrl_rx, _video_rx) =
                            spawn_incoming_dispatch_with_video(cli_conn, tel.clone());
                        (SessionBus::Quic(qbus), ctrl_rx)
                    }
                    Err(quic_err) if allow_tcp_fallback => {
                        let Some(mut stream) = stream_opt.take() else {
                            let mut s = shared.lock().await;
                            s.connected = false;
                            s.status_line = quic_err;
                            return;
                        };
                        match tokio::time::timeout(
                            Duration::from_secs(5),
                            client_upgrade_tcp_stream(&mut stream),
                        )
                        .await
                        {
                            Ok(Ok(())) => {
                                let (tbus, ctrl_rx, _v_rx, _a_rx, tcp_guard) =
                                    spawn_tcp_bus_with_media(
                                        stream,
                                        TcpRole::Client,
                                        &outcome.keys.quic_session_token,
                                        tel.clone(),
                                    );
                                _keep_tcp_guard = Some(tcp_guard);
                                (SessionBus::Tcp(tbus), ctrl_rx)
                            }
                            Ok(Err(tcp_err)) => {
                                let mut s = shared.lock().await;
                                s.connected = false;
                                s.status_line = format!("{quic_err}; TCP fallback failed: {tcp_err}");
                                return;
                            }
                            Err(_) => {
                                let mut s = shared.lock().await;
                                s.connected = false;
                                s.status_line = format!("{quic_err}; TCP fallback timed out");
                                return;
                            }
                        }
                    }
                    Err(quic_err) => {
                        let mut s = shared.lock().await;
                        s.connected = false;
                        s.status_line = quic_err;
                        return;
                    }
                };

                *active_bus.lock().await = Some(bus.clone());
                let is_tcp_fallback = bus.is_tcp_fallback();
                {
                    let mut s = shared.lock().await;
                    s.connected = true;
                    s.connected_remote_addr = Some(addr_str.clone());
                    s.connected_pairing_code = Some(pass);
                    s.using_tcp_fallback = is_tcp_fallback;
                    s.active_track = outcome.host_caps.track;
                    s.negotiated_profile = Some(outcome.media_profile);
                    s.live_quic_rtt_ms = bus.rtt_ms();
                    s.remote_menu_bar = None;
                    s.pending_remote_menu_window_id = None;
                    s.status_line = if is_tcp_fallback {
                        format!("Connected to {addr_str} ({}, TCP fallback)", outcome.authenticated_user)
                    } else {
                        format!("Connected to {addr_str} ({})", outcome.authenticated_user)
                    };
                }

                let shared_rx = shared.clone();
                let active_bus_rx = active_bus.clone();
                let mut requested_icons = HashSet::new();
                let mut rtt_tick = tokio::time::interval(Duration::from_millis(500));
                let mut ping_div = 0u64;
                loop {
                    tokio::select! {
                        _ = rtt_tick.tick() => {
                            ping_div = ping_div.wrapping_add(1);
                            if ping_div % 4 == 0 {
                                let _ = bus.send_keepalive_ping().await;
                            }
                            let mut s = shared_rx.lock().await;
                            s.live_quic_rtt_ms = bus.rtt_ms();
                            s.bus_telemetry = tel.snapshot();
                        }
                        maybe_msg = ctrl_rx.recv() => {
                            let Some(msg) = maybe_msg else {
                                break;
                            };
                            let mut s = shared_rx.lock().await;
                            s.bus_telemetry = tel.snapshot();
                            s.live_quic_rtt_ms = bus.rtt_ms();
                            match msg {
                                ControlMessage::P1(P1WindowMessage::RemoteWindowCatalog {
                                    windows, ..
                                }) => {
                                    let mut to_request = Vec::new();
                                    for w in &windows {
                                        if !s.remote_app_icons.contains_key(&w.bundle_id)
                                            && requested_icons.insert(w.bundle_id.clone())
                                        {
                                            to_request.push(w.bundle_id.clone());
                                        }
                                    }
                                    s.remote_catalog_windows = Some(windows);
                                    drop(s);
                                    for bundle_id in to_request {
                                        if let Some(bus) = active_bus_rx.lock().await.as_ref() {
                                            let _ = bus
                                                .send(&ControlMessage::P2(
                                                    P2BridgeMessage::AppIconRequest { bundle_id },
                                                ))
                                                .await;
                                        }
                                    }
                                }
                                ControlMessage::P2(P2BridgeMessage::AppIconResponse {
                                    bundle_id,
                                    width_px,
                                    height_px,
                                    rgba_bytes,
                                }) => {
                                    if width_px > 0 && height_px > 0 && !rgba_bytes.is_empty() {
                                        s.remote_app_icons
                                            .insert(bundle_id, (width_px, height_px, rgba_bytes));
                                    }
                                }
                                ControlMessage::P1(P1WindowMessage::LazyGlobalMenuTreeJson {
                                    bundle_id,
                                    menu_json,
                                }) => {
                                    let items = serde_json::from_str::<Vec<RemoteMenuItem>>(&menu_json)
                                        .unwrap_or_default();
                                    let wid = s.pending_remote_menu_window_id.take().unwrap_or(0);
                                    s.remote_menu_bar = Some((wid, bundle_id, items));
                                }
                                ControlMessage::P2(P2BridgeMessage::TouchDriverStatus {
                                    active_tier,
                                    driverkit_connected,
                                }) => {
                                    s.active_touch_tier = active_tier;
                                    s.driverkit_connected = driverkit_connected;
                                }
                                _ => {}
                            }
                        }
                    }
                }
                *active_bus_rx.lock().await = None;
                let mut s = shared_rx.lock().await;
                if s.connected {
                    s.connected = false;
                    s.connected_remote_addr = None;
                    s.connected_pairing_code = None;
                    s.using_tcp_fallback = false;
                    s.negotiated_profile = None;
                    s.live_quic_rtt_ms = 0.0;
                    s.remote_app_icons.clear();
                    s.remote_menu_bar = None;
                    s.pending_remote_menu_window_id = None;
                    s.status_line = "Disconnected from host".into();
                }
            }
        });
        self.client_session_task = Some(handle);
    }

    pub fn disconnect_session(&mut self) {
        if let Some(h) = self.client_session_task.take() {
            h.abort();
        }
        let shared = self.shared.clone();
        let active_bus = self.active_bus.clone();
        self.tokio_runtime.spawn(async move {
            *active_bus.lock().await = None;
            let mut s = shared.lock().await;
            s.connected = false;
            s.connected_remote_addr = None;
            s.connected_pairing_code = None;
            s.using_tcp_fallback = false;
            s.remote_catalog_windows = None;
            s.remote_app_icons.clear();
            s.remote_menu_bar = None;
            s.pending_remote_menu_window_id = None;
            s.live_quic_rtt_ms = 0.0;
            s.negotiated_profile = None;
            s.status_line = "Disconnected".into();
        });
    }

    /// Starts the real TCP (`0.0.0.0:<port>`) + QUIC (`<port+1>`) + UDP Beacon + Agent stdio host.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn start_host_server(&mut self, port: u16, password: String) {
        self.stop_host_server();
        let shared = self.shared.clone();
        let agent_stdin = self.host_agent_stdin.clone();
        let headless_virtual = self.headless_virtual_display;
        let track = {
            let s = self.shared.blocking_lock();
            s.active_track
        };
        let handle = self.tokio_runtime.spawn(async move {
            if let Err(err) = run_host_server_loop(
                port,
                password,
                track,
                Some(shared.clone()),
                headless_virtual,
                Some(agent_stdin),
            )
            .await
            {
                let mut s = shared.lock().await;
                s.host_server_running = false;
                s.host_server_status = err;
            }
        });
        self.host_server_task = Some(handle);
    }

    pub fn stop_host_server(&mut self) {
        if let Some(h) = self.host_server_task.take() {
            h.abort();
        }
        let stdin_slot = self.host_agent_stdin.clone();
        self.tokio_runtime.spawn(async move {
            *stdin_slot.lock().await = None;
        });
        if let Ok(mut s) = self.shared.try_lock() {
            s.host_server_running = false;
            s.host_server_status.clear();
            s.virtual_display_active = false;
            s.virtual_display_id = 0;
            s.virtual_display_summary.clear();
        }
    }

    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn set_headless_virtual_display(&mut self, enabled: bool) {
        self.headless_virtual_display = enabled;
        let stdin_slot = self.host_agent_stdin.clone();
        let shared = self.shared.clone();
        self.tokio_runtime.spawn(async move {
            write_agent_cmd(
                &stdin_slot,
                serde_json::json!({
                    "cmd": "enable_virtual_display",
                    "enabled": enabled,
                    "widthPx": 3840,
                    "heightPx": 2160,
                    "hiDPI": true
                }),
            )
            .await;
            if !enabled {
                let mut s = shared.lock().await;
                s.virtual_display_active = false;
                s.virtual_display_id = 0;
                s.virtual_display_summary.clear();
            }
        });
    }

    pub fn apply_host_track_policy(&mut self, track: HostTrack) {
        let prev_windows = self.windows.clone();
        self.slot_manager = if track == HostTrack::ParavirtSoftwareX264 {
            SlotManager::new_paravirt_locked(2560, 1440)
        } else {
            SlotManager::new_standard()
        };
        let mut kept = Vec::new();
        for w in prev_windows {
            if self
                .slot_manager
                .upsert_surface(w.window_id, SurfaceRole::StandardWindow, None)
                .is_ok()
            {
                kept.push(w);
            }
        }
        self.windows = kept;
        if let Ok(mut s) = self.shared.try_lock() {
            s.active_track = track;
        }
    }

    #[cfg_attr(not(feature = "dev-tools"), allow(dead_code))]
    pub fn add_managed_window(&mut self, bundle_id: &str, title: &str) {
        let wid = self.next_window_id;
        self.next_window_id += 1;

        match self
            .slot_manager
            .upsert_surface(wid, SurfaceRole::StandardWindow, None)
        {
            Ok(notes) => {
                self.windows.push(ManagedRemoteWindow {
                    window_id: wid,
                    bundle_id: bundle_id.into(),
                    title: title.into(),
                    bounds_pt: RectPt {
                        x: 100.0 + (self.windows.len() as f32 * 28.0),
                        y: 90.0 + (self.windows.len() as f32 * 24.0),
                        width: 920.0,
                        height: 600.0,
                    },
                    fake_minimized: false,
                    seamless_spawned: false,
                    hit_rects: default_hit_rects(),
                });
                self.record_wm_notifications(&notes);
                self.dispatch_bus_message(ControlMessage::P1(P1WindowMessage::SlotTableUpdate {
                    slots: self.slot_manager.assignments().values().cloned().collect(),
                }));
            }
            Err(err) => {
                self.push_toast(format!("Slot limit reached: {err}"));
            }
        }
    }

    pub fn close_managed_window(&mut self, window_id: MacWindowId) {
        self.windows.retain(|w| w.window_id != window_id);
        self.overflow_popups.retain(|(_, parent, _)| *parent != window_id);
        if let Some(note) = self.slot_manager.remove_surface(window_id) {
            self.record_wm_notifications(&[note]);
        }
        self.dispatch_bus_message(ControlMessage::P1(P1WindowMessage::CloseRemoteWindowRequest {
            window_id,
        }));
        self.dispatch_bus_message(ControlMessage::P1(P1WindowMessage::SlotTableUpdate {
            slots: self.slot_manager.assignments().values().cloned().collect(),
        }));
    }

    pub fn launch_remote_app(&mut self, app_name_or_bundle: &str) {
        let trimmed = app_name_or_bundle.trim();
        if trimmed.is_empty() {
            return;
        }
        self.dispatch_bus_message(ControlMessage::P1(
            P1WindowMessage::LaunchRemoteAppRequest {
                app_name_or_bundle: trimmed.to_owned(),
            },
        ));
    }

    #[allow(dead_code)]
    pub fn request_remote_menu_bar(&mut self, window_id: MacWindowId) {
        if let Ok(mut s) = self.shared.try_lock() {
            s.pending_remote_menu_window_id = Some(window_id);
        }
        self.dispatch_bus_message(ControlMessage::P1(P1WindowMessage::RequestLazyMenuBar {
            window_id,
        }));
    }

    #[allow(dead_code)]
    pub fn invoke_remote_menu_item(&mut self, window_id: MacWindowId, path: Vec<String>) {
        if path.is_empty() {
            return;
        }
        self.dispatch_bus_message(ControlMessage::P1(P1WindowMessage::InvokeMenuBarItem {
            window_id,
            path,
        }));
    }

    #[cfg_attr(not(feature = "dev-tools"), allow(dead_code))]
    pub fn spawn_overflow_popup(&mut self, parent_id: MacWindowId) {
        let popup_id = self.next_window_id;
        self.next_window_id += 1;
        let overflow_uv = UvRect {
            u_min: 0.0,
            v_min: 0.0,
            u_max: 0.85,
            v_max: 0.85,
        };
        if let Ok(notes) = self.slot_manager.upsert_surface(
            popup_id,
            SurfaceRole::ContextMenu { parent: parent_id },
            Some(overflow_uv),
        ) {
            self.overflow_popups.push((popup_id, parent_id, overflow_uv));
            self.record_wm_notifications(&notes);
            self.dispatch_bus_message(ControlMessage::P1(P1WindowMessage::OverflowPopupDelta {
                popup_id,
                parent_id,
                frame_pt: RectPt {
                    x: 240.0,
                    y: 180.0,
                    width: 220.0,
                    height: 310.0,
                },
                visible: true,
            }));
        }
    }

    pub fn spawn_native_seamless_window(&mut self, window_id: MacWindowId, prefer_zh: bool) {
        let (remote_addr, pairing_code, using_tcp_fallback) = if let Ok(s) = self.shared.try_lock()
        {
            (
                s.connected_remote_addr.clone(),
                s.connected_pairing_code.clone(),
                s.using_tcp_fallback,
            )
        } else {
            (None, None, false)
        };

        if let Some(w) = self.windows.iter_mut().find(|w| w.window_id == window_id) {
            w.seamless_spawned = true;
            let title = w.title.clone();
            let bundle = w.bundle_id.clone();
            let width = w.bounds_pt.width.max(480.0);
            let height = w.bounds_pt.height.max(320.0);
            if let Ok(exe) = std::env::current_exe() {
                let mut cmd = Command::new(exe);
                cmd.arg("--seamless-shell")
                    .arg("--window-id")
                    .arg(window_id.to_string())
                    .arg("--title")
                    .arg(title)
                    .arg("--bundle")
                    .arg(bundle)
                    .arg("--width")
                    .arg(format!("{width:.0}"))
                    .arg("--height")
                    .arg(format!("{height:.0}"))
                    .arg("--lang")
                    .arg(if prefer_zh { "zh" } else { "en" });
                if let Some(addr) = remote_addr {
                    cmd.arg("--remote-addr").arg(addr);
                }
                if let Some(code) = pairing_code
                    && !code.is_empty()
                {
                    cmd.arg("--pairing-code").arg(code);
                }
                if !self.audio_enabled {
                    cmd.arg("--no-audio");
                }
                if self.allow_tcp_fallback {
                    cmd.arg("--allow-tcp-fallback");
                }
                if using_tcp_fallback {
                    cmd.arg("--prefer-tcp");
                }
                let _ = cmd.spawn();
            }
        }
    }

    #[cfg_attr(not(feature = "dev-tools"), allow(dead_code))]
    pub fn trigger_viewport_change(&mut self, metrics: ViewportMetrics) {
        self.now_sim_ms += 20;
        self.viewport_metrics = metrics.clone();
        if let Some(immediate) = self.viewport_coord.on_viewport_changed(self.now_sim_ms, metrics) {
            self.derived_viewport_layout = immediate;
            self.viewport_debounce_pending = false;
        } else {
            self.viewport_last_change_ms = self.now_sim_ms;
            self.viewport_debounce_pending = true;
        }
    }

    pub fn tick_viewport_debounce(&mut self, dt_ms: u64) {
        if !self.viewport_debounce_pending {
            return;
        }
        self.now_sim_ms += dt_ms;
        if let Some(committed) = self.viewport_coord.poll_debounced(self.now_sim_ms) {
            self.derived_viewport_layout = committed;
            self.viewport_debounce_pending = false;
            self.dispatch_bus_message(ControlMessage::P1(
                P1WindowMessage::FoldablePostureSignal {
                    posture: self.viewport_metrics.posture,
                    viewport: self.viewport_metrics.clone(),
                },
            ));
        }
    }

    pub fn dispatch_bus_message(&mut self, msg: ControlMessage) {
        let prio = msg.priority();
        let seq = self.next_wire_sequence;
        self.next_wire_sequence += 1;
        let summary = format!("{msg:?}");
        let short = if summary.len() > 110 {
            format!("{}...", &summary[..110])
        } else {
            summary
        };

        let shared = self.shared.clone();
        let active_bus = self.active_bus.clone();
        self.tokio_runtime.spawn(async move {
            let guard = active_bus.lock().await;
            if let Some(bus) = guard.as_ref() {
                let _ = bus.send(&msg).await;
                let snap = bus.telemetry().snapshot();
                drop(guard);
                let mut s = shared.lock().await;
                s.bus_telemetry = snap;
                s.wire_log.push_front(WireEventRecord {
                    seq,
                    priority: prio,
                    summary: short,
                });
                while s.wire_log.len() > 80 {
                    s.wire_log.pop_back();
                }
            } else {
                drop(guard);
                let mut s = shared.lock().await;
                s.wire_log.push_front(WireEventRecord {
                    seq,
                    priority: prio,
                    summary: format!("[offline-preview] {short}"),
                });
                while s.wire_log.len() > 80 {
                    s.wire_log.pop_back();
                }
            }
        });
    }

    #[cfg_attr(not(feature = "dev-tools"), allow(dead_code))]
    pub fn inject_test_p0_to_p3_burst(&mut self) {
        self.dispatch_bus_message(ControlMessage::P0(P0InputMessage::PointerEvent {
            window_id: 1001,
            x_pt: 412.0,
            y_pt: 28.0,
            buttons_mask: 1,
        }));
        self.dispatch_bus_message(ControlMessage::P2(P2BridgeMessage::ClipboardMetadata {
            sequence: self.next_wire_sequence,
            mime_types: vec!["public.utf8-plain-text".into(), "public.png".into()],
            inline_utf8_text: Some("Sillicon zero-copy clipboard test".into()),
            promised_image_bytes: Some(2_480_000),
        }));
        self.dispatch_bus_message(ControlMessage::P3(P3BulkMessage::VirtualSmbBlockIo {
            request_id: self.next_wire_sequence,
            inode: 4096,
            offset: 0,
            length: 65536,
        }));
    }

    fn record_wm_notifications(&mut self, notes: &[WmNotification]) {
        for n in notes {
            let text = match n {
                WmNotification::DemotedToStandard1x { active_windows } => format!(
                    "Window count reached {active_windows} (>=5): auto-demoted to Dual-4K @1x (8 slots)"
                ),
                WmNotification::RestoredToHiDpi2x { active_windows } => format!(
                    "Window count dropped to {active_windows} (<=3): restored Retina @2x HiDPI"
                ),
                WmNotification::SpawnOverflowPopupLayer {
                    popup_id,
                    parent_id,
                } => format!(
                    "Menu #{popup_id} overflowed parent #{parent_id} UV crop -> spawned topmost popup layer"
                ),
            };
            self.push_toast(text);
        }
    }

    fn push_toast(&self, text: String) {
        if let Ok(mut s) = self.shared.try_lock() {
            s.notifications.push_front(text);
            while s.notifications.len() > 6 {
                s.notifications.pop_back();
            }
        }
    }
}

pub fn default_hit_rects() -> Vec<InteractiveHitRect> {
    vec![
        InteractiveHitRect {
            rect_pt: RectPt {
                x: 14.0,
                y: 12.0,
                width: 62.0,
                height: 24.0,
            },
            role_tag: "AXCloseZoomMinimizeCluster".into(),
        },
        InteractiveHitRect {
            rect_pt: RectPt {
                x: 96.0,
                y: 10.0,
                width: 170.0,
                height: 30.0,
            },
            role_tag: "AXTabBarItem".into(),
        },
        InteractiveHitRect {
            rect_pt: RectPt {
                x: 700.0,
                y: 10.0,
                width: 140.0,
                height: 28.0,
            },
            role_tag: "AXSearchField".into(),
        },
    ]
}

async fn run_in_process_loopback_session(
    shared: Arc<Mutex<ConsoleSharedSnapshot>>,
    active_bus: Arc<Mutex<Option<SessionBus>>>,
    host_caps: HostEncodeCaps,
    client_caps: ClientDecodeCaps,
    creds: ClientCredentials,
) -> Result<(), String> {
    let tcp_listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| e.to_string())?;
    let tcp_addr = tcp_listener.local_addr().map_err(|e| e.to_string())?;

    let srv_caps = host_caps.clone();
    let expected_user = creds.username.clone();
    let expected_pass = creds.password.clone();
    let tcp_srv = tokio::spawn(async move {
        let (mut sock, _) = tcp_listener.accept().await.map_err(|e| e.to_string())?;
        run_server_handshake(&mut sock, &srv_caps, |u, p| {
            u == expected_user && p == expected_pass
        })
        .await
        .map_err(|e| e.to_string())
    });

    let mut cli_sock = TcpStream::connect(tcp_addr).await.map_err(|e| e.to_string())?;
    let cli_hs = run_client_handshake(&mut cli_sock, &creds, &client_caps)
        .await
        .map_err(|e| e.to_string())?;
    let srv_hs = tcp_srv.await.map_err(|e| e.to_string())??;

    // Spin up real quinn QUIC server + client bus
    let (srv_ep, cert_der) =
        build_server_endpoint("127.0.0.1:0".parse().expect("valid addr")).map_err(|e| e.to_string())?;
    let quic_addr = srv_ep.local_addr().map_err(|e| e.to_string())?;
    let telemetry = Arc::new(BusTelemetryCounters::default());
    let srv_tel = telemetry.clone();

    tokio::spawn(async move {
        if let Some(inc) = srv_ep.accept().await
            && let Ok(conn) = inc.await
        {
            let mut rx = spawn_incoming_dispatch(conn, srv_tel);
            while rx.recv().await.is_some() {}
        }
    });

    let (cli_ep, cli_conn) = connect_client_bus(quic_addr, Some(cert_der))
        .await
        .map_err(|e| e.to_string())?;
    let bus = QuinnControlBus::with_telemetry(cli_conn, telemetry.clone());
    *active_bus.lock().await = Some(SessionBus::Quic(bus));
    tokio::spawn(async move {
        let _keep_ep = cli_ep;
        tokio::time::sleep(Duration::from_secs(3600)).await;
    });

    // Spin up real UDP SRTP loopback video pulse (RFC 6184/7798 -> SRTP -> Depacketizer)
    let udp_rx_sock = UdpSocket::bind("127.0.0.1:0")
        .await
        .map_err(|e| e.to_string())?;
    let udp_addr: SocketAddr = udp_rx_sock.local_addr().map_err(|e| e.to_string())?;
    let udp_tx_sock = UdpSocket::bind("127.0.0.1:0")
        .await
        .map_err(|e| e.to_string())?;

    let mut tx_srtp = SrtpContext::from_master(srv_hs.keys.srtp_master_key, srv_hs.keys.srtp_master_salt);
    let rx_srtp = SrtpContext::from_master(cli_hs.keys.srtp_master_key, cli_hs.keys.srtp_master_salt);
    let fmt = match cli_hs.media_profile.video_codec {
        NegotiatedVideoCodec::AvcHigh420Nv12 => VideoRtpFormat::H264,
        _ => VideoRtpFormat::Hevc,
    };

    {
        let mut s = shared.lock().await;
        s.connected = true;
        s.active_track = cli_hs.host_caps.track;
        s.negotiated_profile = Some(cli_hs.media_profile.clone());
        s.status_line = format!(
            "Live Loopback Active | QUIC {} | SRTP UDP {}",
            quic_addr, udp_addr
        );
    }

    // Background SRTP video pulse task keeping telemetry & frame-time graph alive while connected
    let shared_media = shared.clone();
    let active_bus_media = active_bus.clone();
    tokio::spawn(async move {
        let mut packetizer = VideoRtpPacketizer::new(fmt, 0x5349_4C4C, 1100);
        let mut receiver = SrtpMediaReceiver::new(rx_srtp, 0, fmt);
        let synthetic_idr: Vec<u8> = match fmt {
            VideoRtpFormat::H264 => [0, 0, 0, 1, 0x65, 0x88, 0x84, 0x21, 0xAA, 0xBB, 0xCC].to_vec(),
            VideoRtpFormat::Hevc => [0, 0, 0, 1, 0x26, 0x01, 0xAF, 0x08, 0xAA, 0xBB, 0xCC].to_vec(),
        };
        let mut ts = 90_000u32;
        let mut buf = [0u8; 2048];

        loop {
            if active_bus_media.lock().await.is_none() {
                break;
            }
            let t0 = Instant::now();
            let pkts = packetizer.packetize_access_unit(&synthetic_idr, ts);
            ts = ts.wrapping_add(3000);

            let mut rx_count = 0u64;
            for pkt in pkts {
                if let Ok(sealed) = tx_srtp.seal_rtp(&pkt)
                    && udp_tx_sock.send_to(&sealed, udp_addr).await.is_ok()
                    && let Ok((n, _)) = udp_rx_sock.recv_from(&mut buf).await
                    && receiver.decrypt_and_push_datagram(5901, &buf[..n]).is_ok()
                {
                    rx_count += 1;
                }
            }
            let nacks = receiver.take_pending_nack_sequences().len() as u64;
            let elapsed_ms = (t0.elapsed().as_secs_f32() * 1000.0).max(0.2);

            let mut s = shared_media.lock().await;
            s.srtp_packets_received += rx_count;
            s.srtp_nack_count += nacks;
            s.bus_telemetry = telemetry.snapshot();
            s.frame_times_ms.push_back(elapsed_ms);
            while s.frame_times_ms.len() > 48 {
                s.frame_times_ms.pop_front();
            }
            drop(s);

            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    });

    Ok(())
}

/// Automated End-to-End Verification (`sillicon --self-test`):
/// Exercises handshake, QUIC P0~P3 bus, SRTP RTP fragmentation, SlotManager hysteresis,
/// iPhone Duo 80ms debounce, and native zero-copy GPU surface adoption.
pub fn run_self_test() -> Result<(), String> {
    let mut wm = SlotManager::new_standard();
    for id in 1..=5 {
        wm.upsert_surface(id, SurfaceRole::StandardWindow, None)
            .map_err(|e| e.to_string())?;
    }
    if wm.mode() != sillicon_wm::DisplayTopologyMode::DualDisplayStandard1x {
        return Err("expected @1x demotion at 5 windows".into());
    }
    wm.remove_surface(5);
    if wm.mode() != sillicon_wm::DisplayTopologyMode::DualDisplayStandard1x {
        return Err("expected hysteresis hold at 4 windows".into());
    }
    wm.remove_surface(4);
    if wm.mode() != sillicon_wm::DisplayTopologyMode::DualDisplayHiDpi {
        return Err("expected @2x restoration at 3 windows".into());
    }

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let shared = Arc::new(Mutex::new(ConsoleSharedSnapshot::default()));
    let active_bus = Arc::new(Mutex::new(None));
    let hw = probe_local_hardware_caps().unwrap_or_default();
    let client_caps = local_client_decode_caps(&hw);
    let host_caps = HostEncodeCaps {
        track: HostTrack::AppleSiliconNative,
        supports_hevc_444: true,
        supports_hevc_420: true,
        supports_avc_420: true,
        max_virtual_displays: 2,
    };

    rt.block_on(async {
        run_in_process_loopback_session(
            shared.clone(),
            active_bus.clone(),
            host_caps,
            client_caps,
            ClientCredentials {
                username: "self-test".into(),
                password: "secret".into(),
                preferred_auth: AuthMechanism::ArdSrpMutual33,
            },
        )
        .await?;

        if let Some(bus) = active_bus.lock().await.as_ref() {
            bus.send(&ControlMessage::P0(P0InputMessage::PointerEvent {
                window_id: 1,
                x_pt: 20.0,
                y_pt: 20.0,
                buttons_mask: 1,
            }))
            .await
            .map_err(|e| e.to_string())?;
        }
        tokio::time::sleep(Duration::from_millis(320)).await;
        let snap = shared.lock().await;
        if !snap.connected || snap.srtp_packets_received == 0 {
            return Err("loopback SRTP/QUIC pipeline did not advance".into());
        }
        *active_bus.lock().await = None;
        Ok::<(), String>(())
    })?;

    let raw_pairing_check = || -> Result<(), String> {
        let code = generate_pairing_code();
        let digits = normalize_pairing_code(&code);
        if digits.len() != 6 {
            return Err("invalid 6-digit pairing code".into());
        }
        let beacon = HostDiscoveryBeacon::new(
            "self-test-host",
            "SelfTestMac",
            "arm64",
            HostTrack::AppleSiliconNative,
            5950,
            5951,
            true,
        );
        let enc = beacon.encode().map_err(|e| e.to_string())?;
        let dec = HostDiscoveryBeacon::decode(&enc).map_err(|e| e.to_string())?;
        if dec.host_id != "self-test-host" {
            return Err("beacon decode mismatch".into());
        }
        Ok(())
    };
    raw_pairing_check()?;

    #[cfg(target_os = "macos")]
    {
        let raw = sillicon_native_codec::create_synthetic_gpu_surface(
            640,
            360,
            0,
            1,
            core::ptr::null_mut(),
        )
        .map_err(|e| format!("synthetic IOSurface failed: {e:?}"))?;
        // SAFETY: `raw` was just produced by `create_synthetic_gpu_surface`.
        let lease = unsafe { ZeroCopySurfaceLease::adopt_from_c(&raw) }
            .map_err(|e| e.to_string())?;
        if !matches!(lease.handle, sillicon_desktop_shell::GpuSurfaceHandle::AppleIoSurface { .. }) {
            return Err("expected AppleIoSurface handle".into());
        }

        if let Some(agent_bin) = find_sillicon_agent_binary()
            && let Ok(out) = Command::new(&agent_bin).arg("--stream-demo-annexb-raw").output()
            && out.status.success()
            && out.stdout.len() > 13
        {
            let (tx, rx) = std::sync::mpsc::channel::<ZeroCopySurfaceLease>();
            let tx_ptr = Box::into_raw(Box::new(tx));
            let cfg = sillicon_video_decoder_config_t {
                abi_version: SILLICON_CODEC_ABI_VERSION,
                codec: sillicon_video_codec_t::SILLICON_VIDEO_CODEC_AVC_420,
                coded_width_px: 640,
                coded_height_px: 360,
                virtual_display_id: 0,
                shared_gpu_device: core::ptr::null_mut(),
                low_latency_realtime: true,
            };
            let mut decoder: *mut sillicon_native_codec::sillicon_video_decoder_t =
                core::ptr::null_mut();
            // SAFETY: `cfg` and `tx_ptr` live past `sillicon_video_decoder_destroy`.
            let rc = unsafe {
                sillicon_video_decoder_create(
                    &raw const cfg,
                    Some(on_decoded_remote_gpu_frame),
                    tx_ptr.cast(),
                    &raw mut decoder,
                )
            };
            if rc != sillicon_status_t::SILLICON_OK || decoder.is_null() {
                // SAFETY: `tx_ptr` has not been freed on creation failure.
                unsafe { drop(Box::from_raw(tx_ptr)) };
                return Err(format!("sillicon_video_decoder_create failed: {rc:?}"));
            }

            let mut offset = 0usize;
            let mut submitted = 0usize;
            let mut last_rc = sillicon_status_t::SILLICON_OK;
            while offset + 13 <= out.stdout.len() {
                let len = u32::from_be_bytes([
                    out.stdout[offset],
                    out.stdout[offset + 1],
                    out.stdout[offset + 2],
                    out.stdout[offset + 3],
                ]) as usize;
                let pts_us = u64::from_be_bytes([
                    out.stdout[offset + 4],
                    out.stdout[offset + 5],
                    out.stdout[offset + 6],
                    out.stdout[offset + 7],
                    out.stdout[offset + 8],
                    out.stdout[offset + 9],
                    out.stdout[offset + 10],
                    out.stdout[offset + 11],
                ]);
                let is_key = out.stdout[offset + 12] != 0;
                offset += 13;
                if len == 0 || offset + len > out.stdout.len() {
                    break;
                }
                let au = &out.stdout[offset..offset + len];
                offset += len;
                // SAFETY: `decoder` and `au` slice are valid for the synchronous submit call.
                last_rc = unsafe {
                    sillicon_video_decoder_submit_au(decoder, au.as_ptr(), au.len(), pts_us, is_key)
                };
                submitted += 1;
            }
            // SAFETY: `decoder` is valid and non-null.
            unsafe {
                sillicon_video_decoder_flush(decoder);
                sillicon_video_decoder_destroy(decoder);
                drop(Box::from_raw(tx_ptr));
            }
            if submitted > 0 {
                let decoded_lease = rx.recv_timeout(Duration::from_secs(2)).map_err(|_| {
                    format!(
                        "VideoToolbox decoder did not emit AppleIoSurface lease (submitted={submitted}, last_rc={last_rc:?})"
                    )
                })?;
                if !matches!(
                    decoded_lease.handle,
                    sillicon_desktop_shell::GpuSurfaceHandle::AppleIoSurface { .. }
                ) {
                    return Err("decoded frame did not produce AppleIoSurface handle".into());
                }
            }
        }
    }

    #[cfg(target_os = "windows")]
    {
        let raw = sillicon_native_codec::create_synthetic_gpu_surface(
            640,
            360,
            0,
            1,
            core::ptr::null_mut(),
        )
        .map_err(|e| format!("synthetic DXGI surface failed: {e:?}"))?;
        // SAFETY: `raw` was just produced by `create_synthetic_gpu_surface`.
        let lease = unsafe { ZeroCopySurfaceLease::adopt_from_c(&raw) }
            .map_err(|e| e.to_string())?;
        if !matches!(
            lease.handle,
            sillicon_desktop_shell::GpuSurfaceHandle::WinDxgiSharedHandle { .. }
        ) {
            return Err("expected WinDxgiSharedHandle".into());
        }
    }

    println!("SILLICON_E2E_SELF_TEST_OK");
    Ok(())
}

#[cfg(target_os = "macos")]
unsafe extern "C" fn on_decoded_remote_gpu_frame(
    user_ctx: *mut core::ffi::c_void,
    surface: *const sillicon_gpu_surface_desc_t,
) {
    if user_ctx.is_null() || surface.is_null() {
        return;
    }
    // SAFETY: `user_ctx` points to a heap-boxed `mpsc::Sender<ZeroCopySurfaceLease>`
    // kept alive until after `sillicon_video_decoder_destroy`.
    let tx = unsafe { &*(user_ctx as *const std::sync::mpsc::Sender<ZeroCopySurfaceLease>) };
    // SAFETY: `surface` was freshly emitted by the active C11 decoder callback.
    if let Ok(lease) = unsafe { ZeroCopySurfaceLease::adopt_from_c(&*surface) } {
        let _ = tx.send(lease);
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
struct WindowGpuSurfaceCallbackContext {
    window_id: MacWindowId,
    tx: std::sync::mpsc::Sender<(MacWindowId, ZeroCopySurfaceLease)>,
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
unsafe extern "C" fn on_decoded_window_gpu_frame(
    user_ctx: *mut core::ffi::c_void,
    surface: *const sillicon_gpu_surface_desc_t,
) {
    if user_ctx.is_null() || surface.is_null() {
        return;
    }
    // SAFETY: `user_ctx` points to a heap-boxed `WindowGpuSurfaceCallbackContext` kept alive until after destroy.
    let ctx = unsafe { &*(user_ctx as *const WindowGpuSurfaceCallbackContext) };
    // SAFETY: `surface` was freshly emitted by the active C11 decoder callback.
    if let Ok(lease) = unsafe { ZeroCopySurfaceLease::adopt_from_c(&*surface) } {
        let _ = ctx.tx.send((ctx.window_id, lease));
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn codec_params_for_negotiated(
    codec: NegotiatedVideoCodec,
) -> (sillicon_video_codec_t, bool, bool) {
    match codec {
        NegotiatedVideoCodec::HevcRext444_10Bit => (
            sillicon_video_codec_t::SILLICON_VIDEO_CODEC_HEVC_REXT_444_10,
            true,
            true,
        ),
        NegotiatedVideoCodec::HevcRext444_8Bit => (
            sillicon_video_codec_t::SILLICON_VIDEO_CODEC_HEVC_REXT_444_8,
            true,
            true,
        ),
        NegotiatedVideoCodec::HevcMain420Nv12 => (
            sillicon_video_codec_t::SILLICON_VIDEO_CODEC_HEVC_420,
            true,
            false,
        ),
        NegotiatedVideoCodec::AvcHigh420Nv12 => (
            sillicon_video_codec_t::SILLICON_VIDEO_CODEC_AVC_420,
            false,
            false,
        ),
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
struct WindowDecoderSlot {
    ptr: *mut sillicon_native_codec::sillicon_video_decoder_t,
    is_hevc: bool,
    is_444: bool,
    callback_ctx_ptr: *mut WindowGpuSurfaceCallbackContext,
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn destroy_window_decoder_slot(slot: WindowDecoderSlot) {
    // SAFETY: `slot.ptr` was created with `slot.callback_ctx_ptr` and is flushed/destroyed before freeing `callback_ctx_ptr`.
    unsafe {
        if !slot.ptr.is_null() {
            sillicon_video_decoder_flush(slot.ptr);
            sillicon_video_decoder_destroy(slot.ptr);
        }
        if !slot.callback_ctx_ptr.is_null() {
            drop(Box::from_raw(slot.callback_ctx_ptr));
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn try_create_window_decoder(
    c_codec: sillicon_video_codec_t,
    width_px: u32,
    height_px: u32,
    gpu_device: *mut core::ffi::c_void,
    callback_ctx_ptr: *mut WindowGpuSurfaceCallbackContext,
) -> Option<*mut sillicon_native_codec::sillicon_video_decoder_t> {
    let cfg = sillicon_video_decoder_config_t {
        abi_version: SILLICON_CODEC_ABI_VERSION,
        codec: c_codec,
        coded_width_px: width_px,
        coded_height_px: height_px,
        virtual_display_id: 0,
        shared_gpu_device: gpu_device,
        low_latency_realtime: true,
    };
    let mut decoder: *mut sillicon_native_codec::sillicon_video_decoder_t = core::ptr::null_mut();
    // SAFETY: `cfg` lives for this synchronous call and `callback_ctx_ptr` lives until after destroy.
    let rc = unsafe {
        sillicon_video_decoder_create(
            &raw const cfg,
            Some(on_decoded_window_gpu_frame),
            callback_ctx_ptr.cast(),
            &raw mut decoder,
        )
    };
    if rc == sillicon_status_t::SILLICON_OK && !decoder.is_null() {
        Some(decoder)
    } else {
        None
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn create_window_decoder_slot_with_fallback(
    window_id: MacWindowId,
    negotiated: NegotiatedVideoCodec,
    width_px: u32,
    height_px: u32,
    gpu_device: *mut core::ffi::c_void,
    lease_tx: std::sync::mpsc::Sender<(MacWindowId, ZeroCopySurfaceLease)>,
) -> Option<WindowDecoderSlot> {
    let callback_ctx_ptr = Box::into_raw(Box::new(WindowGpuSurfaceCallbackContext {
        window_id,
        tx: lease_tx,
    }));
    let primary = codec_params_for_negotiated(negotiated);
    let mut candidates = vec![primary];
    if primary != (sillicon_video_codec_t::SILLICON_VIDEO_CODEC_HEVC_420, true, false) {
        candidates.push((
            sillicon_video_codec_t::SILLICON_VIDEO_CODEC_HEVC_420,
            true,
            false,
        ));
    }
    if primary != (sillicon_video_codec_t::SILLICON_VIDEO_CODEC_AVC_420, false, false) {
        candidates.push((
            sillicon_video_codec_t::SILLICON_VIDEO_CODEC_AVC_420,
            false,
            false,
        ));
    }
    for (c_codec, is_hevc, is_444) in candidates {
        if let Some(dec) =
            try_create_window_decoder(c_codec, width_px, height_px, gpu_device, callback_ctx_ptr)
        {
            return Some(WindowDecoderSlot {
                ptr: dec,
                is_hevc,
                is_444,
                callback_ctx_ptr,
            });
        }
    }
    // SAFETY: Decoder creation failed for all candidates; `callback_ctx_ptr` was never registered.
    unsafe { drop(Box::from_raw(callback_ctx_ptr)) };
    None
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn fnv1a_64_clip(text: Option<&str>, png: Option<&[u8]>) -> u64 {
    let mut h: u64 = 14_695_981_039_346_656_037;
    if let Some(t) = text {
        for &b in t.as_bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(1_099_511_628_211);
        }
    }
    h ^= 0xFF;
    h = h.wrapping_mul(1_099_511_628_211);
    if let Some(p) = png {
        for &b in p {
            h ^= u64::from(b);
            h = h.wrapping_mul(1_099_511_628_211);
        }
    }
    h
}

fn sanitize_drop_filename(raw: &str) -> String {
    let base = std::path::Path::new(raw)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("dropped-file");
    let cleaned: String = base
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | '\0' | ':') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        "dropped-file".to_string()
    } else {
        trimmed.to_string()
    }
}

fn host_downloads_sillicon_dir() -> std::path::PathBuf {
    if let Some(home) = std::env::var_os("HOME") {
        return std::path::PathBuf::from(home)
            .join("Downloads")
            .join("Sillicon");
    }
    std::env::temp_dir().join("SilliconDrops")
}

fn unique_download_path(dir: &std::path::Path, clean_name: &str) -> std::path::PathBuf {
    let cand = dir.join(clean_name);
    if !cand.exists() {
        return cand;
    }
    let p = std::path::Path::new(clean_name);
    let stem = p
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("dropped-file");
    let ext = p.extension().and_then(|s| s.to_str());
    for idx in 1..=9999u32 {
        let numbered = match ext {
            Some(e) => format!("{stem} ({idx}).{e}"),
            None => format!("{stem} ({idx})"),
        };
        let next = dir.join(numbered);
        if !next.exists() {
            return next;
        }
    }
    dir.join(format!("{stem}-{}", unix_now_ms()))
}

#[derive(Debug, Clone)]
enum BridgeOutboundEvent {
    WindowsCatalog {
        host_name: String,
        windows: Vec<RemoteWindowSummary>,
    },
    VideoFrame(RawVideoFrame),
    AudioFrame(RawAudioFrame),
    ClipboardChanged {
        sequence: u64,
        text: Option<String>,
        image_bytes: Option<u64>,
        mime_types: Vec<String>,
    },
    ClipboardImageData {
        sequence: u64,
        png: Vec<u8>,
    },
    CursorShape {
        window_id: MacWindowId,
        cursor_kind: RemoteCursorKind,
    },
    OverflowPopup {
        popup_id: MacWindowId,
        parent_id: MacWindowId,
        rel_x: f32,
        rel_y: f32,
        width: f32,
        height: f32,
        visible: bool,
    },
    AppIcon {
        bundle_id: String,
        width_px: u32,
        height_px: u32,
        rgba: Vec<u8>,
    },
    MenuBarTree {
        window_id: MacWindowId,
        bundle_id: String,
        menu_json: String,
    },
    TouchStatus {
        active_tier: TouchCompatibilityTier,
        driverkit_connected: bool,
    },
    ImeCaret {
        window_id: MacWindowId,
        caret_rect_pt: RectPt,
    },
    TitlebarHits {
        window_id: MacWindowId,
        top_bar_height_pt: f32,
        interactive_rects: Vec<InteractiveHitRect>,
    },
}

async fn write_agent_cmd(
    stdin_slot: &Arc<Mutex<Option<tokio::process::ChildStdin>>>,
    cmd_json: serde_json::Value,
) {
    if let Ok(mut line) = serde_json::to_string(&cmd_json) {
        line.push('\n');
        let mut guard = stdin_slot.lock().await;
        if let Some(stdin) = guard.as_mut()
            && stdin.write_all(line.as_bytes()).await.is_err()
        {
            *guard = None;
        }
    }
}

struct ScopedTaskAbortGuard(tokio::task::JoinHandle<()>);
impl Drop for ScopedTaskAbortGuard {
    fn drop(&mut self) {
        self.0.abort();
    }
}

fn detect_mac_host_name() -> String {
    if cfg!(target_os = "macos")
        && let Ok(out) = Command::new("scutil").args(["--get", "ComputerName"]).output()
        && out.status.success()
    {
        let name = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !name.is_empty() {
            return name;
        }
    }
    std::env::var("HOSTNAME")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Sillicon Mac".to_string())
}

pub fn run_host_daemon_mode(port: u16, pairing_code: String) -> Result<(), String> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    rt.block_on(run_host_server_loop(
        port,
        pairing_code,
        HostTrack::AppleSiliconNative,
        None,
        false,
        None,
    ))
}

#[derive(Clone)]
struct HostSessionResources {
    conn_counter: Arc<AtomicU64>,
    stdin_ref: Arc<Mutex<Option<tokio::process::ChildStdin>>>,
    b_tx: broadcast::Sender<BridgeOutboundEvent>,
    cache_ref: Arc<Mutex<(String, Vec<RemoteWindowSummary>)>>,
    icons_ref: Arc<Mutex<HashMap<String, (u32, u32, Vec<u8>)>>>,
    refcounts_ref: Arc<Mutex<HashMap<u64, usize>>>,
    audio_rc_ref: Arc<Mutex<usize>>,
    shared_ref: Option<Arc<Mutex<ConsoleSharedSnapshot>>>,
}

async fn run_host_client_session(
    conn_id: u64,
    bus: SessionBus,
    mut rx: mpsc::Receiver<ControlMessage>,
    res: HostSessionResources,
) {
    let HostSessionResources {
        conn_counter: _,
        stdin_ref,
        b_tx,
        cache_ref,
        icons_ref,
        refcounts_ref,
        audio_rc_ref,
        shared_ref,
    } = res;
    let active_stream_wid = Arc::new(AtomicU64::new(0));
    let audio_subscribed = Arc::new(AtomicBool::new(false));
    let active_popups: Arc<std::sync::Mutex<HashSet<MacWindowId>>> =
        Arc::new(std::sync::Mutex::new(HashSet::new()));
    let pending_icons: Arc<std::sync::Mutex<HashSet<String>>> =
        Arc::new(std::sync::Mutex::new(HashSet::new()));

    {
        let (hname, list) = cache_ref.lock().await.clone();
        if !list.is_empty() {
            let _ = bus
                .send(&ControlMessage::P1(P1WindowMessage::RemoteWindowCatalog {
                    host_name: hname,
                    windows: list,
                }))
                .await;
        }
        write_agent_cmd(&stdin_ref, serde_json::json!({"cmd": "list_windows"})).await;
        write_agent_cmd(&stdin_ref, serde_json::json!({"cmd": "touch_status"})).await;
    }

    let mut sub = b_tx.subscribe();
    let bus_out = bus.clone();
    let stream_wid_out = active_stream_wid.clone();
    let audio_sub_out = audio_subscribed.clone();
    let popups_out = active_popups.clone();
    let icons_out = pending_icons.clone();
    let out_task = tokio::spawn(async move {
        loop {
            match sub.recv().await {
                Ok(BridgeOutboundEvent::WindowsCatalog { host_name, windows }) => {
                    if bus_out
                        .send(&ControlMessage::P1(
                            P1WindowMessage::RemoteWindowCatalog { host_name, windows },
                        ))
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
                Ok(BridgeOutboundEvent::VideoFrame(vf)) => {
                    let target_wid = stream_wid_out.load(Ordering::Relaxed);
                    let is_active_popup = popups_out
                        .lock()
                        .is_ok_and(|p| p.contains(&vf.window_id));
                    if (target_wid != 0 && vf.window_id == target_wid)
                        || is_active_popup
                    {
                        if bus_out.send_video_frame(&vf).await.is_err() {
                            break;
                        }
                    }
                }
                Ok(BridgeOutboundEvent::AudioFrame(af)) => {
                    if audio_sub_out.load(Ordering::Relaxed)
                        && bus_out.send_audio_frame(&af).await.is_err()
                    {
                        break;
                    }
                }
                Ok(BridgeOutboundEvent::ClipboardChanged {
                    sequence,
                    text,
                    image_bytes,
                    mime_types,
                }) => {
                    let _ = bus_out
                        .send(&ControlMessage::P2(P2BridgeMessage::ClipboardMetadata {
                            sequence,
                            mime_types,
                            inline_utf8_text: text,
                            promised_image_bytes: image_bytes,
                        }))
                        .await;
                }
                Ok(BridgeOutboundEvent::ClipboardImageData { sequence, png }) => {
                    let chunk_sz = 64 * 1024usize;
                    let total = png.len();
                    let mut offset = 0usize;
                    if total == 0 {
                        continue;
                    }
                    while offset < total {
                        let end = (offset + chunk_sz).min(total);
                        let eof = end >= total;
                        let _ = bus_out
                            .send(&ControlMessage::P3(
                                P3BulkMessage::ClipboardImagePullChunk {
                                    sequence,
                                    offset: offset as u64,
                                    eof,
                                    chunk: png[offset..end].to_vec(),
                                },
                            ))
                            .await;
                        offset = end;
                    }
                }
                Ok(BridgeOutboundEvent::CursorShape {
                    window_id,
                    cursor_kind,
                }) => {
                    let target_wid = stream_wid_out.load(Ordering::Relaxed);
                    if target_wid != 0
                        && window_id == target_wid
                        && bus_out
                            .send(&ControlMessage::P1(
                                P1WindowMessage::CursorShapeUpdate {
                                    window_id,
                                    cursor_kind,
                                },
                            ))
                            .await
                            .is_err()
                    {
                        break;
                    }
                }
                Ok(BridgeOutboundEvent::OverflowPopup {
                    popup_id,
                    parent_id,
                    rel_x,
                    rel_y,
                    width,
                    height,
                    visible,
                }) => {
                    let target_wid = stream_wid_out.load(Ordering::Relaxed);
                    if target_wid != 0 && parent_id == target_wid {
                        if let Ok(mut set) = popups_out.lock() {
                            if visible {
                                set.insert(popup_id);
                            } else {
                                set.remove(&popup_id);
                            }
                        }
                        if bus_out
                            .send(&ControlMessage::P1(
                                P1WindowMessage::OverflowPopupDelta {
                                    popup_id,
                                    parent_id,
                                    frame_pt: RectPt {
                                        x: rel_x,
                                        y: rel_y,
                                        width,
                                        height,
                                    },
                                    visible,
                                },
                            ))
                            .await
                            .is_err()
                        {
                            break;
                        }
                    }
                }
                Ok(BridgeOutboundEvent::AppIcon {
                    bundle_id,
                    width_px,
                    height_px,
                    rgba,
                }) => {
                    let wanted = icons_out
                        .lock()
                        .is_ok_and(|mut set| set.remove(&bundle_id));
                    if wanted {
                        let _ = bus_out
                            .send(&ControlMessage::P2(
                                P2BridgeMessage::AppIconResponse {
                                    bundle_id,
                                    width_px,
                                    height_px,
                                    rgba_bytes: rgba,
                                },
                            ))
                            .await;
                    }
                }
                Ok(BridgeOutboundEvent::MenuBarTree {
                    window_id,
                    bundle_id,
                    menu_json,
                }) => {
                    let target_wid = stream_wid_out.load(Ordering::Relaxed);
                    if target_wid == 0 || window_id == target_wid || window_id == 0 {
                        let _ = bus_out
                            .send(&ControlMessage::P1(
                                P1WindowMessage::LazyGlobalMenuTreeJson {
                                    bundle_id,
                                    menu_json,
                                },
                            ))
                            .await;
                    }
                }
                Ok(BridgeOutboundEvent::TouchStatus {
                    active_tier,
                    driverkit_connected,
                }) => {
                    let _ = bus_out
                        .send(&ControlMessage::P2(P2BridgeMessage::TouchDriverStatus {
                            active_tier,
                            driverkit_connected,
                        }))
                        .await;
                }
                Ok(BridgeOutboundEvent::ImeCaret {
                    window_id,
                    caret_rect_pt,
                }) => {
                    let target_wid = stream_wid_out.load(Ordering::Relaxed);
                    if target_wid != 0 && window_id == target_wid {
                        let _ = bus_out
                            .send(&ControlMessage::P0(P0InputMessage::ImeCaretSync {
                                window_id,
                                caret_rect_pt,
                                preedit_text: None,
                            }))
                            .await;
                    }
                }
                Ok(BridgeOutboundEvent::TitlebarHits {
                    window_id,
                    top_bar_height_pt,
                    interactive_rects,
                }) => {
                    let target_wid = stream_wid_out.load(Ordering::Relaxed);
                    if target_wid != 0 && window_id == target_wid {
                        let _ = bus_out
                            .send(&ControlMessage::P1(
                                P1WindowMessage::TitlebarHitRectTable {
                                    window_id,
                                    top_bar_height_pt,
                                    interactive_rects,
                                },
                            ))
                            .await;
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    });

    struct IncomingFileDropTransfer {
        file: std::fs::File,
        path: std::path::PathBuf,
        clean_name: String,
        bytes_written: u64,
    }
    let mut rx_clip_bufs: HashMap<u64, Vec<u8>> = HashMap::new();
    let mut active_drops: HashMap<u64, IncomingFileDropTransfer> = HashMap::new();

    while let Some(msg) = rx.recv().await {
        match msg {
            ControlMessage::P1(P1WindowMessage::StreamWindowRequest {
                window_id,
                width_px,
                height_px,
                fps,
                prefer_hevc,
                prefer_444,
            }) => {
                let prev_wid = active_stream_wid.swap(window_id, Ordering::Relaxed);
                if prev_wid != 0 && prev_wid != window_id {
                    if let Ok(mut set) = active_popups.lock() {
                        set.clear();
                    }
                    let should_stop = {
                        let mut counts = refcounts_ref.lock().await;
                        if let Some(c) = counts.get_mut(&prev_wid) {
                            *c = c.saturating_sub(1);
                            if *c == 0 {
                                counts.remove(&prev_wid);
                                true
                            } else {
                                false
                            }
                        } else {
                            false
                        }
                    };
                    if should_stop {
                        write_agent_cmd(
                            &stdin_ref,
                            serde_json::json!({"cmd": "stop_stream", "windowId": prev_wid as u32}),
                        )
                        .await;
                    }
                }
                let need_start = if prev_wid != window_id {
                    let mut counts = refcounts_ref.lock().await;
                    let entry = counts.entry(window_id).or_insert(0);
                    *entry += 1;
                    *entry == 1
                } else {
                    false
                };
                if need_start {
                    write_agent_cmd(
                        &stdin_ref,
                        serde_json::json!({
                            "cmd": "start_stream",
                            "windowId": window_id as u32,
                            "widthPx": width_px,
                            "heightPx": height_px,
                            "fps": fps,
                            "preferHevc": prefer_hevc,
                            "prefer444": prefer_444
                        }),
                    )
                    .await;
                    write_agent_cmd(
                        &stdin_ref,
                        serde_json::json!({
                            "cmd": "get_titlebar_hits",
                            "windowId": window_id as u32
                        }),
                    )
                    .await;
                    write_agent_cmd(
                        &stdin_ref,
                        serde_json::json!({"cmd": "touch_status"}),
                    )
                    .await;
                } else {
                    write_agent_cmd(
                        &stdin_ref,
                        serde_json::json!({
                            "cmd": "force_keyframe",
                            "windowId": window_id as u32
                        }),
                    )
                    .await;
                }
            }
            ControlMessage::P1(P1WindowMessage::AudioStreamControl {
                enabled,
                prefer_aac_eld,
            }) => {
                if enabled && !audio_subscribed.swap(true, Ordering::Relaxed) {
                    let mut rc = audio_rc_ref.lock().await;
                    *rc += 1;
                    if *rc == 1 {
                        write_agent_cmd(
                            &stdin_ref,
                            serde_json::json!({
                                "cmd": "start_audio",
                                "preferAacEld": prefer_aac_eld
                            }),
                        )
                        .await;
                    }
                } else if !enabled && audio_subscribed.swap(false, Ordering::Relaxed) {
                    let mut rc = audio_rc_ref.lock().await;
                    *rc = rc.saturating_sub(1);
                    if *rc == 0 {
                        write_agent_cmd(
                            &stdin_ref,
                            serde_json::json!({"cmd": "stop_audio"}),
                        )
                        .await;
                    }
                }
            }
            ControlMessage::P1(P1WindowMessage::SlotTableUpdate { slots }) => {
                let vd_active = match &shared_ref {
                    Some(sh) => sh.lock().await.virtual_display_active,
                    None => false,
                };
                if vd_active {
                    for sl in slots {
                        write_agent_cmd(
                            &stdin_ref,
                            serde_json::json!({
                                "cmd": "tile_slot",
                                "windowId": sl.window_id as u32,
                                "displayIndex": sl.virtual_display_id as usize,
                                "uMin": sl.uv_crop.u_min,
                                "vMin": sl.uv_crop.v_min,
                                "uMax": sl.uv_crop.u_max,
                                "vMax": sl.uv_crop.v_max
                            }),
                        )
                        .await;
                    }
                }
            }
            ControlMessage::P1(P1WindowMessage::RefreshWindowCatalogRequest) => {
                write_agent_cmd(&stdin_ref, serde_json::json!({"cmd": "list_windows"}))
                    .await;
            }
            ControlMessage::P1(P1WindowMessage::LaunchRemoteAppRequest {
                app_name_or_bundle,
            }) => {
                write_agent_cmd(
                    &stdin_ref,
                    serde_json::json!({"cmd": "launch_app", "app": app_name_or_bundle}),
                )
                .await;
            }
            ControlMessage::P1(P1WindowMessage::CloseRemoteWindowRequest {
                window_id,
            }) => {
                write_agent_cmd(
                    &stdin_ref,
                    serde_json::json!({"cmd": "close_window", "windowId": window_id as u32}),
                )
                .await;
            }
            ControlMessage::P1(P1WindowMessage::RequestLazyMenuBar { window_id }) => {
                write_agent_cmd(
                    &stdin_ref,
                    serde_json::json!({"cmd": "get_menu_bar", "windowId": window_id as u32}),
                )
                .await;
            }
            ControlMessage::P1(P1WindowMessage::InvokeMenuBarItem { window_id, path }) => {
                write_agent_cmd(
                    &stdin_ref,
                    serde_json::json!({
                        "cmd": "invoke_menu_item",
                        "windowId": window_id as u32,
                        "menuPath": path
                    }),
                )
                .await;
            }
            ControlMessage::P0(P0InputMessage::MultiTouchFrame {
                window_id,
                tier,
                contacts,
            }) => {
                let tier_str = format!("{tier:?}");
                let contacts_json: Vec<serde_json::Value> = contacts
                    .into_iter()
                    .map(|c| {
                        serde_json::json!({
                            "contactId": c.contact_id,
                            "xNorm": c.x_norm,
                            "yNorm": c.y_norm,
                            "pressure": c.pressure,
                            "altitudeRad": c.altitude_rad,
                            "azimuthRad": c.azimuth_rad
                        })
                    })
                    .collect();
                write_agent_cmd(
                    &stdin_ref,
                    serde_json::json!({
                        "cmd": "multitouch",
                        "windowId": window_id as u32,
                        "tier": tier_str,
                        "contacts": contacts_json
                    }),
                )
                .await;
            }
            ControlMessage::P0(P0InputMessage::WindowResizeIntent30Hz {
                window_id,
                requested_width_pt,
                requested_height_pt,
            }) => {
                write_agent_cmd(
                    &stdin_ref,
                    serde_json::json!({
                        "cmd": "resize_window",
                        "windowId": window_id as u32,
                        "widthPt": requested_width_pt,
                        "heightPt": requested_height_pt
                    }),
                )
                .await;
            }
            ControlMessage::P0(P0InputMessage::MouseAction {
                window_id,
                kind,
                x_norm,
                y_norm,
                button,
                delta_x,
                delta_y,
            }) => {
                let kind_str = match kind {
                    MouseActionKind::Move => "move",
                    MouseActionKind::Down => "down",
                    MouseActionKind::Up => "up",
                    MouseActionKind::Scroll => "scroll",
                };
                write_agent_cmd(
                    &stdin_ref,
                    serde_json::json!({
                        "cmd": "mouse",
                        "windowId": window_id as u32,
                        "kind": kind_str,
                        "xNorm": x_norm,
                        "yNorm": y_norm,
                        "button": button,
                        "deltaX": delta_x,
                        "deltaY": delta_y
                    }),
                )
                .await;
            }
            ControlMessage::P0(P0InputMessage::KeyEvent {
                window_id,
                target_bundle_id,
                hid_usage_code,
                pressed,
                remap_ctrl_to_cmd,
            }) => {
                write_agent_cmd(
                    &stdin_ref,
                    serde_json::json!({
                        "cmd": "key",
                        "windowId": window_id as u32,
                        "bundleId": target_bundle_id,
                        "hidUsage": hid_usage_code,
                        "pressed": pressed,
                        "remapCtrlToCmd": remap_ctrl_to_cmd
                    }),
                )
                .await;
            }
            ControlMessage::P0(P0InputMessage::UnicodeTextInput { window_id, text }) => {
                write_agent_cmd(
                    &stdin_ref,
                    serde_json::json!({
                        "cmd": "unicode_text",
                        "windowId": window_id as u32,
                        "text": text
                    }),
                )
                .await;
            }
            ControlMessage::P2(P2BridgeMessage::AppIconRequest { bundle_id }) => {
                let cached = icons_ref.lock().await.get(&bundle_id).cloned();
                if let Some((width_px, height_px, rgba_bytes)) = cached {
                    let _ = bus
                        .send(&ControlMessage::P2(P2BridgeMessage::AppIconResponse {
                            bundle_id,
                            width_px,
                            height_px,
                            rgba_bytes,
                        }))
                        .await;
                } else {
                    if let Ok(mut set) = pending_icons.lock() {
                        set.insert(bundle_id.clone());
                    }
                    write_agent_cmd(
                        &stdin_ref,
                        serde_json::json!({
                            "cmd": "get_app_icon",
                            "bundleId": bundle_id
                        }),
                    )
                    .await;
                }
            }
            ControlMessage::P2(P2BridgeMessage::ClipboardImagePullRequest {
                sequence,
            }) => {
                write_agent_cmd(
                    &stdin_ref,
                    serde_json::json!({
                        "cmd": "pull_clipboard_image",
                        "sequence": sequence
                    }),
                )
                .await;
            }
            ControlMessage::P2(P2BridgeMessage::ClipboardMetadata {
                sequence,
                inline_utf8_text,
                promised_image_bytes,
                ..
            }) => {
                if promised_image_bytes.is_some() {
                    let _ = bus
                        .send(&ControlMessage::P2(
                            P2BridgeMessage::ClipboardImagePullRequest { sequence },
                        ))
                        .await;
                } else if let Some(text) = inline_utf8_text {
                    write_agent_cmd(
                        &stdin_ref,
                        serde_json::json!({
                            "cmd": "set_clipboard",
                            "text": text
                        }),
                    )
                    .await;
                }
            }
            ControlMessage::P3(P3BulkMessage::ClipboardImagePullChunk {
                sequence,
                offset: _,
                eof,
                chunk,
            }) => {
                let buf = rx_clip_bufs.entry(sequence).or_default();
                if buf.len().saturating_add(chunk.len()) <= 16 * 1024 * 1024 {
                    buf.extend_from_slice(&chunk);
                }
                if eof && let Some(full) = rx_clip_bufs.remove(&sequence) {
                    let tmp_path = std::env::temp_dir()
                        .join(format!("sillicon-clip-{conn_id}-{sequence}.png"));
                    if std::fs::write(&tmp_path, &full).is_ok() {
                        write_agent_cmd(
                            &stdin_ref,
                            serde_json::json!({
                                "cmd": "set_clipboard_image",
                                "path": tmp_path.to_string_lossy()
                            }),
                        )
                        .await;
                    }
                }
            }
            ControlMessage::P3(P3BulkMessage::DragEnterFileChunk {
                transfer_id,
                relative_name,
                offset: _,
                eof,
                chunk,
            }) => {
                use std::io::Write as _;
                if !active_drops.contains_key(&transfer_id) {
                    let dir = host_downloads_sillicon_dir();
                    if std::fs::create_dir_all(&dir).is_ok() {
                        let clean_name = sanitize_drop_filename(&relative_name);
                        let dest = unique_download_path(&dir, &clean_name);
                        if let Ok(file) = std::fs::File::create(&dest) {
                            active_drops.insert(
                                transfer_id,
                                IncomingFileDropTransfer {
                                    file,
                                    path: dest,
                                    clean_name,
                                    bytes_written: 0,
                                },
                            );
                        }
                    }
                }
                if let Some(st) = active_drops.get_mut(&transfer_id)
                    && st.bytes_written.saturating_add(chunk.len() as u64)
                        <= 512 * 1024 * 1024
                    && st.file.write_all(&chunk).is_ok()
                {
                    st.bytes_written =
                        st.bytes_written.saturating_add(chunk.len() as u64);
                }
                if eof && let Some(mut st) = active_drops.remove(&transfer_id) {
                    let _ = st.file.flush();
                    let path_str = st.path.to_string_lossy().to_string();
                    let cur_wid = active_stream_wid.load(Ordering::Relaxed);
                    write_agent_cmd(
                        &stdin_ref,
                        serde_json::json!({
                            "cmd": "file_dropped",
                            "path": path_str,
                            "windowId": cur_wid as u32
                        }),
                    )
                    .await;
                    let _ = bus
                        .send(&ControlMessage::P2(
                            P2BridgeMessage::FileTransferComplete {
                                transfer_id,
                                relative_name: st.clean_name,
                                saved_path: path_str,
                                total_bytes: st.bytes_written,
                            },
                        ))
                        .await;
                }
            }
            _ => {}
        }
    }

    if audio_subscribed.swap(false, Ordering::Relaxed) {
        let mut rc = audio_rc_ref.lock().await;
        *rc = rc.saturating_sub(1);
        if *rc == 0 {
            write_agent_cmd(&stdin_ref, serde_json::json!({"cmd": "stop_audio"})).await;
        }
    }
    let prev_wid = active_stream_wid.swap(0, Ordering::Relaxed);
    if prev_wid != 0 {
        let should_stop = {
            let mut counts = refcounts_ref.lock().await;
            if let Some(c) = counts.get_mut(&prev_wid) {
                *c = c.saturating_sub(1);
                if *c == 0 {
                    counts.remove(&prev_wid);
                    true
                } else {
                    false
                }
            } else {
                false
            }
        };
        if should_stop {
            write_agent_cmd(
                &stdin_ref,
                serde_json::json!({"cmd": "stop_stream", "windowId": prev_wid as u32}),
            )
            .await;
        }
    }
    write_agent_cmd(&stdin_ref, serde_json::json!({"cmd": "release_modifiers"})).await;
    out_task.abort();
}

fn spawn_tcp_handshake_conn(
    mut sock: TcpStream,
    peer: SocketAddr,
    port: u16,
    quic_port: u16,
    host_caps: HostEncodeCaps,
    pairing_code: String,
    norm_expected: String,
    res: HostSessionResources,
) {
    tokio::spawn(async move {
        let _ = sock.set_nodelay(true);
        let Ok(outcome) = run_server_handshake(&mut sock, &host_caps, |_u, p| {
            let got_digits = normalize_pairing_code(p);
            pairing_code.is_empty()
                || p == pairing_code
                || (!norm_expected.is_empty() && got_digits == norm_expected)
        })
        .await
        else {
            return;
        };

        if let Some(sh) = &res.shared_ref {
            let mut s = sh.lock().await;
            s.host_connected_clients += 1;
            s.host_server_status = format!("TCP {port} / QUIC {quic_port} ({peer})");
        }

        if server_wait_tcp_upgrade(&mut sock, Duration::from_secs(15)).await {
            if let Some(sh) = &res.shared_ref {
                let mut s = sh.lock().await;
                s.host_server_status = format!("TCP {port} / QUIC {quic_port} ({peer}, TCP)");
            }
            let conn_id = res.conn_counter.fetch_add(1, Ordering::Relaxed);
            let tel = Arc::new(BusTelemetryCounters::default());
            let (tcp_bus, rx, _tcp_guard) = spawn_tcp_bus(
                sock,
                TcpRole::Server,
                &outcome.keys.quic_session_token,
                tel,
            );
            run_host_client_session(conn_id, SessionBus::Tcp(tcp_bus), rx, res).await;
        }
    });
}

async fn run_host_server_loop(
    port: u16,
    pairing_code: String,
    track: HostTrack,
    shared: Option<Arc<Mutex<ConsoleSharedSnapshot>>>,
    headless_virtual: bool,
    shared_agent_stdin: Option<Arc<Mutex<Option<tokio::process::ChildStdin>>>>,
) -> Result<(), String> {
    let host_caps = HostEncodeCaps {
        track,
        supports_hevc_444: track == HostTrack::AppleSiliconNative,
        supports_hevc_420: track != HostTrack::ParavirtSoftwareX264,
        supports_avc_420: true,
        max_virtual_displays: if track == HostTrack::ParavirtSoftwareX264 { 1 } else { 2 },
    };

    let quic_port = port.saturating_add(1);
    let tcp_addr = format!("0.0.0.0:{port}");
    let tcp_listener = TcpListener::bind(&tcp_addr)
        .await
        .map_err(|e| format!("Bind {tcp_addr} failed: {e}"))?;
    let tcp_v6_listener = bind_ipv6_only_tcp_listener(port).ok();
    let (quic_eps, _) = build_dual_stack_server_endpoints(quic_port).map_err(|e| e.to_string())?;
    let _quic_eps_guard = CloseEndpointsOnDrop(quic_eps.clone());
    let has_dual_stack =
        tcp_v6_listener.is_some() || quic_eps.iter().any(|ep| ep.local_addr().is_ok_and(|a| a.is_ipv6()));

    let host_name = detect_mac_host_name();
    let beacon = HostDiscoveryBeacon::new(
        format!("{host_name}:{port}"),
        host_name.clone(),
        std::env::consts::ARCH,
        track,
        port,
        quic_port,
        !pairing_code.is_empty(),
    );
    let mut beacon_targets = vec![
        SocketAddr::new(
            IpAddr::V4(
                DISCOVERY_MULTICAST_V4
                    .parse::<Ipv4Addr>()
                    .unwrap_or(Ipv4Addr::new(239, 255, 77, 83)),
            ),
            DEFAULT_DISCOVERY_UDP_PORT,
        ),
        SocketAddr::new(IpAddr::V4(Ipv4Addr::BROADCAST), DEFAULT_DISCOVERY_UDP_PORT),
        SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), DEFAULT_DISCOVERY_UDP_PORT),
    ];
    if let Some(bcast) = detect_local_lan_broadcast_ipv4() {
        beacon_targets.push(SocketAddr::new(IpAddr::V4(bcast), DEFAULT_DISCOVERY_UDP_PORT));
    }
    let beacon_handle = spawn_beacon_advertiser_with_targets(
        beacon,
        beacon_targets,
        Duration::from_secs(1),
    );
    let _beacon_guard = ScopedTaskAbortGuard(beacon_handle);

    if let Some(sh) = &shared {
        let mut s = sh.lock().await;
        s.host_server_running = true;
        s.host_server_port = port;
        let stack_label = if has_dual_stack { "IPv4+IPv6" } else { "IPv4" };
        s.host_server_status = format!("TCP {port} / QUIC {quic_port} ({stack_label})");
    }

    let (bridge_tx, _) = broadcast::channel::<BridgeOutboundEvent>(256);
    let cached_catalog: Arc<Mutex<(String, Vec<RemoteWindowSummary>)>> =
        Arc::new(Mutex::new((host_name.clone(), Vec::new())));
    let host_icon_cache: Arc<Mutex<HashMap<String, (u32, u32, Vec<u8>)>>> =
        Arc::new(Mutex::new(HashMap::new()));
    let agent_stdin =
        shared_agent_stdin.unwrap_or_else(|| Arc::new(Mutex::new(None)));

    let mut _agent_reader_guard: Option<ScopedTaskAbortGuard> = None;
    if cfg!(target_os = "macos")
        && let Some(agent_bin) = find_sillicon_agent_binary()
        && let Ok(mut child) = tokio::process::Command::new(agent_bin)
            .arg("--bridge-stdio")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
    {
        *agent_stdin.lock().await = child.stdin.take();
        if headless_virtual {
            write_agent_cmd(
                &agent_stdin,
                serde_json::json!({
                    "cmd": "enable_virtual_display",
                    "enabled": true,
                    "widthPx": 3840,
                    "heightPx": 2160,
                    "hiDPI": true
                }),
            )
            .await;
        }
        if let Some(mut stdout) = child.stdout.take() {
            let b_tx = bridge_tx.clone();
            let cache = cached_catalog.clone();
            let shared_vd = shared.clone();
            let icons_map = host_icon_cache.clone();
            let reader_handle = tokio::spawn(async move {
                let _keep_child = child;
                let mut hdr = [0u8; 7];
                while stdout.read_exact(&mut hdr).await.is_ok() {
                    if hdr[0] != b'S' || hdr[1] != b'B' {
                        break;
                    }
                    let kind = hdr[2];
                    let len = u32::from_be_bytes([hdr[3], hdr[4], hdr[5], hdr[6]]) as usize;
                    if len > 24 * 1024 * 1024 {
                        break;
                    }
                    let mut payload = vec![0u8; len];
                    if stdout.read_exact(&mut payload).await.is_err() {
                        break;
                    }
                    match kind {
                        0x01 => {
                            if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&payload) {
                                let hname = val
                                    .get("hostName")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("Mac Host")
                                    .to_string();
                                let mut list = Vec::new();
                                if let Some(arr) = val.get("windows").and_then(|v| v.as_array()) {
                                    for (idx, item) in arr.iter().enumerate() {
                                        let wid = item
                                            .get("windowId")
                                            .and_then(|v| v.as_u64())
                                            .unwrap_or(0);
                                        let owner = item
                                            .get("ownerName")
                                            .and_then(|v| v.as_str())
                                            .unwrap_or("App");
                                        let title = item
                                            .get("title")
                                            .and_then(|v| v.as_str())
                                            .filter(|t| !t.is_empty())
                                            .unwrap_or(owner);
                                        let display_title = if title == owner {
                                            owner.to_string()
                                        } else {
                                            format!("{owner} · {title}")
                                        };
                                        let bundle = item
                                            .get("bundleIdentifier")
                                            .and_then(|v| v.as_str())
                                            .unwrap_or("com.apple.app")
                                            .to_string();
                                        let bw = item
                                            .pointer("/boundsPt/width")
                                            .and_then(|v| v.as_f64())
                                            .unwrap_or(960.0)
                                            as f32;
                                        let bh = item
                                            .pointer("/boundsPt/height")
                                            .and_then(|v| v.as_f64())
                                            .unwrap_or(620.0)
                                            as f32;
                                        if wid != 0 {
                                            list.push(RemoteWindowSummary {
                                                window_id: wid,
                                                title: display_title,
                                                bundle_id: bundle,
                                                width_pt: bw,
                                                height_pt: bh,
                                                slot_id: idx as u8,
                                            });
                                        }
                                    }
                                }
                                *cache.lock().await = (hname.clone(), list.clone());
                                let _ = b_tx.send(BridgeOutboundEvent::WindowsCatalog {
                                    host_name: hname,
                                    windows: list,
                                });
                            }
                        }
                        0x02 if payload.len() >= 18 => {
                            let wid =
                                u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]);
                            let pts_us = u64::from_be_bytes([
                                payload[4], payload[5], payload[6], payload[7], payload[8],
                                payload[9], payload[10], payload[11],
                            ]);
                            let flags = payload[12];
                            let w = u16::from_be_bytes([payload[14], payload[15]]);
                            let h = u16::from_be_bytes([payload[16], payload[17]]);
                            let vf = RawVideoFrame {
                                window_id: u64::from(wid),
                                pts_us,
                                is_keyframe: (flags & 0x01) != 0,
                                is_hevc: (flags & 0x02) != 0,
                                is_444: (flags & 0x04) != 0,
                                width_px: u32::from(w),
                                height_px: u32::from(h),
                                annexb: Bytes::copy_from_slice(&payload[18..]),
                            };
                            let _ = b_tx.send(BridgeOutboundEvent::VideoFrame(vf));
                        }
                        0x03 => {
                            if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&payload) {
                                let seq =
                                    val.get("sequence").and_then(|v| v.as_u64()).unwrap_or(1);
                                let text = val
                                    .get("text")
                                    .and_then(|v| v.as_str())
                                    .map(ToOwned::to_owned);
                                let image_bytes = val.get("imageBytes").and_then(|v| v.as_u64());
                                let mut mime_types = val
                                    .get("mimeTypes")
                                    .and_then(|v| v.as_array())
                                    .map(|arr| {
                                        arr.iter()
                                            .filter_map(|x| x.as_str().map(ToOwned::to_owned))
                                            .collect::<Vec<_>>()
                                    })
                                    .unwrap_or_default();
                                if mime_types.is_empty() && text.is_some() {
                                    mime_types.push("text/plain".into());
                                }
                                let _ = b_tx.send(BridgeOutboundEvent::ClipboardChanged {
                                    sequence: seq,
                                    text,
                                    image_bytes,
                                    mime_types,
                                });
                            }
                        }
                        0x05 => {
                            if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&payload)
                                && let (Some(wid), Some(cur)) = (
                                    val.get("windowId").and_then(|v| v.as_u64()),
                                    val.get("cursor").and_then(|v| v.as_u64()),
                                )
                            {
                                let _ = b_tx.send(BridgeOutboundEvent::CursorShape {
                                    window_id: wid,
                                    cursor_kind: RemoteCursorKind::from_u8(cur as u8),
                                });
                            }
                        }
                        0x06 if payload.len() >= 16 => {
                            let pts_us = u64::from_be_bytes([
                                payload[0], payload[1], payload[2], payload[3], payload[4],
                                payload[5], payload[6], payload[7],
                            ]);
                            let codec = AudioCodecKind::from_u8(payload[8]);
                            let channels = payload[9];
                            let sample_rate_hz = u32::from_be_bytes([
                                payload[10], payload[11], payload[12], payload[13],
                            ]);
                            let cookie_len =
                                u16::from_be_bytes([payload[14], payload[15]]) as usize;
                            let cookie_end = 16 + cookie_len;
                            if payload.len() >= cookie_end {
                                let af = RawAudioFrame {
                                    pts_us,
                                    codec,
                                    channels,
                                    sample_rate_hz,
                                    magic_cookie: Bytes::copy_from_slice(
                                        &payload[16..cookie_end],
                                    ),
                                    payload: Bytes::copy_from_slice(&payload[cookie_end..]),
                                };
                                let _ = b_tx.send(BridgeOutboundEvent::AudioFrame(af));
                            }
                        }
                        0x07 if payload.len() >= 8 => {
                            let seq = u64::from_be_bytes([
                                payload[0], payload[1], payload[2], payload[3], payload[4],
                                payload[5], payload[6], payload[7],
                            ]);
                            let _ = b_tx.send(BridgeOutboundEvent::ClipboardImageData {
                                sequence: seq,
                                png: payload[8..].to_vec(),
                            });
                        }
                        0x08 => {
                            if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&payload)
                                && let (Some(pid), Some(parent)) = (
                                    val.get("popupId").and_then(|v| v.as_u64()),
                                    val.get("parentId").and_then(|v| v.as_u64()),
                                )
                            {
                                let _ = b_tx.send(BridgeOutboundEvent::OverflowPopup {
                                    popup_id: pid,
                                    parent_id: parent,
                                    rel_x: val.get("relX").and_then(|v| v.as_f64()).unwrap_or(0.0)
                                        as f32,
                                    rel_y: val.get("relY").and_then(|v| v.as_f64()).unwrap_or(0.0)
                                        as f32,
                                    width: val
                                        .get("width")
                                        .and_then(|v| v.as_f64())
                                        .unwrap_or(200.0)
                                        as f32,
                                    height: val
                                        .get("height")
                                        .and_then(|v| v.as_f64())
                                        .unwrap_or(160.0)
                                        as f32,
                                    visible: val
                                        .get("visible")
                                        .and_then(|v| v.as_bool())
                                        .unwrap_or(false),
                                });
                            }
                        }
                        0x09 => {
                            if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&payload)
                                && let Some(sh) = &shared_vd
                            {
                                let active =
                                    val.get("active").and_then(|v| v.as_bool()).unwrap_or(false);
                                let did =
                                    val.get("displayId").and_then(|v| v.as_u64()).unwrap_or(0)
                                        as u32;
                                let w =
                                    val.get("widthPx").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                                let h =
                                    val.get("heightPx").and_then(|v| v.as_u64()).unwrap_or(0)
                                        as u32;
                                let hi =
                                    val.get("hiDPI").and_then(|v| v.as_bool()).unwrap_or(true);
                                let headless = val
                                    .get("headlessDetected")
                                    .and_then(|v| v.as_bool())
                                    .unwrap_or(false);
                                let mut s = sh.lock().await;
                                s.virtual_display_active = active;
                                s.virtual_display_id = did;
                                s.headless_detected = headless;
                                s.virtual_display_summary = if active && did != 0 {
                                    format!(
                                        "Display #{did} ({w}x{h} {})",
                                        if hi { "@2x HiDPI" } else { "@1x" }
                                    )
                                } else {
                                    String::new()
                                };
                            }
                        }
                        0x0A if payload.len() >= 6 => {
                            let b_len = u16::from_be_bytes([payload[0], payload[1]]) as usize;
                            if payload.len() >= 6 + b_len {
                                let bundle_id =
                                    String::from_utf8_lossy(&payload[2..2 + b_len]).to_string();
                                let w =
                                    u16::from_be_bytes([payload[2 + b_len], payload[3 + b_len]])
                                        as u32;
                                let h =
                                    u16::from_be_bytes([payload[4 + b_len], payload[5 + b_len]])
                                        as u32;
                                let rgba = payload[6 + b_len..].to_vec();
                                icons_map
                                    .lock()
                                    .await
                                    .insert(bundle_id.clone(), (w, h, rgba.clone()));
                                let _ = b_tx.send(BridgeOutboundEvent::AppIcon {
                                    bundle_id,
                                    width_px: w,
                                    height_px: h,
                                    rgba,
                                });
                            }
                        }
                        0x0B => {
                            if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&payload)
                                && let Some(wid) = val.get("windowId").and_then(|v| v.as_u64())
                            {
                                let bid = val
                                    .get("bundleId")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("unknown.bundle")
                                    .to_string();
                                let items_val = val
                                    .get("items")
                                    .cloned()
                                    .unwrap_or_else(|| serde_json::json!([]));
                                if let Ok(menu_json) = serde_json::to_string(&items_val) {
                                    let _ = b_tx.send(BridgeOutboundEvent::MenuBarTree {
                                        window_id: wid,
                                        bundle_id: bid,
                                        menu_json,
                                    });
                                }
                            }
                        }
                        0x0C => {
                            if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&payload) {
                                let dk = val
                                    .get("driverkitConnected")
                                    .and_then(|v| v.as_bool())
                                    .unwrap_or(false);
                                let tier = match val.get("activeTier").and_then(|v| v.as_str()) {
                                    Some("Tier1HidDigitizer") => {
                                        TouchCompatibilityTier::Tier1HidDigitizer
                                    }
                                    Some("Tier3TrackpadHoverAndStylus") => {
                                        TouchCompatibilityTier::Tier3TrackpadHoverAndStylus
                                    }
                                    _ => TouchCompatibilityTier::Tier2CgEventGestureSynth,
                                };
                                if let Some(sh) = &shared_vd {
                                    let mut s = sh.lock().await;
                                    s.driverkit_connected = dk;
                                    s.active_touch_tier = tier;
                                }
                                let _ = b_tx.send(BridgeOutboundEvent::TouchStatus {
                                    active_tier: tier,
                                    driverkit_connected: dk,
                                });
                            }
                        }
                        0x0D => {
                            if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&payload)
                                && let Some(wid) = val.get("windowId").and_then(|v| v.as_u64())
                            {
                                let rect = RectPt {
                                    x: val.get("x").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
                                    y: val.get("y").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
                                    width: val.get("w").and_then(|v| v.as_f64()).unwrap_or(0.01)
                                        as f32,
                                    height: val.get("h").and_then(|v| v.as_f64()).unwrap_or(0.03)
                                        as f32,
                                };
                                let _ = b_tx.send(BridgeOutboundEvent::ImeCaret {
                                    window_id: wid,
                                    caret_rect_pt: rect,
                                });
                            }
                        }
                        0x0E => {
                            if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&payload)
                                && let Some(wid) = val.get("windowId").and_then(|v| v.as_u64())
                            {
                                let top_h = val
                                    .get("topBarHeightPt")
                                    .and_then(|v| v.as_f64())
                                    .unwrap_or(52.0) as f32;
                                let mut rects = Vec::new();
                                if let Some(arr) = val.get("rects").and_then(|v| v.as_array()) {
                                    for r in arr {
                                        rects.push(InteractiveHitRect {
                                            rect_pt: RectPt {
                                                x: r.get("x").and_then(|v| v.as_f64()).unwrap_or(0.0)
                                                    as f32,
                                                y: r.get("y").and_then(|v| v.as_f64()).unwrap_or(0.0)
                                                    as f32,
                                                width: r
                                                    .get("width")
                                                    .and_then(|v| v.as_f64())
                                                    .unwrap_or(10.0)
                                                    as f32,
                                                height: r
                                                    .get("height")
                                                    .and_then(|v| v.as_f64())
                                                    .unwrap_or(10.0)
                                                    as f32,
                                            },
                                            role_tag: r
                                                .get("roleTag")
                                                .and_then(|v| v.as_str())
                                                .unwrap_or("AXButton")
                                                .to_string(),
                                        });
                                    }
                                }
                                let _ = b_tx.send(BridgeOutboundEvent::TitlebarHits {
                                    window_id: wid,
                                    top_bar_height_pt: top_h,
                                    interactive_rects: rects,
                                });
                            }
                        }
                        _ => {}
                    }
                }
            });
            _agent_reader_guard = Some(ScopedTaskAbortGuard(reader_handle));
        }
    }

    let stream_refcounts: Arc<Mutex<HashMap<u64, usize>>> = Arc::new(Mutex::new(HashMap::new()));
    let audio_refcount: Arc<Mutex<usize>> = Arc::new(Mutex::new(0));
    let host_res = HostSessionResources {
        conn_counter: Arc::new(AtomicU64::new(1)),
        stdin_ref: agent_stdin.clone(),
        b_tx: bridge_tx.clone(),
        cache_ref: cached_catalog.clone(),
        icons_ref: host_icon_cache.clone(),
        refcounts_ref: stream_refcounts.clone(),
        audio_rc_ref: audio_refcount.clone(),
        shared_ref: shared.clone(),
    };
    let mut _quic_guards = Vec::with_capacity(quic_eps.len());
    for quic_ep in quic_eps {
        let ep_res = host_res.clone();
        let quic_task = tokio::spawn(async move {
            while let Some(incoming) = quic_ep.accept().await {
                let session_res = ep_res.clone();
                tokio::spawn(async move {
                    let Ok(conn) = incoming.await else {
                        return;
                    };
                    let conn_id = session_res.conn_counter.fetch_add(1, Ordering::Relaxed);
                    let tel = Arc::new(BusTelemetryCounters::default());
                    let qbus = QuinnControlBus::with_telemetry(conn.clone(), tel.clone());
                    let rx = spawn_incoming_dispatch(conn, tel);
                    run_host_client_session(conn_id, SessionBus::Quic(qbus), rx, session_res).await;
                });
            }
        });
        _quic_guards.push(ScopedTaskAbortGuard(quic_task));
    }

    let norm_expected = normalize_pairing_code(&pairing_code);
    let _tcp_v6_guard = tcp_v6_listener.map(|v6_listener| {
        let caps_v6 = host_caps.clone();
        let pass_v6 = pairing_code.clone();
        let digits_v6 = norm_expected.clone();
        let res_v6 = host_res.clone();
        ScopedTaskAbortGuard(tokio::spawn(async move {
            while let Ok((sock, peer)) = v6_listener.accept().await {
                spawn_tcp_handshake_conn(
                    sock,
                    peer,
                    port,
                    quic_port,
                    caps_v6.clone(),
                    pass_v6.clone(),
                    digits_v6.clone(),
                    res_v6.clone(),
                );
            }
        }))
    });

    loop {
        match tcp_listener.accept().await {
            Ok((sock, peer)) => {
                spawn_tcp_handshake_conn(
                    sock,
                    peer,
                    port,
                    quic_port,
                    host_caps.clone(),
                    pairing_code.clone(),
                    norm_expected.clone(),
                    host_res.clone(),
                );
            }
            Err(_) => break,
        }
    }

    Ok(())
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
async fn upgrade_tcp_with_stop(
    tcp: &mut TcpStream,
    stop_rx: &mut tokio::sync::oneshot::Receiver<()>,
) -> Result<(), Option<String>> {
    tokio::select! {
        _ = stop_rx => Err(None),
        r = tokio::time::timeout(Duration::from_secs(5), client_upgrade_tcp_stream(tcp)) => {
            match r {
                Ok(Ok(())) => Ok(()),
                Ok(Err(e)) => Err(Some(format!("tcp upgrade failed: {e}"))),
                Err(_) => Err(Some("tcp upgrade timed out".to_string())),
            }
        }
    }
}

/// Runs a native borderless Coherence window (`NSWindow`+`CAMetalLayer` / `HWND`+`D3D11`).
/// Supports both local ScreenCaptureKit capture and real remote cross-machine QUIC streaming.
pub fn run_seamless_shell_mode(
    window_id: MacWindowId,
    title: String,
    bundle_id: String,
    width_pt: f32,
    height_pt: f32,
    prefer_zh: bool,
    remote_addr: Option<String>,
    pairing_code: Option<String>,
    audio_enabled: bool,
    allow_tcp_fallback: bool,
    prefer_tcp_fallback: bool,
) -> Result<(), String> {
    let mut shell = NativeDesktopShell::new().map_err(|e| e.to_string())?;
    let mut win_w = width_pt.max(480.0);
    let mut win_h = height_pt.max(320.0);
    let fit = (2200.0 / win_w).min(1350.0 / win_h).min(1.0);
    win_w *= fit;
    win_h *= fit;
    let meta = WindowShellMetadata {
        window_id,
        bundle_id: bundle_id.clone(),
        app_user_model_id: format!("makedieorz.sillicon.{bundle_id}"),
        title: title.clone(),
        fake_minimized_keepalive: false,
    };
    shell
        .upsert_app_window(
            meta,
            RectPt {
                x: 140.0,
                y: 100.0,
                width: win_w,
                height: win_h,
            },
            UvRect {
                u_min: 0.0,
                v_min: 0.0,
                u_max: 1.0,
                v_max: 1.0,
            },
        )
        .map_err(|e| e.to_string())?;
    shell
        .update_titlebar_hit_rects(window_id, TitlebarHitTester::new(52.0, default_hit_rects()))
        .map_err(|e| e.to_string())?;

    if let Some(addr_str) = remote_addr {
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (
                addr_str,
                pairing_code,
                audio_enabled,
                allow_tcp_fallback,
                prefer_tcp_fallback,
            );
            return Err("remote hardware decode unsupported on this platform".into());
        }

        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            let (lease_tx, lease_rx) =
                std::sync::mpsc::channel::<(MacWindowId, ZeroCopySurfaceLease)>();
            let dec_w = ((win_w * 2.0) as u32).clamp(320, 2560) & !1;
            let dec_h = ((win_h * 2.0) as u32).clamp(240, 1600) & !1;

            let mut decoders: HashMap<MacWindowId, WindowDecoderSlot> = HashMap::new();
            let mut active_popups: HashSet<MacWindowId> = HashSet::new();
            let mut last_raw_sizes: HashMap<MacWindowId, (u32, u32)> = HashMap::new();

            let (raw_tx, raw_rx) = std::sync::mpsc::channel::<RawVideoFrame>();
            let (status_tx, status_rx) = std::sync::mpsc::channel::<String>();
            let (ctrl_tx, ctrl_rx_ui) = std::sync::mpsc::channel::<ControlMessage>();
            let (neg_tx, neg_rx) = std::sync::mpsc::channel::<NegotiatedVideoCodec>();
            let (dec_ready_tx, dec_ready_rx) = tokio::sync::oneshot::channel::<(bool, bool)>();
            let (in_tx, mut in_rx) = tokio::sync::mpsc::unbounded_channel::<ControlMessage>();
            let (stop_tx, mut stop_rx) = tokio::sync::oneshot::channel::<()>();
            let (audio_sync_tx, audio_sync_rx) =
                std::sync::mpsc::sync_channel::<RawAudioFrame>(64);
            let clean_title = title.clone();
            let req_bundle = bundle_id.clone();

            let log_path = std::env::temp_dir().join("sillicon-seamless.log");
            let _ = std::fs::write(&log_path, "");
            let append_log = |msg: &str| {
                use std::io::Write;
                if let Ok(mut f) = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&log_path)
                {
                    let _ = writeln!(f, "{msg}");
                }
            };
            append_log(&format!(
                "seamless start window_id={window_id} remote={addr_str} coded={dec_w}x{dec_h} audio={audio_enabled}"
            ));

            let audio_log = log_path.clone();
            let audio_thread = audio_enabled.then(|| {
                std::thread::spawn(move || {
                    let mut player = match AudioPlayer::new(48_000, 2) {
                        Ok(p) => p,
                        Err(_) => return,
                    };
                    let mut aac_dec: Option<SystemAudioDecoder> = None;
                    let mut logged_audio = false;
                    while let Ok(af) = audio_sync_rx.recv() {
                        match af.codec {
                            AudioCodecKind::AacEldSbr => {
                                if aac_dec.is_none() || !af.magic_cookie.is_empty() {
                                    if aac_dec.is_none() {
                                        aac_dec = SystemAudioDecoder::new(
                                            &af.magic_cookie,
                                            af.sample_rate_hz.max(48_000),
                                            u32::from(af.channels.max(2)),
                                        )
                                        .ok();
                                    }
                                }
                                if let Some(dec) = aac_dec.as_mut()
                                    && let Ok(pcm) = dec.decode_au(&af.payload, af.pts_us)
                                    && !pcm.is_empty()
                                {
                                    let _ = player.push_f32(&pcm);
                                    if !logged_audio {
                                        logged_audio = true;
                                        use std::io::Write;
                                        if let Ok(mut f) = std::fs::OpenOptions::new()
                                            .create(true)
                                            .append(true)
                                            .open(&audio_log)
                                        {
                                            let _ = writeln!(
                                                f,
                                                "first decoded audio: codec=AacEldSbr samples={}",
                                                pcm.len()
                                            );
                                        }
                                    }
                                }
                            }
                            AudioCodecKind::PcmInt16Le => {
                                let _ = player.push_i16_le(&af.payload);
                                if !logged_audio {
                                    logged_audio = true;
                                    use std::io::Write;
                                    if let Ok(mut f) = std::fs::OpenOptions::new()
                                        .create(true)
                                        .append(true)
                                        .open(&audio_log)
                                    {
                                        let _ = writeln!(
                                            f,
                                            "first decoded audio: codec=PcmInt16Le bytes={}",
                                            af.payload.len()
                                        );
                                    }
                                }
                            }
                        }
                    }
                })
            });

            let local_hw = probe_local_hardware_caps().unwrap_or_default();
            let client_caps = local_client_decode_caps(&local_hw);
            let pass = pairing_code.unwrap_or_default();
            let net_log = log_path.clone();
            let append_net_log = move |msg: &str| {
                use std::io::Write;
                if let Ok(mut f) = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&net_log)
                {
                    let _ = writeln!(f, "{msg}");
                }
            };

            let prefer_aac_eld = SystemAudioDecoder::is_available();
            let net_thread = std::thread::spawn(move || {
                let Ok(rt) = tokio::runtime::Builder::new_multi_thread()
                    .enable_all()
                    .build()
                else {
                    append_net_log("tokio runtime failed");
                    let _ = status_tx.send("[Runtime Error]".into());
                    return;
                };
                rt.block_on(async move {
                    let mut neg_tx_opt = Some(neg_tx);
                    let mut dec_ready_rx_opt = Some(dec_ready_rx);
                    let mut cached_dec_prefs: Option<(bool, bool)> = None;
                    let backoffs_ms = [500u64, 1000, 2000, 4000];
                    let mut attempt = 0usize;
                    let mut prefer_tcp = allow_tcp_fallback && prefer_tcp_fallback;

                    let (host_part, port_num) = normalize_host_and_port(&addr_str, 5950);
                    let dial_addr = format_host_port(&host_part, port_num);
                    let quic_port_num = port_num.saturating_add(1);
                    let quic_host = format_host_port(&host_part, quic_port_num);

                    'reconnect: loop {
                        let _ = status_tx.send(if attempt == 0 {
                            "[Connecting...]".into()
                        } else {
                            "[Reconnecting...]".into()
                        });
                        let tcp_res = tokio::select! {
                            _ = &mut stop_rx => break 'reconnect,
                            r = tokio::time::timeout(Duration::from_secs(10), TcpStream::connect(&dial_addr)) => r,
                        };
                        let mut tcp = match tcp_res {
                            Ok(Ok(s)) => {
                                let _ = s.set_nodelay(true);
                                append_net_log(&format!("tcp connected: {dial_addr}"));
                                s
                            }
                            Ok(Err(e)) => {
                                append_net_log(&format!("tcp connect failed: {e}"));
                                let _ = status_tx.send(format!("[Reconnecting: {e}]"));
                                let delay = backoffs_ms[attempt.min(backoffs_ms.len() - 1)];
                                attempt += 1;
                                append_net_log(&format!("reconnecting in {delay}ms (attempt {attempt})"));
                                tokio::select! {
                                    _ = &mut stop_rx => break 'reconnect,
                                    _ = tokio::time::sleep(Duration::from_millis(delay)) => continue 'reconnect,
                                }
                            }
                            Err(_) => {
                                append_net_log("tcp connect timed out");
                                let _ = status_tx.send("[Reconnecting: Timed Out]".into());
                                let delay = backoffs_ms[attempt.min(backoffs_ms.len() - 1)];
                                attempt += 1;
                                append_net_log(&format!("reconnecting in {delay}ms (attempt {attempt})"));
                                tokio::select! {
                                    _ = &mut stop_rx => break 'reconnect,
                                    _ = tokio::time::sleep(Duration::from_millis(delay)) => continue 'reconnect,
                                }
                            }
                        };
                        let creds = ClientCredentials {
                            username: "sillicon".into(),
                            password: pass.clone(),
                            preferred_auth: AuthMechanism::ArdSrpMutual33,
                        };
                        let hs_res = tokio::select! {
                            _ = &mut stop_rx => break 'reconnect,
                            r = tokio::time::timeout(Duration::from_secs(8), run_client_handshake(&mut tcp, &creds, &client_caps)) => r,
                        };
                        let hs_outcome = match hs_res {
                            Ok(Ok(outcome)) => {
                                append_net_log(&format!(
                                    "tcp handshake ok codec={:?}",
                                    outcome.media_profile.video_codec
                                ));
                                outcome
                            }
                            Ok(Err(e)) => {
                                append_net_log(&format!("tcp handshake failed: {e}"));
                                let _ = status_tx.send(format!("[Pairing Failed: {e}]"));
                                let delay = backoffs_ms[attempt.min(backoffs_ms.len() - 1)];
                                attempt += 1;
                                append_net_log(&format!("reconnecting in {delay}ms (attempt {attempt})"));
                                tokio::select! {
                                    _ = &mut stop_rx => break 'reconnect,
                                    _ = tokio::time::sleep(Duration::from_millis(delay)) => continue 'reconnect,
                                }
                            }
                            Err(_) => {
                                append_net_log("tcp handshake timed out");
                                let delay = backoffs_ms[attempt.min(backoffs_ms.len() - 1)];
                                attempt += 1;
                                append_net_log(&format!("reconnecting in {delay}ms (attempt {attempt})"));
                                tokio::select! {
                                    _ = &mut stop_rx => break 'reconnect,
                                    _ = tokio::time::sleep(Duration::from_millis(delay)) => continue 'reconnect,
                                }
                            }
                        };
                        if let Some(tx) = neg_tx_opt.take() {
                            let _ = tx.send(hs_outcome.media_profile.video_codec);
                        }

                        let (prefer_hevc, prefer_444) = if let Some(cached) = cached_dec_prefs {
                            cached
                        } else if let Some(rx_ready) = dec_ready_rx_opt.take() {
                            let pair = tokio::select! {
                                _ = &mut stop_rx => break 'reconnect,
                                r = rx_ready => match r {
                                    Ok(p) => p,
                                    Err(_) => break 'reconnect,
                                },
                            };
                            cached_dec_prefs = Some(pair);
                            append_net_log(&format!(
                                "decoder ready prefer_hevc={} prefer_444={}",
                                pair.0, pair.1
                            ));
                            pair
                        } else {
                            break 'reconnect;
                        };

                        let tel = Arc::new(BusTelemetryCounters::default());
                        let mut _keep_ep = None;
                        let mut _keep_tcp_guard = None;

                        let (bus, mut ctrl_rx, mut video_rx, mut audio_rx) = if prefer_tcp {
                            match upgrade_tcp_with_stop(&mut tcp, &mut stop_rx).await {
                                Ok(()) => {}
                                Err(None) => break 'reconnect,
                                Err(Some(e)) => {
                                    append_net_log(&e);
                                    let _ = status_tx.send("[Reconnecting...]".into());
                                    let delay = backoffs_ms[attempt.min(backoffs_ms.len() - 1)];
                                    attempt += 1;
                                    append_net_log(&format!("reconnecting in {delay}ms (attempt {attempt})"));
                                    tokio::select! {
                                        _ = &mut stop_rx => break 'reconnect,
                                        _ = tokio::time::sleep(Duration::from_millis(delay)) => continue 'reconnect,
                                    }
                                }
                            }
                            append_net_log(&format!("tcp bus connected: {dial_addr}"));
                            let (tbus, c_rx, v_rx, a_rx, tcp_guard) = spawn_tcp_bus_with_media(
                                tcp,
                                TcpRole::Client,
                                &hs_outcome.keys.quic_session_token,
                                tel.clone(),
                            );
                            _keep_tcp_guard = Some(tcp_guard);
                            (SessionBus::Tcp(tbus), c_rx, v_rx, a_rx)
                        } else {
                            let peer_quic_addr = tcp
                                .peer_addr()
                                .ok()
                                .map(|p| SocketAddr::new(normalize_ip(p.ip()), quic_port_num));

                            let qaddr_opt = match peer_quic_addr {
                                Some(addr) => Some(addr),
                                None => {
                                    let lookup_res = tokio::select! {
                                        _ = &mut stop_rx => break 'reconnect,
                                        r = tokio::net::lookup_host(&quic_host) => r,
                                    };
                                    lookup_res.ok().and_then(|mut it| it.next())
                                }
                            };

                            let quic_timeout = if allow_tcp_fallback {
                                Duration::from_secs(5)
                            } else {
                                Duration::from_secs(12)
                            };
                            let quic_outcome = match qaddr_opt {
                                Some(qaddr) => {
                                    let res = tokio::select! {
                                        _ = &mut stop_rx => break 'reconnect,
                                        r = tokio::time::timeout(quic_timeout, connect_client_bus(qaddr, None)) => r,
                                    };
                                    match res {
                                        Ok(Ok(pair)) => Ok((qaddr, pair)),
                                        Ok(Err(e)) => Err(format!("quic connect failed: {e}")),
                                        Err(_) => Err("quic connect timed out".to_string()),
                                    }
                                }
                                None => Err(format!("quic lookup failed: {quic_host}")),
                            };

                            match quic_outcome {
                                Ok((qaddr, (cli_ep, cli_conn))) => {
                                    drop(tcp);
                                    append_net_log(&format!("quic connected: {qaddr}"));
                                    _keep_ep = Some(cli_ep);
                                    let qbus = QuinnControlBus::with_telemetry(cli_conn.clone(), tel.clone());
                                    let (c_rx, v_rx, a_rx) =
                                        spawn_incoming_dispatch_with_media(cli_conn, tel.clone());
                                    (SessionBus::Quic(qbus), c_rx, v_rx, a_rx)
                                }
                                Err(err_msg) if allow_tcp_fallback => {
                                    append_net_log(&format!("{err_msg}; trying TCP fallback"));
                                    match upgrade_tcp_with_stop(&mut tcp, &mut stop_rx).await {
                                        Ok(()) => {
                                            prefer_tcp = true;
                                            append_net_log(&format!("tcp fallback active: {dial_addr}"));
                                            let (tbus, c_rx, v_rx, a_rx, tcp_guard) =
                                                spawn_tcp_bus_with_media(
                                                    tcp,
                                                    TcpRole::Client,
                                                    &hs_outcome.keys.quic_session_token,
                                                    tel.clone(),
                                                );
                                            _keep_tcp_guard = Some(tcp_guard);
                                            (SessionBus::Tcp(tbus), c_rx, v_rx, a_rx)
                                        }
                                        Err(None) => break 'reconnect,
                                        Err(Some(e)) => {
                                            append_net_log(&e);
                                            let _ = status_tx.send("[Reconnecting...]".into());
                                            let delay = backoffs_ms[attempt.min(backoffs_ms.len() - 1)];
                                            attempt += 1;
                                            append_net_log(&format!("reconnecting in {delay}ms (attempt {attempt})"));
                                            tokio::select! {
                                                _ = &mut stop_rx => break 'reconnect,
                                                _ = tokio::time::sleep(Duration::from_millis(delay)) => continue 'reconnect,
                                            }
                                        }
                                    }
                                }
                                Err(err_msg) => {
                                    append_net_log(&err_msg);
                                    if qaddr_opt.is_none() {
                                        let _ = status_tx.send("[QUIC Address Error]".into());
                                        break 'reconnect;
                                    }
                                    let _ = status_tx.send("[Reconnecting...]".into());
                                    let delay = backoffs_ms[attempt.min(backoffs_ms.len() - 1)];
                                    attempt += 1;
                                    append_net_log(&format!("reconnecting in {delay}ms (attempt {attempt})"));
                                    tokio::select! {
                                        _ = &mut stop_rx => break 'reconnect,
                                        _ = tokio::time::sleep(Duration::from_millis(delay)) => continue 'reconnect,
                                    }
                                }
                            }
                        };

                        if bus
                            .send(&ControlMessage::P1(P1WindowMessage::StreamWindowRequest {
                                window_id,
                                width_px: dec_w,
                                height_px: dec_h,
                                fps: 60,
                                prefer_hevc,
                                prefer_444,
                            }))
                            .await
                            .is_err()
                        {
                            let delay = backoffs_ms[attempt.min(backoffs_ms.len() - 1)];
                            attempt += 1;
                            append_net_log(&format!("reconnecting in {delay}ms (attempt {attempt})"));
                            tokio::select! {
                                _ = &mut stop_rx => break 'reconnect,
                                _ = tokio::time::sleep(Duration::from_millis(delay)) => continue 'reconnect,
                            }
                        }
                        let _ = bus
                            .send(&ControlMessage::P2(P2BridgeMessage::AppIconRequest {
                                bundle_id: req_bundle.clone(),
                            }))
                            .await;
                        if audio_enabled {
                            if attempt == 0 {
                                append_net_log(&format!(
                                    "audio pipeline ready prefer_aac_eld={prefer_aac_eld}"
                                ));
                            }
                            let _ = bus
                                .send(&ControlMessage::P1(P1WindowMessage::AudioStreamControl {
                                    enabled: true,
                                    prefer_aac_eld,
                                }))
                                .await;
                        }
                        let _ = status_tx.send(String::new());
                        if attempt > 0 {
                            append_net_log("reconnected seamlessly");
                        }
                        attempt = 0;

                        let quic_closed = bus.closed();
                        tokio::pin!(quic_closed);
                        loop {
                            tokio::select! {
                                _ = &mut stop_rx => break 'reconnect,
                                _ = &mut quic_closed => {
                                    break;
                                }
                                maybe_ctrl = ctrl_rx.recv() => {
                                    match maybe_ctrl {
                                        Some(msg) => {
                                            let _ = ctrl_tx.send(msg);
                                        }
                                        None => break,
                                    }
                                }
                                maybe_a = audio_rx.recv() => {
                                    if let Some(af) = maybe_a {
                                        let _ = audio_sync_tx.try_send(af);
                                    }
                                }
                                maybe_v = video_rx.recv() => {
                                    match maybe_v {
                                        Some(vf) => {
                                            if raw_tx.send(vf).is_err() {
                                                break 'reconnect;
                                            }
                                        }
                                        None => {
                                            break;
                                        }
                                    }
                                }
                                maybe_in = in_rx.recv() => {
                                    if let Some(msg) = maybe_in {
                                        let _ = bus.send(&msg).await;
                                    }
                                }
                            }
                        }

                        let delay = backoffs_ms[attempt.min(backoffs_ms.len() - 1)];
                        attempt += 1;
                        let _ = status_tx.send("[Reconnecting...]".into());
                        append_net_log(&format!("reconnecting in {delay}ms (attempt {attempt})"));
                        tokio::select! {
                            _ = &mut stop_rx => break 'reconnect,
                            _ = tokio::time::sleep(Duration::from_millis(delay)) => {}
                        }
                    }
                });
            });

            let mut dec_ready_opt = Some(dec_ready_tx);
            let mut negotiated_codec_opt = Some(NegotiatedVideoCodec::AvcHigh420Nv12);
            let mut logged_raw = false;
            let mut logged_lease = false;
            let mut last_move_sent = Instant::now() - Duration::from_millis(20);
            let mut deferred_move: Option<sillicon_desktop_shell::NativeShellInputEvent> = None;
            let mut pending_resize: Option<(f32, f32, Instant)> = None;
            let mut last_sent_resize = (win_w, win_h);
            let mut last_clip_seq = 0u64;
            let mut last_clip_poll = Instant::now() - Duration::from_millis(500);
            let mut last_remote_clip_hash = 0u64;
            let mut local_clip_png_cache: Option<(u64, Vec<u8>)> = None;
            let mut rx_clip_png_bufs: HashMap<u64, Vec<u8>> = HashMap::new();
            let mut next_drop_id = 1u64;
            let mut alive = true;
            while alive {
                let mut had_work = false;
                alive = shell.pump_events();

                if let Ok(neg_codec) = neg_rx.try_recv()
                    && let Some(ready_tx) = dec_ready_opt.take()
                {
                    negotiated_codec_opt = Some(neg_codec);
                    if let Some(slot) = create_window_decoder_slot_with_fallback(
                        window_id,
                        neg_codec,
                        dec_w,
                        dec_h,
                        shell.gpu_device_ptr(),
                        lease_tx.clone(),
                    ) {
                        let got_hevc = slot.is_hevc;
                        let got_444 = slot.is_444;
                        decoders.insert(window_id, slot);
                        append_log(&format!(
                            "created decoder negotiated={neg_codec:?} actual_hevc={got_hevc} actual_444={got_444}"
                        ));
                        let _ = ready_tx.send((got_hevc, got_444));
                    } else {
                        append_log("all hardware video decoder fallbacks failed");
                        let _ = shell.set_window_title(
                            window_id,
                            &format!("{clean_title} [Decoder Init Failed]"),
                        );
                    }
                }

                while let Ok(status) = status_rx.try_recv() {
                    let full_title = if status.is_empty() {
                        clean_title.clone()
                    } else {
                        format!("{clean_title} {status}")
                    };
                    let _ = shell.set_window_title(window_id, &full_title);
                }

                while let Ok(ctrl_msg) = ctrl_rx_ui.try_recv() {
                    had_work = true;
                    match ctrl_msg {
                        ControlMessage::P1(P1WindowMessage::CursorShapeUpdate {
                            window_id: cwid,
                            cursor_kind,
                        }) => {
                            let _ = shell.set_window_cursor(cwid, cursor_kind as u8);
                        }
                        ControlMessage::P1(P1WindowMessage::OverflowPopupDelta {
                            popup_id,
                            parent_id: _,
                            frame_pt,
                            visible,
                        }) => {
                            if visible {
                                active_popups.insert(popup_id);
                                let (ox, oy) = shell
                                    .window_screen_origin(window_id)
                                    .unwrap_or((140.0, 100.0));
                                let _ = shell.upsert_overflow_popup(
                                    popup_id,
                                    window_id,
                                    RectPt {
                                        x: ox + frame_pt.x,
                                        y: oy + frame_pt.y,
                                        width: frame_pt.width.max(40.0),
                                        height: frame_pt.height.max(30.0),
                                    },
                                    UvRect {
                                        u_min: 0.0,
                                        v_min: 0.0,
                                        u_max: 1.0,
                                        v_max: 1.0,
                                    },
                                );
                            } else {
                                active_popups.remove(&popup_id);
                                let _ = shell.close_window(popup_id);
                                if let Some(old_slot) = decoders.remove(&popup_id) {
                                    destroy_window_decoder_slot(old_slot);
                                }
                            }
                        }
                        ControlMessage::P2(P2BridgeMessage::AppIconResponse {
                            bundle_id: resp_bid,
                            width_px,
                            height_px,
                            rgba_bytes,
                        }) => {
                            if width_px > 0 && height_px > 0 && !rgba_bytes.is_empty() {
                                let rc = shell.set_window_icon_rgba(
                                    window_id,
                                    width_px,
                                    height_px,
                                    &rgba_bytes,
                                );
                                append_log(&format!(
                                    "applied app icon bundle={resp_bid} {width_px}x{height_px} rc={rc:?}"
                                ));
                            }
                        }
                        ControlMessage::P2(P2BridgeMessage::ClipboardMetadata {
                            sequence,
                            inline_utf8_text,
                            promised_image_bytes,
                            ..
                        }) => {
                            if promised_image_bytes.is_some() {
                                let _ = in_tx.send(ControlMessage::P2(
                                    P2BridgeMessage::ClipboardImagePullRequest { sequence },
                                ));
                            } else if let Some(text) = inline_utf8_text {
                                last_remote_clip_hash =
                                    fnv1a_64_clip(Some(&text), None);
                                let _ = set_local_clipboard_text(&text);
                                let _ = poll_local_clipboard(&mut last_clip_seq);
                            }
                        }
                        ControlMessage::P2(P2BridgeMessage::ClipboardImagePullRequest {
                            sequence,
                        }) => {
                            if let Some((_s, png)) = &local_clip_png_cache
                                && !png.is_empty()
                            {
                                let chunk_sz = 64 * 1024usize;
                                let total = png.len();
                                let mut offset = 0usize;
                                while offset < total {
                                    let end = (offset + chunk_sz).min(total);
                                    let _ = in_tx.send(ControlMessage::P3(
                                        P3BulkMessage::ClipboardImagePullChunk {
                                            sequence,
                                            offset: offset as u64,
                                            eof: end >= total,
                                            chunk: png[offset..end].to_vec(),
                                        },
                                    ));
                                    offset = end;
                                }
                            }
                        }
                        ControlMessage::P3(P3BulkMessage::ClipboardImagePullChunk {
                            sequence,
                            offset: _,
                            eof,
                            chunk,
                        }) => {
                            let buf = rx_clip_png_bufs.entry(sequence).or_default();
                            if buf.len().saturating_add(chunk.len()) <= 16 * 1024 * 1024 {
                                buf.extend_from_slice(&chunk);
                            }
                            if eof && let Some(png) = rx_clip_png_bufs.remove(&sequence) {
                                last_remote_clip_hash = fnv1a_64_clip(None, Some(&png));
                                let _ = set_local_clipboard_png(&png);
                                let _ = poll_local_clipboard(&mut last_clip_seq);
                            }
                        }
                        ControlMessage::P2(P2BridgeMessage::FileTransferComplete {
                            relative_name,
                            ..
                        }) => {
                            let _ = shell.set_window_title(window_id, &clean_title);
                            append_log(&format!("file transfer complete: {relative_name}"));
                        }
                        ControlMessage::P0(P0InputMessage::ImeCaretSync {
                            window_id: cwid,
                            caret_rect_pt,
                            ..
                        }) => {
                            let _ = shell.set_window_ime_caret(
                                cwid,
                                caret_rect_pt.x,
                                caret_rect_pt.y,
                                caret_rect_pt.height,
                            );
                        }
                        ControlMessage::P1(P1WindowMessage::TitlebarHitRectTable {
                            window_id: twid,
                            top_bar_height_pt,
                            interactive_rects,
                        }) => {
                            shell.update_window_titlebar_hit_rects(
                                twid,
                                TitlebarHitTester::new(top_bar_height_pt, interactive_rects),
                            );
                        }
                        ControlMessage::P1(P1WindowMessage::LazyGlobalMenuTreeJson {
                            menu_json,
                            ..
                        }) => {
                            let _ = shell.show_window_native_menu(window_id, &menu_json);
                        }
                        _ => {}
                    }
                }

                if last_clip_poll.elapsed() >= Duration::from_millis(450) {
                    last_clip_poll = Instant::now();
                    if let Some(snap) = poll_local_clipboard(&mut last_clip_seq) {
                        let hash = fnv1a_64_clip(
                            snap.text.as_deref(),
                            snap.png_bytes.as_deref(),
                        );
                        let has_content =
                            snap.text.as_ref().is_some_and(|t| !t.is_empty())
                                || snap.png_bytes.is_some();
                        if has_content && hash != 0 && hash != last_remote_clip_hash {
                            let mut mime_types = Vec::new();
                            if snap.text.as_ref().is_some_and(|t| !t.is_empty()) {
                                mime_types.push("text/plain".into());
                            }
                            let promised_image_bytes = snap.png_bytes.as_ref().map(|p| {
                                local_clip_png_cache = Some((snap.seq, p.clone()));
                                mime_types.push("image/png".into());
                                p.len() as u64
                            });
                            let _ = in_tx.send(ControlMessage::P2(
                                P2BridgeMessage::ClipboardMetadata {
                                    sequence: snap.seq,
                                    mime_types,
                                    inline_utf8_text: snap.text,
                                    promised_image_bytes,
                                },
                            ));
                        }
                    }
                }

                while let Ok(frame) = raw_rx.try_recv() {
                    had_work = true;
                    let target_wid = frame.window_id;
                    if target_wid != window_id && !active_popups.contains(&target_wid) {
                        continue;
                    }
                    if !frame.annexb.is_empty() {
                        if frame.width_px > 0 && frame.height_px > 0 {
                            last_raw_sizes.insert(target_wid, (frame.width_px, frame.height_px));
                        }
                        let needs_rebuild = decoders.get(&target_wid).is_none_or(|slot| {
                            slot.is_hevc != frame.is_hevc || slot.is_444 != frame.is_444
                        });
                        if needs_rebuild {
                            if let Some(old_slot) = decoders.remove(&target_wid) {
                                destroy_window_decoder_slot(old_slot);
                            }
                            let target_codec = match (frame.is_hevc, frame.is_444) {
                                (true, true) => NegotiatedVideoCodec::HevcRext444_8Bit,
                                (true, false) => NegotiatedVideoCodec::HevcMain420Nv12,
                                (false, _) => negotiated_codec_opt
                                    .filter(|c| *c == NegotiatedVideoCodec::AvcHigh420Nv12)
                                    .unwrap_or(NegotiatedVideoCodec::AvcHigh420Nv12),
                            };
                            if let Some(new_slot) = create_window_decoder_slot_with_fallback(
                                target_wid,
                                target_codec,
                                frame.width_px.max(if target_wid == window_id { dec_w } else { 128 }),
                                frame.height_px.max(if target_wid == window_id { dec_h } else { 128 }),
                                shell.gpu_device_ptr(),
                                lease_tx.clone(),
                            ) {
                                append_log(&format!(
                                    "decoder ready wid={target_wid} hevc={} 444={}",
                                    new_slot.is_hevc, new_slot.is_444
                                ));
                                decoders.insert(target_wid, new_slot);
                            }
                        }

                        if !logged_raw && target_wid == window_id {
                            logged_raw = true;
                            append_log(&format!(
                                "first raw video frame: {} bytes key={} hevc={} 444={} {}x{}",
                                frame.annexb.len(),
                                frame.is_keyframe,
                                frame.is_hevc,
                                frame.is_444,
                                frame.width_px,
                                frame.height_px
                            ));
                        }
                        if let Some(slot) = decoders.get(&target_wid) {
                            // SAFETY: `slot.ptr` and `frame.annexb` are valid for the synchronous call.
                            let _ = unsafe {
                                sillicon_video_decoder_submit_au(
                                    slot.ptr,
                                    frame.annexb.as_ptr(),
                                    frame.annexb.len(),
                                    frame.pts_us,
                                    frame.is_keyframe,
                                )
                            };
                        }
                    }
                }

                for (_rwid, rw, rh) in shell.take_pending_resizes() {
                    if rw >= 240.0 && rh >= 180.0 {
                        pending_resize = Some((rw, rh, Instant::now()));
                    }
                }
                if let Some((rw, rh, ts)) = pending_resize
                    && ts.elapsed() >= Duration::from_millis(140)
                {
                    pending_resize = None;
                    if (rw - last_sent_resize.0).abs() >= 6.0
                        || (rh - last_sent_resize.1).abs() >= 6.0
                    {
                        last_sent_resize = (rw, rh);
                        let _ = in_tx.send(ControlMessage::P0(
                            P0InputMessage::WindowResizeIntent30Hz {
                                window_id,
                                requested_width_pt: rw,
                                requested_height_pt: rh,
                            },
                        ));
                    }
                }

                let mut latest_leases: HashMap<MacWindowId, ZeroCopySurfaceLease> = HashMap::new();
                while let Ok((lwid, lease)) = lease_rx.try_recv() {
                    latest_leases.insert(lwid, lease);
                }
                for (lwid, mut lease) in latest_leases {
                    had_work = true;
                    if let Some(&(rw, rh)) = last_raw_sizes.get(&lwid)
                        && rw > 0
                        && rh > 0
                    {
                        lease.width_px = lease.width_px.min(rw);
                        lease.height_px = lease.height_px.min(rh);
                    }
                    let rc = shell.present_shared_gpu_frame_to_window(lwid, &lease);
                    if !logged_lease && lwid == window_id {
                        logged_lease = true;
                        let _ = shell.set_window_title(window_id, &clean_title);
                        append_log(&format!(
                            "first gpu lease: {}x{} nv12={} present={rc:?}",
                            lease.width_px, lease.height_px, lease.chroma_nv12
                        ));
                    }
                }

                // Coalesce consecutive MouseMove events with matching button mask inside each batch.
                let raw_inputs = shell.take_pending_input_events();
                if !raw_inputs.is_empty() {
                    had_work = true;
                    let mut coalesced: Vec<sillicon_desktop_shell::NativeShellInputEvent> =
                        Vec::with_capacity(raw_inputs.len());
                    for ev in raw_inputs {
                        if ev.kind == NativeInputKind::MouseMove
                            && let Some(prev) = coalesced.last_mut()
                            && prev.kind == NativeInputKind::MouseMove
                            && prev.window_id == ev.window_id
                            && prev.button == ev.button
                        {
                            *prev = ev;
                            continue;
                        }
                        coalesced.push(ev);
                    }

                    for ev in coalesced {
                        let ev_wid = ev.window_id;
                        if ev.kind == NativeInputKind::MouseMove && ev.button == 0 {
                            deferred_move = Some(ev);
                            continue;
                        }
                        if ev.kind != NativeInputKind::MouseMove
                            && let Some(mv) = deferred_move.take()
                        {
                            let _ = in_tx.send(ControlMessage::P0(P0InputMessage::MouseAction {
                                window_id: mv.window_id,
                                kind: MouseActionKind::Move,
                                x_norm: mv.x_norm,
                                y_norm: mv.y_norm,
                                button: mv.button,
                                delta_x: mv.delta_x,
                                delta_y: mv.delta_y,
                            }));
                            last_move_sent = Instant::now();
                        }

                        let msg = match ev.kind {
                            NativeInputKind::MouseMove => {
                                last_move_sent = Instant::now();
                                Some(ControlMessage::P0(P0InputMessage::MouseAction {
                                    window_id: ev_wid,
                                    kind: MouseActionKind::Move,
                                    x_norm: ev.x_norm,
                                    y_norm: ev.y_norm,
                                    button: ev.button,
                                    delta_x: ev.delta_x,
                                    delta_y: ev.delta_y,
                                }))
                            }
                            NativeInputKind::MouseDown => {
                                Some(ControlMessage::P0(P0InputMessage::MouseAction {
                                    window_id: ev_wid,
                                    kind: MouseActionKind::Down,
                                    x_norm: ev.x_norm,
                                    y_norm: ev.y_norm,
                                    button: ev.button,
                                    delta_x: 0.0,
                                    delta_y: 0.0,
                                }))
                            }
                            NativeInputKind::MouseUp => {
                                Some(ControlMessage::P0(P0InputMessage::MouseAction {
                                    window_id: ev_wid,
                                    kind: MouseActionKind::Up,
                                    x_norm: ev.x_norm,
                                    y_norm: ev.y_norm,
                                    button: ev.button,
                                    delta_x: 0.0,
                                    delta_y: 0.0,
                                }))
                            }
                            NativeInputKind::Scroll => {
                                Some(ControlMessage::P0(P0InputMessage::MouseAction {
                                    window_id: ev_wid,
                                    kind: MouseActionKind::Scroll,
                                    x_norm: ev.x_norm,
                                    y_norm: ev.y_norm,
                                    button: 0,
                                    delta_x: ev.delta_x,
                                    delta_y: ev.delta_y,
                                }))
                            }
                            NativeInputKind::KeyDown => {
                                Some(ControlMessage::P0(P0InputMessage::KeyEvent {
                                    window_id: ev_wid,
                                    target_bundle_id: bundle_id.clone(),
                                    hid_usage_code: ev.key_code,
                                    pressed: true,
                                    remap_ctrl_to_cmd: true,
                                }))
                            }
                            NativeInputKind::KeyUp => {
                                Some(ControlMessage::P0(P0InputMessage::KeyEvent {
                                    window_id: ev_wid,
                                    target_bundle_id: bundle_id.clone(),
                                    hid_usage_code: ev.key_code,
                                    pressed: false,
                                    remap_ctrl_to_cmd: true,
                                }))
                            }
                            NativeInputKind::UnicodeText => ev.utf8_text.map(|text| {
                                ControlMessage::P0(P0InputMessage::UnicodeTextInput {
                                    window_id: ev_wid,
                                    text,
                                })
                            }),
                            NativeInputKind::FileDrop => {
                                if let Some(path_str) = ev.utf8_text {
                                    let transfer_id = next_drop_id;
                                    next_drop_id += 1;
                                    let tx_drop = in_tx.clone();
                                    let rel = sanitize_drop_filename(&path_str);
                                    let _ = shell.set_window_title(
                                        window_id,
                                        &format!("{clean_title} [Sending {rel}...]"),
                                    );
                                    std::thread::spawn(move || {
                                        use std::io::Read;
                                        if let Ok(meta) = std::fs::metadata(&path_str)
                                            && meta.is_file()
                                            && meta.len() <= 512 * 1024 * 1024
                                            && let Ok(mut file) = std::fs::File::open(&path_str)
                                        {
                                            let mut buf = vec![0u8; 64 * 1024];
                                            let mut offset = 0u64;
                                            loop {
                                                let n = match file.read(&mut buf) {
                                                    Ok(n) => n,
                                                    Err(_) => break,
                                                };
                                                let eof = n == 0
                                                    || offset + (n as u64) >= meta.len();
                                                let _ = tx_drop.send(ControlMessage::P3(
                                                    P3BulkMessage::DragEnterFileChunk {
                                                        transfer_id,
                                                        relative_name: rel.clone(),
                                                        offset,
                                                        eof,
                                                        chunk: buf[..n].to_vec(),
                                                    },
                                                ));
                                                offset += n as u64;
                                                if eof {
                                                    break;
                                                }
                                            }
                                        }
                                    });
                                }
                                None
                            }
                            NativeInputKind::MenuRequest => {
                                Some(ControlMessage::P1(P1WindowMessage::RequestLazyMenuBar {
                                    window_id: ev_wid,
                                }))
                            }
                            NativeInputKind::MenuInvoke => ev.utf8_text.map(|joined| {
                                let path: Vec<String> =
                                    joined.split('\x1F').map(ToOwned::to_owned).collect();
                                ControlMessage::P1(P1WindowMessage::InvokeMenuBarItem {
                                    window_id: ev_wid,
                                    path,
                                })
                            }),
                        };
                        if let Some(m) = msg {
                            let _ = in_tx.send(m);
                        }
                    }
                }

                if deferred_move.is_some()
                    && last_move_sent.elapsed() >= Duration::from_millis(6)
                    && let Some(mv) = deferred_move.take()
                {
                    let _ = in_tx.send(ControlMessage::P0(P0InputMessage::MouseAction {
                        window_id: mv.window_id,
                        kind: MouseActionKind::Move,
                        x_norm: mv.x_norm,
                        y_norm: mv.y_norm,
                        button: mv.button,
                        delta_x: mv.delta_x,
                        delta_y: mv.delta_y,
                    }));
                    last_move_sent = Instant::now();
                }

                if !had_work {
                    std::thread::sleep(Duration::from_millis(2));
                }
            }

            let _ = stop_tx.send(());
            let _ = net_thread.join();
            if let Some(ath) = audio_thread {
                let _ = ath.join();
            }
            for (_wid, slot) in decoders.drain() {
                destroy_window_decoder_slot(slot);
            }
            return Ok(());
        }
    }

    shell
        .attach_local_window_capture(window_id, &title, prefer_zh)
        .map_err(|e| e.to_string())?;

    let mut frame_seq = 1u64;
    let mut alive = true;
    while alive {
        alive = shell.pump_events();
        #[cfg(not(target_os = "macos"))]
        {
            if let Ok(raw) = sillicon_native_codec::create_synthetic_gpu_surface(
                1280,
                720,
                0,
                frame_seq,
                shell.gpu_device_ptr(),
            ) {
                // SAFETY: `raw` is a fresh zero-copy surface lease owned by `lease`.
                if let Ok(lease) = unsafe { ZeroCopySurfaceLease::adopt_from_c(&raw) } {
                    let _ = shell.present_shared_gpu_frame(&lease);
                }
            }
        }
        frame_seq = frame_seq.wrapping_add(1);
        std::thread::sleep(Duration::from_millis(16));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn e2e_self_test_passes_cleanly() {
        run_self_test().expect("Sillicon E2E self-test must pass");
    }

    #[test]
    fn console_runtime_hysteresis_and_duo_debounce() {
        let mut rt = ConsoleRuntime::new();
        assert_eq!(rt.windows.len(), rt.slot_manager.active_standard_window_count());
        // Add windows up to 5 to trigger @1x demotion
        while rt.slot_manager.active_standard_window_count() < 5 {
            rt.add_managed_window("com.apple.Safari", "Safari");
        }
        assert_eq!(
            rt.slot_manager.mode(),
            sillicon_wm::DisplayTopologyMode::DualDisplayStandard1x
        );

        // Trigger iPhone Duo half-fold 110° -> 80ms debounce -> LaptopClamshellSplit
        rt.trigger_viewport_change(ViewportMetrics {
            width_pt: 669.0,
            height_pt: 951.0,
            scale_factor: 3.0,
            horizontal_size_class: LayoutSizeClass::Regular,
            vertical_size_class: LayoutSizeClass::Regular,
            posture: FoldablePosture::HalfFoldedHover {
                hinge_angle_deg: 110.0,
            },
            hinge_reserved_region: Some(RectPt {
                x: 0.0,
                y: 465.0,
                width: 669.0,
                height: 20.0,
            }),
            remote_app_min_width_pt: Some(640.0),
        });
        assert!(rt.viewport_debounce_pending);
        rt.tick_viewport_debounce(90);
        assert!(!rt.viewport_debounce_pending);
        assert!(matches!(
            rt.derived_viewport_layout,
            DerivedViewportLayout::LaptopClamshellSplit { .. }
        ));
    }

    #[test]
    fn lan_ipv4_filter_rejects_surge_tun_and_accepts_rfc1918() {
        assert!(!is_usable_lan_ipv4(Ipv4Addr::new(198, 18, 0, 1)));
        assert!(!is_usable_lan_ipv4(Ipv4Addr::new(198, 19, 12, 34)));
        assert!(!is_usable_lan_ipv4(Ipv4Addr::new(127, 0, 0, 1)));
        assert!(is_usable_lan_ipv4(Ipv4Addr::new(192, 168, 2, 228)));
        assert!(is_usable_lan_ipv4(Ipv4Addr::new(10, 0, 1, 5)));
    }

    #[test]
    fn lan_discovery_deduplicates_by_host_id_and_prefers_lan_ip() {
        let make_beacon = |host_id: &str, name: &str| {
            HostDiscoveryBeacon::new(
                host_id,
                name,
                "arm64",
                HostTrack::AppleSiliconNative,
                5950,
                5951,
                true,
            )
        };
        let mut hosts = Vec::new();
        let b = make_beacon("mac-mini-01", "tau的Mac mini");

        // 1. Surge fake-IP beacon must be ignored completely.
        upsert_discovered_host(
            &mut hosts,
            DiscoveredHost {
                beacon: b.clone(),
                source_ip: IpAddr::V4(Ipv4Addr::new(198, 18, 0, 1)),
                seen_at_ms: 10_000,
            },
            10_000,
        );
        assert!(hosts.is_empty());

        // 2. Loopback beacon arrives first, then real LAN beacon upgrades it without duplicating.
        upsert_discovered_host(
            &mut hosts,
            DiscoveredHost {
                beacon: b.clone(),
                source_ip: IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1)),
                seen_at_ms: 10_100,
            },
            10_100,
        );
        upsert_discovered_host(
            &mut hosts,
            DiscoveredHost {
                beacon: b.clone(),
                source_ip: IpAddr::V4(Ipv4Addr::new(192, 168, 2, 228)),
                seen_at_ms: 10_200,
            },
            10_200,
        );
        assert_eq!(hosts.len(), 1);
        assert_eq!(
            hosts[0].source_ip,
            IpAddr::V4(Ipv4Addr::new(192, 168, 2, 228))
        );

        // 3. Subsequent loopback beacon must refresh TTL without downgrading away from 192.168.2.228.
        upsert_discovered_host(
            &mut hosts,
            DiscoveredHost {
                beacon: b,
                source_ip: IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1)),
                seen_at_ms: 11_000,
            },
            11_000,
        );
        assert_eq!(hosts.len(), 1);
        assert_eq!(
            hosts[0].source_ip,
            IpAddr::V4(Ipv4Addr::new(192, 168, 2, 228))
        );
        assert_eq!(hosts[0].seen_at_ms, 11_000);
    }

    #[test]
    fn normalize_host_and_port_handles_ipv4_ipv6_schemes_and_explicit_ports() {
        assert_eq!(
            normalize_host_and_port("100.64.0.17", 5950),
            ("100.64.0.17".into(), 5950)
        );
        assert_eq!(
            normalize_host_and_port("100.64.0.17:6000", 5950),
            ("100.64.0.17".into(), 6000)
        );
        assert_eq!(
            normalize_host_and_port("mac.tailnet.ts.net:5950", 5950),
            ("mac.tailnet.ts.net".into(), 5950)
        );
        assert_eq!(
            normalize_host_and_port("sillicon://192.168.2.228:5960/", 5950),
            ("192.168.2.228".into(), 5960)
        );
        assert_eq!(
            normalize_host_and_port("fd7a:115c:a1e0::1", 5950),
            ("fd7a:115c:a1e0::1".into(), 5950)
        );
        assert_eq!(
            normalize_host_and_port("[fd7a:115c:a1e0::1]:5960", 5950),
            ("fd7a:115c:a1e0::1".into(), 5960)
        );
        assert_eq!(format_host_port("fd7a:115c:a1e0::1", 5951), "[fd7a:115c:a1e0::1]:5951");
        assert_eq!(format_host_port("100.64.0.17", 5951), "100.64.0.17:5951");
        let mapped: IpAddr = "::ffff:192.168.2.228".parse().unwrap();
        assert_eq!(normalize_ip(mapped), IpAddr::V4(Ipv4Addr::new(192, 168, 2, 228)));
    }
}
