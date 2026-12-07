//! Authentic macOS HIG (Sequoia / Tahoe) UI implementation:
//! - Translucent vibrancy-styled source-list sidebar (220pt, collapses < 720pt)
//! - 52pt unified toolbar, 0.5pt hairline separators, radius-10 inset grouped cards
//! - macOS Host Sharing ("共享此 Mac", compiled strictly on `target_os = "macos"`)
//! - Separate `⌘,` Settings window (`通用` / `共享` toolbar tabs + 6-metric `诊断` disclosure)

use std::time::{Duration, Instant};

#[cfg(target_os = "macos")]
use eframe::egui::Color32;
use eframe::egui::{
    self, Align, CornerRadius, FontId, Id, Layout, Margin, Rect, RichText, Sense, Stroke, Ui,
    pos2, vec2,
};

use crate::config::PersistedQualityMode;
use crate::i18n::{I18n, Language};
#[cfg(target_os = "macos")]
use crate::local_signing::LocalSigningState;
use crate::session::ConsoleSharedSnapshot;
#[cfg(target_os = "macos")]
use crate::session::{launch_menu_bar_host, open_macos_privacy_settings};
use crate::theme::{
    MacTokens, SidebarTrailing, StudioThemeMode, UiIcon, centered_max_width, localized_app_name,
    mac_bordered_button, mac_disclosure_header, mac_hairline, mac_icon_button, mac_inset_group,
    mac_popup_button, mac_primary_button, mac_segmented, mac_sidebar_row, mac_switch,
    paint_app_icon_tile, paint_ui_icon, render_app_icon, tint, truncated_label,
};
use crate::ui::common::{
    ALL_MAC_APPS, CONTENT_MAX_WIDTH, DiagnosticsSummary, MAC_QUICK_APPS, SIDEBAR_COLLAPSE_WIDTH,
    is_error_status, open_logs_folder, sanitize_pairing_digits, should_show_status_alert,
};
#[cfg(target_os = "macos")]
use crate::ui::common::format_pairing_code_3x3;
use crate::ui::{MacSettingsTab, MainTab, SilliconConsoleApp};

pub fn render_macos_main_window(
    app: &mut SilliconConsoleApp,
    ctx: &egui::Context,
    tok: &MacTokens,
    snap: &ConsoleSharedSnapshot,
    t: &I18n,
) {
    if app.preview_settings_inline {
        let frame = egui::Frame::new()
            .fill(tok.window_bg)
            .inner_margin(Margin::ZERO);
        egui::CentralPanel::default()
            .frame(frame)
            .show(ctx, |ui| {
                render_macos_settings_contents(app, ui, tok, snap, t);
            });
        return;
    }

    let viewport_w = ctx.screen_rect().width();
    let collapsed = viewport_w < SIDEBAR_COLLAPSE_WIDTH;

    render_macos_sidebar(app, ctx, tok, snap, t, collapsed);

    let central_frame = egui::Frame::new()
        .fill(tok.window_bg)
        .inner_margin(Margin::ZERO);

    egui::CentralPanel::default()
        .frame(central_frame)
        .show(ctx, |ui| match app.active_tab {
            MainTab::ConnectMac => render_mac_client_page(app, ui, tok, snap, t),
            #[cfg(target_os = "macos")]
            MainTab::ShareThisMac => render_mac_host_share_page(app, ui, tok, snap, t),
            MainTab::Settings => {
                // On macOS, Settings opens in the separate `⌘,` viewport; fall back to client page.
                app.open_macos_settings = true;
                app.active_tab = MainTab::ConnectMac;
                render_mac_client_page(app, ui, tok, snap, t);
            }
        });

    render_macos_modals(app, ctx, tok, snap, t);
}

fn render_macos_sidebar(
    app: &mut SilliconConsoleApp,
    ctx: &egui::Context,
    tok: &MacTokens,
    snap: &ConsoleSharedSnapshot,
    t: &I18n,
    collapsed: bool,
) {
    let width = if collapsed { 56.0 } else { 220.0 };
    let top_pad = 14;
    let sidebar_frame = egui::Frame::new()
        .fill(tok.sidebar_bg)
        .inner_margin(Margin {
            left: if collapsed { 8 } else { 10 },
            right: if collapsed { 8 } else { 10 },
            top: top_pad,
            bottom: 12,
        });

    egui::SidePanel::left("macos_source_sidebar")
        .resizable(false)
        .exact_width(width)
        .show_separator_line(false)
        .frame(sidebar_frame)
        .show(ctx, |ui| {
            // Paint crisp 0.5pt right separator
            let panel_rect = ui.max_rect();
            ui.painter().line_segment(
                [
                    pos2(panel_rect.right() + if collapsed { 8.0 } else { 10.0 }, panel_rect.top() - top_pad as f32),
                    pos2(panel_rect.right() + if collapsed { 8.0 } else { 10.0 }, panel_rect.bottom() + 12.0),
                ],
                Stroke::new(0.5_f32, tok.separator),
            );

            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;

                    // Section: 我的 Mac
                    if !collapsed {
                        sidebar_section_label(ui, tok, t.nav_my_macs, false);
                    }
                    let mut remove_idx: Option<usize> = None;
                    let visible_profiles: Vec<usize> = app.visible_profile_indices();
                    for idx in visible_profiles {
                        let prof = &app.profiles[idx];
                        let is_selected = app.active_tab == MainTab::ConnectMac
                            && app.selected_profile_idx == idx;
                        let is_this_connected = snap.connected
                            && snap
                                .connected_remote_addr
                                .as_deref()
                                .map(|a| a.starts_with(&prof.address))
                                .unwrap_or(false);
                        let icon = if prof.label.to_ascii_lowercase().contains("book") {
                            UiIcon::Laptop
                        } else {
                            UiIcon::DesktopMac
                        };
                        let trailing = if is_this_connected {
                            SidebarTrailing::GreenDot
                        } else {
                            SidebarTrailing::MutedText(t.status_offline)
                        };
                        let label = prof.label.clone();
                        let resp =
                            mac_sidebar_row(ui, tok, icon, &label, trailing, is_selected, collapsed);
                        if resp.clicked() {
                            app.selected_profile_idx = idx;
                            app.active_tab = MainTab::ConnectMac;
                            let hint = app.profiles[idx].track_hint;
                            app.runtime.apply_host_track_policy(hint);
                        }
                        if !prof.is_local_loopback {
                            resp.context_menu(|ui| {
                                if ui.button(t.action_remove).clicked() {
                                    remove_idx = Some(idx);
                                    ui.close_menu();
                                }
                            });
                        }
                    }
                    if let Some(rm) = remove_idx {
                        app.remove_profile(rm);
                    }

                    ui.add_space(12.0);

                    // Section: 附近
                    if !collapsed {
                        sidebar_section_label(
                            ui,
                            tok,
                            t.nav_nearby,
                            snap.discovered_hosts.is_empty(),
                        );
                    }
                    for d in &snap.discovered_hosts {
                        let resp = mac_sidebar_row(
                            ui,
                            tok,
                            UiIcon::Laptop,
                            &d.beacon.host_name,
                            SidebarTrailing::AccentText(t.action_pair),
                            false,
                            collapsed,
                        );
                        if resp.clicked() {
                            app.pairing_modal_host = Some(d.clone());
                            app.quick_pair_code.clear();
                            app.focus_quick_pair = true;
                        }
                    }

                    // + 按地址添加…
                    let add_resp = mac_sidebar_row(
                        ui,
                        tok,
                        UiIcon::PlusCircle,
                        t.nav_add_by_address,
                        SidebarTrailing::None,
                        false,
                        collapsed,
                    );
                    if add_resp.clicked() {
                        app.open_add_address_sheet();
                    }

                    // Section: 本机 › 共享此 Mac (compiled ONLY on macOS)
                    #[cfg(target_os = "macos")]
                    {
                        ui.add_space(14.0);
                        if !collapsed {
                            sidebar_section_label(ui, tok, t.nav_this_mac, false);
                        }
                        let share_selected = app.active_tab == MainTab::ShareThisMac;
                        let trailing = if snap.host_server_running {
                            SidebarTrailing::GreenDot
                        } else {
                            SidebarTrailing::MutedText(t.toggle_off)
                        };
                        let resp = mac_sidebar_row(
                            ui,
                            tok,
                            UiIcon::Broadcast,
                            t.share_title,
                            trailing,
                            share_selected,
                            collapsed,
                        );
                        if resp.clicked() {
                            app.active_tab = MainTab::ShareThisMac;
                            app.runtime.refresh_live_agent_probe();
                        }
                    }
                });
        });
}

