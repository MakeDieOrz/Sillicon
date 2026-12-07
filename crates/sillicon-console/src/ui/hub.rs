use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use eframe::egui::{self, Align, CornerRadius, Layout, Margin, RichText, Stroke, Ui, vec2};
use sillicon_proto::AuthMechanism;
use sillicon_wm::SlotAssignment;

use crate::i18n::{I18n, Language};
use crate::session::{
    ConsoleSharedSnapshot, HostProfile, ManagedRemoteWindow, gpu_vendor_display,
    launch_menu_bar_host, open_macos_privacy_settings,
};
use crate::theme::{
    NavIcon, StudioPalette, StudioThemeMode, app_monogram_badge, danger_button,
    disclosure_toggle, friendly_app_name, ghost_button, paint_icon, pairing_code_tiles,
    pill_badge, primary_button, section_header_row, secondary_button, sidebar_nav_item,
    status_dot_badge, subtle_divider, success_button, truncated_label,
};
use crate::ui::{
    MainTab, SilliconConsoleApp, format_codec_label, format_track_label, host_policy,
};

pub fn render_hub_window(
    app: &mut SilliconConsoleApp,
    ctx: &egui::Context,
    pal: &StudioPalette,
    snap: &ConsoleSharedSnapshot,
    t: &I18n,
) {
    render_left_sidebar(app, ctx, pal, snap, t);

    let canvas_frame = egui::Frame::new()
        .fill(pal.bg_canvas)
        .inner_margin(Margin::symmetric(26, 22));

    egui::CentralPanel::default()
        .frame(canvas_frame)
        .show(ctx, |ui| match app.active_tab {
            MainTab::ConnectMac => render_connect_tab(app, ui, pal, snap, t),
            MainTab::ShareThisMac => render_share_tab(app, ui, pal, snap, t),
            MainTab::Settings => render_settings_tab(app, ui, pal, snap, t),
        });
}

fn render_left_sidebar(
    app: &mut SilliconConsoleApp,
    ctx: &egui::Context,
    pal: &StudioPalette,
    snap: &ConsoleSharedSnapshot,
    t: &I18n,
) {
    let sidebar_frame = egui::Frame::new()
        .fill(pal.bg_sidebar)
        .stroke(Stroke::new(1.0_f32, pal.border_subtle))
        .inner_margin(Margin::symmetric(14, 18));

    egui::SidePanel::left("sillicon_nav_rail")
        .resizable(false)
        .exact_width(228.0)
        .frame(sidebar_frame)
        .show(ctx, |ui| {
            // Brand header
            ui.horizontal(|ui| {
                let (logo_rect, _) = ui.allocate_exact_size(vec2(26.0, 26.0), egui::Sense::hover());
                paint_icon(ui.painter(), logo_rect, NavIcon::BrandLogo, pal.accent_cyan);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(RichText::new("Sillicon").size(17.5).strong().color(pal.text_primary));
                    ui.label(RichText::new(t.tagline).small().color(pal.text_muted));
                });
            });

            ui.add_space(16.0);

            // Primary navigation
            let win_count_badge;
            let connect_badge = if snap.connected {
                win_count_badge = app.runtime.windows.len().to_string();
                Some((win_count_badge.as_str(), pal.accent_emerald))
            } else if !snap.discovered_hosts.is_empty() {
                win_count_badge = snap.discovered_hosts.len().to_string();
                Some((win_count_badge.as_str(), pal.accent_cyan))
            } else {
                None
            };

            if sidebar_nav_item(
                ui,
                pal,
                NavIcon::Connect,
                t.tab_connect,
                connect_badge,
                app.active_tab == MainTab::ConnectMac,
            )
            .clicked()
            {
                app.active_tab = MainTab::ConnectMac;
            }

            let share_badge = if snap.host_server_running {
                Some((
                    if app.lang == Language::ZhCn { "共享中" } else { "Live" },
                    pal.accent_emerald,
                ))
            } else {
                None
            };

            if sidebar_nav_item(
                ui,
                pal,
                NavIcon::Share,
                t.tab_share,
                share_badge,
                app.active_tab == MainTab::ShareThisMac,
            )
            .clicked()
            {
                app.active_tab = MainTab::ShareThisMac;
                app.runtime.refresh_live_agent_probe();
            }

            if sidebar_nav_item(
                ui,
                pal,
                NavIcon::Settings,
                t.tab_settings,
                None,
                app.active_tab == MainTab::Settings,
            )
            .clicked()
            {
                app.active_tab = MainTab::Settings;
            }

            ui.add_space(12.0);
            subtle_divider(ui, pal);

            // Quiet diagnostic viewports
            ui.label(
                RichText::new(t.nav_diagnostics)
                    .small()
                    .strong()
                    .color(pal.text_muted),
            );
            ui.add_space(4.0);

            if sidebar_nav_item(
                ui,
                pal,
                NavIcon::Topology,
                t.btn_win_topology,
                None,
                app.open_slot_inspector,
            )
            .clicked()
            {
                app.open_slot_inspector = !app.open_slot_inspector;
            }

            if sidebar_nav_item(
                ui,
                pal,
                NavIcon::Telemetry,
                t.btn_win_telemetry,
                None,
                app.open_telemetry_monitor,
            )
            .clicked()
            {
                app.open_telemetry_monitor = !app.open_telemetry_monitor;
            }

            // Bottom pinned live status + theme/language controls
            ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                ui.add_space(2.0);
                // Bottom theme & language controls
                ui.horizontal(|ui| {
                    let is_dark = app.theme_mode == StudioThemeMode::ObsidianDark;
                    if ui
                        .selectable_label(!is_dark, t.theme_light_label)
                        .clicked()
                    {
                        app.theme_mode = StudioThemeMode::DaylightStudio;
                    }
                    if ui
                        .selectable_label(is_dark, t.theme_dark_label)
                        .clicked()
                    {
                        app.theme_mode = StudioThemeMode::ObsidianDark;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button(app.lang.toggle_label()).clicked() {
                            let next = app.lang.toggle();
                            app.set_language(next);
                        }
                    });
                });

                subtle_divider(ui, pal);

                // Zero-copy compact badge
                ui.label(
                    RichText::new(t.status_readback_zero)
                        .small()
                        .color(pal.text_muted),
                );

                if snap.connected {
                    ui.add_space(4.0);
                    pal.inset_frame().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.with_layout(Layout::top_down(Align::Min), |ui| {
                            status_dot_badge(ui, t.badge_online, pal.accent_emerald);
                            if let Some(addr) = &snap.connected_remote_addr {
                                truncated_label(
                                    ui,
                                    RichText::new(addr).small().monospace().color(pal.text_secondary),
                                    addr,
                                );
                            }
                            if ghost_button(ui, pal, t.btn_disconnect).clicked() {
                                app.runtime.disconnect_session();
                            }
                        });
                    });
                } else if snap.host_server_running {
                    ui.add_space(4.0);
                    pal.inset_frame().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.with_layout(Layout::top_down(Align::Min), |ui| {
                            status_dot_badge(ui, t.badge_hosting_live, pal.accent_emerald);
                            ui.label(
                                RichText::new(format!("{}:{}", app.lan_ipv4, app.host_port_input))
                                    .small()
                                    .monospace()
                                    .color(pal.text_secondary),
                            );
                            if ghost_button(ui, pal, t.btn_stop_host).clicked() {
                                app.runtime.stop_host_server();
                            }
                        });
                    });
                }
            });
        });
}

