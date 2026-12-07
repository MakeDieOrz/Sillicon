/*
 * sillicon_shell.h — Native Borderless Coherence Window & Zero-Copy SwapChain C ABI
 */

#ifndef SILLICON_SHELL_H
#define SILLICON_SHELL_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct sillicon_shell_ctx sillicon_shell_ctx_t;

typedef struct sillicon_shell_uv_crop {
    float u_min;
    float v_min;
    float u_max;
    float v_max;
    float corner_radius_px;
} sillicon_shell_uv_crop_t;

typedef struct sillicon_shell_rect_pt {
    float x;
    float y;
    float width;
    float height;
} sillicon_shell_rect_pt_t;

typedef struct sillicon_shell_hit_rect {
    float x;
    float y;
    float width;
    float height;
} sillicon_shell_hit_rect_t;

typedef int32_t (*sillicon_shell_hittest_cb)(
    void*    user_ctx,
    uint64_t window_id,
    float    width_pt,
    float    height_pt,
    float    x_pt,
    float    y_pt
);

typedef void (*sillicon_shell_resize_cb)(
    void*    user_ctx,
    uint64_t window_id,
    float    width_pt,
    float    height_pt
);

/* Special key_code sentinel emitted with SILLICON_INPUT_KEY_UP on window blur to clear stuck modifiers. */
#define SILLICON_KEY_RELEASE_ALL_MODIFIERS 0xFFFFu

typedef enum sillicon_shell_input_kind {
    SILLICON_INPUT_MOUSE_MOVE   = 1,
    SILLICON_INPUT_MOUSE_DOWN   = 2,
    SILLICON_INPUT_MOUSE_UP     = 3,
    SILLICON_INPUT_SCROLL       = 4,
    SILLICON_INPUT_KEY_DOWN     = 5,
    SILLICON_INPUT_KEY_UP       = 6,
    SILLICON_INPUT_UNICODE_TEXT = 7,
    SILLICON_INPUT_FILE_DROP    = 8,
    SILLICON_INPUT_MENU_REQUEST = 9,
    SILLICON_INPUT_MENU_INVOKE  = 10
} sillicon_shell_input_kind_t;

typedef void (*sillicon_shell_input_cb)(
    void*       user_ctx,
    uint64_t    window_id,
    int32_t     input_kind,
    float       x_norm,
    float       y_norm,
    uint8_t     button,
    float       delta_x,
    float       delta_y,
    uint16_t    key_code,
    const char* utf8_text
);

sillicon_shell_ctx_t* sillicon_shell_create(
    sillicon_shell_hittest_cb hittest_cb,
    sillicon_shell_resize_cb  resize_cb,
    void*                     user_ctx
);

void sillicon_shell_set_input_callback(
    sillicon_shell_ctx_t*    ctx,
    sillicon_shell_input_cb  input_cb
);

void sillicon_shell_destroy(sillicon_shell_ctx_t* ctx);

void* sillicon_shell_gpu_device(sillicon_shell_ctx_t* ctx);

int32_t sillicon_shell_upsert_window(
    sillicon_shell_ctx_t*           ctx,
    uint64_t                        window_id,
    const char*                     title_utf8,
    const char*                     app_user_model_id_utf8,
    const sillicon_shell_rect_pt_t* bounds_pt,
    const sillicon_shell_uv_crop_t* uv_crop,
    bool                            fake_minimized_keepalive,
    bool                            is_overflow_popup,
    uint64_t                        parent_window_id
);

int32_t sillicon_shell_close_window(sillicon_shell_ctx_t* ctx, uint64_t window_id);

int32_t sillicon_shell_set_window_title(
    sillicon_shell_ctx_t* ctx,
    uint64_t              window_id,
    const char*           title_utf8
);

int32_t sillicon_shell_set_cursor(
    sillicon_shell_ctx_t* ctx,
    uint64_t              window_id,
    uint8_t               cursor_kind
);

int32_t sillicon_shell_set_window_icon_rgba(
    sillicon_shell_ctx_t* ctx,
    uint64_t              window_id,
    uint32_t              width_px,
    uint32_t              height_px,
    const uint8_t*        rgba_bytes,
    size_t                rgba_len
);