fn sidebar_section_label(ui: &mut Ui, tok: &MacTokens, text: &str, show_spinner: bool) {
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        ui.label(
            RichText::new(text)
                .size(11.0)
                .strong()
                .color(tok.label_tertiary),
        );
        if show_spinner {
            ui.add_space(4.0);
            ui.add(egui::Spinner::new().size(10.0).color(tok.label_tertiary));
        }
    });
    ui.add_space(3.0);
}

fn render_mac_client_page(
    app: &mut SilliconConsoleApp,
    ui: &mut Ui,
    tok: &MacTokens,
    snap: &ConsoleSharedSnapshot,
    t: &I18n,
) {
    let diag = DiagnosticsSummary::from_runtime(&app.runtime, snap);
    let active_mac_name = app.active_mac_display_name(snap);

    // 52pt Unified Toolbar
    egui::Frame::new()
        .fill(tok.window_bg)
        .inner_margin(Margin::symmetric(20, 0))
        .show(ui, |ui| {
            ui.set_height(52.0);
            ui.horizontal_centered(|ui| {
                // Leading: Mac title + status subtitle
                ui.vertical(|ui| {
                    ui.add_space(8.0);
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(
                        RichText::new(&active_mac_name)
                            .size(15.0)
                            .strong()
                            .color(tok.label_primary),
                    );
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        if snap.connected {
                            let (dot_r, _) =
                                ui.allocate_exact_size(vec2(7.0, 12.0), Sense::hover());
                            ui.painter().circle_filled(dot_r.center(), 3.2, tok.status_green);
                            ui.label(
                                RichText::new(format!(
                                    "{} · {} ms",
                                    t.status_connected, diag.latency_ms
                                ))
                                .size(11.0)
                                .color(tok.label_secondary),
                            );
                        } else if app.current_selected_profile().is_some() {
                            ui.label(
                                RichText::new(t.status_offline)
                                    .size(11.0)
                                    .color(tok.label_tertiary),
                            );
                        }
                    });
                });

                // Trailing toolbar controls
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;

                    if mac_icon_button(
                        ui,
                        tok,
                        UiIcon::Gear,
                        false,
                        false,
                        t.tooltip_settings,
                    )
                    .clicked()
                    {
                        app.open_macos_settings = true;
                    }

                    if snap.connected {
                        if mac_bordered_button(ui, tok, t.action_disconnect).clicked() {
                            app.runtime.disconnect_session();
                        }

                        // Compact search field (190pt)
                        render_mac_search_field(
                            ui,
                            tok,
                            &mut app.window_search_query,
                            t.search_windows_placeholder,
                            190.0,
                        );

                        let audio_tip = if app.runtime.audio_enabled {
                            t.tooltip_audio_on
                        } else {
                            t.tooltip_audio_off
                        };
                        if mac_icon_button(
                            ui,
                            tok,
                            if app.runtime.audio_enabled {
                                UiIcon::SpeakerOn
                            } else {
                                UiIcon::SpeakerOff
                            },
                            app.runtime.audio_enabled,
                            false,
                            audio_tip,
                        )
                        .clicked()
                        {
                            app.runtime.audio_enabled = !app.runtime.audio_enabled;
                        }
                    }
                });
            });
        });

    mac_hairline(ui, tok, 0.0);

    // Main scrollable body
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            egui::Frame::new()
                .inner_margin(Margin::symmetric(20, 16))
                .show(ui, |ui| {
                    centered_max_width(ui, CONTENT_MAX_WIDTH, |ui| {
                        if should_show_status_alert(&snap.status_line) {
                            render_mac_alert(ui, tok, &snap.status_line);
                            ui.add_space(12.0);
                        }

                        if snap.connected {
                            render_mac_connected_body(app, ui, tok, snap, t);
                        } else {
                            render_mac_disconnected_body(app, ui, tok, snap, t);
                        }
                    });
                });
        });
}

fn render_mac_connected_body(
    app: &mut SilliconConsoleApp,
    ui: &mut Ui,
    tok: &MacTokens,
    snap: &ConsoleSharedSnapshot,
    t: &I18n,
) {
    let is_zh = app.lang == Language::ZhCn;

    // Section: 窗口
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(t.section_windows)
                .size(13.0)
                .strong()
                .color(tok.label_primary),
        );
        ui.add_space(6.0);
        ui.label(
            RichText::new(t.section_windows_hint)
                .size(11.5)
                .color(tok.label_tertiary),
        );
    });
    ui.add_space(8.0);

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
                    || localized_app_name(&w.bundle_id, &w.title, is_zh)
                        .to_ascii_lowercase()
                        .contains(&q_lower)
            }
        })
        .map(|(idx, _)| idx)
        .collect();

    let mut spawn_target: Option<u64> = None;
    let mut hide_target: Option<usize> = None;
    let mut toggle_hide_ctx: Option<usize> = None;
    let mut close_target: Option<u64> = None;

    mac_inset_group(ui, tok, |ui| {
        if matched_indices.is_empty() {
            egui::Frame::new()
                .inner_margin(Margin::symmetric(16, 18))
                .show(ui, |ui| {
                    ui.centered_and_justified(|ui| {
                        ui.label(
                            RichText::new(t.no_matching_windows)
                                .size(13.0)
                                .color(tok.label_tertiary),
                        );
                    });
                });
        } else {
            for (pos, &win_idx) in matched_indices.iter().enumerate() {
                if pos > 0 {
                    mac_hairline(ui, tok, 52.0);
                }
                let win = &app.runtime.windows[win_idx];
                let mut is_open_locally = win.seamless_spawned && !win.fake_minimized;
                let row_resp = egui::Frame::new()
                    .inner_margin(Margin::symmetric(14, 8))
                    .show(ui, |ui| {
                        ui.set_min_height(32.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.0;
                            render_app_icon(
                                ui,
                                &win.bundle_id,
                                &win.title,
                                28.0,
                                &snap.remote_app_icons,
                                &mut app.app_icon_textures,
                            );
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                truncated_label(
                                    ui,
                                    RichText::new(&win.title)
                                        .size(13.0)
                                        .color(tok.label_primary),
                                    &win.title,
                                );
                                let app_sub = localized_app_name(&win.bundle_id, &win.title, is_zh);
                                ui.label(
                                    RichText::new(app_sub)
                                        .size(11.0)
                                        .color(tok.label_secondary),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if mac_switch(ui, tok, &mut is_open_locally, true).changed() {
                                    if is_open_locally {
                                        spawn_target = Some(win.window_id);
                                    } else {
                                        hide_target = Some(win_idx);
                                    }
                                }
                            });
                        });
                    })
                    .response;

                row_resp.context_menu(|ui| {
                    let hide_lbl = if win.fake_minimized {
                        t.ctx_restore_window
                    } else {
                        t.ctx_hide_keepalive
                    };
                    if ui.button(hide_lbl).clicked() {
                        toggle_hide_ctx = Some(win_idx);
                        ui.close_menu();
                    }
                    if ui.button(t.ctx_close_window).clicked() {
                        close_target = Some(win.window_id);
                        ui.close_menu();
                    }
                });
            }
        }
    });

    if let Some(wid) = spawn_target {
        if let Some(w) = app.runtime.windows.iter_mut().find(|w| w.window_id == wid) {
            w.fake_minimized = false;
        }
        app.runtime.spawn_native_seamless_window(wid, is_zh);
    }
    if let Some(idx) = hide_target
        && let Some(w) = app.runtime.windows.get_mut(idx)
    {
        w.seamless_spawned = false;
        w.fake_minimized = true;
    }
    if let Some(idx) = toggle_hide_ctx
        && let Some(w) = app.runtime.windows.get_mut(idx)
    {
        w.fake_minimized = !w.fake_minimized;
    }
    if let Some(wid) = close_target {
        app.runtime.close_managed_window(wid);
    }

    ui.add_space(20.0);

    // Section: 应用 (Icon Grid)
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(t.section_apps)
                .size(13.0)
                .strong()
                .color(tok.label_primary),
        );
        ui.add_space(6.0);
        ui.label(
            RichText::new(t.section_apps_hint)
                .size(11.5)
                .color(tok.label_tertiary),
        );
    });
    ui.add_space(8.0);

    let mut launch_bundle: Option<&str> = None;
    mac_inset_group(ui, tok, |ui| {
        egui::Frame::new()
            .inner_margin(Margin::symmetric(14, 14))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(12.0, 10.0);
                    for entry in MAC_QUICK_APPS {
                        if render_mac_app_tile(ui, tok, entry.bundle_id, entry.label(app.lang))
                            .clicked()
                        {
                            launch_bundle = Some(entry.launch_target);
                        }
                    }
                    if render_mac_app_tile(ui, tok, "__all_apps__", t.app_all_apps).clicked() {
                        app.show_all_apps_modal = true;
                        app.all_apps_query.clear();
                    }
                });
            });
    });

    if let Some(target) = launch_bundle {
        app.runtime.launch_remote_app(target);
    }
}

