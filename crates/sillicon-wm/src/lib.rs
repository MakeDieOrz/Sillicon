//! `sillicon-wm`: Window Orchestration State Machine & Viewport Coordinator.
//!
//! Responsibilities:
//! 1. **HiDPI 4-Slot / Standard 8-Slot Allocation (`SlotManager`)**:
//!    - On-demand virtual display activation (`1..=2` -> 1x 4K `@2x`, `3..=4` -> 2x 4K `@2x`).
//!    - Hysteresis scale switching: demotes to `2x 4K @1x` (up to 8 slots) when opening the
//!      5th `AXStandardWindow`, and only restores `@2x` HiDPI once count drops to `<= 3`.
//!    - Popup exemption (`AXSheet`, context menus, popovers never consume top-level slots).
//!    - Track B `Paravirt` single-canvas lock (1080p/1440p, hard max 4 slots).
//! 2. **Mobile, Tablet & iPhone Duo Viewport Coordinator (`ViewportCoordinator`)**:
//!    - **Hard Redline #4**: Zero reliance on `UIDevice.userInterfaceIdiom`.
//!    - Driven strictly by live viewport geometry, Size Classes, hinge posture angle
//!      (`90°..=130°` Laptop split mode), `reservedRegions`, and `80ms` fold debounce.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const VIRTUAL_DISPLAY_4K_WIDTH_PX: u32 = 3840;
pub const VIRTUAL_DISPLAY_4K_HEIGHT_PX: u32 = 2160;
pub const CENTRAL_ISOLATION_GUTTER_PX: u32 = 64;
pub const HOST_GESTURE_GUARD_INSET_PT: f32 = 16.0;
pub const FOLDABLE_POSTURE_DEBOUNCE_MS: u64 = 80;
pub const SLAB_PHONE_LANDSCAPE_MIN_WIDTH_PT: f32 = 840.0;

pub type MacWindowId = u64;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum WmError {
    #[error("maximum standard window slot capacity ({max_slots}) exhausted")]
    SlotCapacityExhausted { max_slots: usize },
    #[error("parent window {0} not registered for auxiliary surface")]
    UnknownParentWindow(MacWindowId),
}

/// Normalized `[0.0, 1.0]` UV crop rectangle sampled by per-window SwapChain pixel shaders.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UvRect {
    pub u_min: f32,
    pub v_min: f32,
    pub u_max: f32,
    pub v_max: f32,
}