fn render_connect_tab(
    app: &mut SilliconConsoleApp,
    ui: &mut Ui,
    pal: &StudioPalette,
    snap: &ConsoleSharedSnapshot,
    t: &I18n,
) {
    if snap.connected {
        render_connected_workspace(app, ui, pal, snap, t);
        return;
    }

    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.add_space(2.0);
        // Page header + local GPU status pill (plain horizontal, never horizontal_wrapped + right_to_left)
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.label(RichText::new(t.connect_page_title).size(22.0).strong());
                ui.label(RichText::new(t.connect_page_subtitle).color(pal.text_secondary));
            });
            ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                let caps = &snap.local_hw_caps;
                let (hw_text, hw_col) =
                    if caps.supports_hevc_444_10bit_hw || caps.supports_hevc_444_8bit_hw {
                        (t.hw_supports_444, pal.accent_emerald)
                    } else {
                        (t.hw_fallback_420, pal.accent_amber)
                    };
                status_dot_badge(ui, hw_text, hw_col);
            });
        });

        // Inline status/error alert banner when pairing failed or host rejected
        if should_show_status_alert(&snap.status_line) {
            ui.add_space(12.0);
            let is_error = is_error_status(&snap.status_line);
            let alert_col = if is_error {
                pal.accent_rose
            } else {
                pal.accent_amber
            };
            egui::Frame::new()
                .fill(alert_col.linear_multiply(0.12))
                .stroke(Stroke::new(1.0_f32, alert_col.linear_multiply(0.45)))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), egui::Sense::hover());
                        paint_icon(ui.painter(), r, NavIcon::Alert, alert_col);
                        ui.label(RichText::new(&snap.status_line).color(alert_col).strong());
                    });
                });
        }

        ui.add_space(16.0);

        // Card 1: Auto-discovered LAN Macs (deduplicated per host_id)
        pal.card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            section_header_row(ui, t.nearby_macs_heading, |ui| {
                if !snap.discovered_hosts.is_empty() {
                    let count_str = if app.lang == Language::ZhCn {
                        format!("发现 {} 台设备", snap.discovered_hosts.len())
                    } else {
                        format!("{} found", snap.discovered_hosts.len())
                    };
                    status_dot_badge(ui, &count_str, pal.accent_emerald);
                } else {
                    let scanning_short = if app.lang == Language::ZhCn {
                        "UDP 5953 监听中"
                    } else {
                        "Scanning UDP 5953"
                    };
                    status_dot_badge(ui, scanning_short, pal.accent_cyan);
                }
            });
            ui.add_space(8.0);

            if snap.discovered_hosts.is_empty() {
                pal.inset_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.vertical_centered(|ui| {
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(t.nearby_scanning)
                                .strong()
                                .color(pal.text_primary),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(t.nearby_scanning_hint)
                                .small()
                                .color(pal.text_muted),
                        );
                        if cfg!(target_os = "macos") {
                            ui.add_space(8.0);
                            if secondary_button(ui, pal, t.cta_switch_to_share).clicked() {
                                app.active_tab = MainTab::ShareThisMac;
                                app.runtime.refresh_live_agent_probe();
                            }
                        }
                        ui.add_space(6.0);
                    });
                });
            } else {
                for d in &snap.discovered_hosts {
                    let host_id = d.beacon.host_id.clone();
                    let is_expanded = app.selected_discovered_host_id.as_ref() == Some(&host_id);
                    let ip_port = format!("{}:{}", d.source_ip, d.beacon.tcp_port);

                    let row_frame = egui::Frame::new()
                        .fill(if is_expanded {
                            pal.accent_cyan.linear_multiply(0.08)
                        } else {
                            pal.bg_panel
                        })
                        .stroke(Stroke::new(
                            1.0_f32,
                            if is_expanded {
                                pal.accent_cyan.linear_multiply(0.55)
                            } else {
                                pal.border_subtle
                            },
                        ))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(14, 12));

                    row_frame.show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let (icon_rect, _) =
                                ui.allocate_exact_size(vec2(26.0, 26.0), egui::Sense::hover());
                            paint_icon(
                                ui.painter(),
                                icon_rect,
                                NavIcon::Laptop,
                                if is_expanded {
                                    pal.accent_cyan
                                } else {
                                    pal.text_secondary
                                },
                            );

                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.label(
                                    RichText::new(&d.beacon.host_name)
                                        .size(15.0)
                                        .strong()
                                        .color(pal.text_primary),
                                );
                                ui.label(
                                    RichText::new(format!(
                                        "{ip_port} · {}",
                                        format_track_label(d.beacon.host_track, app.lang)
                                    ))
                                    .small()
                                    .monospace()
                                    .color(pal.text_muted),
                                );
                            });

                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let pair_btn_label = if is_expanded {
                                    if app.lang == Language::ZhCn { "收起" } else { "Cancel" }
                                } else {
                                    t.btn_select_discovered
                                };
                                let btn_resp = if is_expanded {
                                    ghost_button(ui, pal, pair_btn_label)
                                } else {
                                    secondary_button(ui, pal, pair_btn_label)
                                };
                                if btn_resp.clicked() {
                                    if is_expanded {
                                        app.selected_discovered_host_id = None;
                                    } else {
                                        app.selected_discovered_host_id = Some(host_id.clone());
                                        app.focus_quick_pair = true;
                                        let _ = app.upsert_discovered_profile(d);
                                    }
                                }
                            });
                        });

                        if is_expanded {
                            subtle_divider(ui, pal);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(t.label_password).color(pal.text_secondary));
                                let edit = egui::TextEdit::singleline(&mut app.quick_pair_code)
                                    .hint_text(t.quick_pair_hint)
                                    .desired_width(145.0);
                                let edit_resp = ui.add(edit);
                                if app.focus_quick_pair {
                                    edit_resp.request_focus();
                                    app.focus_quick_pair = false;
                                }
                                let enter = edit_resp.lost_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                let connect_clicked =
                                    primary_button(ui, pal, t.btn_connect_now).clicked();
                                if enter || connect_clicked {
                                    let prof = app.upsert_discovered_profile(d);
                                    app.password_input = app.quick_pair_code.clone();
                                    app.runtime.connect_session(
                                        &prof,
                                        app.auth_mech,
                                        &app.quick_pair_code,
                                    );
                                }
                            });
                        }
                    });
                    ui.add_space(8.0);
                }
            }
        });

        ui.add_space(14.0);

        // Card 2: Manual Connect & Saved Macs (clean simple row + collapsible advanced)
        pal.card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            section_header_row(ui, t.manual_connect_heading, |ui| {
                if ghost_button(ui, pal, t.btn_add_mac).clicked() {
                    let custom_count = app
                        .profiles
                        .iter()
                        .filter(|p| !p.is_local_loopback)
                        .count()
                        + 1;
                    let label = if app.lang == Language::ZhCn {
                        format!("自定义 Mac #{custom_count}")
                    } else {
                        format!("Custom Mac #{custom_count}")
                    };
                    app.profiles.push(HostProfile {
                        id: format!("custom-{custom_count}"),
                        label,
                        address: "192.168.1.100".into(),
                        port: 5950,
                        username: "sillicon".into(),
                        track_hint: sillicon_proto::HostTrack::AppleSiliconNative,
                        is_local_loopback: false,
                    });
                    app.selected_profile_idx = app.profiles.len() - 1;
                }
            });

            // Saved non-loopback device chips
            let selectable_indices: Vec<usize> = app
                .profiles
                .iter()
                .enumerate()
                .filter(|(_, p)| !p.is_local_loopback)
                .map(|(idx, _)| idx)
                .collect();

            if !selectable_indices.is_empty() {
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    for idx in selectable_indices {
                        let selected = idx == app.selected_profile_idx;
                        let lbl = app.profiles[idx].label.clone();
                        if ui.selectable_label(selected, &lbl).clicked() {
                            app.selected_profile_idx = idx;
                            let hint = app.profiles[idx].track_hint;
                            app.runtime.apply_host_track_policy(hint);
                        }
                    }
                });
            }

            if app.profiles[app.selected_profile_idx].is_local_loopback
                && let Some(first_real) = app.profiles.iter().position(|p| !p.is_local_loopback)
            {
                app.selected_profile_idx = first_real;
            }

            ui.add_space(10.0);
            let active_idx = app.selected_profile_idx;
            let can_delete =
                app.profiles.iter().filter(|p| !p.is_local_loopback).count() > 1
                    && !app.profiles[active_idx].is_local_loopback;

            let mut trigger_manual_connect = false;
            ui.horizontal_wrapped(|ui| {
                let active = &mut app.profiles[active_idx];
                ui.label(RichText::new(t.label_address).color(pal.text_secondary));
                let addr_resp = ui.add(
                    egui::TextEdit::singleline(&mut active.address)
                        .hint_text("192.168.x.x")
                        .desired_width(150.0),
                );
                ui.label(RichText::new(t.label_password).color(pal.text_secondary));
                let pass_resp = ui.add(
                    egui::TextEdit::singleline(&mut app.password_input)
                        .hint_text("007-667")
                        .desired_width(120.0),
                );

                if (addr_resp.lost_focus() || pass_resp.lost_focus())
                    && ui.input(|i| i.key_pressed(egui::Key::Enter))
                {
                    trigger_manual_connect = true;
                }

                if primary_button(ui, pal, t.btn_connect_now).clicked() {
                    trigger_manual_connect = true;
                }

                if can_delete && ghost_button(ui, pal, t.btn_delete).clicked() {
                    app.profiles.remove(active_idx);
                    app.selected_profile_idx = app.selected_profile_idx.saturating_sub(1);
                }
            });

            if trigger_manual_connect {
                let prof_clone = app.profiles[app.selected_profile_idx].clone();
                app.runtime
                    .connect_session(&prof_clone, app.auth_mech, &app.password_input);
            }

            ui.add_space(6.0);
            disclosure_toggle(ui, pal, t.btn_advanced_options, &mut app.show_advanced_connect);

            if app.show_advanced_connect {
                ui.add_space(4.0);
                pal.inset_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let active = &mut app.profiles[app.selected_profile_idx];
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(t.label_device_name).small().color(pal.text_secondary));
                        ui.add(egui::TextEdit::singleline(&mut active.label).desired_width(160.0));
                        ui.label(RichText::new(t.label_port).small().color(pal.text_secondary));
                        ui.add(egui::DragValue::new(&mut active.port).range(1..=65535));
                        ui.label(RichText::new(t.label_user).small().color(pal.text_secondary));
                        ui.add(egui::TextEdit::singleline(&mut active.username).desired_width(100.0));
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(t.label_auth_method).small().color(pal.text_secondary));
                        ui.radio_value(
                            &mut app.auth_mech,
                            AuthMechanism::ArdSrpMutual33,
                            t.auth_33_label,
                        );
                        ui.radio_value(
                            &mut app.auth_mech,
                            AuthMechanism::ArdDhKeyExchange36,
                            t.auth_36_label,
                        );
                    });
                });
            }
        });

        ui.add_space(12.0);
        // Quiet single-Mac pipeline demo footer
        ui.horizontal(|ui| {
            if let Some(demo_prof) = app.profiles.iter().find(|p| p.is_local_loopback).cloned()
                && ghost_button(ui, pal, t.cta_local_demo).clicked()
            {
                app.runtime
                    .connect_session(&demo_prof, app.auth_mech, &app.password_input);
            }
        });
    });
}

