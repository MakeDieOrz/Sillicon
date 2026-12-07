//! Authentic Windows 11 Fluent 2 / WinUI 3 client UI implementation:
//! - Pure client: ZERO host/server route, tab, notice, or copy
//! - Mica-toned NavigationView (268px, collapses < 720px) with 3×18 accent pill indicator
//! - Inline InfoBar with 6 digit boxes (3 + 3) + accent Pair button
//! - Fluent SettingsCard & SettingsExpander (per-app Ctrl -> ⌘ rules + collapsed Diagnostics)

use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Align2, CornerRadius, FontId, Id, Layout, Margin, Rect, RichText, Sense, Stroke,
    Ui, pos2, vec2,
};

use crate::config::PersistedQualityMode;
use crate::i18n::{I18n, Language};
use crate::session::{BundleRemapRule, ConsoleSharedSnapshot};
use crate::theme::{
    FluentTokens, SidebarTrailing, StudioThemeMode, UiIcon, centered_max_width,
    fluent_accent_button, fluent_combo_box, fluent_digit_boxes, fluent_divider,
    fluent_hyperlink_button, fluent_icon_button, fluent_nav_item, fluent_settings_card,
    fluent_standard_button, fluent_toggle_switch, localized_app_name, paint_app_icon_tile,
    paint_ui_icon, render_app_icon, tint, truncated_label,
};
use crate::ui::common::{
    ALL_MAC_APPS, CONTENT_MAX_WIDTH, DiagnosticsSummary, SIDEBAR_COLLAPSE_WIDTH, WIN_QUICK_APPS,
    is_error_status, open_logs_folder, sanitize_pairing_digits, should_show_status_alert,
};
use crate::ui::{MainTab, SilliconConsoleApp};

pub fn render_fluent_main_window(
    app: &mut SilliconConsoleApp,
    ctx: &egui::Context,
    tok: &FluentTokens,
    snap: &ConsoleSharedSnapshot,
    t: &I18n,
) {
    let viewport_w = ctx.screen_rect().width();
    let collapsed = viewport_w < SIDEBAR_COLLAPSE_WIDTH;

    render_fluent_navigation_view(app, ctx, tok, snap, t, collapsed);

    // Outer Mica canvas wrapping the layered rounded content surface (top-left radius 8)
    let mica_outer = egui::Frame::new()
        .fill(tok.mica_bg)
        .inner_margin(Margin {
            left: 0,
            right: 0,
            top: 8,
            bottom: 0,
        });

    egui::CentralPanel::default()
        .frame(mica_outer)
        .show(ctx, |ui| {
            let layer_frame = egui::Frame::new()
                .fill(tok.content_layer_bg)
                .stroke(Stroke::new(1.0_f32, tok.content_layer_stroke))
                .corner_radius(CornerRadius {
                    nw: 8,
                    ne: 0,
                    sw: 0,
                    se: 0,
                })
                .inner_margin(Margin::ZERO);

            layer_frame.show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                match app.active_tab {
                    MainTab::Settings => render_fluent_settings_page(app, ui, tok, snap, t),
                    _ => render_fluent_mac_page(app, ui, tok, snap, t),
                }
            });
        });

    render_fluent_modals(app, ctx, tok, t);
}

fn render_fluent_navigation_view(
    app: &mut SilliconConsoleApp,
    ctx: &egui::Context,
    tok: &FluentTokens,
    snap: &ConsoleSharedSnapshot,
    t: &I18n,
    collapsed: bool,
) {
    let width = if collapsed { 52.0 } else { 268.0 };
    let nav_frame = egui::Frame::new()
        .fill(tok.mica_bg)
        .inner_margin(Margin {
            left: if collapsed { 6 } else { 10 },
            right: if collapsed { 6 } else { 10 },
            top: 12,
            bottom: 10,
        });

    egui::SidePanel::left("fluent_nav_view")
        .resizable(false)
        .exact_width(width)
        .show_separator_line(false)
        .frame(nav_frame)
        .show(ctx, |ui| {
            // Top Brand Bar
            ui.horizontal(|ui| {
                ui.add_space(if collapsed { 9.0 } else { 6.0 });
                let (br, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                paint_ui_icon(ui.painter(), br, UiIcon::BrandLogo, tok.accent);
                if !collapsed {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("Sillicon")
                            .size(13.0)
                            .strong()
                            .color(tok.text_primary),
                    );
                }
            });
            ui.add_space(16.0);

            // Footer pinned to bottom above divider: 设置
            let footer_h = 46.0;
            let body_h = (ui.available_height() - footer_h).max(120.0);

            egui::ScrollArea::vertical()
                .max_height(body_h)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;

                    // BodyStrong header: 我的 Mac
                    if !collapsed {
                        ui.horizontal(|ui| {
                            ui.add_space(10.0);
                            ui.label(
                                RichText::new(t.nav_my_macs)
                                    .size(14.0)
                                    .strong()
                                    .color(tok.text_primary),
                            );
                        });
                        ui.add_space(4.0);
                    }

                    let mut remove_idx: Option<usize> = None;
                    let visible_profiles = app.visible_profile_indices();
                    for idx in visible_profiles {
                        let prof = &app.profiles[idx];
                        let selected = app.active_tab == MainTab::ConnectMac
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
                            fluent_nav_item(ui, tok, icon, &label, trailing, selected, collapsed);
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

                    ui.add_space(14.0);

                    // Caption sub-header: 附近
                    if !collapsed {
                        ui.horizontal(|ui| {
                            ui.add_space(10.0);
                            ui.label(
                                RichText::new(t.nav_nearby)
                                    .size(12.0)
                                    .color(tok.text_tertiary),
                            );
                            if snap.discovered_hosts.is_empty() {
                                ui.add_space(4.0);
                                ui.add(egui::Spinner::new().size(11.0).color(tok.text_tertiary));
                            }
                        });
                        ui.add_space(3.0);
                    }

                    for d in &snap.discovered_hosts {
                        let resp = fluent_nav_item(
                            ui,
                            tok,
                            UiIcon::Laptop,
                            &d.beacon.host_name,
                            SidebarTrailing::AccentText(t.action_pair),
                            false,
                            collapsed,
                        );
                        if resp.clicked() {
                            app.active_tab = MainTab::ConnectMac;
                            app.win_infobar_host_id = Some(d.beacon.host_id.clone());
                            app.win_infobar_dismissed_id = None;
                            app.quick_pair_code.clear();
                        }
                    }

                    // + 按地址添加
                    let add_resp = fluent_nav_item(
                        ui,
                        tok,
                        UiIcon::Plus,
                        t.nav_add_by_address,
                        SidebarTrailing::None,
                        false,
                        collapsed,
                    );
                    if add_resp.clicked() {
                        app.open_add_address_sheet();
                    }
                });

            // Footer pinned to bottom: divider + 设置
            ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                let settings_selected = app.active_tab == MainTab::Settings;
                if fluent_nav_item(
                    ui,
                    tok,
                    UiIcon::Gear,
                    t.nav_settings,
                    SidebarTrailing::None,
                    settings_selected,
                    collapsed,
                )
                .clicked()
                {
                    app.active_tab = MainTab::Settings;
                }
                ui.add_space(4.0);
                fluent_divider(ui, tok);
            });
        });
}

