//! `sillicon-desktop-shell`: Native Borderless Multi-Window & Zero-Copy SwapChain Engine.
//!
//! Enforces Hard Redline #2 (Zero-Copy VRAM Pipeline):
//! - Wraps hardware-decoded GPU textures (`GpuSurfaceHandle`) directly from `sillicon-native-codec`
//!   without any `GPU -> CPU` system RAM pixel readback.
//! - Each native window (`Win32 HWND` with `DWMWCP_ROUND` / `macOS NSWindow` with `CAMetalLayer`)
//!   samples its assigned sub-rectangle of the shared virtual display texture via `UvCropUniforms`.
//! - Resolves `WM_NCHITTEST` locally in `0ms` using `SilliconAgent`'s `52pt` interactive hit-rect
//!   table (`HTCLIENT` on toolbar controls vs `HTCAPTION` on blank chrome for native Win11 Snap).

pub mod native_bridge;

use core::ffi::c_void;

use serde::{Deserialize, Serialize};
use sillicon_bus::InteractiveHitRect;
use sillicon_native_codec::{
    sillicon_chroma_format_t, sillicon_gpu_surface_desc_t, sillicon_surface_backend_t,
    sillicon_surface_release_fn,
};
use sillicon_wm::{MacWindowId, RectPt, UvRect};
use thiserror::Error;

pub use native_bridge::{
    LocalClipboardSnapshot, NativeDesktopShell, NativeInputKind, NativeShellInputEvent,
    poll_local_clipboard, set_local_clipboard_png, set_local_clipboard_text,
};

pub const UNIFIED_MAC_TITLEBAR_HEIGHT_PT: f32 = 52.0;
pub const RESIZE_BORDER_THICKNESS_PT: f32 = 6.0;

#[derive(Debug, Error)]
pub enum ShellError {
    #[error("unsupported or empty GPU surface backend: {0:?}")]
    UnsupportedSurfaceBackend(sillicon_surface_backend_t),
    #[error("null native GPU handle inside zero-copy surface descriptor")]
    NullGpuSurfaceHandle,
    #[error("window {0} does not exist in desktop shell")]
    WindowNotFound(MacWindowId),
    #[error("failed to initialize native GPU desktop shell")]
    NativeInitFailed,
    #[error("native shell call failed with code {0}")]
    NativeCallFailed(i32),
}

/// Cross-platform zero-copy GPU texture handle residing strictly in VRAM / unified GPU memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuSurfaceHandle {
    WinDxgiSharedHandle { nt_handle_bits: usize },
    AppleIoSurface {
        iosurface_id: u32,
        cv_pixel_buffer_bits: usize,
    },
    AndroidHardwareBuffer { ahardwarebuffer_bits: usize },
}

impl GpuSurfaceHandle {
    /// Extracts a typed zero-copy handle from the C11 `sillicon_gpu_surface_desc_t`.
    ///
    /// # Safety
    /// `desc` must have its `handle` union initialized matching `desc.backend`.
    pub unsafe fn from_raw_desc(desc: &sillicon_gpu_surface_desc_t) -> Result<Self, ShellError> {
        match desc.backend {
            sillicon_surface_backend_t::SILLICON_SURFACE_BACKEND_WIN_DXGI_SHARED_HANDLE => {
                // SAFETY: `desc.backend` tags the `win_dxgi_shared_handle` union arm.
                let ptr = unsafe { desc.handle.win_dxgi_shared_handle };
                if ptr.is_null() && desc.release_ctx.is_null() {
                    return Err(ShellError::NullGpuSurfaceHandle);
                }
                Ok(Self::WinDxgiSharedHandle {
                    nt_handle_bits: ptr as usize,
                })
            }
            sillicon_surface_backend_t::SILLICON_SURFACE_BACKEND_APPLE_IOSURFACE => {
                // SAFETY: `desc.backend` tags the `apple_iosurface` union arm.
                let apple = unsafe { desc.handle.apple_iosurface };
                if apple.iosurface_id == 0 && apple.cv_pixel_buffer_ref.is_null() {
                    return Err(ShellError::NullGpuSurfaceHandle);
                }
                Ok(Self::AppleIoSurface {
                    iosurface_id: apple.iosurface_id,
                    cv_pixel_buffer_bits: apple.cv_pixel_buffer_ref as usize,
                })
            }
            sillicon_surface_backend_t::SILLICON_SURFACE_BACKEND_ANDROID_AHARDWAREBUFFER => {
                // SAFETY: `desc.backend` tags the `android_ahardware_buffer` union arm.
                let ptr = unsafe { desc.handle.android_ahardware_buffer };
                if ptr.is_null() {
                    return Err(ShellError::NullGpuSurfaceHandle);
                }
                Ok(Self::AndroidHardwareBuffer {
                    ahardwarebuffer_bits: ptr as usize,
                })
            }
            other => Err(ShellError::UnsupportedSurfaceBackend(other)),
        }
    }
}

