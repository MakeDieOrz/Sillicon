use eframe::egui;
use sillicon_wm::{
    FoldablePosture, LayoutSizeClass, ViewportCoordinator, ViewportMetrics,
};

use crate::i18n::{I18n, Language};
use crate::session::ConsoleSharedSnapshot;
use crate::theme::{StudioPalette, pill_badge};
use crate::ui::SilliconConsoleApp;

pub fn render_contents(
    app: &mut SilliconConsoleApp,
    ui: &mut egui::Ui,
    pal: &StudioPalette,
    _snap: &ConsoleSharedSnapshot,
    t: &I18n,
) {
    let is_zh = app.lang == Language::ZhCn;

    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.heading(t.topo_heading);
        ui.label(egui::RichText::new(t.topo_explain).small().color(pal.text_muted));
        ui.add_space(8.0);

        let assignments: Vec<_> = app.runtime.slot_manager.assignments().values().cloned().collect();
        ui.columns(2, |cols| {
            for display_id in 0..2u8 {
                let ui_col = &mut cols[display_id as usize];
                pal.card_frame().show(ui_col, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        egui::RichText::new(format!(
                            "{} #{} (3840 × 2160)",
                            t.topo_display_prefix,
                            display_id + 1
                        ))
                        .strong(),
                    );
                    let avail_w = ui.available_width().max(240.0);
                    let canvas_h = avail_w * (9.0 / 16.0);
                    let (rect, _) = ui.allocate_exact_size(
                        egui::vec2(avail_w, canvas_h),
                        egui::Sense::hover(),
                    );
                    let p = ui.painter_at(rect);
                    p.rect_filled(rect, egui::CornerRadius::same(6), pal.bg_canvas);
                    p.rect_stroke(
                        rect,
                        egui::CornerRadius::same(6),
                        egui::Stroke::new(1.0_f32, pal.border_subtle),
                        egui::StrokeKind::Inside,
                    );

                    let mid_x = rect.center().x;
                    let mid_y = rect.center().y;
                    p.line_segment(
                        [egui::pos2(mid_x, rect.top()), egui::pos2(mid_x, rect.bottom())],
                        egui::Stroke::new(2.0_f32, pal.accent_amber.linear_multiply(0.35)),
                    );
                    p.line_segment(
                        [egui::pos2(rect.left(), mid_y), egui::pos2(rect.right(), mid_y)],
                        egui::Stroke::new(2.0_f32, pal.accent_amber.linear_multiply(0.35)),
                    );

                    for slot in assignments
                        .iter()
                        .filter(|s| s.virtual_display_id == display_id)
                    {
                        let sr = egui::Rect::from_min_max(
                            egui::pos2(
                                rect.left() + slot.uv_crop.u_min * rect.width(),
                                rect.top() + slot.uv_crop.v_min * rect.height(),
                            ),
                            egui::pos2(
                                rect.left() + slot.uv_crop.u_max * rect.width(),
                                rect.top() + slot.uv_crop.v_max * rect.height(),
                            ),
                        )
                        .shrink(3.0);

                        let fill = if slot.scale_factor == 2 {
                            pal.accent_emerald.linear_multiply(0.22)
                        } else {
                            pal.accent_amber.linear_multiply(0.22)
                        };
                        let stroke = if slot.scale_factor == 2 {
                            pal.accent_emerald
                        } else {
                            pal.accent_amber
                        };
                        p.rect_filled(sr, egui::CornerRadius::same(5), fill);
                        p.rect_stroke(
                            sr,
                            egui::CornerRadius::same(5),
                            egui::Stroke::new(1.5_f32, stroke),
                            egui::StrokeKind::Inside,
                        );
                        let win_title = app
                            .runtime
                            .windows
                            .iter()
                            .find(|w| w.window_id == slot.window_id)
                            .map(|w| w.title.as_str())
                            .unwrap_or("App");
                        p.text(
                            sr.left_top() + egui::vec2(8.0, 8.0),
                            egui::Align2::LEFT_TOP,
                            format!(
                                "#{} {win_title}\n@{}x",
                                slot.slot_index + 1,
                                slot.scale_factor,
                            ),
                            egui::FontId::proportional(11.0),
                            pal.text_primary,
                        );
                    }

                    for (pid, parent_id, uv) in &app.runtime.overflow_popups {
                        if assignments
                            .iter()
                            .any(|s| s.window_id == *parent_id && s.virtual_display_id == display_id)
                        {
                            let pr = egui::Rect::from_min_max(
                                egui::pos2(
                                    rect.left() + (uv.u_max - 0.18).max(0.0) * rect.width(),
                                    rect.top() + (uv.v_max - 0.25).max(0.0) * rect.height(),
                                ),
                                egui::pos2(
                                    rect.left() + uv.u_max * rect.width(),
                                    rect.top() + uv.v_max * rect.height(),
                                ),
                            );
                            p.rect_filled(
                                pr,
                                egui::CornerRadius::same(4),
                                pal.accent_rose.linear_multiply(0.28),
                            );
                            p.rect_stroke(
                                pr,
                                egui::CornerRadius::same(4),
                                egui::Stroke::new(1.5_f32, pal.accent_rose),
                                egui::StrokeKind::Inside,
                            );
                            p.text(
                                pr.center(),
                                egui::Align2::CENTER_CENTER,
                                format!("Popup #{pid}"),
                                egui::FontId::proportional(10.0),
                                pal.text_primary,
                            );
                        }
                    }
                });
            }
        });

        ui.add_space(10.0);
        pal.card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let sel_win = app
                .selected_window_id
                .and_then(|id| app.runtime.windows.iter().find(|w| w.window_id == id))
                .or_else(|| app.runtime.windows.first());
            ui.heading(t.topo_52pt_heading);
            ui.label(egui::RichText::new(t.topo_52pt_explain).small().color(pal.text_muted));
            if let Some(w) = sel_win {
                let bar_w = ui.available_width().max(400.0);
                let (rect, _) = ui.allocate_exact_size(egui::vec2(bar_w, 52.0), egui::Sense::hover());
                let p = ui.painter_at(rect);
                p.rect_filled(rect, egui::CornerRadius::same(6), pal.accent_emerald.linear_multiply(0.18));
                p.rect_stroke(
                    rect,
                    egui::CornerRadius::same(6),
                    egui::Stroke::new(1.0_f32, pal.accent_emerald),
                    egui::StrokeKind::Inside,
                );
                let scale_x = rect.width() / w.bounds_pt.width.max(900.0);
                for hr in &w.hit_rects {
                    let hr_rect = egui::Rect::from_min_size(
                        egui::pos2(rect.left() + hr.rect_pt.x * scale_x, rect.top() + hr.rect_pt.y),
                        egui::vec2(hr.rect_pt.width * scale_x, hr.rect_pt.height),
                    );
                    p.rect_filled(hr_rect, egui::CornerRadius::same(4), pal.accent_cyan.linear_multiply(0.35));
                    p.rect_stroke(
                        hr_rect,
                        egui::CornerRadius::same(4),
                        egui::Stroke::new(1.2_f32, pal.accent_cyan),
                        egui::StrokeKind::Inside,
                    );
                    p.text(
                        hr_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        &hr.role_tag,
                        egui::FontId::monospace(10.0),
                        pal.text_primary,
                    );
                }
            }
        });

        ui.add_space(10.0);
        ui.collapsing(t.topo_advanced_lab, |ui| {
            pal.card_frame().show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(if is_zh { "模拟应用标题:" } else { "Title:" });
                    ui.add(egui::TextEdit::singleline(&mut app.new_window_title).desired_width(170.0));
                    ui.label("Bundle ID:");
                    ui.add(egui::TextEdit::singleline(&mut app.new_window_bundle).desired_width(150.0));
                    if ui.button(t.btn_add_sim_window).clicked() {
                        let title = app.new_window_title.clone();
                        let b = app.new_window_bundle.clone();
                        app.runtime.add_managed_window(&b, &title);
                    }
                    if let Some(first_wid) = app.runtime.windows.first().map(|w| w.window_id)
                        && ui.button(t.btn_add_overflow_popup).clicked()
                    {
                        app.runtime.spawn_overflow_popup(first_wid);
                    }
                });
            });

            ui.add_space(8.0);
            pal.card_frame().show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.heading(t.duo_lab_heading);
                    pill_badge(ui, "80ms Debounce", pal.accent_cyan);
                });
                ui.label(egui::RichText::new(t.duo_lab_note).small().color(pal.text_muted));
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.button(if is_zh { "外屏 (466×678)" } else { "Outer Cover (466×678)" }).clicked() {
                        app.runtime.trigger_viewport_change(ViewportMetrics {
                            width_pt: 466.0,
                            height_pt: 678.0,
                            scale_factor: 3.0,
                            horizontal_size_class: LayoutSizeClass::Compact,
                            vertical_size_class: LayoutSizeClass::Regular,
                            posture: FoldablePosture::OuterCoverCompact,
                            hinge_reserved_region: None,
                            remote_app_min_width_pt: Some(640.0),
                        });
                    }
                    if ui.button(if is_zh { "展开内屏 (951×669 @3x)" } else { "Unfolded Inner (951×669 @3x)" }).clicked() {
                        app.runtime.trigger_viewport_change(ViewportMetrics {
                            width_pt: 951.0,
                            height_pt: 669.0,
                            scale_factor: 3.0,
                            horizontal_size_class: LayoutSizeClass::Regular,
                            vertical_size_class: LayoutSizeClass::Regular,
                            posture: FoldablePosture::FlatUnfolded,
                            hinge_reserved_region: None,
                            remote_app_min_width_pt: Some(640.0),
                        });
                    }
                    if ui.button(if is_zh { "半折悬停 (110° 笔记本模式)" } else { "Half-Fold (110° Clamshell)" }).clicked() {
                        app.runtime.trigger_viewport_change(ViewportMetrics {
                            width_pt: 669.0,
                            height_pt: 951.0,
                            scale_factor: 3.0,
                            horizontal_size_class: LayoutSizeClass::Regular,
                            vertical_size_class: LayoutSizeClass::Regular,
                            posture: FoldablePosture::HalfFoldedHover {
                                hinge_angle_deg: 110.0,
                            },
                            hinge_reserved_region: Some(sillicon_wm::RectPt {
                                x: 0.0,
                                y: 465.0,
                                width: 669.0,
                                height: 20.0,
                            }),
                            remote_app_min_width_pt: Some(640.0),
                        });
                    }
                });

                let mut angle = match app.runtime.viewport_metrics.posture {
                    FoldablePosture::HalfFoldedHover { hinge_angle_deg } => hinge_angle_deg,
                    _ => 180.0,
                };
                if ui
                    .add(egui::Slider::new(&mut angle, 80.0..=180.0).text(if is_zh { "铰链角度 (°)" } else { "Hinge Angle (°)" }))
                    .changed()
                {
                    let mut m = app.runtime.viewport_metrics.clone();
                    m.posture = if (90.0..=130.0).contains(&angle) {
                        FoldablePosture::HalfFoldedHover {
                            hinge_angle_deg: angle,
                        }
                    } else {
                        FoldablePosture::FlatUnfolded
                    };
                    app.runtime.trigger_viewport_change(m);
                }

                let _ = ViewportCoordinator::derive_layout(&app.runtime.viewport_metrics);
                ui.label(
                    egui::RichText::new(format!("{:?}", app.runtime.derived_viewport_layout))
                        .small()
                        .monospace()
                        .color(if app.runtime.viewport_debounce_pending {
                            pal.accent_amber
                        } else {
                            pal.accent_emerald
                        }),
                );
            });
        });
    });
}