fn render_fluent_mac_page(
    app: &mut SilliconConsoleApp,
    ui: &mut Ui,
    tok: &FluentTokens,
    snap: &ConsoleSharedSnapshot,
    t: &I18n,
) {
    let is_zh = app.lang == Language::ZhCn;
    let diag = DiagnosticsSummary::from_runtime(&app.runtime, snap);
    let active_mac_name = app.active_mac_display_name(snap);

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            egui::Frame::new()
                .inner_margin(Margin::symmetric(28, 22))
                .show(ui, |ui| {
                    centered_max_width(ui, CONTENT_MAX_WIDTH, |ui| {
                        // Page Header: Title + Status line + Trailing command buttons
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 4.0;
                                ui.label(
                                    RichText::new(&active_mac_name)
                                        .size(28.0)
                                        .strong()
                                        .color(tok.text_primary),
                                );
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    if snap.connected {
                                        let (dr, _) = ui
                                            .allocate_exact_size(vec2(7.0, 14.0), Sense::hover());
                                        ui.painter()
                                            .circle_filled(dr.center(), 3.2, tok.status_green);
                                        let ip = snap
                                            .connected_remote_addr
                                            .as_deref()
                                            .map(|a| a.split(':').next().unwrap_or(a))
                                            .unwrap_or("");
                                        let sub = if ip.is_empty() {
                                            format!(
                                                "{} · {} ms",
                                                t.status_connected, diag.latency_ms
                                            )
                                        } else {
                                            format!(
                                                "{} · {} ms · {ip}",
                                                t.status_connected, diag.latency_ms
                                            )
                                        };
                                        ui.label(
                                            RichText::new(sub)
                                                .size(12.0)
                                                .color(tok.text_secondary),
                                        );
                                    } else if let Some(p) = app.current_selected_profile() {
                                        ui.label(
                                            RichText::new(format!(
                                                "{} · {}",
                                                t.status_offline, p.address
                                            ))
                                            .size(12.0)
                                            .color(tok.text_tertiary),
                                        );
                                    }
                                });
                            });

                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                if snap.connected {
                                    if fluent_standard_button(ui, tok, t.action_disconnect)
                                        .clicked()
                                    {
                                        app.runtime.disconnect_session();
                                    }
                                    if fluent_accent_button(
                                        ui,
                                        tok,
                                        Some(UiIcon::GridApps),
                                        t.btn_launch_app,
                                        true,
                                    )
                                    .clicked()
                                    {
                                        app.show_all_apps_modal = true;
                                        app.all_apps_query.clear();
                                    }
                                    let tip = if app.runtime.audio_enabled {
                                        t.tooltip_audio_on
                                    } else {
                                        t.tooltip_audio_off
                                    };
                                    if fluent_icon_button(
                                        ui,
                                        tok,
                                        if app.runtime.audio_enabled {
                                            UiIcon::SpeakerOn
                                        } else {
                                            UiIcon::SpeakerOff
                                        },
                                        app.runtime.audio_enabled,
                                        tip,
                                    )
                                    .clicked()
                                    {
                                        app.runtime.audio_enabled = !app.runtime.audio_enabled;
                                    }
                                } else if let Some(prof) = app.current_selected_profile().cloned() {
                                    if fluent_accent_button(
                                        ui,
                                        tok,
                                        None,
                                        t.action_connect,
                                        true,
                                    )
                                    .clicked()
                                    {
                                        app.runtime.connect_session(
                                            &prof,
                                            app.auth_mech,
                                            &app.password_input,
                                        );
                                    }
                                }
                            });
                        });

                        ui.add_space(14.0);

                        // Status error alert (if any)
                        if should_show_status_alert(&snap.status_line) {
                            render_fluent_alert(ui, tok, &snap.status_line);
                            ui.add_space(12.0);
                        }

                        // Inline InfoBar for nearby Mac pairing (6 digit boxes 3+3 + accent 配对 button)
                        if let Some(nearby) = pick_infobar_host(app, snap) {
                            render_fluent_pairing_infobar(app, ui, tok, &nearby, t);
                            ui.add_space(16.0);
                        }

                        if snap.connected {
                            render_fluent_connected_sections(app, ui, tok, snap, t, is_zh);
                        } else {
                            render_fluent_disconnected_body(app, ui, tok, snap, t);
                        }
                    });
                });
        });
}