fn render_connected_workspace(
    app: &mut SilliconConsoleApp,
    ui: &mut Ui,
    pal: &StudioPalette,
    snap: &ConsoleSharedSnapshot,
    t: &I18n,
) {
    // Connected Host Summary Header Card
    pal.card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let (icon_rect, _) = ui.allocate_exact_size(vec2(28.0, 28.0), egui::Sense::hover());
            paint_icon(ui.painter(), icon_rect, NavIcon::Laptop, pal.accent_emerald);

            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.horizontal(|ui| {
                    let host_title = snap
                        .connected_remote_addr
                        .as_deref()
                        .unwrap_or("Mac Host");
                    ui.label(RichText::new(host_title).size(17.5).strong());
                    status_dot_badge(ui, t.badge_online, pal.accent_emerald);
                });
                ui.horizontal_wrapped(|ui| {
                    pill_badge(
                        ui,
                        format_track_label(snap.active_track, app.lang),
                        pal.accent_emerald,
                    );
                    pill_badge(ui, format_codec_label(snap, app.lang), pal.accent_violet);
                    pill_badge(ui, t.hw_zero_copy_vram, pal.accent_cyan);
                });
            });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if danger_button(ui, pal, t.btn_disconnect).clicked() {
                    app.runtime.disconnect_session();
                }
                if secondary_button(ui, pal, t.btn_refresh_windows).clicked() {
                    app.runtime.refresh_connected_windows();
                }
                let audio_label = if app.runtime.audio_enabled {
                    t.btn_audio_on
                } else {
                    t.btn_audio_off
                };
                if secondary_button(ui, pal, audio_label).clicked() {
                    app.runtime.audio_enabled = !app.runtime.audio_enabled;
                }
                if secondary_button(ui, pal, t.btn_launch_app_drawer).clicked() {
                    app.show_launch_app_drawer = !app.show_launch_app_drawer;
                }
            });
        });
    });

    if app.show_launch_app_drawer {
        ui.add_space(10.0);
        pal.card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut target_to_launch: Option<String> = None;
            ui.horizontal_wrapped(|ui| {
                for (label, target) in [
                    ("Finder", "com.apple.finder"),
                    ("Terminal", "com.apple.Terminal"),
                    ("Safari", "com.apple.Safari"),
                    ("TextEdit", "com.apple.TextEdit"),
                    ("WeChat", "com.tencent.xinWeChat"),
                    ("Xcode", "com.apple.dt.Xcode"),
                ] {
                    if secondary_button(ui, pal, label).clicked() {
                        target_to_launch = Some(target.to_owned());
                    }
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let edit_resp = ui.add(
                    egui::TextEdit::singleline(&mut app.launch_app_input)
                        .hint_text(t.launch_app_hint)
                        .desired_width(280.0),
                );
                let enter =
                    edit_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (enter || primary_button(ui, pal, t.btn_launch_app_go).clicked())
                    && !app.launch_app_input.trim().is_empty()
                {
                    target_to_launch = Some(app.launch_app_input.trim().to_owned());
                }
            });
            if let Some(target) = target_to_launch {
                app.runtime.launch_remote_app(&target);
                app.show_launch_app_drawer = false;
            }
        });
    }

    ui.add_space(12.0);

    // Search & filter bar
    let q_lower = app.window_search_query.trim().to_ascii_lowercase();
    let matched_indices: Vec<usize> = app
        .runtime
        .windows
        .iter()
        .enumerate()
        .filter(|(_, w)| {
            if q_lower.is_empty() {
                true
            } else {
                w.title.to_ascii_lowercase().contains(&q_lower)
                    || w.bundle_id.to_ascii_lowercase().contains(&q_lower)
                    || friendly_app_name(&w.bundle_id, &w.title)
                        .to_ascii_lowercase()
                        .contains(&q_lower)
            }
        })
        .map(|(idx, _)| idx)
        .collect();

    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!(
                "{} ({})",
                t.connected_apps_heading,
                matched_indices.len()
            ))
            .size(16.0)
            .strong(),
        );

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if !app.window_search_query.is_empty() && ghost_button(ui, pal, "×").clicked() {
                app.window_search_query.clear();
            }
            ui.add(
                egui::TextEdit::singleline(&mut app.window_search_query)
                    .hint_text(t.search_windows_hint)
                    .desired_width(240.0),
            );
            let (s_rect, _) = ui.allocate_exact_size(vec2(16.0, 16.0), egui::Sense::hover());
            paint_icon(ui.painter(), s_rect, NavIcon::Search, pal.text_muted);
        });
    });

    ui.add_space(10.0);

    if snap.pending_remote_menu_window_id.is_some() || snap.remote_menu_bar.is_some() {
        pal.inset_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut invoke_req: Option<(u64, Vec<String>)> = None;
            let mut close_menu = false;
            if let Some((mwid, ref mbundle, ref items)) = snap.remote_menu_bar {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "{} · {}",
                            t.btn_mac_menu,
                            friendly_app_name(mbundle, mbundle)
                        ))
                        .strong()
                        .color(pal.text_primary),
                    );
                    if snap.pending_remote_menu_window_id.is_some() {
                        ui.label(RichText::new(t.menu_loading).small().color(pal.accent_cyan));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ghost_button(ui, pal, "×").clicked() {
                            close_menu = true;
                        }
                    });
                });
                ui.add_space(4.0);
                if items.is_empty() {
                    ui.label(RichText::new(t.menu_empty).small().color(pal.text_muted));
                } else {
                    ui.horizontal_wrapped(|ui| {
                        for top in items {
                            ui.menu_button(&top.title, |ui| {
                                if top.children.is_empty() {
                                    let lbl = match &top.shortcut {
                                        Some(sc) => format!("{}  ({sc})", top.title),
                                        None => top.title.clone(),
                                    };
                                    if ui.add_enabled(top.enabled, egui::Button::new(lbl)).clicked() {
                                        invoke_req = Some((mwid, vec![top.title.clone()]));
                                        ui.close_menu();
                                    }
                                } else {
                                    for child in &top.children {
                                        render_remote_menu_subtree(
                                            ui,
                                            mwid,
                                            &[top.title.clone()],
                                            child,
                                            &mut invoke_req,
                                            0,
                                        );
                                    }
                                }
                            });
                        }
                    });
                }
            } else {
                ui.label(RichText::new(t.menu_loading).small().color(pal.accent_cyan));
            }
            if let Some((mwid, path)) = invoke_req {
                app.runtime.invoke_remote_menu_item(mwid, path);
            }
            if close_menu && let Ok(mut s) = app.runtime.shared.try_lock() {
                s.remote_menu_bar = None;
                s.pending_remote_menu_window_id = None;
            }
        });
        ui.add_space(10.0);
    }

    if matched_indices.is_empty() {
        pal.inset_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical_centered(|ui| {
                ui.add_space(18.0);
                ui.label(RichText::new(t.no_matching_windows).color(pal.text_muted));
                ui.add_space(18.0);
            });
        });
        return;
    }

    // Uniform 2-column responsive window card grid
    let assignments = app.runtime.slot_manager.assignments().clone();
    let mut spawn_seamless_target: Option<u64> = None;
    let mut menu_request_target: Option<u64> = None;
    let mut toggle_hide_target: Option<usize> = None;
    let mut close_target: Option<u64> = None;

    let two_cols = ui.available_width() >= 620.0;
    egui::ScrollArea::vertical().show(ui, |ui| {
        if two_cols {
            for pair in matched_indices.chunks(2) {
                ui.columns(2, |cols| {
                    for (col_idx, &win_idx) in pair.iter().enumerate() {
                        render_window_card(
                            &mut cols[col_idx],
                            pal,
                            &app.runtime.windows[win_idx],
                            win_idx,
                            &assignments,
                            &snap.remote_app_icons,
                            &mut app.app_icon_textures,
                            t,
                            &mut spawn_seamless_target,
                            &mut menu_request_target,
                            &mut toggle_hide_target,
                            &mut close_target,
                        );
                    }
                });
                ui.add_space(10.0);
            }
        } else {
            for &win_idx in &matched_indices {
                render_window_card(
                    ui,
                    pal,
                    &app.runtime.windows[win_idx],
                    win_idx,
                    &assignments,
                    &snap.remote_app_icons,
                    &mut app.app_icon_textures,
                    t,
                    &mut spawn_seamless_target,
                    &mut menu_request_target,
                    &mut toggle_hide_target,
                    &mut close_target,
                );
                ui.add_space(10.0);
            }
        }
    });

    if let Some(idx) = toggle_hide_target
        && let Some(w) = app.runtime.windows.get_mut(idx)
    {
        w.fake_minimized = !w.fake_minimized;
    }
    if let Some(wid) = spawn_seamless_target {
        app.runtime
            .spawn_native_seamless_window(wid, app.lang == Language::ZhCn);
    }
    if let Some(wid) = menu_request_target {
        app.runtime.request_remote_menu_bar(wid);
    }
    if let Some(wid) = close_target {
        app.runtime.close_managed_window(wid);
    }
}