fn render_mac_app_tile(ui: &mut Ui, tok: &MacTokens, bundle_id: &str, label: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(72.0, 74.0), Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(10), tok.sidebar_hover);
    }
    let icon_rect = Rect::from_center_size(pos2(rect.center().x, rect.top() + 28.0), vec2(42.0, 42.0));
    paint_app_icon_tile(ui.painter(), icon_rect, bundle_id, label);
    ui.painter().text(
        pos2(rect.center().x, rect.bottom() - 11.0),
        egui::Align2::CENTER_CENTER,
        label,
        FontId::proportional(11.5),
        tok.label_secondary,
    );
    resp
}

fn render_mac_disconnected_body(
    app: &mut SilliconConsoleApp,
    ui: &mut Ui,
    tok: &MacTokens,
    snap: &ConsoleSharedSnapshot,
    t: &I18n,
) {
    if let Some(prof) = app.current_selected_profile().cloned() {
        mac_inset_group(ui, tok, |ui| {
            egui::Frame::new()
                .inner_margin(Margin::symmetric(16, 16))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("{}:{}", prof.address, prof.port))
                                .size(12.5)
                                .monospace()
                                .color(tok.label_secondary),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let digits = sanitize_pairing_digits(&app.password_input);
                            let can_go = prof.is_local_loopback || digits.len() == 6 || !app.password_input.trim().is_empty();
                            if mac_primary_button(ui, tok, t.action_connect, can_go).clicked() {
                                app.runtime.connect_session(&prof, app.auth_mech, &app.password_input);
                            }
                            let edit = ui.add(
                                egui::TextEdit::singleline(&mut app.password_input)
                                    .hint_text("482 913")
                                    .desired_width(120.0),
                            );
                            if edit.lost_focus()
                                && ui.input(|i| i.key_pressed(egui::Key::Enter))
                                && can_go
                            {
                                app.runtime.connect_session(&prof, app.auth_mech, &app.password_input);
                            }
                            ui.label(
                                RichText::new(t.field_pairing_code)
                                    .size(12.5)
                                    .color(tok.label_secondary),
                            );
                        });
                    });
                });
        });
        return;
    }

    // Empty state: no saved Mac selected
    ui.add_space(64.0);
    ui.vertical_centered(|ui| {
        let (icon_r, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
        paint_ui_icon(ui.painter(), icon_r, UiIcon::DesktopMac, tok.label_tertiary);
        ui.add_space(10.0);
        ui.label(
            RichText::new(if snap.discovered_hosts.is_empty() {
                t.empty_no_macs
            } else {
                t.nav_nearby
            })
            .size(15.0)
            .strong()
            .color(tok.label_secondary),
        );
        ui.add_space(12.0);
        if mac_bordered_button(ui, tok, t.nav_add_by_address).clicked() {
            app.open_add_address_sheet();
        }
    });
}

// ---------------------------------------------------------------------------
// macOS Host Sharing ("共享此 Mac") — compiled strictly on `target_os = "macos"`
// ---------------------------------------------------------------------------