fn pick_infobar_host(
    app: &SilliconConsoleApp,
    snap: &ConsoleSharedSnapshot,
) -> Option<sillicon_proto::discovery::DiscoveredHost> {
    if let Some(target_id) = app.win_infobar_host_id.as_deref() {
        if let Some(found) = snap
            .discovered_hosts
            .iter()
            .find(|h| h.beacon.host_id == target_id)
        {
            return Some(found.clone());
        }
    }
    snap.discovered_hosts
        .iter()
        .find(|h| app.win_infobar_dismissed_id.as_deref() != Some(h.beacon.host_id.as_str()))
        .cloned()
}

fn render_fluent_pairing_infobar(
    app: &mut SilliconConsoleApp,
    ui: &mut Ui,
    tok: &FluentTokens,
    host: &sillicon_proto::discovery::DiscoveredHost,
    t: &I18n,
) {
    let mut trigger_pair = false;
    let mut dismiss = false;

    egui::Frame::new()
        .fill(tok.infobar_bg)
        .stroke(Stroke::new(1.0_f32, tok.infobar_stroke))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let (ir, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                paint_ui_icon(ui.painter(), ir, UiIcon::InfoCircle, tok.accent);

                ui.label(
                    RichText::new(format!("{} {}", t.infobar_found_prefix, host.beacon.host_name))
                        .size(13.5)
                        .strong()
                        .color(tok.text_primary),
                );
                ui.label(
                    RichText::new(t.infobar_enter_code)
                        .size(12.5)
                        .color(tok.text_secondary),
                );

                ui.add_space(4.0);
                if fluent_digit_boxes(ui, tok, &mut app.quick_pair_code, "win_infobar_digits") {
                    trigger_pair = true;
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (xr, xresp) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
                    if xresp.hovered() {
                        ui.painter()
                            .rect_filled(xr, CornerRadius::same(4), tok.nav_hover);
                    }
                    paint_ui_icon(
                        ui.painter(),
                        Rect::from_center_size(xr.center(), vec2(12.0, 12.0)),
                        UiIcon::Close,
                        tok.text_secondary,
                    );
                    if xresp.clicked() {
                        dismiss = true;
                    }

                    let ready = sanitize_pairing_digits(&app.quick_pair_code).len() == 6;
                    if fluent_accent_button(ui, tok, None, t.action_pair, ready).clicked() {
                        trigger_pair = true;
                    }
                });
            });
        });

    if trigger_pair {
        let prof = app.upsert_discovered_profile(host);
        let code = app.quick_pair_code.clone();
        app.password_input = code.clone();
        app.runtime.connect_session(&prof, app.auth_mech, &code);
        app.win_infobar_host_id = None;
    } else if dismiss {
        app.win_infobar_dismissed_id = Some(host.beacon.host_id.clone());
        app.win_infobar_host_id = None;
    }
}

fn render_fluent_connected_sections(
    app: &mut SilliconConsoleApp,
    ui: &mut Ui,
    tok: &FluentTokens,
    snap: &ConsoleSharedSnapshot,
    t: &I18n,
    is_zh: bool,
) {
    // Section: 窗口
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(t.section_windows)
                .size(14.0)
                .strong()
                .color(tok.text_primary),
        );
        ui.add_space(6.0);
        ui.label(
            RichText::new(t.section_windows_hint)
                .size(12.0)
                .color(tok.text_tertiary),
        );
    });
    ui.add_space(8.0);

    let mut spawn_target: Option<u64> = None;
    let mut hide_target: Option<usize> = None;
    let mut toggle_hide_ctx: Option<usize> = None;
    let mut close_target: Option<u64> = None;

    egui::Frame::new()
        .fill(tok.card_bg)
        .stroke(Stroke::new(1.0_f32, tok.card_stroke))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::ZERO)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;

            if app.runtime.windows.is_empty() {
                egui::Frame::new()
                    .inner_margin(Margin::symmetric(16, 18))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(t.no_matching_windows)
                                .size(13.0)
                                .color(tok.text_tertiary),
                        );
                    });
            } else {
                for (win_idx, win) in app.runtime.windows.iter().enumerate() {
                    if win_idx > 0 {
                        fluent_divider(ui, tok);
                    }
                    let mut is_open_locally = win.seamless_spawned && !win.fake_minimized;
                    let row_resp = egui::Frame::new()
                        .inner_margin(Margin::symmetric(16, 11))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 14.0;
                                render_app_icon(
                                    ui,
                                    &win.bundle_id,
                                    &win.title,
                                    30.0,
                                    &snap.remote_app_icons,
                                    &mut app.app_icon_textures,
                                );
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    truncated_label(
                                        ui,
                                        RichText::new(&win.title)
                                            .size(14.0)
                                            .color(tok.text_primary),
                                        &win.title,
                                    );
                                    let app_sub =
                                        localized_app_name(&win.bundle_id, &win.title, is_zh);
                                    ui.label(
                                        RichText::new(app_sub)
                                            .size(12.0)
                                            .color(tok.text_secondary),
                                    );
                                });
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if fluent_toggle_switch(
                                        ui,
                                        tok,
                                        &mut is_open_locally,
                                        t.toggle_on,
                                        t.toggle_off,
                                        true,
                                    )
                                    .changed()
                                    {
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

    // Section: 应用 (Fluent Tile Grid)
    ui.label(
        RichText::new(t.section_apps)
            .size(14.0)
            .strong()
            .color(tok.text_primary),
    );
    ui.add_space(8.0);

    let mut launch_bundle: Option<&str> = None;
    fluent_settings_card(ui, tok, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(10.0, 10.0);
            for entry in WIN_QUICK_APPS {
                if render_fluent_app_tile(ui, tok, entry.bundle_id, entry.label(app.lang)).clicked()
                {
                    launch_bundle = Some(entry.launch_target);
                }
            }
            if render_fluent_app_tile(ui, tok, "__all_apps__", t.app_all_apps).clicked() {
                app.show_all_apps_modal = true;
                app.all_apps_query.clear();
            }
        });
    });

    if let Some(target) = launch_bundle {
        app.runtime.launch_remote_app(target);
    }
}