fn render_remote_menu_subtree(
    ui: &mut Ui,
    window_id: u64,
    prefix: &[String],
    node: &crate::session::RemoteMenuItem,
    invoke_req: &mut Option<(u64, Vec<String>)>,
    depth: usize,
) {
    if depth > 4 {
        return;
    }
    let mut next_path = prefix.to_vec();
    next_path.push(node.title.clone());
    if node.children.is_empty() {
        let lbl = match &node.shortcut {
            Some(sc) => format!("{}  ({sc})", node.title),
            None => node.title.clone(),
        };
        if ui.add_enabled(node.enabled, egui::Button::new(lbl)).clicked() {
            *invoke_req = Some((window_id, next_path));
            ui.close_menu();
        }
    } else {
        ui.menu_button(&node.title, |ui| {
            for child in &node.children {
                render_remote_menu_subtree(ui, window_id, &next_path, child, invoke_req, depth + 1);
            }
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn render_window_card(
    ui: &mut Ui,
    pal: &StudioPalette,
    win: &ManagedRemoteWindow,
    win_idx: usize,
    assignments: &BTreeMap<u64, SlotAssignment>,
    remote_app_icons: &std::collections::HashMap<String, (u32, u32, Vec<u8>)>,
    icon_textures: &mut std::collections::HashMap<String, egui::TextureHandle>,
    t: &I18n,
    spawn_target: &mut Option<u64>,
    menu_target: &mut Option<u64>,
    toggle_hide_target: &mut Option<usize>,
    close_target: &mut Option<u64>,
) {
    let slot = assignments.get(&win.window_id);
    pal.card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());

        // Header row: Real remote macOS app icon (with monogram fallback) + title + subtitle
        let header_resp = ui
            .horizontal(|ui| {
                if !icon_textures.contains_key(&win.bundle_id) {
                    if let Some((w, h, rgba)) = remote_app_icons.get(&win.bundle_id) {
                        let need = (*w as usize).saturating_mul(*h as usize).saturating_mul(4);
                        if *w > 0 && *h > 0 && rgba.len() >= need {
                            let img = egui::ColorImage::from_rgba_unmultiplied(
                                [*w as usize, *h as usize],
                                &rgba[..need],
                            );
                            let tex = ui.ctx().load_texture(
                                format!("app_icon_{}", win.bundle_id),
                                img,
                                egui::TextureOptions::LINEAR,
                            );
                            icon_textures.insert(win.bundle_id.clone(), tex);
                        }
                    }
                }
                if let Some(tex) = icon_textures.get(&win.bundle_id) {
                    ui.add(
                        egui::Image::new(tex)
                            .fit_to_exact_size(vec2(38.0, 38.0))
                            .corner_radius(egui::CornerRadius::same(9)),
                    );
                } else {
                    app_monogram_badge(ui, &win.bundle_id, &win.title, 38.0);
                }
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    truncated_label(
                        ui,
                        RichText::new(&win.title)
                            .size(15.0)
                            .strong()
                            .color(pal.text_primary),
                        &win.title,
                    );
                    let app_name = friendly_app_name(&win.bundle_id, &win.title);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(app_name).small().color(pal.text_muted));
                        if let Some(sl) = slot {
                            let quality_txt = if sl.scale_factor == 2 {
                                t.badge_retina_2x
                            } else {
                                t.badge_std_1x
                            };
                            pill_badge(
                                ui,
                                quality_txt,
                                if sl.scale_factor == 2 {
                                    pal.accent_emerald
                                } else {
                                    pal.accent_amber
                                },
                            );
                        }
                    });
                });
            })
            .response;

        if header_resp.double_clicked() {
            *spawn_target = Some(win.window_id);
        }

        ui.add_space(10.0);

        // Status + Actions row
        ui.horizontal(|ui| {
            if primary_button(ui, pal, t.btn_open_seamless).clicked() {
                *spawn_target = Some(win.window_id);
            }

            if win.seamless_spawned {
                status_dot_badge(ui, t.badge_window_open, pal.accent_emerald);
            } else if win.fake_minimized {
                status_dot_badge(ui, t.badge_window_hidden, pal.accent_amber);
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ghost_button(ui, pal, t.btn_close_window).clicked() {
                    *close_target = Some(win.window_id);
                }
                let hide_lbl = if win.fake_minimized {
                    t.btn_restore_keepalive
                } else {
                    t.btn_hide_keepalive
                };
                if ghost_button(ui, pal, hide_lbl).clicked() {
                    *toggle_hide_target = Some(win_idx);
                }
                if ghost_button(ui, pal, t.btn_mac_menu).clicked() {
                    *menu_target = Some(win.window_id);
                }
            });
        });
    });
}