int32_t sillicon_shell_get_window_screen_origin(
    sillicon_shell_ctx_t* ctx,
    uint64_t              window_id,
    float*                out_x_pt,
    float*                out_y_pt
);

int32_t sillicon_shell_set_ime_caret(
    sillicon_shell_ctx_t* ctx,
    uint64_t              window_id,
    float                 x_norm,
    float                 y_norm,
    float                 h_norm
);

int32_t sillicon_shell_show_native_menu(
    sillicon_shell_ctx_t* ctx,
    uint64_t              window_id,
    const char*           menu_json_utf8
);

/**
 * Configures the Windows 11 floating Acrylic Mac Menu Strip docked above a seamless window.
 * No-op (returns 0) on macOS where remote apps integrate with the native system menu bar.
 * Pass NULL for `menu_json_utf8` to keep the currently cached menu tree unchanged.
 */
int32_t sillicon_shell_configure_menu_strip(
    sillicon_shell_ctx_t* ctx,
    uint64_t              window_id,
    const char*           app_name_utf8,
    const char*           source_host_utf8,
    bool                  remap_ctrl_to_cmd,
    const char*           menu_json_utf8
);

/**
 * Explicitly shows or hides the Windows 11 floating Acrylic Mac Menu Strip for `window_id`.
 * No-op (returns 0) on macOS.
 */
int32_t sillicon_shell_set_menu_strip_visible(
    sillicon_shell_ctx_t* ctx,
    uint64_t              window_id,
    bool                  visible
);

/**
 * Presents a zero-copy GPU surface (`IOSurfaceID` / `CVPixelBufferRef` on macOS,
 * DXGI shared `HANDLE` on Windows) into all visible windows belonging to `virtual_display_id`.
 */
int32_t sillicon_shell_present_surface(
    sillicon_shell_ctx_t* ctx,
    uint32_t              virtual_display_id,
    uint32_t              backend_kind,
    uint32_t              chroma_format,
    uint32_t              width_px,
    uint32_t              height_px,
    uint64_t              native_handle_or_iosurface_id,
    void*                 cv_pixel_buffer_ref
);

/**
 * Presents a zero-copy GPU surface exclusively into one target `window_id`.
 */
int32_t sillicon_shell_present_surface_to_window(
    sillicon_shell_ctx_t* ctx,
    uint64_t              window_id,
    uint32_t              backend_kind,
    uint32_t              chroma_format,
    uint32_t              width_px,
    uint32_t              height_px,
    uint64_t              native_handle_or_iosurface_id,
    void*                 cv_pixel_buffer_ref
);

int32_t sillicon_clipboard_poll(
    uint64_t* inout_seq,
    uint8_t** out_utf8,
    size_t*   out_utf8_len,
    uint8_t** out_png,
    size_t*   out_png_len
);

void sillicon_clipboard_free(void* ptr);

int32_t sillicon_clipboard_set_text(const char* utf8_text);

int32_t sillicon_clipboard_set_png(const uint8_t* png_bytes, size_t png_len);

/**
 * Attaches a live macOS ScreenCaptureKit zero-copy IOSurface capture stream for
 * `target_cg_window_id` into the matching Sillicon window (no-op on Windows).
 */
int32_t sillicon_shell_attach_local_window_capture(
    sillicon_shell_ctx_t* ctx,
    uint64_t              target_cg_window_id,
    const char*           title_utf8,
    bool                  prefer_zh
);

bool sillicon_shell_pump_events(sillicon_shell_ctx_t* ctx);

typedef struct sillicon_sparkle_status {
    bool framework_loaded;
    bool eddsa_configured;
    bool feed_configured;
    bool managed_by_homebrew;
    bool updater_started;
    bool can_check_for_updates;
    bool automatically_checks;
} sillicon_sparkle_status_t;

int32_t sillicon_sparkle_init(bool start_updater, bool managed_by_homebrew);
int32_t sillicon_sparkle_get_status(sillicon_sparkle_status_t* out_status);
int32_t sillicon_sparkle_check_for_updates(void);
int32_t sillicon_sparkle_set_auto_checks(bool enabled);

#ifdef __cplusplus
}
#endif

#endif /* SILLICON_SHELL_H */