fn render_fluent_app_tile(
    ui: &mut Ui,
    tok: &FluentTokens,
    bundle_id: &str,
    label: &str,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(82.0, 84.0), Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), tok.card_hover);
    }
    let icon_rect =
        Rect::from_center_size(pos2(rect.center().x, rect.top() + 32.0), vec2(40.0, 40.0));
    paint_app_icon_tile(ui.painter(), icon_rect, bundle_id, label);
    ui.painter().text(
        pos2(rect.center().x, rect.bottom() - 13.0),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(12.0),
        tok.text_secondary,
    );
    resp
}

fn render_fluent_disconnected_body(
    app: &mut SilliconConsoleApp,
    ui: &mut Ui,
    tok: &FluentTokens,
    snap: &ConsoleSharedSnapshot,
    t: &I18n,
) {
    if let Some(prof) = app.current_selected_profile().cloned() {
        fluent_settings_card(ui, tok, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                ui.label(
                    RichText::new(t.field_pairing_code)
                        .size(13.5)
                        .color(tok.text_primary),
                );
                let submitted =
                    fluent_digit_boxes(ui, tok, &mut app.password_input, "win_saved_digits");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let ready = prof.is_local_loopback
                        || sanitize_pairing_digits(&app.password_input).len() == 6;
                    if submitted
                        || fluent_accent_button(ui, tok, None, t.action_connect, ready).clicked()
                    {
                        app.runtime
                            .connect_session(&prof, app.auth_mech, &app.password_input);
                    }
                });
            });
        });
        return;
    }

    if snap.discovered_hosts.is_empty() {
        ui.add_space(56.0);
        ui.vertical_centered(|ui| {
            let (ir, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
            paint_ui_icon(ui.painter(), ir, UiIcon::DesktopMac, tok.text_tertiary);
            ui.add_space(10.0);
            ui.label(
                RichText::new(t.empty_no_macs)
                    .size(16.0)
                    .strong()
                    .color(tok.text_secondary),
            );
            ui.add_space(12.0);
            if fluent_standard_button(ui, tok, t.nav_add_by_address).clicked() {
                app.open_add_address_sheet();
            }
        });
    }
}

// ---------------------------------------------------------------------------
// Windows 11 Settings Page (Fluent SettingsCard + SettingsExpander)
// ---------------------------------------------------------------------------

