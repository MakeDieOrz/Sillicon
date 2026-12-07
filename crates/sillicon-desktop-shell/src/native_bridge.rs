//! Safe Rust wrapper around `native/sillicon_shell.h` (macOS `NSWindow`+Metal / Win32 `HWND`+D3D11).

#![allow(non_camel_case_types)]

use core::ffi::{CStr, c_char, c_void};
use std::collections::HashMap;
use std::ffi::CString;

use sillicon_wm::{MacWindowId, RectPt, UvRect};

use crate::{
    DesktopWindowShell, GpuSurfaceHandle, HitTestZone, MacMenuStripConfig, ShellError,
    TitlebarHitTester, WindowShellMetadata, ZeroCopySurfaceLease,
};

#[repr(C)]
struct sillicon_shell_ctx_t {
    _opaque: [u8; 0],
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct sillicon_shell_uv_crop_t {
    u_min: f32,
    v_min: f32,
    u_max: f32,
    v_max: f32,
    corner_radius_px: f32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct sillicon_shell_rect_pt_t {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

type sillicon_shell_hittest_cb = Option<
    unsafe extern "C" fn(
        user_ctx: *mut c_void,
        window_id: u64,
        width_pt: f32,
        height_pt: f32,
        x_pt: f32,
        y_pt: f32,
    ) -> i32,
>;

type sillicon_shell_resize_cb = Option<
    unsafe extern "C" fn(user_ctx: *mut c_void, window_id: u64, width_pt: f32, height_pt: f32),
>;

type sillicon_shell_input_cb = Option<
    unsafe extern "C" fn(
        user_ctx: *mut c_void,
        window_id: u64,
        input_kind: i32,
        x_norm: f32,
        y_norm: f32,
        button: u8,
        delta_x: f32,
        delta_y: f32,
        key_code: u16,
        utf8_text: *const c_char,
    ),
>;

#[cfg(any(target_os = "macos", target_os = "windows"))]
unsafe extern "C" {
    fn sillicon_shell_create(
        hittest_cb: sillicon_shell_hittest_cb,
        resize_cb: sillicon_shell_resize_cb,
        user_ctx: *mut c_void,
    ) -> *mut sillicon_shell_ctx_t;

    fn sillicon_shell_set_input_callback(
        ctx: *mut sillicon_shell_ctx_t,
        input_cb: sillicon_shell_input_cb,
    );

    fn sillicon_shell_destroy(ctx: *mut sillicon_shell_ctx_t);

    fn sillicon_shell_gpu_device(ctx: *mut sillicon_shell_ctx_t) -> *mut c_void;

    fn sillicon_shell_upsert_window(
        ctx: *mut sillicon_shell_ctx_t,
        window_id: u64,
        title_utf8: *const c_char,
        app_user_model_id_utf8: *const c_char,
        bounds_pt: *const sillicon_shell_rect_pt_t,
        uv_crop: *const sillicon_shell_uv_crop_t,
        fake_minimized_keepalive: bool,
        is_overflow_popup: bool,
        parent_window_id: u64,
    ) -> i32;

    fn sillicon_shell_close_window(ctx: *mut sillicon_shell_ctx_t, window_id: u64) -> i32;

    fn sillicon_shell_set_window_title(
        ctx: *mut sillicon_shell_ctx_t,
        window_id: u64,
        title_utf8: *const c_char,
    ) -> i32;

    fn sillicon_shell_set_cursor(
        ctx: *mut sillicon_shell_ctx_t,
        window_id: u64,
        cursor_kind: u8,
    ) -> i32;

    fn sillicon_shell_set_window_icon_rgba(
        ctx: *mut sillicon_shell_ctx_t,
        window_id: u64,
        width_px: u32,
        height_px: u32,
        rgba_bytes: *const u8,
        rgba_len: usize,
    ) -> i32;

    fn sillicon_shell_get_window_screen_origin(
        ctx: *mut sillicon_shell_ctx_t,
        window_id: u64,
        out_x_pt: *mut f32,
        out_y_pt: *mut f32,
    ) -> i32;

    fn sillicon_shell_set_ime_caret(
        ctx: *mut sillicon_shell_ctx_t,
        window_id: u64,
        x_norm: f32,
        y_norm: f32,
        h_norm: f32,
    ) -> i32;

    fn sillicon_shell_show_native_menu(
        ctx: *mut sillicon_shell_ctx_t,
        window_id: u64,
        menu_json_utf8: *const c_char,
    ) -> i32;

    fn sillicon_shell_configure_menu_strip(
        ctx: *mut sillicon_shell_ctx_t,
        window_id: u64,
        app_name_utf8: *const c_char,
        source_host_utf8: *const c_char,
        remap_ctrl_to_cmd: bool,
        menu_json_utf8: *const c_char,
    ) -> i32;

    fn sillicon_shell_set_menu_strip_visible(
        ctx: *mut sillicon_shell_ctx_t,
        window_id: u64,
        visible: bool,
    ) -> i32;

    fn sillicon_shell_present_surface(
        ctx: *mut sillicon_shell_ctx_t,
        virtual_display_id: u32,
        backend_kind: u32,
        chroma_format: u32,
        width_px: u32,
        height_px: u32,
        native_handle_or_iosurface_id: u64,
        cv_pixel_buffer_ref: *mut c_void,
    ) -> i32;

    fn sillicon_shell_present_surface_to_window(
        ctx: *mut sillicon_shell_ctx_t,
        window_id: u64,
        backend_kind: u32,
        chroma_format: u32,
        width_px: u32,
        height_px: u32,
        native_handle_or_iosurface_id: u64,
        cv_pixel_buffer_ref: *mut c_void,
    ) -> i32;

    fn sillicon_shell_attach_local_window_capture(
        ctx: *mut sillicon_shell_ctx_t,
        target_cg_window_id: u64,
        title_utf8: *const c_char,
        prefer_zh: bool,
    ) -> i32;

    fn sillicon_shell_pump_events(ctx: *mut sillicon_shell_ctx_t) -> bool;

    fn sillicon_clipboard_poll(
        inout_seq: *mut u64,
        out_utf8: *mut *mut u8,
        out_utf8_len: *mut usize,
        out_png: *mut *mut u8,
        out_png_len: *mut usize,
    ) -> i32;

    fn sillicon_clipboard_free(ptr: *mut c_void);

    fn sillicon_clipboard_set_text(utf8_text: *const c_char) -> i32;

    fn sillicon_clipboard_set_png(png_bytes: *const u8, png_len: usize) -> i32;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeInputKind {
    MouseMove,
    MouseDown,
    MouseUp,
    Scroll,
    KeyDown,
    KeyUp,
    UnicodeText,
    FileDrop,
    MenuRequest,
    MenuInvoke,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LocalClipboardSnapshot {
    pub seq: u64,
    pub text: Option<String>,
    pub png_bytes: Option<Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NativeShellInputEvent {
    pub window_id: MacWindowId,
    pub kind: NativeInputKind,
    pub x_norm: f32,
    pub y_norm: f32,
    pub button: u8,
    pub delta_x: f32,
    pub delta_y: f32,
    pub key_code: u16,
    pub utf8_text: Option<String>,
}

#[derive(Debug, Default)]
struct NativeCallbackState {
    hit_testers: HashMap<MacWindowId, TitlebarHitTester>,
    pending_resizes: Vec<(MacWindowId, f32, f32)>,
    pending_inputs: Vec<NativeShellInputEvent>,
}

unsafe extern "C" fn on_native_hittest(
    user_ctx: *mut c_void,
    window_id: u64,
    width_pt: f32,
    height_pt: f32,
    x_pt: f32,
    y_pt: f32,
) -> i32 {
    if user_ctx.is_null() {
        return 1;
    }
    // SAFETY: `user_ctx` is a valid pointer to `Box<NativeCallbackState>` kept alive by
    // `NativeDesktopShell` until after `sillicon_shell_destroy` completes.
    let state = unsafe { &*(user_ctx as *const NativeCallbackState) };
    let zone = state
        .hit_testers
        .get(&window_id)
        .map(|t| {
            t.hit_test(
                RectPt {
                    x: 0.0,
                    y: 0.0,
                    width: width_pt,
                    height: height_pt,
                },
                x_pt,
                y_pt,
            )
        })
        .unwrap_or(HitTestZone::ClientInteractive);

    match zone {
        HitTestZone::ClientInteractive => 1,
        HitTestZone::NativeCaptionDrag => 2,
        HitTestZone::ResizeLeft => 3,
        HitTestZone::ResizeRight => 4,
        HitTestZone::ResizeTop => 5,
        HitTestZone::ResizeBottom => 6,
        HitTestZone::ResizeTopLeft => 7,
        HitTestZone::ResizeTopRight => 8,
        HitTestZone::ResizeBottomLeft => 9,
        HitTestZone::ResizeBottomRight => 10,
    }
}

unsafe extern "C" fn on_native_resize(
    user_ctx: *mut c_void,
    window_id: u64,
    width_pt: f32,
    height_pt: f32,
) {
    if user_ctx.is_null() {
        return;
    }
    // SAFETY: Called synchronously on the main shell thread inside `sillicon_shell_pump_events`.
    let state = unsafe { &mut *(user_ctx as *mut NativeCallbackState) };
    state.pending_resizes.push((window_id, width_pt, height_pt));
}

unsafe extern "C" fn on_native_input(
    user_ctx: *mut c_void,
    window_id: u64,
    input_kind: i32,
    x_norm: f32,
    y_norm: f32,
    button: u8,
    delta_x: f32,
    delta_y: f32,
    key_code: u16,
    utf8_text: *const c_char,
) {
    if user_ctx.is_null() {
        return;
    }
    let kind = match input_kind {
        1 => NativeInputKind::MouseMove,
        2 => NativeInputKind::MouseDown,
        3 => NativeInputKind::MouseUp,
        4 => NativeInputKind::Scroll,
        5 => NativeInputKind::KeyDown,
        6 => NativeInputKind::KeyUp,
        7 => NativeInputKind::UnicodeText,
        8 => NativeInputKind::FileDrop,
        9 => NativeInputKind::MenuRequest,
        10 => NativeInputKind::MenuInvoke,
        _ => return,
    };
    let text = if !utf8_text.is_null() {
        // SAFETY: Valid C string passed synchronously from native event handler.
        unsafe { CStr::from_ptr(utf8_text) }
            .to_str()
            .ok()
            .map(ToOwned::to_owned)
    } else {
        None
    };
    // SAFETY: Called synchronously on the main shell thread inside `sillicon_shell_pump_events`.
    let state = unsafe { &mut *(user_ctx as *mut NativeCallbackState) };
    state.pending_inputs.push(NativeShellInputEvent {
        window_id,
        kind,
        x_norm,
        y_norm,
        button,
        delta_x,
        delta_y,
        key_code,
        utf8_text: text,
    });
}

/// Concrete `DesktopWindowShell` backed by Metal `NSWindow` (macOS) or D3D11 `HWND` (Windows).
#[derive(Debug)]
pub struct NativeDesktopShell {
    ctx: *mut sillicon_shell_ctx_t,
    cb_state: Box<NativeCallbackState>,
}

// SAFETY: `NativeDesktopShell` must be driven from the UI/shell thread or synchronized externally.
unsafe impl Send for NativeDesktopShell {}

impl NativeDesktopShell {
    pub fn new() -> Result<Self, ShellError> {
        let mut cb_state = Box::new(NativeCallbackState::default());
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            let state_ptr = (&raw mut *cb_state) as *mut c_void;
            // SAFETY: `state_ptr` points to heap-pinned `cb_state`, destroyed only after
            // `sillicon_shell_destroy` in `Drop`.
            let ctx = unsafe {
                sillicon_shell_create(Some(on_native_hittest), Some(on_native_resize), state_ptr)
            };
            if ctx.is_null() {
                return Err(ShellError::NativeInitFailed);
            }
            // SAFETY: `ctx` is valid and `on_native_input` stays valid for `ctx` lifetime.
            unsafe { sillicon_shell_set_input_callback(ctx, Some(on_native_input)) };
            Ok(Self { ctx, cb_state })
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (&mut cb_state, on_native_hittest, on_native_resize, on_native_input);
            Err(ShellError::NativeInitFailed)
        }
    }

    pub fn gpu_device_ptr(&self) -> *mut c_void {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            // SAFETY: `self.ctx` is valid for the lifetime of `NativeDesktopShell`.
            unsafe { sillicon_shell_gpu_device(self.ctx) }
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            core::ptr::null_mut()
        }
    }

    pub fn pump_events(&mut self) -> bool {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            // SAFETY: `self.ctx` is valid and owned by `&mut self`.
            unsafe { sillicon_shell_pump_events(self.ctx) }
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            false
        }
    }

    pub fn take_pending_resizes(&mut self) -> Vec<(MacWindowId, f32, f32)> {
        std::mem::take(&mut self.cb_state.pending_resizes)
    }

    pub fn take_pending_input_events(&mut self) -> Vec<NativeShellInputEvent> {
        std::mem::take(&mut self.cb_state.pending_inputs)
    }

    pub fn set_window_title(&mut self, window_id: MacWindowId, title: &str) -> Result<(), ShellError> {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            let c_title = CString::new(title).unwrap_or_default();
            // SAFETY: `self.ctx` and `c_title` stay valid for the synchronous FFI call.
            let rc = unsafe {
                sillicon_shell_set_window_title(self.ctx, window_id, c_title.as_ptr())
            };
            if rc == 0 {
                Ok(())
            } else {
                Err(ShellError::NativeCallFailed(rc))
            }
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (window_id, title);
            Ok(())
        }
    }

    pub fn set_window_cursor(
        &mut self,
        window_id: MacWindowId,
        cursor_kind: u8,
    ) -> Result<(), ShellError> {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            // SAFETY: `self.ctx` is valid for the lifetime of `NativeDesktopShell`.
            let rc = unsafe { sillicon_shell_set_cursor(self.ctx, window_id, cursor_kind) };
            if rc == 0 {
                Ok(())
            } else {
                Err(ShellError::NativeCallFailed(rc))
            }
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (window_id, cursor_kind);
            Ok(())
        }
    }

    pub fn set_window_icon_rgba(
        &mut self,
        window_id: MacWindowId,
        width_px: u32,
        height_px: u32,
        rgba_bytes: &[u8],
    ) -> Result<(), ShellError> {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            if rgba_bytes.is_empty() {
                return Ok(());
            }
            // SAFETY: `self.ctx` and `rgba_bytes` stay valid during the synchronous FFI call.
            let rc = unsafe {
                sillicon_shell_set_window_icon_rgba(
                    self.ctx,
                    window_id,
                    width_px,
                    height_px,
                    rgba_bytes.as_ptr(),
                    rgba_bytes.len(),
                )
            };
            if rc == 0 {
                Ok(())
            } else {
                Err(ShellError::NativeCallFailed(rc))
            }
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (window_id, width_px, height_px, rgba_bytes);
            Ok(())
        }
    }