fn render_share_tab(
    app: &mut SilliconConsoleApp,
    ui: &mut Ui,
    pal: &StudioPalette,
    snap: &ConsoleSharedSnapshot,
    t: &I18n,
) {
    if !cfg!(target_os = "macos") {
        pal.card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical_centered(|ui| {
                ui.add_space(20.0);
                pill_badge(ui, t.share_heading, pal.accent_amber);
                ui.add_space(10.0);
                ui.label(RichText::new(t.share_win_notice).color(pal.text_secondary));
                ui.add_space(14.0);
                if primary_button(ui, pal, t.tab_connect).clicked() {
                    app.active_tab = MainTab::ConnectMac;
                }
                ui.add_space(16.0);
            });
        });
        return;
    }

    egui::ScrollArea::vertical().show(ui, |ui| {
        // Page Header
        ui.horizontal_wrapped(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.label(RichText::new(t.share_heading).size(22.0).strong());
                ui.label(RichText::new(t.share_subtitle).color(pal.text_secondary));
            });
        });
        ui.add_space(16.0);

        let two_cols = ui.available_width() >= 680.0;
        if two_cols {
            ui.columns(2, |cols| {
                render_share_host_card(app, &mut cols[0], pal, snap, t);
                render_share_right_column(app, &mut cols[1], pal, snap, t);
            });
        } else {
            render_share_host_card(app, ui, pal, snap, t);
            ui.add_space(12.0);
            render_share_right_column(app, ui, pal, snap, t);
        }
    });
}