fn render_fluent_settings_page(
    app: &mut SilliconConsoleApp,
    ui: &mut Ui,
    tok: &FluentTokens,
    snap: &ConsoleSharedSnapshot,
    t: &I18n,
) {
    let is_zh = app.lang == Language::ZhCn;

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            egui::Frame::new()
                .inner_margin(Margin::symmetric(28, 22))
                .show(ui, |ui| {
                    centered_max_width(ui, CONTENT_MAX_WIDTH, |ui| {
                        ui.label(
                            RichText::new(t.nav_settings)
                                .size(28.0)
                                .strong()
                                .color(tok.text_primary),
                        );
                        ui.add_space(16.0);

                        // Group 1: 通用
                        ui.label(
                            RichText::new(t.settings_tab_general)
                                .size(14.0)
                                .strong()
                                .color(tok.text_primary),
                        );
                        ui.add_space(8.0);

                        fluent_setting_row_card(
                            ui,
                            tok,
                            UiIcon::Palette,
                            t.settings_appearance,
                            None,
                            |ui| {
                                fluent_combo_box(
                                    ui,
                                    tok,
                                    Id::new("win_theme_combo"),
                                    152.0,
                                    &[
                                        (StudioThemeMode::FollowSystem, t.theme_auto),
                                        (StudioThemeMode::DaylightStudio, t.theme_light),
                                        (StudioThemeMode::ObsidianDark, t.theme_dark),
                                    ],
                                    &mut app.theme_mode,
                                );
                            },
                        );
                        ui.add_space(4.0);

                        fluent_setting_row_card(
                            ui,
                            tok,
                            UiIcon::Globe,
                            t.settings_language,
                            None,
                            |ui| {
                                let mut lang = app.lang;
                                fluent_combo_box(
                                    ui,
                                    tok,
                                    Id::new("win_lang_combo"),
                                    152.0,
                                    &[(Language::ZhCn, "简体中文"), (Language::EnUs, "English")],
                                    &mut lang,
                                );
                                if lang != app.lang {
                                    app.set_language(lang);
                                }
                            },
                        );
                        ui.add_space(4.0);

                        let hw_444 = snap.local_hw_caps.supports_hevc_444_8bit_hw
                            || snap.local_hw_caps.supports_hevc_444_10bit_hw;
                        let q_sub = if hw_444 {
                            t.quality_sub_444
                        } else {
                            t.quality_sub_420
                        };
                        fluent_setting_row_card(
                            ui,
                            tok,
                            UiIcon::Video,
                            t.settings_quality,
                            Some(q_sub),
                            |ui| {
                                fluent_combo_box(
                                    ui,
                                    tok,
                                    Id::new("win_quality_combo"),
                                    152.0,
                                    &[
                                        (PersistedQualityMode::Auto, t.quality_auto),
                                        (PersistedQualityMode::High444, t.quality_444),
                                        (PersistedQualityMode::Balanced420, t.quality_420),
                                    ],
                                    &mut app.quality_mode,
                                );
                            },
                        );

                        ui.add_space(18.0);

                        // Group 2: 键盘 (SettingsExpander for Ctrl -> ⌘ per-app rules)
                        ui.label(
                            RichText::new(t.settings_group_keyboard)
                                .size(14.0)
                                .strong()
                                .color(tok.text_primary),
                        );
                        ui.add_space(8.0);
                        render_fluent_keyboard_expander(app, ui, tok, t, is_zh);

                        ui.add_space(18.0);

                        // Group 3: 声音与剪贴板
                        ui.label(
                            RichText::new(t.settings_group_clipboard)
                                .size(14.0)
                                .strong()
                                .color(tok.text_primary),
                        );
                        ui.add_space(8.0);

                        fluent_setting_row_card(
                            ui,
                            tok,
                            UiIcon::SpeakerOn,
                            t.settings_play_audio,
                            None,
                            |ui| {
                                fluent_toggle_switch(
                                    ui,
                                    tok,
                                    &mut app.runtime.audio_enabled,
                                    t.toggle_on,
                                    t.toggle_off,
                                    true,
                                );
                            },
                        );
                        ui.add_space(4.0);

                        fluent_setting_row_card(
                            ui,
                            tok,
                            UiIcon::Clipboard,
                            t.settings_sync_clipboard,
                            Some(t.settings_sync_clipboard_sub),
                            |ui| {
                                fluent_toggle_switch(
                                    ui,
                                    tok,
                                    &mut app.runtime.clipboard_lazy_pull,
                                    t.toggle_on,
                                    t.toggle_off,
                                    true,
                                );
                            },
                        );
                        ui.add_space(4.0);

                        fluent_setting_row_card(
                            ui,
                            tok,
                            UiIcon::DropFile,
                            t.settings_drag_drop,
                            None,
                            |ui| {
                                fluent_toggle_switch(
                                    ui,
                                    tok,
                                    &mut app.runtime.drag_enter_prestage,
                                    t.toggle_on,
                                    t.toggle_off,
                                    true,
                                );
                            },
                        );
                        ui.add_space(4.0);

                        fluent_setting_row_card(
                            ui,
                            tok,
                            UiIcon::Folder,
                            t.settings_remote_folder,
                            None,
                            |ui| {
                                fluent_toggle_switch(
                                    ui,
                                    tok,
                                    &mut app.runtime.virtual_smb_drive,
                                    t.toggle_on,
                                    t.toggle_off,
                                    true,
                                );
                            },
                        );

                        ui.add_space(18.0);

                        // Group 4: 关于 › Collapsed 诊断 Expander
                        ui.label(
                            RichText::new(t.settings_group_about)
                                .size(14.0)
                                .strong()
                                .color(tok.text_primary),
                        );
                        ui.add_space(8.0);
                        render_fluent_diagnostics_expander(app, ui, tok, snap, t);

                        #[cfg(feature = "dev-tools")]
                        {
                            ui.add_space(18.0);
                            ui.label(
                                RichText::new(t.dev_tools_heading)
                                    .size(14.0)
                                    .strong()
                                    .color(tok.text_secondary),
                            );
                            ui.add_space(6.0);
                            ui.horizontal_wrapped(|ui| {
                                if fluent_standard_button(ui, tok, t.btn_win_topology).clicked() {
                                    app.open_slot_inspector = true;
                                }
                                if fluent_standard_button(ui, tok, t.btn_win_telemetry).clicked() {
                                    app.open_telemetry_monitor = true;
                                }
                                if fluent_standard_button(ui, tok, t.btn_win_policy).clicked() {
                                    app.open_host_policy = true;
                                }
                            });
                        }
                    });
                });
        });
}

fn fluent_setting_row_card(
    ui: &mut Ui,
    tok: &FluentTokens,
    icon: UiIcon,
    title: &str,
    desc: Option<&str>,
    control: impl FnOnce(&mut Ui),
) {
    fluent_settings_card(ui, tok, |ui| {
        ui.set_min_height(38.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            let (ir, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
            paint_ui_icon(ui.painter(), ir, icon, tok.text_primary);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(RichText::new(title).size(14.0).color(tok.text_primary));
                if let Some(d) = desc {
                    ui.label(RichText::new(d).size(12.0).color(tok.text_secondary));
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), control);
        });
    });
}