#[cfg(target_os = "macos")]
fn render_mac_host_share_page(
    app: &mut SilliconConsoleApp,
    ui: &mut Ui,
    tok: &MacTokens,
    snap: &ConsoleSharedSnapshot,
    t: &I18n,
) {
    let perms_ok = snap.host_accessibility_trusted && snap.host_screen_recording_trusted;

    // 52pt Unified Toolbar
    egui::Frame::new()
        .fill(tok.window_bg)
        .inner_margin(Margin::symmetric(20, 0))
        .show(ui, |ui| {
            ui.set_height(52.0);
            ui.horizontal_centered(|ui| {
                ui.vertical(|ui| {
                    ui.add_space(8.0);
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(
                        RichText::new(t.share_title)
                            .size(15.0)
                            .strong()
                            .color(tok.label_primary),
                    );
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        if !perms_ok {
                            let (r, _) = ui.allocate_exact_size(vec2(7.0, 12.0), Sense::hover());
                            ui.painter().circle_filled(r.center(), 3.2, tok.status_orange);
                            ui.label(
                                RichText::new(t.share_status_needs_perm)
                                    .size(11.0)
                                    .color(tok.status_orange),
                            );
                        } else if snap.host_server_running {
                            let (r, _) = ui.allocate_exact_size(vec2(7.0, 12.0), Sense::hover());
                            ui.painter().circle_filled(r.center(), 3.2, tok.status_green);
                            let sub = if snap.host_connected_clients > 0 {
                                if app.lang == Language::ZhCn {
                                    format!(
                                        "{} · {} 台设备已连接",
                                        t.share_status_live, snap.host_connected_clients
                                    )
                                } else {
                                    format!(
                                        "{} · {} connected",
                                        t.share_status_live, snap.host_connected_clients
                                    )
                                }
                            } else {
                                t.share_status_live.to_owned()
                            };
                            ui.label(RichText::new(sub).size(11.0).color(tok.label_secondary));
                        } else {
                            ui.label(
                                RichText::new(t.share_status_off)
                                    .size(11.0)
                                    .color(tok.label_tertiary),
                            );
                        }
                    });
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if mac_icon_button(ui, tok, UiIcon::Gear, false, false, t.tooltip_settings)
                        .clicked()
                    {
                        app.macos_settings_tab = MacSettingsTab::Sharing;
                        app.open_macos_settings = true;
                    }
                });
            });
        });

    mac_hairline(ui, tok, 0.0);

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            egui::Frame::new()
                .inner_margin(Margin::symmetric(20, 16))
                .show(ui, |ui| {
                    centered_max_width(ui, CONTENT_MAX_WIDTH, |ui| {
                        // 1. Master Switch Card
                        mac_inset_group(ui, tok, |ui| {
                            egui::Frame::new()
                                .inner_margin(Margin::symmetric(14, 12))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 12.0;
                                        let (badge_r, _) = ui.allocate_exact_size(
                                            vec2(36.0, 36.0),
                                            Sense::hover(),
                                        );
                                        ui.painter().rect_filled(
                                            badge_r,
                                            CornerRadius::same(9),
                                            Color32::from_rgb(20, 42, 66),
                                        );
                                        paint_ui_icon(
                                            ui.painter(),
                                            badge_r.shrink(8.0),
                                            UiIcon::BrandLogo,
                                            Color32::from_rgb(86, 200, 255),
                                        );
                                        ui.vertical(|ui| {
                                            ui.spacing_mut().item_spacing.y = 2.0;
                                            ui.label(
                                                RichText::new(t.share_master_label)
                                                    .size(13.5)
                                                    .strong()
                                                    .color(tok.label_primary),
                                            );
                                            ui.label(
                                                RichText::new(format!(
                                                    "{} · {}",
                                                    app.local_computer_name, app.lan_ipv4
                                                ))
                                                .size(11.5)
                                                .color(tok.label_secondary),
                                            );
                                        });
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            let mut running = snap.host_server_running;
                                            if mac_switch(ui, tok, &mut running, perms_ok).changed() {
                                                if running {
                                                    app.runtime.start_host_server(
                                                        app.host_port_input,
                                                        app.host_password_input.clone(),
                                                    );
                                                } else {
                                                    app.runtime.stop_host_server();
                                                }
                                            }
                                        });
                                    });
                                });
                        });

                        ui.add_space(16.0);

                        // 2. Pairing Code Card
                        ui.label(
                            RichText::new(t.share_code_section)
                                .size(13.0)
                                .strong()
                                .color(tok.label_primary),
                        );
                        ui.add_space(6.0);
                        mac_inset_group(ui, tok, |ui| {
                            egui::Frame::new()
                                .inner_margin(Margin::symmetric(16, 14))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.spacing_mut().item_spacing.y = 4.0;
                                            let formatted =
                                                format_pairing_code_3x3(&app.host_password_input);
                                            ui.label(
                                                RichText::new(formatted)
                                                    .size(34.0)
                                                    .strong()
                                                    .monospace()
                                                    .color(tok.label_primary),
                                            );
                                            ui.label(
                                                RichText::new(t.share_code_hint)
                                                    .size(11.5)
                                                    .color(tok.label_secondary),
                                            );
                                        });
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            ui.spacing_mut().item_spacing.x = 6.0;
                                            if !snap.host_server_running
                                                && mac_icon_button(
                                                    ui,
                                                    tok,
                                                    UiIcon::Refresh,
                                                    false,
                                                    true,
                                                    t.tooltip_regen_code,
                                                )
                                                .clicked()
                                            {
                                                app.host_password_input =
                                                    app.runtime.regenerate_pairing_code();
                                            }
                                            if mac_icon_button(
                                                ui,
                                                tok,
                                                UiIcon::Copy,
                                                false,
                                                true,
                                                t.tooltip_copy_code,
                                            )
                                            .clicked()
                                            {
                                                ui.ctx().copy_text(format_pairing_code_3x3(
                                                    &app.host_password_input,
                                                ));
                                                app.copied_toast_msg = Some((
                                                    t.toast_copied.to_owned(),
                                                    Instant::now() + Duration::from_secs(2),
                                                ));
                                            }
                                            if let Some((msg, until)) = &app.copied_toast_msg
                                                && Instant::now() < *until
                                            {
                                                ui.label(
                                                    RichText::new(msg)
                                                        .size(11.5)
                                                        .color(tok.status_green),
                                                );
                                            }
                                        });
                                    });
                                });
                        });

                        ui.add_space(16.0);

                        // 3. Connected Client Section
                        ui.label(
                            RichText::new(t.share_connected_section)
                                .size(13.0)
                                .strong()
                                .color(tok.label_primary),
                        );
                        ui.add_space(6.0);
                        mac_inset_group(ui, tok, |ui| {
                            egui::Frame::new()
                                .inner_margin(Margin::symmetric(14, 10))
                                .show(ui, |ui| {
                                    if snap.host_server_running && snap.host_connected_clients > 0 {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 12.0;
                                            paint_colored_icon_tile(
                                                ui,
                                                UiIcon::Laptop,
                                                Color32::from_rgb(112, 114, 120),
                                            );
                                            ui.vertical(|ui| {
                                                ui.spacing_mut().item_spacing.y = 1.0;
                                                let title = if app.lang == Language::ZhCn {
                                                    format!(
                                                        "已连接 {} 台客户端",
                                                        snap.host_connected_clients
                                                    )
                                                } else {
                                                    format!(
                                                        "{} client connected",
                                                        snap.host_connected_clients
                                                    )
                                                };
                                                ui.label(
                                                    RichText::new(title)
                                                        .size(13.0)
                                                        .color(tok.label_primary),
                                                );
                                                ui.label(
                                                    RichText::new(&snap.host_server_status)
                                                        .size(11.0)
                                                        .color(tok.label_secondary),
                                                );
                                            });
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    if mac_bordered_button(
                                                        ui,
                                                        tok,
                                                        t.action_disconnect,
                                                    )
                                                    .clicked()
                                                    {
                                                        app.runtime.stop_host_server();
                                                    }
                                                },
                                            );
                                        });
                                    } else {
                                        ui.label(
                                            RichText::new(t.share_waiting_clients)
                                                .size(12.5)
                                                .color(tok.label_tertiary),
                                        );
                                    }
                                });
                        });

                        ui.add_space(16.0);

                        // 4. Permissions Section
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(t.share_perm_section)
                                    .size(13.0)
                                    .strong()
                                    .color(tok.label_primary),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if mac_icon_button(
                                    ui,
                                    tok,
                                    UiIcon::Refresh,
                                    false,
                                    false,
                                    t.tooltip_refresh_perms,
                                )
                                .clicked()
                                {
                                    app.runtime.refresh_live_agent_probe();
                                }
                            });
                        });
                        ui.add_space(4.0);
                        mac_inset_group(ui, tok, |ui| {
                            render_mac_perm_row(
                                ui,
                                tok,
                                UiIcon::Accessibility,
                                Color32::from_rgb(10, 132, 255),
                                t.perm_ax_label,
                                t.perm_ax_desc,
                                snap.host_accessibility_trusted,
                                t,
                                "Privacy_Accessibility",
                            );
                            mac_hairline(ui, tok, 52.0);
                            render_mac_perm_row(
                                ui,
                                tok,
                                UiIcon::ScreenRecord,
                                Color32::from_rgb(165, 86, 240),
                                t.perm_sc_label,
                                t.perm_sc_desc,
                                snap.host_screen_recording_trusted,
                                t,
                                "Privacy_ScreenCapture",
                            );
                        });

                        ui.add_space(16.0);

                        // 5. Options Section
                        ui.label(
                            RichText::new(t.share_options_section)
                                .size(13.0)
                                .strong()
                                .color(tok.label_primary),
                        );
                        ui.add_space(6.0);
                        mac_inset_group(ui, tok, |ui| {
                            egui::Frame::new()
                                .inner_margin(Margin::symmetric(14, 10))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 12.0;
                                        paint_colored_icon_tile(
                                            ui,
                                            UiIcon::VirtualDisplay,
                                            Color32::from_rgb(56, 178, 245),
                                        );
                                        ui.vertical(|ui| {
                                            ui.spacing_mut().item_spacing.y = 1.0;
                                            ui.label(
                                                RichText::new(t.share_headless_vd)
                                                    .size(13.0)
                                                    .color(tok.label_primary),
                                            );
                                            ui.label(
                                                RichText::new(t.share_headless_vd_sub)
                                                    .size(11.0)
                                                    .color(tok.label_secondary),
                                            );
                                        });
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            let mut vd = app.runtime.headless_virtual_display;
                                            if mac_switch(ui, tok, &mut vd, true).changed() {
                                                app.runtime.set_headless_virtual_display(vd);
                                            }
                                        });
                                    });
                                });
                            mac_hairline(ui, tok, 52.0);
                            egui::Frame::new()
                                .inner_margin(Margin::symmetric(14, 10))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 12.0;
                                        paint_colored_icon_tile(
                                            ui,
                                            UiIcon::MenuBar,
                                            Color32::from_rgb(138, 140, 148),
                                        );
                                        ui.label(
                                            RichText::new(t.share_show_menubar)
                                                .size(13.0)
                                                .color(tok.label_primary),
                                        );
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            if mac_switch(ui, tok, &mut app.show_in_menu_bar, true)
                                                .changed()
                                                && app.show_in_menu_bar
                                            {
                                                let _ = launch_menu_bar_host(
                                                    app.host_port_input,
                                                    &app.host_password_input,
                                                    !snap.host_server_running,
                                                );
                                            }
                                        });
                                    });
                                });
                        });
                    });
                });
        });
}