fn render_share_host_card(
    app: &mut SilliconConsoleApp,
    ui: &mut Ui,
    pal: &StudioPalette,
    snap: &ConsoleSharedSnapshot,
    t: &I18n,
) {
    pal.card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());

        // Host status + Start / Stop controls
        ui.horizontal(|ui| {
            if snap.host_server_running {
                status_dot_badge(ui, t.badge_hosting_live, pal.accent_emerald);
            } else {
                status_dot_badge(ui, t.badge_hosting_idle, pal.text_muted);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if secondary_button(ui, pal, t.btn_launch_menubar).clicked() {
                    let _ = launch_menu_bar_host(
                        app.host_port_input,
                        &app.host_password_input,
                        !snap.host_server_running,
                    );
                }
                if !snap.host_server_running {
                    if success_button(ui, pal, t.btn_start_host).clicked() {
                        app.runtime.start_host_server(
                            app.host_port_input,
                            app.host_password_input.clone(),
                        );
                    }
                } else if danger_button(ui, pal, t.btn_stop_host).clicked() {
                    app.runtime.stop_host_server();
                }
            });
        });

        ui.add_space(14.0);

        // Large 6-tile pairing code + LAN address inset box
        pal.inset_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(t.share_pairing_code_label)
                    .small()
                    .strong()
                    .color(pal.text_secondary),
            );
            ui.add_space(8.0);
            pairing_code_tiles(ui, pal, &app.host_password_input);
            ui.add_space(10.0);

            ui.horizontal(|ui| {
                if secondary_button(ui, pal, t.btn_copy_code).clicked() {
                    ui.ctx().copy_text(app.host_password_input.clone());
                    app.copied_toast_msg = Some((
                        t.share_copied_code.to_owned(),
                        Instant::now() + Duration::from_secs(3),
                    ));
                }
                if !snap.host_server_running && ghost_button(ui, pal, t.btn_regen_code).clicked() {
                    app.host_password_input = app.runtime.regenerate_pairing_code();
                }
            });

            subtle_divider(ui, pal);

            let host_addr = format!("{}:{}", app.lan_ipv4, app.host_port_input);
            ui.label(
                RichText::new(t.share_lan_addr_label)
                    .small()
                    .strong()
                    .color(pal.text_secondary),
            );
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                pill_badge(ui, &host_addr, pal.accent_emerald);
                if ghost_button(ui, pal, t.btn_copy_addr).clicked() {
                    ui.ctx().copy_text(host_addr);
                    app.copied_toast_msg = Some((
                        t.share_copied_addr.to_owned(),
                        Instant::now() + Duration::from_secs(3),
                    ));
                }
            });

            if let Some((toast, until)) = &app.copied_toast_msg
                && Instant::now() < *until
            {
                ui.add_space(4.0);
                ui.label(RichText::new(toast).small().color(pal.accent_emerald));
            }
        });

        if snap.host_server_running {
            ui.add_space(10.0);
            let live_text = if app.lang == Language::ZhCn {
                format!(
                    "{} · {} · 已握手 {} 次",
                    t.share_broadcast_active, snap.host_server_status, snap.host_connected_clients
                )
            } else {
                format!(
                    "{} · {} · {} handshakes",
                    t.share_broadcast_active, snap.host_server_status, snap.host_connected_clients
                )
            };
            ui.label(RichText::new(live_text).small().color(pal.accent_emerald));
        }

        ui.add_space(8.0);
        disclosure_toggle(ui, pal, t.btn_advanced_share, &mut app.show_advanced_share);

        if app.show_advanced_share {
            ui.add_space(4.0);
            pal.inset_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(t.label_port).small().color(pal.text_secondary));
                    ui.add_enabled(
                        !snap.host_server_running,
                        egui::DragValue::new(&mut app.host_port_input).range(1024..=65535),
                    );
                    ui.label(RichText::new(t.label_password).small().color(pal.text_secondary));
                    ui.add_enabled(
                        !snap.host_server_running,
                        egui::TextEdit::singleline(&mut app.host_password_input)
                            .desired_width(120.0),
                    );
                });
            });
        }
    });
}