fn render_fluent_keyboard_expander(
    app: &mut SilliconConsoleApp,
    ui: &mut Ui,
    tok: &FluentTokens,
    t: &I18n,
    is_zh: bool,
) {
    egui::Frame::new()
        .fill(tok.card_bg)
        .stroke(Stroke::new(1.0_f32, tok.card_stroke))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::ZERO)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;

            // Expander Header Card
            egui::Frame::new()
                .inner_margin(Margin::symmetric(16, 13))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 14.0;
                        let (ir, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
                        paint_ui_icon(ui.painter(), ir, UiIcon::Keyboard, tok.text_primary);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.label(
                                RichText::new(t.settings_ctrl_to_cmd)
                                    .size(14.0)
                                    .color(tok.text_primary),
                            );
                            ui.label(
                                RichText::new(t.settings_ctrl_to_cmd_sub)
                                    .size(12.0)
                                    .color(tok.text_secondary),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let (cr, cresp) =
                                ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
                            if cresp.hovered() {
                                ui.painter()
                                    .rect_filled(cr, CornerRadius::same(4), tok.nav_hover);
                            }
                            paint_ui_icon(
                                ui.painter(),
                                Rect::from_center_size(cr.center(), vec2(12.0, 12.0)),
                                if app.win_keyboard_expanded {
                                    UiIcon::ChevronUp
                                } else {
                                    UiIcon::ChevronDown
                                },
                                tok.text_secondary,
                            );
                            if cresp.clicked() {
                                app.win_keyboard_expanded = !app.win_keyboard_expanded;
                            }
                            fluent_toggle_switch(
                                ui,
                                tok,
                                &mut app.remap_ctrl_to_cmd_enabled,
                                t.toggle_on,
                                t.toggle_off,
                                true,
                            );
                        });
                    });
                });

            if app.win_keyboard_expanded {
                let mut remove_idx: Option<usize> = None;

                for (idx, rule) in app.runtime.bundle_rules.iter_mut().enumerate() {
                    fluent_divider(ui, tok);
                    egui::Frame::new()
                        .fill(tok.nested_row_bg)
                        .inner_margin(Margin {
                            left: 54,
                            right: 16,
                            top: 8,
                            bottom: 8,
                        })
                        .show(ui, |ui| {
                            ui.set_min_height(32.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 12.0;
                                let (ar, _) =
                                    ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
                                paint_app_icon_tile(ui.painter(), ar, &rule.bundle_id, &rule.label);
                                let display_name =
                                    localized_app_name(&rule.bundle_id, &rule.label, is_zh);
                                ui.label(
                                    RichText::new(display_name)
                                        .size(13.5)
                                        .color(tok.text_primary),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let (xr, xresp) =
                                        ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
                                    if xresp.hovered() {
                                        ui.painter().rect_filled(
                                            xr,
                                            CornerRadius::same(4),
                                            tok.nav_hover,
                                        );
                                    }
                                    paint_ui_icon(
                                        ui.painter(),
                                        Rect::from_center_size(xr.center(), vec2(11.0, 11.0)),
                                        UiIcon::Close,
                                        tok.text_secondary,
                                    );
                                    if xresp.clicked() {
                                        remove_idx = Some(idx);
                                    }
                                    ui.add_space(4.0);
                                    fluent_combo_box(
                                        ui,
                                        tok,
                                        Id::new(("win_rule_combo", idx)),
                                        132.0,
                                        &[(false, t.rule_keep_ctrl), (true, t.rule_map_cmd)],
                                        &mut rule.remap_ctrl_to_cmd,
                                    );
                                });
                            });
                        });
                }

                if let Some(rm) = remove_idx {
                    app.runtime.bundle_rules.remove(rm);
                }

                // Default fallback rule row ("其他应用 · 默认规则")
                fluent_divider(ui, tok);
                egui::Frame::new()
                    .fill(tok.nested_row_bg)
                    .inner_margin(Margin {
                        left: 54,
                        right: 46,
                        top: 8,
                        bottom: 8,
                    })
                    .show(ui, |ui| {
                        ui.set_min_height(32.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.0;
                            let (gr, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
                            paint_ui_icon(ui.painter(), gr, UiIcon::GridApps, tok.text_secondary);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                ui.label(
                                    RichText::new(t.rule_other_apps)
                                        .size(13.5)
                                        .color(tok.text_primary),
                                );
                                ui.label(
                                    RichText::new(t.rule_default)
                                        .size(11.5)
                                        .color(tok.text_tertiary),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                fluent_combo_box(
                                    ui,
                                    tok,
                                    Id::new("win_default_rule_combo"),
                                    132.0,
                                    &[(false, t.rule_keep_ctrl), (true, t.rule_map_cmd)],
                                    &mut app.default_other_apps_remap,
                                );
                            });
                        });
                    });

                // Footer "+ 添加应用" row
                fluent_divider(ui, tok);
                egui::Frame::new()
                    .fill(tok.nested_row_bg)
                    .inner_margin(Margin {
                        left: 54,
                        right: 16,
                        top: 8,
                        bottom: 8,
                    })
                    .show(ui, |ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if fluent_standard_button(ui, tok, t.btn_add_app_rule).clicked() {
                                app.show_add_rule_modal = true;
                            }
                        });
                    });
            }
        });
}