    pub fn window_screen_origin(&self, window_id: MacWindowId) -> Option<(f32, f32)> {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            let mut x = 0.0_f32;
            let mut y = 0.0_f32;
            // SAFETY: `self.ctx` is valid and `x`/`y` are writable stack locals.
            let rc = unsafe {
                sillicon_shell_get_window_screen_origin(self.ctx, window_id, &raw mut x, &raw mut y)
            };
            if rc == 0 { Some((x, y)) } else { None }
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = window_id;
            None
        }
    }

    pub fn set_window_ime_caret(
        &mut self,
        window_id: MacWindowId,
        x_norm: f32,
        y_norm: f32,
        h_norm: f32,
    ) -> Result<(), ShellError> {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            // SAFETY: `self.ctx` is valid for this synchronous FFI call.
            let rc = unsafe {
                sillicon_shell_set_ime_caret(self.ctx, window_id, x_norm, y_norm, h_norm)
            };
            if rc == 0 {
                Ok(())
            } else {
                Err(ShellError::NativeCallFailed(rc))
            }
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (window_id, x_norm, y_norm, h_norm);
            Ok(())
        }
    }

    pub fn show_window_native_menu(
        &mut self,
        window_id: MacWindowId,
        menu_json_utf8: &str,
    ) -> Result<(), ShellError> {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            let Ok(c_json) = CString::new(menu_json_utf8) else {
                return Err(ShellError::NativeCallFailed(-1));
            };
            // SAFETY: `self.ctx` and `c_json` stay valid during the synchronous menu loop.
            let rc =
                unsafe { sillicon_shell_show_native_menu(self.ctx, window_id, c_json.as_ptr()) };
            if rc == 0 {
                Ok(())
            } else {
                Err(ShellError::NativeCallFailed(rc))
            }
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (window_id, menu_json_utf8);
            Ok(())
        }
    }

    /// Configures the optional Windows 11 floating Acrylic Mac Menu Strip attached to `window_id`
    /// (no-op on macOS where remote apps use the native system menu bar).
    pub fn configure_window_menu_strip(
        &mut self,
        window_id: MacWindowId,
        config: &MacMenuStripConfig,
    ) -> Result<(), ShellError> {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            let c_app = CString::new(config.app_name.as_str()).unwrap_or_default();
            let c_host = CString::new(config.source_host_name.as_str()).unwrap_or_default();
            let c_json = match config.menu_json.as_deref() {
                Some(json) => Some(
                    CString::new(json).map_err(|_| ShellError::NativeCallFailed(-1))?,
                ),
                None => None,
            };
            let json_ptr = c_json
                .as_ref()
                .map_or(core::ptr::null(), |s| s.as_ptr());
            // SAFETY: `self.ctx`, `c_app`, `c_host`, and optional `c_json` stay valid for the
            // duration of the synchronous FFI call; the C side copies all string buffers.
            let rc = unsafe {
                sillicon_shell_configure_menu_strip(
                    self.ctx,
                    window_id,
                    c_app.as_ptr(),
                    c_host.as_ptr(),
                    config.remap_ctrl_to_cmd,
                    json_ptr,
                )
            };
            if rc == 0 {
                Ok(())
            } else {
                Err(ShellError::NativeCallFailed(rc))
            }
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (window_id, config);
            Ok(())
        }
    }

    /// Explicitly shows or hides the Windows 11 floating Acrylic Mac Menu Strip for `window_id`
    /// (no-op on macOS).
    pub fn set_window_menu_strip_visible(
        &mut self,
        window_id: MacWindowId,
        visible: bool,
    ) -> Result<(), ShellError> {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            // SAFETY: `self.ctx` is valid for the lifetime of `NativeDesktopShell`.
            let rc = unsafe { sillicon_shell_set_menu_strip_visible(self.ctx, window_id, visible) };
            if rc == 0 {
                Ok(())
            } else {
                Err(ShellError::NativeCallFailed(rc))
            }
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (window_id, visible);
            Ok(())
        }
    }

    pub fn update_window_titlebar_hit_rects(
        &mut self,
        window_id: MacWindowId,
        tester: TitlebarHitTester,
    ) {
        self.cb_state.hit_testers.insert(window_id, tester);
    }

    pub fn present_shared_gpu_frame_to_window(
        &mut self,
        window_id: MacWindowId,
        lease: &ZeroCopySurfaceLease,
    ) -> Result<(), ShellError> {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            let (backend_kind, handle_val, cv_pb_ptr) = match lease.handle {
                GpuSurfaceHandle::WinDxgiSharedHandle { nt_handle_bits } => {
                    (1u32, nt_handle_bits as u64, lease.release_ctx)
                }
                GpuSurfaceHandle::AppleIoSurface {
                    iosurface_id,
                    cv_pixel_buffer_bits,
                } => (
                    2u32,
                    u64::from(iosurface_id),
                    cv_pixel_buffer_bits as *mut c_void,
                ),
                GpuSurfaceHandle::AndroidHardwareBuffer {
                    ahardwarebuffer_bits,
                } => (3u32, ahardwarebuffer_bits as u64, core::ptr::null_mut()),
            };
            let chroma_code = if lease.chroma_nv12 { 1u32 } else { 4u32 };
            // SAFETY: `self.ctx` and `lease` remain valid for this synchronous GPU presentation.
            let rc = unsafe {
                sillicon_shell_present_surface_to_window(
                    self.ctx,
                    window_id,
                    backend_kind,
                    chroma_code,
                    lease.width_px,
                    lease.height_px,
                    handle_val,
                    cv_pb_ptr,
                )
            };
            if rc == 0 {
                Ok(())
            } else {
                Err(ShellError::NativeCallFailed(rc))
            }
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (window_id, lease);
            Err(ShellError::NativeInitFailed)
        }
    }

    /// On macOS, attaches a live ScreenCaptureKit zero-copy IOSurface capture stream for
    /// `target_window_id` so the seamless window displays the actual macOS window pixels.
    pub fn attach_local_window_capture(
        &mut self,
        target_window_id: MacWindowId,
        title: &str,
        prefer_zh: bool,
    ) -> Result<(), ShellError> {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            let c_title = CString::new(title).unwrap_or_default();
            // SAFETY: `self.ctx` and `c_title` remain valid for the synchronous FFI call.
            let rc = unsafe {
                sillicon_shell_attach_local_window_capture(
                    self.ctx,
                    target_window_id,
                    c_title.as_ptr(),
                    prefer_zh,
                )
            };
            if rc == 0 {
                Ok(())
            } else {
                Err(ShellError::NativeCallFailed(rc))
            }
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (target_window_id, title, prefer_zh);
            Ok(())
        }
    }
}