#[cfg(target_os = "macos")]
#[allow(clippy::too_many_arguments)]
fn render_mac_perm_row(
    ui: &mut Ui,
    tok: &MacTokens,
    icon: UiIcon,
    tile_bg: Color32,
    label: &str,
    desc: &str,
    granted: bool,
    t: &I18n,
    pane: &str,
) {
    egui::Frame::new()
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                paint_colored_icon_tile(ui, icon, tile_bg);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(RichText::new(label).size(13.0).color(tok.label_primary));
                    ui.label(RichText::new(desc).size(11.0).color(tok.label_secondary));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if granted {
                        ui.label(
                            RichText::new(t.perm_granted)
                                .size(12.0)
                                .color(tok.label_secondary),
                        );
                        let (cr, _) = ui.allocate_exact_size(vec2(15.0, 15.0), Sense::hover());
                        paint_ui_icon(ui.painter(), cr, UiIcon::CheckCircle, tok.status_green);
                    } else {
                        if mac_bordered_button(ui, tok, t.btn_open_system_settings).clicked() {
                            open_macos_privacy_settings(pane);
                        }
                        let (ar, _) = ui.allocate_exact_size(vec2(15.0, 15.0), Sense::hover());
                        paint_ui_icon(ui.painter(), ar, UiIcon::AlertCircle, tok.status_orange);
                    }
                });
            });
        });
}

#[cfg(target_os = "macos")]
fn paint_colored_icon_tile(ui: &mut Ui, icon: UiIcon, bg: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(7), bg);
    paint_ui_icon(ui.painter(), rect.shrink(6.0), icon, Color32::WHITE);
}

// ---------------------------------------------------------------------------
// macOS Separate Settings Window (`⌘,`)
// ---------------------------------------------------------------------------

pub fn render_macos_settings_contents(
    app: &mut SilliconConsoleApp,
    ui: &mut Ui,
    tok: &MacTokens,
    snap: &ConsoleSharedSnapshot,
    t: &I18n,
) {
    // Centered toolbar tabs (72×50 each)
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let tab_count = if cfg!(target_os = "macos") { 2.0 } else { 1.0 };
        let total_w = tab_count * 74.0 + (tab_count - 1.0) * 8.0;
        let pad = ((ui.available_width() - total_w) * 0.5).max(0.0);
        ui.add_space(pad);

        if render_mac_settings_tab_btn(
            ui,
            tok,
            UiIcon::Gear,
            t.settings_tab_general,
            app.macos_settings_tab == MacSettingsTab::General,
        )
        .clicked()
        {
            app.macos_settings_tab = MacSettingsTab::General;
        }

        #[cfg(target_os = "macos")]
        {
            ui.add_space(8.0);
            if render_mac_settings_tab_btn(
                ui,
                tok,
                UiIcon::Broadcast,
                t.settings_tab_sharing,
                app.macos_settings_tab == MacSettingsTab::Sharing,
            )
            .clicked()
            {
                app.macos_settings_tab = MacSettingsTab::Sharing;
            }
        }
    });
    ui.add_space(8.0);
    mac_hairline(ui, tok, 0.0);

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            egui::Frame::new()
                .inner_margin(Margin::symmetric(20, 14))
                .show(ui, |ui| match app.macos_settings_tab {
                    MacSettingsTab::General => {
                        render_mac_settings_general(app, ui, tok, snap, t);
                    }
                    #[cfg(target_os = "macos")]
                    MacSettingsTab::Sharing => {
                        render_mac_settings_sharing(app, ui, tok, snap, t);
                    }
                });
        });

    #[cfg(target_os = "macos")]
    render_remove_local_cert_confirm_modal(app, ui.ctx(), tok, t);
}

fn render_mac_settings_tab_btn(
    ui: &mut Ui,
    tok: &MacTokens,
    icon: UiIcon,
    label: &str,
    active: bool,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(72.0, 50.0), Sense::click());
    if active {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(8), tok.sidebar_selected);
    } else if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(8), tok.sidebar_hover);
    }
    let ic_col = if active { tok.accent } else { tok.label_secondary };
    paint_ui_icon(
        ui.painter(),
        Rect::from_center_size(pos2(rect.center().x, rect.top() + 19.0), vec2(20.0, 20.0)),
        icon,
        ic_col,
    );
    ui.painter().text(
        pos2(rect.center().x, rect.bottom() - 10.0),
        egui::Align2::CENTER_CENTER,
        label,
        FontId::proportional(11.0),
        if active { tok.label_primary } else { tok.label_secondary },
    );
    resp
}