impl UvRect {
    pub fn contains_rect(&self, other: &UvRect) -> bool {
        other.u_min >= self.u_min
            && other.v_min >= self.v_min
            && other.u_max <= self.u_max
            && other.v_max <= self.v_max
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RectPt {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl RectPt {
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= (self.x + self.width) && py >= self.y && py <= (self.y + self.height)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SurfaceRole {
    /// Top-level `AXStandardWindow` counted against the 4/8 slot quota.
    StandardWindow,
    /// Exempt auxiliary surfaces that never consume top-level slots.
    ContextMenu { parent: MacWindowId },
    ModalSheet { parent: MacWindowId },
    Popover { parent: MacWindowId },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DisplayTopologyMode {
    /// 0 top-level windows open.
    Idle,
    /// 1..=2 windows: 1 virtual 4K display in `@2x` HiDPI Retina mode.
    SingleDisplayHiDpi,
    /// 3..=4 windows (or hysteresis recovery `== 3`): 2 virtual 4K displays in `@2x` HiDPI.
    DualDisplayHiDpi,
    /// 5..=8 windows (held at 4 via hysteresis until `<= 3`): 2 virtual 4K displays in `@1x`.
    DualDisplayStandard1x,
    /// Track B `Paravirt` Reims vGPU: locked to 1x 1080p/1440p standard canvas, max 4 slots.
    ParavirtSingleCanvas { width_px: u32, height_px: u32 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SlotAssignment {
    pub window_id: MacWindowId,
    pub slot_index: u8,
    pub virtual_display_id: u8,
    pub scale_factor: u8,
    pub uv_crop: UvRect,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum WmNotification {
    /// Emitted when opening the 5th window triggers `@2x -> @1x` standard density demotion.
    DemotedToStandard1x { active_windows: usize },
    /// Emitted when window count drops to `<= 3` and crisp `@2x` HiDPI is restored.
    RestoredToHiDpi2x { active_windows: usize },
    /// Emitted when an auxiliary menu/popup overflows its parent window's UV crop box,
    /// instructing `sillicon-desktop-shell` to spawn a topmost transparent popup layer.
    SpawnOverflowPopupLayer {
        popup_id: MacWindowId,
        parent_id: MacWindowId,
    },
}

/// Deterministic 4/8 slot state machine with hysteresis scale protection.
#[derive(Debug, Clone)]
pub struct SlotManager {
    paravirt_canvas: Option<(u32, u32)>,
    mode: DisplayTopologyMode,
    standard_windows: BTreeMap<MacWindowId, SlotAssignment>,
    exempt_overlays: BTreeMap<MacWindowId, (MacWindowId, UvRect)>,
}

impl SlotManager {
    pub fn new_standard() -> Self {
        Self {
            paravirt_canvas: None,
            mode: DisplayTopologyMode::Idle,
            standard_windows: BTreeMap::new(),
            exempt_overlays: BTreeMap::new(),
        }
    }

    pub fn new_paravirt_locked(width_px: u32, height_px: u32) -> Self {
        Self {
            paravirt_canvas: Some((width_px, height_px)),
            mode: DisplayTopologyMode::ParavirtSingleCanvas {
                width_px,
                height_px,
            },
            standard_windows: BTreeMap::new(),
            exempt_overlays: BTreeMap::new(),
        }
    }

    pub fn mode(&self) -> DisplayTopologyMode {
        self.mode
    }

    pub fn active_standard_window_count(&self) -> usize {
        self.standard_windows.len()
    }

    pub fn max_slots(&self) -> usize {
        if self.paravirt_canvas.is_some() { 4 } else { 8 }
    }

    pub fn assignments(&self) -> &BTreeMap<MacWindowId, SlotAssignment> {
        &self.standard_windows
    }

    /// Registers a window or popup surface, recomputing topology & UV slots if needed.
    pub fn upsert_surface(
        &mut self,
        id: MacWindowId,
        role: SurfaceRole,
        overlay_uv: Option<UvRect>,
    ) -> Result<Vec<WmNotification>, WmError> {
        let mut notes = Vec::new();

        match role {
            SurfaceRole::StandardWindow => {
                if !self.standard_windows.contains_key(&id)
                    && self.standard_windows.len() >= self.max_slots()
                {
                    return Err(WmError::SlotCapacityExhausted {
                        max_slots: self.max_slots(),
                    });
                }
                // Insert placeholder and rebalance all slots deterministically
                self.standard_windows.entry(id).or_insert(SlotAssignment {
                    window_id: id,
                    slot_index: 0,
                    virtual_display_id: 0,
                    scale_factor: 2,
                    uv_crop: UvRect {
                        u_min: 0.0,
                        v_min: 0.0,
                        u_max: 0.5,
                        v_max: 0.5,
                    },
                });
                if let Some(note) = self.reconcile_mode_and_slots() {
                    notes.push(note);
                }
            }
            SurfaceRole::ContextMenu { parent }
            | SurfaceRole::ModalSheet { parent }
            | SurfaceRole::Popover { parent } => {
                let Some(parent_slot) = self.standard_windows.get(&parent) else {
                    return Err(WmError::UnknownParentWindow(parent));
                };
                let uv = overlay_uv.unwrap_or(parent_slot.uv_crop);
                if !parent_slot.uv_crop.contains_rect(&uv) {
                    notes.push(WmNotification::SpawnOverflowPopupLayer {
                        popup_id: id,
                        parent_id: parent,
                    });
                }
                self.exempt_overlays.insert(id, (parent, uv));
            }
        }

        Ok(notes)
    }

    pub fn remove_surface(&mut self, id: MacWindowId) -> Option<WmNotification> {
        if self.exempt_overlays.remove(&id).is_some() {
            return None;
        }
        if self.standard_windows.remove(&id).is_some() {
            // Also prune orphan overlays attached to this standard window
            self.exempt_overlays.retain(|_, (parent, _)| *parent != id);
            return self.reconcile_mode_and_slots();
        }
        None
    }

    fn reconcile_mode_and_slots(&mut self) -> Option<WmNotification> {
        let count = self.standard_windows.len();
        let prev_mode = self.mode;

        if let Some((width_px, height_px)) = self.paravirt_canvas {
            self.mode = DisplayTopologyMode::ParavirtSingleCanvas {
                width_px,
                height_px,
            };
            self.assign_quadrant_uvs(1, count.max(1));
            return None;
        }

        let next_mode = match (prev_mode, count) {
            (_, 0) => DisplayTopologyMode::Idle,
            (DisplayTopologyMode::DualDisplayStandard1x, 4) => {
                // Hysteresis hold: remain in @1x at 4 windows until count drops to <= 3
                DisplayTopologyMode::DualDisplayStandard1x
            }
            (_, 1..=2) => DisplayTopologyMode::SingleDisplayHiDpi,
            (_, 3) => DisplayTopologyMode::DualDisplayHiDpi,
            (_, 4) => DisplayTopologyMode::DualDisplayHiDpi,
            (_, 5..=8) => DisplayTopologyMode::DualDisplayStandard1x,
            _ => DisplayTopologyMode::DualDisplayStandard1x,
        };

        self.mode = next_mode;

        let scale_factor = match next_mode {
            DisplayTopologyMode::DualDisplayStandard1x => 1,
            _ => 2,
        };
        let slots_per_display = if scale_factor == 2 { 2 } else { 4 };
        self.assign_quadrant_uvs(scale_factor, slots_per_display);

        if prev_mode != DisplayTopologyMode::DualDisplayStandard1x
            && next_mode == DisplayTopologyMode::DualDisplayStandard1x
        {
            Some(WmNotification::DemotedToStandard1x {
                active_windows: count,
            })
        } else if prev_mode == DisplayTopologyMode::DualDisplayStandard1x
            && matches!(
                next_mode,
                DisplayTopologyMode::DualDisplayHiDpi | DisplayTopologyMode::SingleDisplayHiDpi
            )
        {
            Some(WmNotification::RestoredToHiDpi2x {
                active_windows: count,
            })
        } else {
            None
        }
    }

    /// Pins slots to the outer corners of each virtual canvas with a central isolation gutter.
    fn assign_quadrant_uvs(&mut self, scale_factor: u8, slots_per_display: usize) {
        let half_gutter_u =
            (CENTRAL_ISOLATION_GUTTER_PX as f32 * 0.5) / VIRTUAL_DISPLAY_4K_WIDTH_PX as f32;
        let half_gutter_v =
            (CENTRAL_ISOLATION_GUTTER_PX as f32 * 0.5) / VIRTUAL_DISPLAY_4K_HEIGHT_PX as f32;

        for (idx, slot) in self.standard_windows.values_mut().enumerate() {
            let display_id = (idx / slots_per_display) as u8;
            let local_idx = idx % slots_per_display;

            let uv_crop = if slots_per_display <= 2 {
                // 2 side-by-side HiDPI slots pinned to outer left/right edges
                if local_idx == 0 {
                    UvRect {
                        u_min: 0.0,
                        v_min: 0.0,
                        u_max: 0.5 - half_gutter_u,
                        v_max: 1.0,
                    }
                } else {
                    UvRect {
                        u_min: 0.5 + half_gutter_u,
                        v_min: 0.0,
                        u_max: 1.0,
                        v_max: 1.0,
                    }
                }
            } else {
                // 4 corner-pinned quadrant slots with central isolation cross-gutter
                let col = local_idx % 2;
                let row = local_idx / 2;
                let (u_min, u_max) = if col == 0 {
                    (0.0, 0.5 - half_gutter_u)
                } else {
                    (0.5 + half_gutter_u, 1.0)
                };
                let (v_min, v_max) = if row == 0 {
                    (0.0, 0.5 - half_gutter_v)
                } else {
                    (0.5 + half_gutter_v, 1.0)
                };
                UvRect {
                    u_min,
                    v_min,
                    u_max,
                    v_max,
                }
            };

            slot.slot_index = idx as u8;
            slot.virtual_display_id = display_id;
            slot.scale_factor = scale_factor;
            slot.uv_crop = uv_crop;
        }
    }
}

/* ========================================================================== *
 * Mobile, Tablet & iPhone Duo Viewport Coordinator (Redline #4 Compliant)    *
 * ========================================================================== */

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LayoutSizeClass {
    Compact,
    Regular,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum FoldablePosture {
    /// Standard flat slab, tablet, or fully unfolded inner display (~180°).
    FlatUnfolded,
    /// Outer cover screen while folded closed (e.g., iPhone Duo `466 × 678 pt`).
    OuterCoverCompact,
    /// Half-folded tabletop posture (`90°..=130°` triggers Laptop Clamshell Split Mode).
    HalfFoldedHover { hinge_angle_deg: f32 },
}

/// Device-agnostic viewport geometry. Intentionally omits `userInterfaceIdiom` per Redline #4!
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ViewportMetrics {
    pub width_pt: f32,
    pub height_pt: f32,
    pub scale_factor: f32,
    pub horizontal_size_class: LayoutSizeClass,
    pub vertical_size_class: LayoutSizeClass,
    pub posture: FoldablePosture,
    /// Hinge/crease occlusion rect from iOS 27 `reservedRegions` or Android `FoldingFeature`.
    pub hinge_reserved_region: Option<RectPt>,
    pub remote_app_min_width_pt: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum DerivedViewportLayout {
    /// Multi-pane / large regular canvas (iPad Stage Manager, Android Freeform, or
    /// iPhone Duo unfolded inner `951 × 669 pt @3x` `.regular × .regular`).
    RegularDesktopCanvas {
        usable_width_pt: f32,
        usable_height_pt: f32,
        supports_dual_slot_side_by_side: bool,
    },
    /// Foldable `90°..=130°` Laptop Clamshell Mode: top Mac window + bottom virtual Mac trackpad.
    LaptopClamshellSplit {
        top_app_viewport: RectPt,
        bottom_trackpad_deck: RectPt,
    },
    /// Outer cover or narrow compact single window with automatic Mac sidebar collapse hint.
    CompactNarrowDirect {
        usable_width_pt: f32,
        usable_height_pt: f32,
        auto_collapse_mac_sidebar: bool,
    },
    /// Portrait phone fallback when remote app's `AXMinimumSize.width` exceeds narrow screen.
    PortraitHeightFitHorizontalPan {
        virtual_width_pt: f32,
        usable_height_pt: f32,
    },
}

#[derive(Debug, Clone)]
pub struct ViewportCoordinator {
    last_committed: Option<ViewportMetrics>,
    pending_transition: Option<(u64, ViewportMetrics)>,
}

impl Default for ViewportCoordinator {
    fn default() -> Self {
        Self::new()
    }
}

impl ViewportCoordinator {
    pub fn new() -> Self {
        Self {
            last_committed: None,
            pending_transition: None,
        }
    }

    /// Computes layout purely from geometry, Size Classes, posture, and `reservedRegions`.
    pub fn derive_layout(metrics: &ViewportMetrics) -> DerivedViewportLayout {
        let guard = HOST_GESTURE_GUARD_INSET_PT * 2.0;
        let usable_w = (metrics.width_pt - guard).max(320.0);
        let usable_h = (metrics.height_pt - guard).max(240.0);

        // 1. Half-folded tabletop posture (90°..=130°) -> Laptop Clamshell Split
        if let FoldablePosture::HalfFoldedHover { hinge_angle_deg } = metrics.posture
            && (90.0..=130.0).contains(&hinge_angle_deg)
        {
            let split_y = metrics
                .hinge_reserved_region
                .map(|r| r.y)
                .unwrap_or(metrics.height_pt * 0.5);
            let crease_h = metrics
                .hinge_reserved_region
                .map(|r| r.height)
                .unwrap_or(0.0);

            return DerivedViewportLayout::LaptopClamshellSplit {
                top_app_viewport: RectPt {
                    x: HOST_GESTURE_GUARD_INSET_PT,
                    y: HOST_GESTURE_GUARD_INSET_PT,
                    width: usable_w,
                    height: (split_y - HOST_GESTURE_GUARD_INSET_PT).max(120.0),
                },
                bottom_trackpad_deck: RectPt {
                    x: HOST_GESTURE_GUARD_INSET_PT,
                    y: split_y + crease_h,
                    width: usable_w,
                    height: (metrics.height_pt
                        - (split_y + crease_h)
                        - HOST_GESTURE_GUARD_INSET_PT)
                        .max(120.0),
                },
            };
        }

        // 2. Outer cover folded posture (e.g. iPhone Duo 466x678pt) -> Compact + collapse sidebar
        if metrics.posture == FoldablePosture::OuterCoverCompact {
            return DerivedViewportLayout::CompactNarrowDirect {
                usable_width_pt: usable_w,
                usable_height_pt: usable_h,
                auto_collapse_mac_sidebar: true,
            };
        }

        // 3. Regular x Regular viewport (includes iPhone Duo unfolded inner 951x669pt @3x
        //    AND iPad / Android Tablet — WITHOUT checking userInterfaceIdiom!)
        if metrics.horizontal_size_class == LayoutSizeClass::Regular
            && metrics.vertical_size_class == LayoutSizeClass::Regular
        {
            return DerivedViewportLayout::RegularDesktopCanvas {
                usable_width_pt: usable_w,
                usable_height_pt: usable_h,
                supports_dual_slot_side_by_side: usable_w >= 860.0,
            };
        }

        // 4. Slab phone landscape: enforce >= 840pt logical width floor
        if metrics.width_pt > metrics.height_pt {
            return DerivedViewportLayout::CompactNarrowDirect {
                usable_width_pt: usable_w.max(SLAB_PHONE_LANDSCAPE_MIN_WIDTH_PT),
                usable_height_pt: usable_h,
                auto_collapse_mac_sidebar: false,
            };
        }

        // 5. Slab phone portrait: split between Narrow Direct vs Height-Fit + Horizontal Pan
        if let Some(min_w) = metrics.remote_app_min_width_pt
            && min_w > usable_w
        {
            return DerivedViewportLayout::PortraitHeightFitHorizontalPan {
                virtual_width_pt: min_w,
                usable_height_pt: usable_h,
            };
        }

        DerivedViewportLayout::CompactNarrowDirect {
            usable_width_pt: usable_w,
            usable_height_pt: usable_h,
            auto_collapse_mac_sidebar: true,
        }
    }

    /// Handles fold/unfold transitions with an `80ms` debounce so local rendering scales
    /// existing GPU textures seamlessly without tearing down or spamming remote re-layouts.
    pub fn on_viewport_changed(
        &mut self,
        now_ms: u64,
        metrics: ViewportMetrics,
    ) -> Option<DerivedViewportLayout> {
        if self.last_committed.is_none() {
            let layout = Self::derive_layout(&metrics);
            self.last_committed = Some(metrics);
            return Some(layout);
        }
        self.pending_transition = Some((now_ms, metrics));
        None
    }

    pub fn poll_debounced(&mut self, now_ms: u64) -> Option<DerivedViewportLayout> {
        let (armed_at_ms, _) = self.pending_transition.as_ref()?;
        if now_ms.saturating_sub(*armed_at_ms) >= FOLDABLE_POSTURE_DEBOUNCE_MS {
            let (_, metrics) = self.pending_transition.take()?;
            let layout = Self::derive_layout(&metrics);
            self.last_committed = Some(metrics);
            Some(layout)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_manager_hysteresis_and_popup_exemption() {
        let mut wm = SlotManager::new_standard();
        assert_eq!(wm.mode(), DisplayTopologyMode::Idle);

        // 1..=2 windows -> SingleDisplayHiDpi
        wm.upsert_surface(101, SurfaceRole::StandardWindow, None).unwrap();
        wm.upsert_surface(102, SurfaceRole::StandardWindow, None).unwrap();
        assert_eq!(wm.mode(), DisplayTopologyMode::SingleDisplayHiDpi);

        // 3..=4 windows -> DualDisplayHiDpi
        wm.upsert_surface(103, SurfaceRole::StandardWindow, None).unwrap();
        wm.upsert_surface(104, SurfaceRole::StandardWindow, None).unwrap();
        assert_eq!(wm.mode(), DisplayTopologyMode::DualDisplayHiDpi);

        // Exempt context menu overflowing parent slot triggers overflow popup, NOT @1x demotion!
        let popup_notes = wm
            .upsert_surface(
                9001,
                SurfaceRole::ContextMenu { parent: 101 },
                Some(UvRect {
                    u_min: 0.0,
                    v_min: 0.0,
                    u_max: 0.75,
                    v_max: 0.75,
                }),
            )
            .unwrap();
        assert_eq!(wm.mode(), DisplayTopologyMode::DualDisplayHiDpi);
        assert_eq!(
            popup_notes,
            vec![WmNotification::SpawnOverflowPopupLayer {
                popup_id: 9001,
                parent_id: 101
            }]
        );

        // 5th standard window -> Demote to DualDisplayStandard1x
        let notes_5 = wm
            .upsert_surface(105, SurfaceRole::StandardWindow, None)
            .unwrap();
        assert_eq!(wm.mode(), DisplayTopologyMode::DualDisplayStandard1x);
        assert_eq!(
            notes_5,
            vec![WmNotification::DemotedToStandard1x { active_windows: 5 }]
        );

        // Closing down to 4 windows -> Hysteresis keeps DualDisplayStandard1x!
        assert_eq!(wm.remove_surface(105), None);
        assert_eq!(wm.mode(), DisplayTopologyMode::DualDisplayStandard1x);

        // Closing down to 3 windows -> Restores DualDisplayHiDpi (@2x)!
        assert_eq!(
            wm.remove_surface(104),
            Some(WmNotification::RestoredToHiDpi2x { active_windows: 3 })
        );
        assert_eq!(wm.mode(), DisplayTopologyMode::DualDisplayHiDpi);
    }

    #[test]
    fn iphone_duo_postures_and_80ms_debounce() {
        let mut coord = ViewportCoordinator::new();

        // Outer cover: 466 x 678 pt
        let cover = ViewportMetrics {
            width_pt: 466.0,
            height_pt: 678.0,
            scale_factor: 3.0,
            horizontal_size_class: LayoutSizeClass::Compact,
            vertical_size_class: LayoutSizeClass::Regular,
            posture: FoldablePosture::OuterCoverCompact,
            hinge_reserved_region: None,
            remote_app_min_width_pt: None,
        };
        let initial = coord.on_viewport_changed(1000, cover).unwrap();
        assert!(matches!(
            initial,
            DerivedViewportLayout::CompactNarrowDirect {
                auto_collapse_mac_sidebar: true,
                ..
            }
        ));

        // Unfold to inner screen: 951 x 669 pt @3x (.regular x .regular)
        let inner = ViewportMetrics {
            width_pt: 951.0,
            height_pt: 669.0,
            scale_factor: 3.0,
            horizontal_size_class: LayoutSizeClass::Regular,
            vertical_size_class: LayoutSizeClass::Regular,
            posture: FoldablePosture::FlatUnfolded,
            hinge_reserved_region: None,
            remote_app_min_width_pt: None,
        };
        assert!(coord.on_viewport_changed(1010, inner).is_none());
        assert!(coord.poll_debounced(1050).is_none()); // 40ms < 80ms debounce
        let committed = coord.poll_debounced(1090).unwrap(); // 80ms elapsed!
        assert!(matches!(
            committed,
            DerivedViewportLayout::RegularDesktopCanvas {
                supports_dual_slot_side_by_side: true,
                ..
            }
        ));

        // Half-folded 110° -> Laptop Clamshell Split Mode
        let laptop = ViewportMetrics {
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
            remote_app_min_width_pt: None,
        };
        assert!(matches!(
            ViewportCoordinator::derive_layout(&laptop),
            DerivedViewportLayout::LaptopClamshellSplit { .. }
        ));
    }
}