fn render_fluent_diagnostics_expander(
    app: &mut SilliconConsoleApp,
    ui: &mut Ui,
    tok: &FluentTokens,
    snap: &ConsoleSharedSnapshot,
    t: &I18n,
) {
    let diag = DiagnosticsSummary::from_runtime(&app.runtime, snap);
    let summary_line = diag.one_line_summary(snap, t);
    let host_name = app.active_mac_display_name(snap);

    egui::Frame::new()
        .fill(tok.card_bg)
        .stroke(Stroke::new(1.0_f32, tok.card_stroke))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::ZERO)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;

            egui::Frame::new()
                .inner_margin(Margin::symmetric(16, 12))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 14.0;
                        let (ir, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
                        paint_ui_icon(ui.painter(), ir, UiIcon::Activity, tok.text_primary);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.label(
                                RichText::new(t.diag_title)
                                    .size(14.0)
                                    .color(tok.text_primary),
                            );
                            ui.label(
                                RichText::new(&summary_line)
                                    .size(12.0)
                                    .color(tok.text_secondary),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let (cr, cresp) =
                                ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
                            if cresp.hovered() {
                                ui.painter()
                                    .rect_filled(cr, CornerRadius::same(4), tok.nav_hover);
                            }
                            paint_ui_icon(
                                ui.painter(),
                                Rect::from_center_size(cr.center(), vec2(12.0, 12.0)),
                                if app.win_diag_expanded {
                                    UiIcon::ChevronUp
                                } else {
                                    UiIcon::ChevronDown
                                },
                                tok.text_secondary,
                            );
                            if cresp.clicked() {
                                app.win_diag_expanded = !app.win_diag_expanded;
                            }
                            if fluent_hyperlink_button(ui, tok, t.btn_copy_diag).clicked() {
                                let report =
                                    diag.clipboard_report(&host_name, snap, app.lang, t);
                                ui.ctx().copy_text(report);
                                app.copied_toast_msg = Some((
                                    t.toast_copied.to_owned(),
                                    Instant::now() + Duration::from_secs(2),
                                ));
                            }
                            if let Some((msg, until)) = &app.copied_toast_msg
                                && Instant::now() < *until
                            {
                                ui.label(RichText::new(msg).size(12.0).color(tok.status_green));
                            }
                        });
                    });
                });

            if app.win_diag_expanded {
                let (win_cnt, win_tier) = diag.window_quality_parts(app.lang, t);
                fluent_divider(ui, tok);
                egui::Frame::new()
                    .fill(tok.nested_row_bg)
                    .inner_margin(Margin::symmetric(20, 14))
                    .show(ui, |ui| {
                        ui.columns(3, |cols| {
                            render_fluent_metric(
                                &mut cols[0],
                                tok,
                                t.diag_latency,
                                &format!("{} ms", diag.latency_ms),
                            );
                            render_fluent_metric(
                                &mut cols[1],
                                tok,
                                t.diag_fps,
                                &format!("{} fps", diag.fps),
                            );
                            render_fluent_metric(
                                &mut cols[2],
                                tok,
                                t.diag_loss,
                                &format!("{:.1}%", diag.loss_pct),
                            );
                        });
                        ui.add_space(10.0);
                        ui.columns(3, |cols| {
                            render_fluent_metric(&mut cols[0], tok, t.diag_codec, diag.codec_short);
                            render_fluent_metric(
                                &mut cols[1],
                                tok,
                                t.diag_window_quality,
                                &format!("{win_cnt} {win_tier}"),
                            );
                            render_fluent_metric(
                                &mut cols[2],
                                tok,
                                t.diag_zero_copy,
                                if diag.zero_copy_ok {
                                    t.diag_zero_copy_ok
                                } else {
                                    t.diag_zero_copy_warn
                                },
                            );
                        });
                        ui.add_space(10.0);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if fluent_standard_button(ui, tok, t.btn_show_logs).clicked() {
                                open_logs_folder();
                            }
                        });
                    });
            }
        });
}

fn render_fluent_metric(ui: &mut Ui, tok: &FluentTokens, label: &str, value: &str) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 3.0;
        ui.label(RichText::new(label).size(11.5).color(tok.text_tertiary));
        ui.label(
            RichText::new(value)
                .size(14.0)
                .strong()
                .color(tok.text_primary),
        );
    });
}

fn render_fluent_alert(ui: &mut Ui, tok: &FluentTokens, msg: &str) {
    let col = if is_error_status(msg) {
        tok.status_red
    } else {
        tok.status_amber
    };
    egui::Frame::new()
        .fill(tint(col, 24))
        .stroke(Stroke::new(1.0_f32, tint(col, 90)))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (ir, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                paint_ui_icon(ui.painter(), ir, UiIcon::AlertCircle, col);
                ui.label(RichText::new(msg).size(13.0).color(col));
            });
        });
}

// ---------------------------------------------------------------------------
// Fluent Modals: Add by Address, All Apps Picker, Add App Rule Picker
// ---------------------------------------------------------------------------