impl Drop for NativeDesktopShell {
    fn drop(&mut self) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        if !self.ctx.is_null() {
            // SAFETY: Destroys native OS windows/contexts before `self.cb_state` is dropped.
            unsafe { sillicon_shell_destroy(self.ctx) };
            self.ctx = core::ptr::null_mut();
        }
    }
}

impl DesktopWindowShell for NativeDesktopShell {
    fn upsert_app_window(
        &mut self,
        meta: WindowShellMetadata,
        bounds_pt: RectPt,
        uv_crop: UvRect,
    ) -> Result<(), ShellError> {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            let c_title = CString::new(meta.title.as_str()).unwrap_or_default();
            let c_aumid = CString::new(meta.app_user_model_id.as_str()).unwrap_or_default();
            let rect = sillicon_shell_rect_pt_t {
                x: bounds_pt.x,
                y: bounds_pt.y,
                width: bounds_pt.width,
                height: bounds_pt.height,
            };
            let crop = sillicon_shell_uv_crop_t {
                u_min: uv_crop.u_min,
                v_min: uv_crop.v_min,
                u_max: uv_crop.u_max,
                v_max: uv_crop.v_max,
                corner_radius_px: 10.0,
            };
            // SAFETY: All pointers remain valid for the synchronous FFI call.
            let rc = unsafe {
                sillicon_shell_upsert_window(
                    self.ctx,
                    meta.window_id,
                    c_title.as_ptr(),
                    c_aumid.as_ptr(),
                    &raw const rect,
                    &raw const crop,
                    meta.fake_minimized_keepalive,
                    false,
                    0,
                )
            };
            if rc == 0 {
                Ok(())
            } else {
                Err(ShellError::NativeCallFailed(rc))
            }
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (meta, bounds_pt, uv_crop);
            Err(ShellError::NativeInitFailed)
        }
    }

    fn update_titlebar_hit_rects(
        &mut self,
        window_id: MacWindowId,
        tester: TitlebarHitTester,
    ) -> Result<(), ShellError> {
        self.cb_state.hit_testers.insert(window_id, tester);
        Ok(())
    }

    fn upsert_overflow_popup(
        &mut self,
        popup_id: MacWindowId,
        parent_id: MacWindowId,
        bounds_pt: RectPt,
        uv_crop: UvRect,
    ) -> Result<(), ShellError> {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            let rect = sillicon_shell_rect_pt_t {
                x: bounds_pt.x,
                y: bounds_pt.y,
                width: bounds_pt.width,
                height: bounds_pt.height,
            };
            let crop = sillicon_shell_uv_crop_t {
                u_min: uv_crop.u_min,
                v_min: uv_crop.v_min,
                u_max: uv_crop.u_max,
                v_max: uv_crop.v_max,
                corner_radius_px: 6.0,
            };
            // SAFETY: Pointers valid for synchronous FFI call.
            let rc = unsafe {
                sillicon_shell_upsert_window(
                    self.ctx,
                    popup_id,
                    core::ptr::null(),
                    core::ptr::null(),
                    &raw const rect,
                    &raw const crop,
                    false,
                    true,
                    parent_id,
                )
            };
            if rc == 0 {
                Ok(())
            } else {
                Err(ShellError::NativeCallFailed(rc))
            }
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (popup_id, parent_id, bounds_pt, uv_crop);
            Err(ShellError::NativeInitFailed)
        }
    }

    fn present_shared_gpu_frame(&mut self, lease: &ZeroCopySurfaceLease) -> Result<(), ShellError> {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            let (backend_kind, handle_val, cv_pb_ptr) = match lease.handle {
                GpuSurfaceHandle::WinDxgiSharedHandle { nt_handle_bits } => {
                    (1u32, nt_handle_bits as u64, lease.release_ctx)
                }
                GpuSurfaceHandle::AppleIoSurface {
                    iosurface_id,
                    cv_pixel_buffer_bits,
                } => (
                    2u32,
                    u64::from(iosurface_id),
                    cv_pixel_buffer_bits as *mut c_void,
                ),
                GpuSurfaceHandle::AndroidHardwareBuffer {
                    ahardwarebuffer_bits,
                } => (3u32, ahardwarebuffer_bits as u64, core::ptr::null_mut()),
            };
            let chroma_code = if lease.chroma_nv12 { 1u32 } else { 4u32 };
            // SAFETY: `self.ctx` is valid and `lease` stays borrowed during synchronous GPU encode.
            let rc = unsafe {
                sillicon_shell_present_surface(
                    self.ctx,
                    lease.virtual_display_id,
                    backend_kind,
                    chroma_code,
                    lease.width_px,
                    lease.height_px,
                    handle_val,
                    cv_pb_ptr,
                )
            };
            if rc == 0 {
                Ok(())
            } else {
                Err(ShellError::NativeCallFailed(rc))
            }
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = lease;
            Err(ShellError::NativeInitFailed)
        }
    }

    fn close_window(&mut self, window_id: MacWindowId) -> Result<(), ShellError> {
        self.cb_state.hit_testers.remove(&window_id);
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            // SAFETY: `self.ctx` is valid.
            let rc = unsafe { sillicon_shell_close_window(self.ctx, window_id) };
            if rc == 0 {
                Ok(())
            } else {
                Err(ShellError::NativeCallFailed(rc))
            }
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            Err(ShellError::NativeInitFailed)
        }
    }
}

