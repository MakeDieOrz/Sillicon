use eframe::egui;
use sillicon_bus::PriorityClass;

use crate::i18n::{I18n, Language};
use crate::session::ConsoleSharedSnapshot;
use crate::theme::{StudioPalette, pill_badge};
use crate::ui::SilliconConsoleApp;

pub fn render_contents(
    app: &mut SilliconConsoleApp,
    ui: &mut egui::Ui,
    pal: &StudioPalette,
    snap: &ConsoleSharedSnapshot,
    t: &I18n,
) {
    let is_zh = app.lang == Language::ZhCn;

    ui.horizontal_wrapped(|ui| {
        ui.heading(t.tel_heading);
        pill_badge(
            ui,
            &format!("{} ({} B)", t.tel_zero_copy_ok, snap.cpu_readback_bytes),
            pal.accent_emerald,
        );
        if snap.live_quic_rtt_ms > 0.0 {
            pill_badge(
                ui,
                &format!("{}: {:.2} ms", t.tel_live_rtt, snap.live_quic_rtt_ms),
                pal.accent_cyan,
            );
        }
        if ui.button(t.btn_inject_burst).clicked() {
            app.runtime.inject_test_p0_to_p3_burst();
        }
    });
    ui.add_space(8.0);

    ui.columns(2, |cols| {
        pal.card_frame().show(&mut cols[0], |ui| {
            ui.set_width(ui.available_width());
            ui.label(egui::RichText::new(t.tel_vram_card).size(15.5).strong());
            ui.label(
                egui::RichText::new(&snap.active_vram_handle)
                    .monospace()
                    .color(pal.accent_cyan),
            );
            ui.label(if is_zh {
                format!(
                    "SRTP 视频收包: {} | 丢包 NACK: {}",
                    snap.srtp_packets_received, snap.srtp_nack_count
                )
            } else {
                format!(
                    "SRTP Packets RX: {} | Missing NACKs: {}",
                    snap.srtp_packets_received, snap.srtp_nack_count
                )
            });
            ui.add_space(6.0);

            let (rect, _) = ui.allocate_exact_size(
                egui::vec2(ui.available_width().max(200.0), 90.0),
                egui::Sense::hover(),
            );
            let p = ui.painter_at(rect);
            p.rect_filled(rect, egui::CornerRadius::same(6), pal.bg_canvas);
            if snap.frame_times_ms.len() >= 2 {
                let max_ms = snap
                    .frame_times_ms
                    .iter()
                    .copied()
                    .fold(16.6_f32, f32::max);
                let n = snap.frame_times_ms.len() - 1;
                let pts: Vec<egui::Pos2> = snap
                    .frame_times_ms
                    .iter()
                    .enumerate()
                    .map(|(i, ms)| {
                        let x = rect.left() + (i as f32 / n as f32) * rect.width();
                        let y = rect.bottom() - ((*ms / max_ms).clamp(0.05, 0.95)) * rect.height();
                        egui::pos2(x, y)
                    })
                    .collect();
                p.add(egui::Shape::line(pts, egui::Stroke::new(2.0_f32, pal.accent_cyan)));
            }
            let last_ms = snap.frame_times_ms.back().copied().unwrap_or(0.0);
            ui.label(
                egui::RichText::new(if is_zh {
                    format!("最近帧解码耗时: {last_ms:.2} ms")
                } else {
                    format!("Latest Frame Time: {last_ms:.2} ms")
                })
                .small()
                .monospace()
                .color(pal.text_muted),
            );
        });

        pal.card_frame().show(&mut cols[1], |ui| {
            ui.set_width(ui.available_width());
            ui.label(egui::RichText::new(t.tel_quic_card).size(15.5).strong());
            let q = &snap.bus_telemetry;
            if is_zh {
                ui.label(format!("P0 实时键鼠/触控 (权重 255): {} 包 ({} 数据报)", q.p0_packets, q.datagrams_tx));
                ui.label(format!("P1 窗口槽位与热区 (权重 192): {} 包", q.p1_packets));
                ui.label(format!("P2 应用通知/剪贴板 (权重 96): {} 包", q.p2_packets));
                ui.label(format!("P3 后台大文件拖拽 (权重 16): {} 包", q.p3_packets));
            } else {
                ui.label(format!("P0 Realtime Input (wt=255): {} pkts ({} dgrams)", q.p0_packets, q.datagrams_tx));
                ui.label(format!("P1 Window & Posture (wt=192): {} pkts", q.p1_packets));
                ui.label(format!("P2 System Bridge (wt=96): {} pkts", q.p2_packets));
                ui.label(format!("P3 Bulk Background (wt=16): {} pkts", q.p3_packets));
            }
            ui.separator();
            ui.label(
                egui::RichText::new(format!("TX: {} B | RX: {} B", q.total_bytes_tx, q.total_bytes_rx))
                    .monospace()
                    .color(pal.accent_emerald),
            );
        });
    });

    ui.add_space(10.0);
    pal.card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new(t.tel_wire_log).size(15.5).strong());
            if ui
                .selectable_label(app.wire_log_priority_filter.is_none(), t.tel_filter_all)
                .clicked()
            {
                app.wire_log_priority_filter = None;
            }
            for (prio, lbl) in [
                (PriorityClass::P0RealtimeInput, "P0"),
                (PriorityClass::P1WindowState, "P1"),
                (PriorityClass::P2SystemBridge, "P2"),
                (PriorityClass::P3BulkBackground, "P3"),
            ] {
                if ui
                    .selectable_label(app.wire_log_priority_filter == Some(prio), lbl)
                    .clicked()
                {
                    app.wire_log_priority_filter = Some(prio);
                }
            }
        });
        ui.separator();
        egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
            for ev in &snap.wire_log {
                if let Some(f) = app.wire_log_priority_filter
                    && ev.priority != f
                {
                    continue;
                }
                let col = match ev.priority {
                    PriorityClass::P0RealtimeInput => pal.accent_rose,
                    PriorityClass::P1WindowState => pal.accent_cyan,
                    PriorityClass::P2SystemBridge => pal.accent_emerald,
                    PriorityClass::P3BulkBackground => pal.accent_amber,
                };
                ui.horizontal(|ui| {
                    pill_badge(ui, &format!("#{} {:?}", ev.seq, ev.priority), col);
                    ui.label(egui::RichText::new(&ev.summary).small().monospace());
                });
            }
        });
    });
}
