//! `sillicon-cli`: Diagnostic & Verification Companion Binary for Sillicon Distributions.

#[path = "../local_signing.rs"]
mod local_signing;

use std::process::ExitCode;

use serde::Serialize;
use sillicon_native_codec::probe_local_hardware_caps;
use sillicon_proto::{
    ClientDecodeCaps, ClientPlatform, GpuVendor, HostEncodeCaps, HostTrack, negotiate_media_profile,
};
use sillicon_wm::{SlotManager, SurfaceRole};

use local_signing::{
    CERT_COMMON_NAME, LiveCommandExecutor, LocalSigningState, LocalSigningStatusSnapshot,
    default_login_keychain_path, inspect_status, remove_local_certificate, resign_app,
    resolve_current_app_bundle_path, setup_local_certificate,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OutputFormat {
    Table,
    Json,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct LocalSignStatusPayload<'a> {
    state: &'a str,
    #[serde(rename = "identitySHA1")]
    identity_sha1: Option<&'a str>,
    app_path: &'a str,
    app_signature_summary: &'a str,
    is_app_signed_with_local_cert: bool,
    is_app_writable: bool,
}

fn state_slug(state: &LocalSigningState) -> &'static str {
    match state {
        LocalSigningState::NotConfigured => "notConfigured",
        LocalSigningState::CertificateReadyNeedsResign { .. } => "needsResign",
        LocalSigningState::Active { .. } => "active",
    }
}

fn print_local_sign_snapshot(
    snap: &LocalSigningStatusSnapshot,
    format: OutputFormat,
    quiet: bool,
) -> ExitCode {
    let slug = state_slug(&snap.state);
    if format == OutputFormat::Json {
        let payload = LocalSignStatusPayload {
            state: slug,
            identity_sha1: snap.identity_sha1.as_deref(),
            app_path: &snap.app_path,
            app_signature_summary: &snap.app_signature_summary,
            is_app_signed_with_local_cert: snap.is_app_signed_with_local_cert,
            is_app_writable: snap.is_app_writable,
        };
        match serde_json::to_string_pretty(&payload) {
            Ok(json) => {
                println!("{json}");
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("error: failed to serialize status JSON: {err}");
                ExitCode::FAILURE
            }
        }
    } else {
        if !quiet {
            println!("State:      {slug}");
            println!(
                "Identity:   {}",
                snap.identity_sha1.as_deref().unwrap_or("none")
            );
            println!("App:        {} ({})", snap.app_path, snap.app_signature_summary);
        }
        ExitCode::SUCCESS
    }
}

fn handle_local_sign(args: &[String], format: OutputFormat) -> ExitCode {
    let Some(sub) = args.first().map(String::as_str) else {
        eprintln!(
            "Usage: sillicon-cli [--format table|json] local-sign <status|setup|apply|remove> [--app <path>] [--no-resign] [--quiet]"
        );
        return ExitCode::from(2);
    };

    let mut app_path = resolve_current_app_bundle_path();
    let mut no_resign = false;
    let mut quiet = false;
    let mut i = 1usize;
    while i < args.len() {
        match args[i].as_str() {
            "--app" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("error: missing value for --app");
                    return ExitCode::from(2);
                }
                app_path = args[i].clone();
            }
            "--no-resign" => no_resign = true,
            "--quiet" => quiet = true,
            other => {
                eprintln!("error: unknown flag '{other}'");
                return ExitCode::from(2);
            }
        }
        i += 1;
    }

    let exec = LiveCommandExecutor;
    let keychain = default_login_keychain_path();

    match sub {
        "status" => {
            let snap = inspect_status(&app_path, Some(&keychain), true, &exec);
            print_local_sign_snapshot(&snap, format, quiet)
        }
        "setup" => {
            let identity = match setup_local_certificate(&keychain, true, &exec) {
                Ok(id) => id,
                Err(err) => {
                    eprintln!("error: {err}");
                    return ExitCode::FAILURE;
                }
            };
            if !no_resign
                && std::path::Path::new(&app_path).exists()
                && let Err(err) = resign_app(&app_path, Some(&identity.sha1), Some(&keychain), &exec)
            {
                eprintln!("error: {err}");
                return ExitCode::FAILURE;
            }
            if format == OutputFormat::Json {
                let snap = inspect_status(&app_path, Some(&keychain), true, &exec);
                print_local_sign_snapshot(&snap, format, quiet)
            } else {
                if !quiet {
                    println!("Configured '{}' ({})", identity.common_name, identity.sha1);
                }
                ExitCode::SUCCESS
            }
        }
        "apply" => {
            if let Err(err) = resign_app(&app_path, None, Some(&keychain), &exec) {
                eprintln!("error: {err}");
                return ExitCode::FAILURE;
            }
            if format == OutputFormat::Json {
                let snap = inspect_status(&app_path, Some(&keychain), true, &exec);
                print_local_sign_snapshot(&snap, format, quiet)
            } else {
                if !quiet {
                    println!("Re-signed {app_path}");
                }
                ExitCode::SUCCESS
            }
        }
        "remove" => {
            if let Err(err) = remove_local_certificate(&keychain, &exec) {
                eprintln!("error: {err}");
                return ExitCode::FAILURE;
            }
            if !quiet {
                println!("Removed '{CERT_COMMON_NAME}' certificate");
            }
            ExitCode::SUCCESS
        }
        other => {
            eprintln!(
                "error: unknown local-sign subcommand '{other}' (expected status|setup|apply|remove)"
            );
            ExitCode::from(2)
        }
    }
}

