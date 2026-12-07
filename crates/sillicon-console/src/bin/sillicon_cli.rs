//! `sillicon-cli`: Diagnostic & Verification Companion Binary for Sillicon Distributions.

use std::process::ExitCode;

use sillicon_native_codec::probe_local_hardware_caps;
use sillicon_proto::{
    ClientDecodeCaps, ClientPlatform, GpuVendor, HostEncodeCaps, HostTrack, negotiate_media_profile,
};
use sillicon_wm::{SlotManager, SurfaceRole};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let cmd = args.get(1).map(String::as_str).unwrap_or("help");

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
        _ => {
            println!("Usage: sillicon-cli <version|probe-hw|simulate-wm|test-negotiation>");
            ExitCode::SUCCESS
        }
    }
}