/// RAII lease over a hardware-decoded VRAM surface; returns the surface to the C11
/// decoder pool only after swapchain presentation completes.
#[derive(Debug)]
pub struct ZeroCopySurfaceLease {
    pub handle: GpuSurfaceHandle,
    pub virtual_display_id: u32,
    pub chroma_nv12: bool,
    pub width_px: u32,
    pub height_px: u32,
    pub pts_us: u64,
    release_fn: sillicon_surface_release_fn,
    release_ctx: *mut c_void,
    native_token: *mut c_void,
}

// SAFETY: GPU shared handles (`HANDLE`, `IOSurfaceID`, `AHardwareBuffer*`) and C11 pool
// release callbacks are thread-safe across render worker threads.
unsafe impl Send for ZeroCopySurfaceLease {}
unsafe impl Sync for ZeroCopySurfaceLease {}

impl ZeroCopySurfaceLease {
    /// Adopts ownership of a C11 `sillicon_gpu_surface_desc_t` lease.
    ///
    /// # Safety
    /// Caller guarantees `desc` was freshly emitted by `sillicon_on_gpu_frame_cb` and its
    /// `release_fn` has not yet been invoked.
    pub unsafe fn adopt_from_c(desc: &sillicon_gpu_surface_desc_t) -> Result<Self, ShellError> {
        // SAFETY: Forwarded from caller's `sillicon_on_gpu_frame_cb` invariant.
        let handle = unsafe { GpuSurfaceHandle::from_raw_desc(desc)? };
        Ok(Self {
            handle,
            virtual_display_id: desc.virtual_display_id,
            chroma_nv12: desc.chroma == sillicon_chroma_format_t::SILLICON_CHROMA_420_NV12,
            width_px: desc.width_px,
            height_px: desc.height_px,
            pts_us: desc.pts_us,
            release_fn: desc.release_fn,
            release_ctx: desc.release_ctx,
            native_token: desc.native_token,
        })
    }
}