fn render_mac_settings_general(
    app: &mut SilliconConsoleApp,
    ui: &mut Ui,
    tok: &MacTokens,
    snap: &ConsoleSharedSnapshot,
    t: &I18n,
) {
    // Group 1: Appearance / Language / Launch at Login
    mac_inset_group(ui, tok, |ui| {
        mac_form_row(ui, tok, t.settings_appearance, None, |ui| {
            mac_segmented(
                ui,
                tok,
                &[
                    (StudioThemeMode::FollowSystem, t.theme_auto),
                    (StudioThemeMode::DaylightStudio, t.theme_light),
                    (StudioThemeMode::ObsidianDark, t.theme_dark),
                ],
                &mut app.theme_mode,
            );
        });
        mac_hairline(ui, tok, 14.0);
        mac_form_row(ui, tok, t.settings_language, None, |ui| {
            let mut lang = app.lang;
            mac_popup_button(
                ui,
                tok,
                Id::new("mac_lang_popup"),
                &[(Language::ZhCn, "简体中文"), (Language::EnUs, "English")],
                &mut lang,
            );
            if lang != app.lang {
                app.set_language(lang);
            }
        });
        mac_hairline(ui, tok, 14.0);
        mac_form_row(ui, tok, t.settings_launch_at_login, None, |ui| {
            mac_switch(ui, tok, &mut app.launch_at_login, true);
        });
    });

    ui.add_space(16.0);
    ui.label(
        RichText::new(t.settings_group_video_audio)
            .size(13.0)
            .strong()
            .color(tok.label_primary),
    );
    ui.add_space(6.0);
    let hw_444 =
        snap.local_hw_caps.supports_hevc_444_8bit_hw || snap.local_hw_caps.supports_hevc_444_10bit_hw;
    let quality_sub = if hw_444 {
        t.quality_sub_444
    } else {
        t.quality_sub_420
    };
    mac_inset_group(ui, tok, |ui| {
        mac_form_row(ui, tok, t.settings_quality, Some(quality_sub), |ui| {
            mac_popup_button(
                ui,
                tok,
                Id::new("mac_quality_popup"),
                &[
                    (PersistedQualityMode::Auto, t.quality_auto),
                    (PersistedQualityMode::High444, t.quality_444),
                    (PersistedQualityMode::Balanced420, t.quality_420),
                ],
                &mut app.quality_mode,
            );
        });
        mac_hairline(ui, tok, 14.0);
        mac_form_row(ui, tok, t.settings_play_audio, None, |ui| {
            mac_switch(ui, tok, &mut app.runtime.audio_enabled, true);
        });
        mac_hairline(ui, tok, 14.0);
        mac_form_row(
            ui,
            tok,
            t.settings_tcp_fallback,
            Some(t.settings_tcp_fallback_sub),
            |ui| {
                mac_switch(ui, tok, &mut app.runtime.allow_tcp_fallback, true);
            },
        );
    });

    ui.add_space(16.0);
    ui.label(
        RichText::new(t.settings_group_clipboard)
            .size(13.0)
            .strong()
            .color(tok.label_primary),
    );
    ui.add_space(6.0);
    mac_inset_group(ui, tok, |ui| {
        mac_form_row(ui, tok, t.settings_sync_clipboard, None, |ui| {
            mac_switch(ui, tok, &mut app.runtime.clipboard_lazy_pull, true);
        });
        mac_hairline(ui, tok, 14.0);
        mac_form_row(ui, tok, t.settings_drag_drop, None, |ui| {
            mac_switch(ui, tok, &mut app.runtime.drag_enter_prestage, true);
        });
        mac_hairline(ui, tok, 14.0);
        mac_form_row(ui, tok, t.settings_remote_folder, None, |ui| {
            mac_switch(ui, tok, &mut app.runtime.virtual_smb_drive, true);
        });
    });

    #[cfg(target_os = "macos")]
    {
        ui.add_space(16.0);
        ui.label(
            RichText::new(t.updates_group)
                .size(13.0)
                .strong()
                .color(tok.label_primary),
        );
        ui.add_space(6.0);
        let sp = app.sparkle_status;
        let updates_sub = if sp.managed_by_homebrew {
            t.updates_status_homebrew
        } else if sp.updater_started && sp.eddsa_configured {
            t.updates_status_sparkle_ok
        } else {
            t.updates_status_adhoc
        };
        mac_inset_group(ui, tok, |ui| {
            mac_form_row(ui, tok, t.updates_auto_check, Some(updates_sub), |ui| {
                let mut auto = sp.automatically_checks;
                if mac_switch(ui, tok, &mut auto, sp.updater_started).changed() {
                    match sillicon_desktop_shell::sparkle::set_auto_checks(auto) {
                        Ok(()) => {
                            app.sparkle_status = sillicon_desktop_shell::sparkle::status();
                            app.updates_status_error = None;
                        }
                        Err(err) => {
                            app.updates_status_error = Some(err.to_owned());
                        }
                    }
                }
            });
            mac_hairline(ui, tok, 14.0);
            egui::Frame::new()
                .inner_margin(Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let can_check = sp.updater_started && sp.can_check_for_updates;
                        if sp.managed_by_homebrew {
                            ui.label(
                                RichText::new(t.updates_homebrew_hint)
                                    .size(11.5)
                                    .color(tok.label_secondary),
                            );
                        } else if mac_bordered_button(ui, tok, t.updates_btn_check).clicked() {
                            if can_check {
                                match sillicon_desktop_shell::sparkle::check_for_updates() {
                                    Ok(()) => app.updates_status_error = None,
                                    Err(err) => app.updates_status_error = Some(err.to_owned()),
                                }
                            } else {
                                app.updates_status_error = Some(t.updates_err_prefix.to_owned());
                            }
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                                    .size(11.5)
                                    .color(tok.label_secondary),
                            );
                        });
                    });
                    if let Some(err) = &app.updates_status_error {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(format!("{}: {err}", t.updates_err_prefix))
                                .size(11.0)
                                .color(tok.status_orange),
                        );
                    }
                });
        });

        ui.add_space(16.0);
        ui.label(
            RichText::new(t.local_sign_group)
                .size(13.0)
                .strong()
                .color(tok.label_primary),
        );
        ui.add_space(6.0);
        mac_inset_group(ui, tok, |ui| {
            let (status_icon, status_col, status_text) = match &app.local_signing_status.state {
                LocalSigningState::Active { .. } => {
                    (UiIcon::CheckCircle, tok.status_green, t.local_sign_status_active)
                }
                LocalSigningState::CertificateReadyNeedsResign { .. } => (
                    UiIcon::AlertCircle,
                    tok.status_orange,
                    t.local_sign_status_needs_resign,
                ),
                LocalSigningState::NotConfigured => (
                    UiIcon::InfoCircle,
                    tok.label_secondary,
                    t.local_sign_status_not_configured,
                ),
            };
            egui::Frame::new()
                .inner_margin(Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let (ir, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                        paint_ui_icon(ui.painter(), ir, status_icon, status_col);
                        ui.label(RichText::new(status_text).size(13.0).color(tok.label_primary));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if let Some(sha1) = &app.local_signing_status.identity_sha1 {
                                let short: String = sha1.chars().take(8).collect();
                                ui.label(
                                    RichText::new(short)
                                        .size(11.5)
                                        .monospace()
                                        .color(tok.label_secondary),
                                );
                            }
                        });
                    });
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(t.local_sign_desc)
                            .size(11.0)
                            .color(tok.label_secondary),
                    );
                });

            mac_hairline(ui, tok, 14.0);
            egui::Frame::new()
                .inner_margin(Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let busy = app.local_signing_busy;
                        match app.local_signing_status.state {
                            LocalSigningState::NotConfigured => {
                                if mac_primary_button(ui, tok, t.local_sign_btn_enable, !busy)
                                    .clicked()
                                {
                                    app.trigger_local_signing_setup();
                                }
                            }
                            LocalSigningState::CertificateReadyNeedsResign { .. }
                            | LocalSigningState::Active { .. } => {
                                if mac_bordered_button(ui, tok, t.local_sign_btn_resign).clicked()
                                    && !busy
                                {
                                    app.trigger_local_signing_apply();
                                }
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let btn = egui::Button::new(
                                        RichText::new(t.local_sign_btn_remove)
                                            .size(12.5)
                                            .color(tok.status_red),
                                    )
                                    .fill(tok.control_fill)
                                    .stroke(Stroke::new(0.5_f32, tok.control_stroke))
                                    .corner_radius(CornerRadius::same(6))
                                    .min_size(vec2(0.0, 26.0));
                                    if ui.add_enabled(!busy, btn).clicked() {
                                        app.show_remove_local_cert_confirm = true;
                                    }
                                });
                            }
                        }
                        if busy {
                            ui.add(egui::Spinner::new().size(14.0));
                        }
                    });
                    if let Some((msg, is_err)) = &app.local_signing_message {
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(msg)
                                .size(11.5)
                                .color(if *is_err { tok.status_orange } else { tok.status_green }),
                        );
                    }
                    if app.local_signing_requires_relaunch {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(t.local_sign_relaunch_hint)
                                .size(11.5)
                                .color(tok.accent),
                        );
                    }
                });
        });
    }

    ui.add_space(16.0);

    // Bottom 6-metric Diagnostics Disclosure
    let host_name = app.active_mac_display_name(snap);
    let right_caption = if snap.connected {
        format!("{host_name} · {}", t.status_connected)
    } else {
        t.diag_not_connected.to_owned()
    };
    mac_disclosure_header(
        ui,
        tok,
        t.diag_title,
        &right_caption,
        &mut app.mac_diag_expanded,
    );

    if app.mac_diag_expanded {
        ui.add_space(6.0);
        let diag = DiagnosticsSummary::from_runtime(&app.runtime, snap);
        let (win_cnt, win_tier) = diag.window_quality_parts(app.lang, t);

        mac_inset_group(ui, tok, |ui| {
            egui::Frame::new()
                .inner_margin(Margin::symmetric(14, 12))
                .show(ui, |ui| {
                    ui.columns(3, |cols| {
                        render_mac_metric_cell(
                            &mut cols[0],
                            tok,
                            t.diag_latency,
                            &diag.latency_ms.to_string(),
                            "ms",
                        );
                        render_mac_metric_cell(
                            &mut cols[1],
                            tok,
                            t.diag_fps,
                            &diag.fps.to_string(),
                            "fps",
                        );
                        render_mac_metric_cell(
                            &mut cols[2],
                            tok,
                            t.diag_loss,
                            &format!("{:.1}", diag.loss_pct),
                            "%",
                        );
                    });
                });
            mac_hairline(ui, tok, 14.0);
            egui::Frame::new()
                .inner_margin(Margin::symmetric(14, 12))
                .show(ui, |ui| {
                    ui.columns(3, |cols| {
                        render_mac_metric_cell(&mut cols[0], tok, t.diag_codec, diag.codec_short, "");
                        render_mac_metric_cell(
                            &mut cols[1],
                            tok,
                            t.diag_window_quality,
                            &win_cnt,
                            win_tier,
                        );
                        cols[2].vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 4.0;
                            ui.label(
                                RichText::new(t.diag_zero_copy)
                                    .size(11.0)
                                    .color(tok.label_secondary),
                            );
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 5.0;
                                let (ir, _) =
                                    ui.allocate_exact_size(vec2(13.0, 13.0), Sense::hover());
                                let (ic, col, txt) = if diag.zero_copy_ok {
                                    (UiIcon::CheckCircle, tok.status_green, t.diag_zero_copy_ok)
                                } else {
                                    (UiIcon::AlertCircle, tok.status_orange, t.diag_zero_copy_warn)
                                };
                                paint_ui_icon(ui.painter(), ir, ic, col);
                                ui.label(RichText::new(txt).size(13.5).strong().color(col));
                            });
                        });
                    });
                });
            mac_hairline(ui, tok, 0.0);
            egui::Frame::new()
                .inner_margin(Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if mac_bordered_button(ui, tok, t.btn_show_logs).clicked() {
                            open_logs_folder();
                        }
                        if mac_bordered_button(ui, tok, t.btn_copy_diag).clicked() {
                            let report = diag.clipboard_report(&host_name, snap, app.lang, t);
                            ui.ctx().copy_text(report);
                            app.copied_toast_msg = Some((
                                t.toast_copied.to_owned(),
                                Instant::now() + Duration::from_secs(2),
                            ));
                        }
                        if let Some((msg, until)) = &app.copied_toast_msg
                            && Instant::now() < *until
                        {
                            ui.label(RichText::new(msg).size(11.5).color(tok.status_green));
                        }
                    });
                });
        });
    }

    #[cfg(feature = "dev-tools")]
    {
        ui.add_space(16.0);
        ui.label(
            RichText::new(t.dev_tools_heading)
                .size(13.0)
                .strong()
                .color(tok.label_secondary),
        );
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if mac_bordered_button(ui, tok, t.btn_win_topology).clicked() {
                app.open_slot_inspector = true;
            }
            if mac_bordered_button(ui, tok, t.btn_win_telemetry).clicked() {
                app.open_telemetry_monitor = true;
            }
            if mac_bordered_button(ui, tok, t.btn_win_policy).clicked() {
                app.open_host_policy = true;
            }
        });
    }
}