fn render_share_right_column(
    app: &mut SilliconConsoleApp,
    ui: &mut Ui,
    pal: &StudioPalette,
    snap: &ConsoleSharedSnapshot,
    t: &I18n,
) {
    // Card 1: System Permissions + Track Status
    pal.card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        section_header_row(ui, t.share_perm_heading, |ui| {
            if ghost_button(ui, pal, t.btn_refresh_windows).clicked() {
                app.runtime.refresh_live_agent_probe();
            }
        });
        ui.add_space(10.0);

        for (granted, label, desc, pane) in [
            (
                snap.host_accessibility_trusted,
                t.perm_ax_label,
                t.perm_ax_desc,
                "Privacy_Accessibility",
            ),
            (
                snap.host_screen_recording_trusted,
                t.perm_sc_label,
                t.perm_sc_desc,
                "Privacy_ScreenCapture",
            ),
        ] {
            pal.inset_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (icon_r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), egui::Sense::hover());
                    let col = if granted {
                        pal.accent_emerald
                    } else {
                        pal.accent_amber
                    };
                    paint_icon(
                        ui.painter(),
                        icon_r,
                        if granted { NavIcon::Check } else { NavIcon::Alert },
                        col,
                    );
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(RichText::new(label).strong().color(pal.text_primary));
                        ui.label(RichText::new(desc).small().color(pal.text_muted));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if !granted {
                            if secondary_button(ui, pal, t.btn_open_settings).clicked() {
                                open_macos_privacy_settings(pane);
                            }
                        } else {
                            pill_badge(ui, t.perm_granted, pal.accent_emerald);
                        }
                    });
                });
            });
            ui.add_space(6.0);
        }

        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(t.share_track_label).small().color(pal.text_muted));
            pill_badge(ui, format_track_label(snap.active_track, app.lang), pal.accent_cyan);
            ui.label(RichText::new(&snap.host_gpu_display_name).small().color(pal.text_muted));
        });
        ui.add_space(6.0);
        subtle_divider(ui, pal);
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            let mut vd_enabled = app.runtime.headless_virtual_display;
            if ui.checkbox(&mut vd_enabled, t.share_vdisplay_toggle).changed() {
                app.runtime.set_headless_virtual_display(vd_enabled);
            }
            if snap.virtual_display_active {
                let txt = if snap.virtual_display_summary.is_empty() {
                    t.share_vdisplay_active.to_owned()
                } else {
                    format!("{} · {}", t.share_vdisplay_active, snap.virtual_display_summary)
                };
                pill_badge(ui, &txt, pal.accent_emerald);
            } else {
                pill_badge(ui, t.share_vdisplay_idle, pal.text_muted);
            }
        });
    });

    ui.add_space(12.0);

    // Card 2: Shareable open windows on this Mac
    pal.card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        section_header_row(ui, t.share_live_windows_heading, |ui| {
            pill_badge(ui, &app.runtime.windows.len().to_string(), pal.accent_cyan);
        });
        ui.add_space(8.0);
        egui::ScrollArea::vertical().max_height(250.0).show(ui, |ui| {
            for win in &app.runtime.windows {
                ui.horizontal(|ui| {
                    app_monogram_badge(ui, &win.bundle_id, &win.title, 24.0);
                    truncated_label(
                        ui,
                        RichText::new(&win.title).color(pal.text_primary),
                        &win.title,
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(friendly_app_name(&win.bundle_id, &win.title))
                                .small()
                                .color(pal.text_muted),
                        );
                    });
                });
                ui.add_space(4.0);
            }
        });
    });
}

