#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

mod config;
mod fonts;
mod i18n;
mod local_signing;
mod session;
mod theme;
mod ui;

use std::process::ExitCode;

use crate::theme::PlatformUi;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();

    if args.iter().any(|a| a == "--self-test") {
        match session::run_self_test() {
            Ok(()) => return ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("SILLICON_E2E_SELF_TEST_FAILED: {err}");
                return ExitCode::FAILURE;
            }
        }
    }

    if args.iter().any(|a| a == "--host-daemon") {
        let mut port = 5950u16;
        let mut pairing_code = sillicon_proto::discovery::generate_pairing_code();
        let mut i = 1usize;
        while i < args.len() {
            match args[i].as_str() {
                "--port" if i + 1 < args.len() => {
                    port = args[i + 1].parse().unwrap_or(5950);
                    i += 2;
                }
                "--pairing-code" if i + 1 < args.len() => {
                    pairing_code = args[i + 1].clone();
                    i += 2;
                }
                _ => i += 1,
            }
        }
        if let Err(err) = session::run_host_daemon_mode(port, pairing_code) {
            eprintln!("Host daemon exited with error: {err}");
            return ExitCode::FAILURE;
        }
        return ExitCode::SUCCESS;
    }

    if args.iter().any(|a| a == "--seamless-shell") {
        let mut window_id = 1001u64;
        let mut title = "Sillicon".to_string();
        let mut bundle = "com.apple.Finder".to_string();
        let mut width_pt = 960.0_f32;
        let mut height_pt = 620.0_f32;
        let mut prefer_zh = i18n::Language::detect_system() == i18n::Language::ZhCn;
        let mut remote_addr: Option<String> = None;
        let mut pairing_code: Option<String> = None;
        let mut audio_enabled = true;
        let mut allow_tcp_fallback = false;
        let mut prefer_tcp_fallback = false;
        let mut i = 1usize;
        while i < args.len() {
            match args[i].as_str() {
                "--window-id" if i + 1 < args.len() => {
                    window_id = args[i + 1].parse().unwrap_or(1001);
                    i += 2;
                }
                "--title" if i + 1 < args.len() => {
                    title = args[i + 1].clone();
                    i += 2;
                }
                "--bundle" if i + 1 < args.len() => {
                    bundle = args[i + 1].clone();
                    i += 2;
                }
                "--width" if i + 1 < args.len() => {
                    width_pt = args[i + 1].parse().unwrap_or(960.0);
                    i += 2;
                }
                "--height" if i + 1 < args.len() => {
                    height_pt = args[i + 1].parse().unwrap_or(620.0);
                    i += 2;
                }
                "--lang" if i + 1 < args.len() => {
                    prefer_zh = args[i + 1] == "zh";
                    i += 2;
                }
                "--remote-addr" if i + 1 < args.len() => {
                    remote_addr = Some(args[i + 1].clone());
                    i += 2;
                }
                "--pairing-code" if i + 1 < args.len() => {
                    pairing_code = Some(args[i + 1].clone());
                    i += 2;
                }
                "--no-audio" => {
                    audio_enabled = false;
                    i += 1;
                }
                "--allow-tcp-fallback" => {
                    allow_tcp_fallback = true;
                    i += 1;
                }
                "--prefer-tcp" => {
                    prefer_tcp_fallback = true;
                    i += 1;
                }
                _ => i += 1,
            }
        }
        if let Err(err) = session::run_seamless_shell_mode(
            window_id,
            title,
            bundle,
            width_pt,
            height_pt,
            prefer_zh,
            remote_addr,
            pairing_code,
            audio_enabled,
            allow_tcp_fallback,
            prefer_tcp_fallback,
        ) {
            eprintln!("Seamless shell exited with error: {err}");
            return ExitCode::FAILURE;
        }
        return ExitCode::SUCCESS;
    }

    // Optional QA / preview CLI flags
    let mut platform_ui = PlatformUi::current();
    let mut demo_mode = false;
    let mut preview_theme = None;
    let mut preview_screen = None;
    let mut i = 1usize;
    while i < args.len() {
        match args[i].as_str() {
            "--preview-platform" if i + 1 < args.len() => {
                if let Some(parsed) = PlatformUi::from_arg(&args[i + 1]) {
                    platform_ui = parsed;
                }
                i += 2;
            }
            "--preview-theme" if i + 1 < args.len() => {
                preview_theme = match args[i + 1].trim().to_ascii_lowercase().as_str() {
                    "dark" => Some(theme::StudioThemeMode::ObsidianDark),
                    "light" => Some(theme::StudioThemeMode::DaylightStudio),
                    "system" | "auto" => Some(theme::StudioThemeMode::FollowSystem),
                    _ => None,
                };
                i += 2;
            }
            "--preview-screen" if i + 1 < args.len() => {
                preview_screen = ui::PreviewScreen::from_arg(&args[i + 1]);
                i += 2;
            }
            "--demo" => {
                demo_mode = true;
                i += 1;
            }
            _ => i += 1,
        }
    }

    let lang = i18n::Language::detect_system();
    let t = i18n::strings_for(lang, platform_ui);

    let is_mac_settings_preview =
        platform_ui == PlatformUi::MacOs && preview_screen == Some(ui::PreviewScreen::Settings);
    let initial_size = if is_mac_settings_preview {
        [520.0, 640.0]
    } else {
        [1020.0, 680.0]
    };

    let mut viewport = egui::ViewportBuilder::default()
        .with_title(if is_mac_settings_preview {
            t.win_settings_title
        } else {
            t.win_hub_title
        })
        .with_inner_size(initial_size)
        .with_min_inner_size(if is_mac_settings_preview {
            [460.0, 500.0]
        } else {
            [600.0, 520.0]
        });

    if cfg!(target_os = "macos") && platform_ui == PlatformUi::MacOs && !is_mac_settings_preview {
        viewport = viewport.with_title_shown(false);
    }

    let launch_opts = ui::ConsoleLaunchOptions {
        platform_ui,
        demo_mode,
        preview_theme,
        preview_screen,
    };

    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport,
        ..Default::default()
    };

    if let Err(err) = eframe::run_native(
        t.win_hub_title,
        options,
        Box::new(move |cc| Ok(Box::new(ui::SilliconConsoleApp::new(cc, launch_opts)))),
    ) {
        eprintln!("Failed to launch Sillicon Console UI: {err}");
        return ExitCode::FAILURE;
    }

    ExitCode::SUCCESS
}