#[cfg(target_os = "macos")]
fn render_mac_settings_sharing(
    app: &mut SilliconConsoleApp,
    ui: &mut Ui,
    tok: &MacTokens,
    snap: &ConsoleSharedSnapshot,
    t: &I18n,
) {
    mac_inset_group(ui, tok, |ui| {
        mac_form_row(ui, tok, t.field_port, None, |ui| {
            ui.add_enabled(
                !snap.host_server_running,
                egui::DragValue::new(&mut app.host_port_input).range(1024..=65535),
            );
        });
        mac_hairline(ui, tok, 14.0);
        mac_form_row(ui, tok, t.field_pairing_code, None, |ui| {
            ui.add_enabled(
                !snap.host_server_running,
                egui::TextEdit::singleline(&mut app.host_password_input).desired_width(110.0),
            );
        });
    });

    ui.add_space(16.0);
    ui.label(
        RichText::new(t.share_touch_section)
            .size(13.0)
            .strong()
            .color(tok.label_primary),
    );
    ui.add_space(6.0);
    mac_inset_group(ui, tok, |ui| {
        mac_form_row(ui, tok, t.share_headless_vd, Some(t.share_headless_vd_sub), |ui| {
            let mut vd = app.runtime.headless_virtual_display;
            if mac_switch(ui, tok, &mut vd, true).changed() {
                app.runtime.set_headless_virtual_display(vd);
            }
        });
        mac_hairline(ui, tok, 14.0);
        mac_form_row(ui, tok, t.share_show_menubar, None, |ui| {
            mac_switch(ui, tok, &mut app.show_in_menu_bar, true);
        });
    });
}

fn mac_form_row(
    ui: &mut Ui,
    tok: &MacTokens,
    label: &str,
    sub: Option<&str>,
    control: impl FnOnce(&mut Ui),
) {
    egui::Frame::new()
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(RichText::new(label).size(13.0).color(tok.label_primary));
                    if let Some(s) = sub {
                        ui.label(RichText::new(s).size(11.0).color(tok.label_secondary));
                    }
                });
                ui.with_layout(Layout::right_to_left(Align::Center), control);
            });
        });
}

fn render_mac_metric_cell(ui: &mut Ui, tok: &MacTokens, title: &str, value: &str, unit: &str) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.label(RichText::new(title).size(11.0).color(tok.label_secondary));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(
                RichText::new(value)
                    .size(14.5)
                    .strong()
                    .color(tok.label_primary),
            );
            if !unit.is_empty() {
                ui.label(RichText::new(unit).size(11.5).color(tok.label_secondary));
            }
        });
    });
}

fn render_mac_search_field(
    ui: &mut Ui,
    tok: &MacTokens,
    query: &mut String,
    placeholder: &str,
    width: f32,
) {
    egui::Frame::new()
        .fill(tok.input_fill)
        .stroke(Stroke::new(0.5_f32, tok.control_stroke))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.set_width(width);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                let (sr, _) = ui.allocate_exact_size(vec2(13.0, 13.0), Sense::hover());
                paint_ui_icon(ui.painter(), sr, UiIcon::Search, tok.label_tertiary);
                ui.add(
                    egui::TextEdit::singleline(query)
                        .frame(false)
                        .hint_text(placeholder)
                        .desired_width((width - 36.0).max(60.0)),
                );
            });
        });
}