fn render_fluent_modals(
    app: &mut SilliconConsoleApp,
    ctx: &egui::Context,
    tok: &FluentTokens,
    t: &I18n,
) {
    // 1. Add by Address ContentDialog
    if app.show_add_address_modal {
        let mut open = true;
        egui::Window::new(t.add_sheet_title)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .fixed_size(vec2(380.0, 230.0))
            .show(ctx, |ui| {
                ui.add_space(4.0);
                ui.label(RichText::new(t.field_address).size(12.5).color(tok.text_secondary));
                ui.add(
                    egui::TextEdit::singleline(&mut app.add_address_input)
                        .hint_text("192.168.1.24")
                        .desired_width(ui.available_width()),
                );
                ui.add_space(8.0);
                ui.label(
                    RichText::new(t.field_pairing_code)
                        .size(12.5)
                        .color(tok.text_secondary),
                );
                fluent_digit_boxes(ui, tok, &mut app.add_code_input, "win_add_addr_digits");

                ui.add_space(10.0);
                if fluent_hyperlink_button(ui, tok, t.disclosure_advanced).clicked() {
                    app.add_advanced_open = !app.add_advanced_open;
                }
                if app.add_advanced_open {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(t.field_name_optional)
                                .size(12.0)
                                .color(tok.text_secondary),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut app.add_name_input)
                                .hint_text("Mac Studio")
                                .desired_width(140.0),
                        );
                        ui.label(
                            RichText::new(t.field_port)
                                .size(12.0)
                                .color(tok.text_secondary),
                        );
                        ui.add(egui::DragValue::new(&mut app.add_port_input).range(1..=65535));
                    });
                }

                ui.add_space(14.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let can_submit = !app.add_address_input.trim().is_empty();
                    if fluent_accent_button(ui, tok, None, t.action_connect, can_submit).clicked() {
                        app.submit_add_by_address();
                    }
                    if fluent_standard_button(ui, tok, t.action_cancel).clicked() {
                        app.show_add_address_modal = false;
                    }
                });
            });
        if !open {
            app.show_add_address_modal = false;
        }
    }

    // 2. All Apps searchable dialog
    if app.show_all_apps_modal {
        let mut open = true;
        let mut launch_target: Option<&str> = None;
        egui::Window::new(t.app_all_apps)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .fixed_size(vec2(360.0, 380.0))
            .show(ctx, |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut app.all_apps_query)
                        .hint_text(t.search_apps_placeholder)
                        .desired_width(ui.available_width()),
                );
                ui.add_space(8.0);
                let q = app.all_apps_query.trim().to_ascii_lowercase();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for entry in ALL_MAC_APPS {
                        let lbl = entry.label(app.lang);
                        if !q.is_empty()
                            && !lbl.to_ascii_lowercase().contains(&q)
                            && !entry.bundle_id.to_ascii_lowercase().contains(&q)
                        {
                            continue;
                        }
                        let (r, resp) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
                        if resp.hovered() {
                            ui.painter()
                                .rect_filled(r, CornerRadius::same(4), tok.nav_hover);
                        }
                        paint_app_icon_tile(
                            ui.painter(),
                            Rect::from_center_size(
                                pos2(r.left() + 20.0, r.center().y),
                                vec2(24.0, 24.0),
                            ),
                            entry.bundle_id,
                            lbl,
                        );
                        ui.painter().text(
                            pos2(r.left() + 42.0, r.center().y),
                            Align2::LEFT_CENTER,
                            lbl,
                            FontId::proportional(13.5),
                            tok.text_primary,
                        );
                        if resp.clicked() {
                            launch_target = Some(entry.launch_target);
                        }
                    }
                });
            });
        if let Some(target) = launch_target {
            app.runtime.launch_remote_app(target);
            app.show_all_apps_modal = false;
        } else if !open {
            app.show_all_apps_modal = false;
        }
    }

    // 3. Add App Rule modal (for Keyboard Ctrl -> ⌘ expander)
    if app.show_add_rule_modal {
        let mut open = true;
        let mut add_entry: Option<(&str, &str)> = None;
        egui::Window::new(t.btn_add_app_rule)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .fixed_size(vec2(340.0, 320.0))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for entry in ALL_MAC_APPS {
                        let exists = app
                            .runtime
                            .bundle_rules
                            .iter()
                            .any(|r| r.bundle_id == entry.bundle_id);
                        if exists {
                            continue;
                        }
                        let lbl = entry.label(app.lang);
                        let (r, resp) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
                        if resp.hovered() {
                            ui.painter()
                                .rect_filled(r, CornerRadius::same(4), tok.nav_hover);
                        }
                        paint_app_icon_tile(
                            ui.painter(),
                            Rect::from_center_size(
                                pos2(r.left() + 18.0, r.center().y),
                                vec2(22.0, 22.0),
                            ),
                            entry.bundle_id,
                            lbl,
                        );
                        ui.painter().text(
                            pos2(r.left() + 38.0, r.center().y),
                            Align2::LEFT_CENTER,
                            lbl,
                            FontId::proportional(13.5),
                            tok.text_primary,
                        );
                        if resp.clicked() {
                            add_entry = Some((entry.bundle_id, lbl));
                        }
                    }
                });
            });
        if let Some((bid, lbl)) = add_entry {
            let is_term = bid.to_ascii_lowercase().contains("terminal")
                || bid.to_ascii_lowercase().contains("iterm");
            app.runtime.bundle_rules.push(BundleRemapRule {
                bundle_id: bid.to_owned(),
                label: lbl.to_owned(),
                remap_ctrl_to_cmd: !is_term,
            });
            app.show_add_rule_modal = false;
        } else if !open {
            app.show_add_rule_modal = false;
        }
    }
}