impl Drop for ZeroCopySurfaceLease {
    fn drop(&mut self) {
        if let Some(release) = self.release_fn {
            // SAFETY: Invoked at most once in `Drop` with the exact opaque context/token
            // supplied by `native-codec` when the frame was emitted.
            unsafe { release(self.release_ctx, self.native_token) };
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UvCropUniforms {
    pub uv_offset: [f32; 2],
    pub uv_scale: [f32; 2],
    pub corner_radius_px: f32,
    pub swapchain_size_px: [f32; 2],
    pub _pad0: f32,
}

impl UvCropUniforms {
    pub fn from_uv_rect(
        rect: UvRect,
        swapchain_w_px: f32,
        swapchain_h_px: f32,
        radius_px: f32,
    ) -> Self {
        Self {
            uv_offset: [rect.u_min, rect.v_min],
            uv_scale: [rect.u_max - rect.u_min, rect.v_max - rect.v_min],
            corner_radius_px: radius_px,
            swapchain_size_px: [swapchain_w_px, swapchain_h_px],
            _pad0: 0.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTestZone {
    ClientInteractive,
    NativeCaptionDrag,
    ResizeLeft,
    ResizeRight,
    ResizeTop,
    ResizeBottom,
    ResizeTopLeft,
    ResizeTopRight,
    ResizeBottomLeft,
    ResizeBottomRight,
}

#[derive(Debug, Clone, Default)]
pub struct TitlebarHitTester {
    pub top_bar_height_pt: f32,
    pub interactive_rects: Vec<InteractiveHitRect>,
}

impl TitlebarHitTester {
    pub fn new(top_bar_height_pt: f32, interactive_rects: Vec<InteractiveHitRect>) -> Self {
        Self {
            top_bar_height_pt,
            interactive_rects,
        }
    }

    pub fn hit_test(&self, window_size_pt: RectPt, cursor_x_pt: f32, cursor_y_pt: f32) -> HitTestZone {
        let b = RESIZE_BORDER_THICKNESS_PT;
        let on_left = cursor_x_pt >= 0.0 && cursor_x_pt < b;
        let on_right = cursor_x_pt <= window_size_pt.width && cursor_x_pt > window_size_pt.width - b;
        let on_top = cursor_y_pt >= 0.0 && cursor_y_pt < b;
        let on_bottom =
            cursor_y_pt <= window_size_pt.height && cursor_y_pt > window_size_pt.height - b;

        match (on_left, on_right, on_top, on_bottom) {
            (true, _, true, _) => return HitTestZone::ResizeTopLeft,
            (_, true, true, _) => return HitTestZone::ResizeTopRight,
            (true, _, _, true) => return HitTestZone::ResizeBottomLeft,
            (_, true, _, true) => return HitTestZone::ResizeBottomRight,
            (true, _, _, _) => return HitTestZone::ResizeLeft,
            (_, true, _, _) => return HitTestZone::ResizeRight,
            (_, _, true, _) => return HitTestZone::ResizeTop,
            (_, _, _, true) => return HitTestZone::ResizeBottom,
            _ => {}
        }

        let bar_h = if self.top_bar_height_pt > 0.0 {
            self.top_bar_height_pt
        } else {
            UNIFIED_MAC_TITLEBAR_HEIGHT_PT
        };

        if cursor_y_pt <= bar_h {
            if self
                .interactive_rects
                .iter()
                .any(|item| item.rect_pt.contains(cursor_x_pt, cursor_y_pt))
            {
                return HitTestZone::ClientInteractive;
            }
            return HitTestZone::NativeCaptionDrag;
        }

        HitTestZone::ClientInteractive
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowShellMetadata {
    pub window_id: MacWindowId,
    pub bundle_id: String,
    pub app_user_model_id: String,
    pub title: String,
    pub fake_minimized_keepalive: bool,
}

pub trait DesktopWindowShell: Send {
    fn upsert_app_window(
        &mut self,
        meta: WindowShellMetadata,
        bounds_pt: RectPt,
        uv_crop: UvRect,
    ) -> Result<(), ShellError>;

    fn update_titlebar_hit_rects(
        &mut self,
        window_id: MacWindowId,
        tester: TitlebarHitTester,
    ) -> Result<(), ShellError>;

    fn upsert_overflow_popup(
        &mut self,
        popup_id: MacWindowId,
        parent_id: MacWindowId,
        bounds_pt: RectPt,
        uv_crop: UvRect,
    ) -> Result<(), ShellError>;

    fn present_shared_gpu_frame(&mut self, lease: &ZeroCopySurfaceLease) -> Result<(), ShellError>;

    fn close_window(&mut self, window_id: MacWindowId) -> Result<(), ShellError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hit_tester_distinguishes_controls_caption_and_resize_edges() {
        let tester = TitlebarHitTester::new(
            52.0,
            vec![InteractiveHitRect {
                rect_pt: RectPt {
                    x: 14.0,
                    y: 12.0,
                    width: 62.0,
                    height: 24.0,
                },
                role_tag: "AXCloseZoomMinimizeCluster".into(),
            }],
        );
        let win = RectPt {
            x: 0.0,
            y: 0.0,
            width: 1200.0,
            height: 800.0,
        };

        assert_eq!(tester.hit_test(win, 24.0, 20.0), HitTestZone::ClientInteractive);
        assert_eq!(tester.hit_test(win, 400.0, 26.0), HitTestZone::NativeCaptionDrag);
        assert_eq!(tester.hit_test(win, 400.0, 300.0), HitTestZone::ClientInteractive);
        assert_eq!(tester.hit_test(win, 1198.0, 798.0), HitTestZone::ResizeBottomRight);
    }

    #[test]
    fn uv_crop_uniforms_computes_offset_and_scale() {
        let u = UvCropUniforms::from_uv_rect(
            UvRect {
                u_min: 0.5,
                v_min: 0.0,
                u_max: 1.0,
                v_max: 0.5,
            },
            1920.0,
            1080.0,
            8.0,
        );
        assert_eq!(u.uv_offset, [0.5, 0.0]);
        assert_eq!(u.uv_scale, [0.5, 0.5]);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_metal_shell_creates_and_adopts_zero_copy_iosurface_lease() {
        let mut shell = NativeDesktopShell::new().expect("Metal device available on macOS host");
        let raw = sillicon_native_codec::create_synthetic_gpu_surface(
            640,
            360,
            0,
            1,
            shell.gpu_device_ptr(),
        )
        .expect("synthetic IOSurface created");
        // SAFETY: `raw` was just produced by `create_synthetic_gpu_surface`.
        let lease = unsafe { ZeroCopySurfaceLease::adopt_from_c(&raw) }
            .expect("ZeroCopySurfaceLease adopts IOSurface");
        assert!(matches!(lease.handle, GpuSurfaceHandle::AppleIoSurface { .. }));
        shell
            .present_shared_gpu_frame(&lease)
            .expect("CVPixelBufferGetIOSurface direct zero-copy presentation succeeds");
    }
}