fn render_mac_alert(ui: &mut Ui, tok: &MacTokens, msg: &str) {
    let col = if is_error_status(msg) {
        tok.status_red
    } else {
        tok.status_orange
    };
    egui::Frame::new()
        .fill(tint(col, 24))
        .stroke(Stroke::new(0.5_f32, tint(col, 90)))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (ir, _) = ui.allocate_exact_size(vec2(15.0, 15.0), Sense::hover());
                paint_ui_icon(ui.painter(), ir, UiIcon::AlertCircle, col);
                ui.label(RichText::new(msg).size(12.5).color(col));
            });
        });
}

// ---------------------------------------------------------------------------
// macOS Sheets: Add by Address, Nearby Pairing, All Apps Search Popover
// ---------------------------------------------------------------------------

fn render_macos_modals(
    app: &mut SilliconConsoleApp,
    ctx: &egui::Context,
    tok: &MacTokens,
    _snap: &ConsoleSharedSnapshot,
    t: &I18n,
) {
    // 1. Add by Address sheet (Address + 6-digit pairing code + collapsed Advanced port)
    if app.show_add_address_modal {
        let mut open = true;
        egui::Window::new(t.add_sheet_title)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .fixed_size(vec2(360.0, 210.0))
            .show(ctx, |ui| {
                ui.add_space(4.0);
                mac_inset_group(ui, tok, |ui| {
                    mac_form_row(ui, tok, t.field_address, None, |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut app.add_address_input)
                                .hint_text("192.168.1.24")
                                .desired_width(190.0),
                        );
                    });
                    mac_hairline(ui, tok, 14.0);
                    mac_form_row(ui, tok, t.field_pairing_code, None, |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut app.add_code_input)
                                .hint_text("482 913")
                                .desired_width(190.0),
                        );
                    });
                });

                ui.add_space(8.0);
                mac_disclosure_header(
                    ui,
                    tok,
                    t.disclosure_advanced,
                    "",
                    &mut app.add_advanced_open,
                );
                if app.add_advanced_open {
                    ui.add_space(4.0);
                    mac_inset_group(ui, tok, |ui| {
                        mac_form_row(ui, tok, t.field_name_optional, None, |ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut app.add_name_input)
                                    .hint_text("Mac Studio")
                                    .desired_width(190.0),
                            );
                        });
                        mac_hairline(ui, tok, 14.0);
                        mac_form_row(ui, tok, t.field_port, None, |ui| {
                            ui.add(egui::DragValue::new(&mut app.add_port_input).range(1..=65535));
                        });
                    });
                }

                ui.add_space(12.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let can_submit = !app.add_address_input.trim().is_empty();
                    if mac_primary_button(ui, tok, t.action_connect, can_submit).clicked() {
                        app.submit_add_by_address();
                    }
                    if mac_bordered_button(ui, tok, t.action_cancel).clicked() {
                        app.show_add_address_modal = false;
                    }
                });
            });
        if !open {
            app.show_add_address_modal = false;
        }
    }

    // 2. Nearby Mac Pairing sheet
    if let Some(host) = app.pairing_modal_host.clone() {
        let mut open = true;
        let mut submit = false;
        egui::Window::new(&host.beacon.host_name)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .fixed_size(vec2(330.0, 140.0))
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(t.pair_sheet_prompt)
                        .size(12.5)
                        .color(tok.label_secondary),
                );
                ui.add_space(8.0);
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut app.quick_pair_code)
                        .hint_text("482 913")
                        .desired_width(ui.available_width()),
                );
                if app.focus_quick_pair {
                    resp.request_focus();
                    app.focus_quick_pair = false;
                }
                let digits = sanitize_pairing_digits(&app.quick_pair_code);
                if resp.lost_focus()
                    && ui.input(|i| i.key_pressed(egui::Key::Enter))
                    && digits.len() == 6
                {
                    submit = true;
                }
                ui.add_space(10.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if mac_primary_button(ui, tok, t.action_pair, digits.len() == 6).clicked() {
                        submit = true;
                    }
                    if mac_bordered_button(ui, tok, t.action_cancel).clicked() {
                        app.pairing_modal_host = None;
                    }
                });
            });
        if submit {
            let prof = app.upsert_discovered_profile(&host);
            let code = app.quick_pair_code.clone();
            app.password_input = code.clone();
            app.runtime.connect_session(&prof, app.auth_mech, &code);
            app.pairing_modal_host = None;
        } else if !open {
            app.pairing_modal_host = None;
        }
    }

    // 3. All Apps searchable popover
    if app.show_all_apps_modal {
        let mut open = true;
        let mut launch_target: Option<&str> = None;
        egui::Window::new(t.app_all_apps)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .fixed_size(vec2(340.0, 360.0))
            .show(ctx, |ui| {
                render_mac_search_field(
                    ui,
                    tok,
                    &mut app.all_apps_query,
                    t.search_apps_placeholder,
                    316.0,
                );
                ui.add_space(8.0);
                let q = app.all_apps_query.trim().to_ascii_lowercase();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    mac_inset_group(ui, tok, |ui| {
                        let mut shown = 0usize;
                        for entry in ALL_MAC_APPS {
                            let lbl = entry.label(app.lang);
                            if !q.is_empty()
                                && !lbl.to_ascii_lowercase().contains(&q)
                                && !entry.bundle_id.to_ascii_lowercase().contains(&q)
                            {
                                continue;
                            }
                            if shown > 0 {
                                mac_hairline(ui, tok, 44.0);
                            }
                            shown += 1;
                            let (r, resp) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 38.0),
                                Sense::click(),
                            );
                            if resp.hovered() {
                                ui.painter()
                                    .rect_filled(r, CornerRadius::ZERO, tok.sidebar_hover);
                            }
                            paint_app_icon_tile(
                                ui.painter(),
                                Rect::from_center_size(
                                    pos2(r.left() + 24.0, r.center().y),
                                    vec2(24.0, 24.0),
                                ),
                                entry.bundle_id,
                                lbl,
                            );
                            ui.painter().text(
                                pos2(r.left() + 44.0, r.center().y),
                                egui::Align2::LEFT_CENTER,
                                lbl,
                                FontId::proportional(13.0),
                                tok.label_primary,
                            );
                            if resp.clicked() {
                                launch_target = Some(entry.launch_target);
                            }
                        }
                    });
                });
            });
        if let Some(target) = launch_target {
            app.runtime.launch_remote_app(target);
            app.show_all_apps_modal = false;
        } else if !open {
            app.show_all_apps_modal = false;
        }
    }
}

#[cfg(target_os = "macos")]
fn render_remove_local_cert_confirm_modal(
    app: &mut SilliconConsoleApp,
    ctx: &egui::Context,
    tok: &MacTokens,
    t: &I18n,
) {
    if !app.show_remove_local_cert_confirm {
        return;
    }
    let mut open = true;
    egui::Window::new(t.local_sign_remove_title)
        .id(Id::new("sillicon_remove_local_cert_confirm"))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .fixed_size(vec2(380.0, 140.0))
        .show(ctx, |ui| {
            ui.label(
                RichText::new(t.local_sign_remove_body)
                    .size(12.5)
                    .color(tok.label_secondary),
            );
            ui.add_space(12.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let confirm_btn = egui::Button::new(
                    RichText::new(t.local_sign_remove_confirm)
                        .size(13.0)
                        .color(Color32::WHITE),
                )
                .fill(tok.status_red)
                .stroke(Stroke::NONE)
                .corner_radius(CornerRadius::same(6));
                if ui.add(confirm_btn).clicked() {
                    app.show_remove_local_cert_confirm = false;
                    app.trigger_local_signing_remove();
                }
                if mac_bordered_button(ui, tok, t.action_cancel).clicked() {
                    app.show_remove_local_cert_confirm = false;
                }
            });
        });
    if !open {
        app.show_remove_local_cert_confirm = false;
    }
}