fn render_settings_tab(
    app: &mut SilliconConsoleApp,
    ui: &mut Ui,
    pal: &StudioPalette,
    snap: &ConsoleSharedSnapshot,
    t: &I18n,
) {
    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.label(RichText::new(t.settings_page_title).size(22.0).strong());
                ui.label(RichText::new(t.settings_page_subtitle).color(pal.text_secondary));
            });
            ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                if secondary_button(ui, pal, t.btn_open_detached_settings).clicked() {
                    app.open_host_policy = true;
                }
            });
        });

        ui.add_space(14.0);
        host_policy::render_inner_cards(app, ui, pal, snap, t);

        // Local GPU & Diagnostics card at bottom of settings
        ui.add_space(12.0);
        pal.card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            section_header_row(ui, t.local_hw_heading, |_| {});
            ui.add_space(6.0);
            ui.label(gpu_vendor_display(snap.local_hw_caps.vendor, app.lang));
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if secondary_button(ui, pal, t.btn_win_topology).clicked() {
                    app.open_slot_inspector = true;
                }
                if secondary_button(ui, pal, t.btn_win_telemetry).clicked() {
                    app.open_telemetry_monitor = true;
                }
            });
        });
    });
}

fn should_show_status_alert(status_line: &str) -> bool {
    let trimmed = status_line.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    !lower.contains("disconnected from host")
        && !lower.contains("已断开")
        && !lower.starts_with("ready")
        && !trimmed.starts_with("就绪")
}

fn is_error_status(status_line: &str) -> bool {
    let lower = status_line.to_ascii_lowercase();
    lower.contains("fail")
        || lower.contains("reject")
        || lower.contains("error")
        || lower.contains("denied")
        || lower.contains("timeout")
        || status_line.contains("失败")
        || status_line.contains("拒绝")
        || status_line.contains("错误")
}