fn main() -> ExitCode {
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    let mut format = OutputFormat::Table;
    let mut args = Vec::with_capacity(raw_args.len());
    let mut i = 0usize;
    while i < raw_args.len() {
        let arg = &raw_args[i];
        if arg == "--format" {
            i += 1;
            let Some(val) = raw_args.get(i) else {
                eprintln!("error: missing value for --format (expected table or json)");
                return ExitCode::from(2);
            };
            format = match val.to_ascii_lowercase().as_str() {
                "table" => OutputFormat::Table,
                "json" => OutputFormat::Json,
                _ => {
                    eprintln!("error: invalid --format '{val}' (expected table or json)");
                    return ExitCode::from(2);
                }
            };
        } else if let Some(val) = arg.strip_prefix("--format=") {
            format = match val.to_ascii_lowercase().as_str() {
                "table" => OutputFormat::Table,
                "json" => OutputFormat::Json,
                _ => {
                    eprintln!("error: invalid --format '{val}' (expected table or json)");
                    return ExitCode::from(2);
                }
            };
        } else {
            args.push(arg.clone());
        }
        i += 1;
    }

    let cmd = args.first().map(String::as_str).unwrap_or("help");
    match cmd {
        "version" => {
            println!("sillicon-cli {} ({})", env!("CARGO_PKG_VERSION"), std::env::consts::OS);
            ExitCode::SUCCESS
        }
        "probe-hw" => match probe_local_hardware_caps() {
            Ok(caps) => {
                println!(
                    "abi={:#x} vendor={:?} pci={:04x}:{:04x} avc420={} hevc420={} hevc444_8b={} hevc444_10b={}",
                    caps.abi_version,
                    caps.vendor,
                    caps.pci_vendor_id,
                    caps.pci_device_id,
                    caps.supports_avc_420_hw,
                    caps.supports_hevc_420_hw,
                    caps.supports_hevc_444_8bit_hw,
                    caps.supports_hevc_444_10bit_hw
                );
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("probe-hw error: {err:?}");
                ExitCode::FAILURE
            }
        },
        "simulate-wm" => {
            let mut wm = SlotManager::new_standard();
            for id in 1..=5 {
                let notes = wm.upsert_surface(id, SurfaceRole::StandardWindow, None).unwrap();
                println!("add wid={id} -> mode={:?} notes={notes:?}", wm.mode());
            }
            for id in [5, 4] {
                let note = wm.remove_surface(id);
                println!("remove wid={id} -> mode={:?} note={note:?}", wm.mode());
            }
            ExitCode::SUCCESS
        }
        "test-negotiation" => {
            let host = HostEncodeCaps {
                track: HostTrack::AppleSiliconNative,
                supports_hevc_444: true,
                supports_hevc_420: true,
                supports_avc_420: true,
                max_virtual_displays: 2,
            };
            let amd_win = ClientDecodeCaps {
                platform: ClientPlatform::Windows,
                gpu_vendor: GpuVendor::Amd,
                supports_avc_420_hw: true,
                supports_hevc_420_hw: true,
                supports_hevc_444_8bit_hw: false,
                supports_hevc_444_10bit_hw: false,
                max_displays: 2,
            };
            let profile = negotiate_media_profile(&host, &amd_win).unwrap();
            println!("AppleSilicon -> Windows AMD negotiated: {profile:?}");
            ExitCode::SUCCESS
        }
        "local-sign" => handle_local_sign(&args[1..], format),
        _ => {
            println!(
                "Usage: sillicon-cli [--format table|json] <version|probe-hw|simulate-wm|test-negotiation|local-sign>\n\
                 \n\
                 Subcommands:\n\
                   local-sign status|setup|apply|remove [--app <path>] [--no-resign] [--quiet]"
            );
            ExitCode::SUCCESS
        }
    }
}