pub fn poll_local_clipboard(last_seq: &mut u64) -> Option<LocalClipboardSnapshot> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let mut utf8_ptr: *mut u8 = core::ptr::null_mut();
        let mut utf8_len: usize = 0;
        let mut png_ptr: *mut u8 = core::ptr::null_mut();
        let mut png_len: usize = 0;
        // SAFETY: Stack out-pointers are valid for the synchronous FFI call; heap buffers returned
        // are copied and immediately freed via `sillicon_clipboard_free`.
        let rc = unsafe {
            sillicon_clipboard_poll(
                last_seq as *mut u64,
                &raw mut utf8_ptr,
                &raw mut utf8_len,
                &raw mut png_ptr,
                &raw mut png_len,
            )
        };
        let text = if !utf8_ptr.is_null() && utf8_len > 0 {
            // SAFETY: `utf8_ptr` is initialized for `utf8_len` bytes from native clipboard helper.
            let bytes = unsafe { core::slice::from_raw_parts(utf8_ptr, utf8_len) };
            let out = String::from_utf8(bytes.to_vec()).ok();
            // SAFETY: Allocated by C helper using `malloc`.
            unsafe { sillicon_clipboard_free(utf8_ptr as *mut c_void) };
            out
        } else {
            if !utf8_ptr.is_null() {
                // SAFETY: Allocated by C helper using `malloc`.
                unsafe { sillicon_clipboard_free(utf8_ptr as *mut c_void) };
            }
            None
        };
        let png_bytes = if !png_ptr.is_null() && png_len > 0 {
            // SAFETY: `png_ptr` is initialized for `png_len` bytes from native clipboard helper.
            let slice = unsafe { core::slice::from_raw_parts(png_ptr, png_len) };
            let out = Some(slice.to_vec());
            // SAFETY: Allocated by C helper using `malloc`.
            unsafe { sillicon_clipboard_free(png_ptr as *mut c_void) };
            out
        } else {
            if !png_ptr.is_null() {
                // SAFETY: Allocated by C helper using `malloc`.
                unsafe { sillicon_clipboard_free(png_ptr as *mut c_void) };
            }
            None
        };
        if rc > 0 {
            Some(LocalClipboardSnapshot {
                seq: *last_seq,
                text,
                png_bytes,
            })
        } else {
            None
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = last_seq;
        None
    }
}

pub fn set_local_clipboard_text(text: &str) -> Result<(), ShellError> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let c_text = CString::new(text).unwrap_or_default();
        // SAFETY: `c_text` stays valid for the synchronous FFI call.
        let rc = unsafe { sillicon_clipboard_set_text(c_text.as_ptr()) };
        if rc == 0 {
            Ok(())
        } else {
            Err(ShellError::NativeCallFailed(rc))
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = text;
        Ok(())
    }
}

pub fn set_local_clipboard_png(png_bytes: &[u8]) -> Result<(), ShellError> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        if png_bytes.is_empty() {
            return Ok(());
        }
        // SAFETY: `png_bytes` stays borrowed for the synchronous FFI call.
        let rc = unsafe { sillicon_clipboard_set_png(png_bytes.as_ptr(), png_bytes.len()) };
        if rc == 0 {
            Ok(())
        } else {
            Err(ShellError::NativeCallFailed(rc))
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = png_bytes;
        Ok(())
    }
}
