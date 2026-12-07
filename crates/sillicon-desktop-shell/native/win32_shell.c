/*
 * win32_shell.c — Native Win32 Borderless HWND + DWM Rounded Corners +
 *                 0ms WM_NCHITTEST + AppUserModelID + IME + D3D11 UV Crop SwapChain
 */

#include "sillicon_shell.h"

#if defined(_WIN32)
#ifndef UNICODE
#define UNICODE
#endif
#ifndef _UNICODE
#define _UNICODE
#endif
#define COBJMACROS
#define WIN32_LEAN_AND_MEAN
#ifndef _WIN32_WINNT
#define _WIN32_WINNT 0x0A00
#endif

#include <windows.h>
#include <windowsx.h>
#include <objbase.h>
#include <dwmapi.h>
#include <d3d11.h>
#include <d3d11_1.h>
#include <d3d10.h>
#include <dxgi1_2.h>
#include <d3dcompiler.h>
#include <imm.h>
#include <propsys.h>
#include <propkey.h>
#include <shellapi.h>
#include <wincodec.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#ifndef DWMWA_USE_IMMERSIVE_DARK_MODE_BEFORE_20H1
#define DWMWA_USE_IMMERSIVE_DARK_MODE_BEFORE_20H1 19
#endif
#ifndef DWMWA_USE_IMMERSIVE_DARK_MODE
#define DWMWA_USE_IMMERSIVE_DARK_MODE 20
#endif
#ifndef DWMWA_WINDOW_CORNER_PREFERENCE
#define DWMWA_WINDOW_CORNER_PREFERENCE 33
#endif
#ifndef DWMWA_SYSTEMBACKDROP_TYPE
#define DWMWA_SYSTEMBACKDROP_TYPE 38
#endif
#ifndef DWMWCP_ROUND
#define DWMWCP_ROUND 2
#endif
#ifndef DWMSBT_TRANSIENTWINDOW
#define DWMSBT_TRANSIENTWINDOW 3
#endif

#define SILLICON_MAX_TOP_MENUS             24
#define SILLICON_MENU_STRIP_HEIGHT_PX      40
#define SILLICON_MENU_STRIP_DOCK_GAP_PX    6
#define SILLICON_MENU_STRIP_HOVER_EDGE_PX  8
#define SILLICON_MENU_STRIP_CLASS_NAME     L"SilliconMacMenuStrip"

/* Define D3D10/D3D11/DXGI IIDs locally for pure-C11 MSVC linking (uuid.lib/dxguid.lib omit them). */
static const IID SILLICON_IID_ID3D10Multithread = {
    0x9b7e4e00u, 0x342cu, 0x4106u, {0xa1u, 0x9fu, 0x4fu, 0x27u, 0x04u, 0xf6u, 0x89u, 0xf0u}
};
static const IID SILLICON_IID_IDXGIDevice = {
    0x54ec77fau, 0x1377u, 0x44e6u, {0x8cu, 0x32u, 0x88u, 0xfdu, 0x5fu, 0x44u, 0xc8u, 0x4cu}
};
static const IID SILLICON_IID_IDXGIFactory2 = {
    0x50c83a1cu, 0xe072u, 0x4c48u, {0x87u, 0xb0u, 0x36u, 0x30u, 0xfau, 0x36u, 0xa6u, 0xd0u}
};
static const IID SILLICON_IID_ID3D11Texture2D = {
    0x6f15aaf2u, 0xd208u, 0x4e89u, {0x9au, 0xb4u, 0x48u, 0x95u, 0x35u, 0xd3u, 0x4fu, 0x9cu}
};
static const IID SILLICON_IID_ID3D11Device1 = {
    0xa04bfb29u, 0x08efu, 0x43d6u, {0xa4u, 0x9cu, 0xa9u, 0xbdu, 0xbdu, 0xcbu, 0xe6u, 0x86u}
};

static const char* kSilliconHlslVsSrc =
    "cbuffer UvUniforms : register(b0) {\n"
    "    float2 uv_offset;\n"
    "    float2 uv_scale;\n"
    "    float  corner_radius_px;\n"
    "    float  _pad0;\n"
    "    float2 swapchain_size_px;\n"
    "};\n"
    "struct VsOut {\n"
    "    float4 pos : SV_POSITION;\n"
    "    float2 uv  : TEXCOORD0;\n"
    "};\n"
    "VsOut vs_quad(uint vid : SV_VertexID) {\n"
    "    float2 corners[4] = { float2(-1,1), float2(1,1), float2(-1,-1), float2(1,-1) };\n"
    "    float2 tex[4]     = { float2(0,0),  float2(1,0), float2(0,1),   float2(1,1) };\n"
    "    VsOut o;\n"
    "    o.pos = float4(corners[vid], 0.0, 1.0);\n"
    "    o.uv  = uv_offset + tex[vid] * uv_scale;\n"
    "    return o;\n"
    "}\n";

static const char* kSilliconHlslPsBgraSrc =
    "struct VsOut {\n"
    "    float4 pos : SV_POSITION;\n"
    "    float2 uv  : TEXCOORD0;\n"
    "};\n"
    "Texture2D srcTex : register(t0);\n"
    "SamplerState samp0 : register(s0);\n"
    "float4 ps_uv_crop(VsOut inp) : SV_TARGET {\n"
    "    return float4(srcTex.Sample(samp0, inp.uv).rgb, 1.0);\n"
    "}\n";

static const char* kSilliconHlslPsNv12Src =
    "struct VsOut {\n"
    "    float4 pos : SV_POSITION;\n"
    "    float2 uv  : TEXCOORD0;\n"
    "};\n"
    "Texture2D<float> yTex : register(t0);\n"
    "Texture2D<float2> cbcrTex : register(t1);\n"
    "SamplerState samp0 : register(s0);\n"
    "float4 ps_uv_crop_nv12(VsOut inp) : SV_TARGET {\n"
    "    float  y    = (yTex.Sample(samp0, inp.uv) - (16.0 / 255.0)) * 1.164383;\n"
    "    float2 cbcr = cbcrTex.Sample(samp0, inp.uv) - float2(0.5, 0.5);\n"
    "    float  r    = saturate(y + 1.792741 * cbcr.y);\n"
    "    float  g    = saturate(y - 0.213249 * cbcr.x - 0.532909 * cbcr.y);\n"
    "    float  b    = saturate(y + 2.112402 * cbcr.x);\n"
    "    return float4(r, g, b, 1.0);\n"
    "}\n";

typedef struct sillicon_hlsl_uniforms {
    float uv_offset[2];
    float uv_scale[2];
    float corner_radius_px;
    float _pad0;
    float swapchain_size_px[2];
} sillicon_hlsl_uniforms_t;

typedef struct sillicon_win32_top_menu {
    wchar_t title[64];
    char*   title_utf8;
    char*   children_json;
    bool    enabled;
    RECT    item_rect;
} sillicon_win32_top_menu_t;

typedef struct sillicon_win32_window {
    uint64_t                 window_id;
    uint32_t                 virtual_display_id;
    HWND                     hwnd;
    IDXGISwapChain1*         swapchain;
    ID3D11RenderTargetView*  rtv;
    sillicon_shell_uv_crop_t uv_crop;
    UINT                     swapchain_w;
    UINT                     swapchain_h;
    float                    content_vp_x;
    float                    content_vp_y;
    float                    content_vp_w;
    float                    content_vp_h;
    uint32_t                 last_video_w;
    uint32_t                 last_video_h;
    bool                     fitted_to_video;
    DWORD                    win_style;
    DWORD                    win_ex_style;
    bool                     fake_minimized;
    bool                     is_popup;
    wchar_t                  pending_high_surrogate;
    uint8_t                  pressed_buttons_mask;
    bool                     shortcut_key_sent[256];
    HCURSOR                  current_cursor;
    HICON                    hicon;
    float                    ime_x_norm;
    float                    ime_y_norm;
    float                    ime_h_norm;
    bool                     ime_caret_valid;
    /* Windows 11 Fluent 2 floating Acrylic Mac Menu Strip state */
    HWND                     menu_strip_hwnd;
    bool                     menu_strip_visible;
    bool                     menu_strip_acrylic_active;
    bool                     menu_strip_dark_theme;
    bool                     menu_strip_pending_fetch;
    bool                     menu_strip_popup_open;
    bool                     menu_strip_remap_ctrl_to_cmd;
    bool                     menu_strip_remap_explicit;
    bool                     menu_strip_app_name_explicit;
    bool                     alt_tap_candidate;
    bool                     strip_mouse_tracking;
    int                      hovered_menu_index;
    int                      active_menu_index;
    int                      menu_strip_width_px;
    wchar_t                  menu_strip_app_name[128];
    wchar_t                  menu_strip_source_host[128];
    char*                    menu_strip_json;
    sillicon_win32_top_menu_t top_menus[SILLICON_MAX_TOP_MENUS];
    int                      top_menu_count;
    struct sillicon_shell_ctx* ctx;
    struct sillicon_win32_window* next;
} sillicon_win32_window_t;

#define IDM_SILLICON_MAC_MENU 0x0FF0u

static void sillicon_win32_apply_ime_caret(HWND hwnd, const sillicon_win32_window_t* window_record) {
    if (hwnd == NULL || window_record == NULL || !window_record->ime_caret_valid) {
        return;
    }
    HIMC himc = ImmGetContext(hwnd);
    if (himc == NULL) {
        return;
    }
    float viewport_w_px = window_record->content_vp_w > 1.0f ? window_record->content_vp_w : (float)window_record->swapchain_w;
    float viewport_h_px = window_record->content_vp_h > 1.0f ? window_record->content_vp_h : (float)window_record->swapchain_h;
    LONG caret_x_px = (LONG)(window_record->content_vp_x + window_record->ime_x_norm * viewport_w_px);
    LONG caret_y_px = (LONG)(window_record->content_vp_y + window_record->ime_y_norm * viewport_h_px);
    LONG caret_height_px = (LONG)(window_record->ime_h_norm * viewport_h_px);
    if (caret_height_px < 16) caret_height_px = 16;

    COMPOSITIONFORM composition_form;
    memset(&composition_form, 0, sizeof(composition_form));
    composition_form.dwStyle        = CFS_POINT;
    composition_form.ptCurrentPos.x = caret_x_px;
    composition_form.ptCurrentPos.y = caret_y_px;
    ImmSetCompositionWindow(himc, &composition_form);

    CANDIDATEFORM candidate_form;
    memset(&candidate_form, 0, sizeof(candidate_form));
    candidate_form.dwIndex        = 0;
    candidate_form.dwStyle        = CFS_EXCLUDE;
    candidate_form.ptCurrentPos.x = caret_x_px;
    candidate_form.ptCurrentPos.y = caret_y_px + caret_height_px;
    candidate_form.rcArea.left    = caret_x_px;
    candidate_form.rcArea.top     = caret_y_px;
    candidate_form.rcArea.right   = caret_x_px + 4;
    candidate_form.rcArea.bottom  = caret_y_px + caret_height_px;
    ImmSetCandidateWindow(himc, &candidate_form);
    ImmReleaseContext(hwnd, himc);
}

static HCURSOR sillicon_win_cursor_for_kind(uint8_t kind) {
    LPCWSTR idc = IDC_ARROW;
    switch (kind) {
        case 1: idc = IDC_IBEAM; break;
        case 2: idc = IDC_HAND; break;
        case 3: idc = IDC_CROSS; break;
        case 4: idc = IDC_SIZEWE; break;
        case 5: idc = IDC_SIZENS; break;
        case 6: idc = IDC_HAND; break;
        case 7: idc = IDC_SIZEALL; break;
        case 8: idc = IDC_NO; break;
        default: idc = IDC_ARROW; break;
    }
    return LoadCursorW(NULL, idc);
}

struct sillicon_shell_ctx {
    sillicon_shell_hittest_cb hittest_cb;
    sillicon_shell_resize_cb  resize_cb;
    sillicon_shell_input_cb   input_cb;
    void*                     user_ctx;
    ID3D11Device*             device;
    ID3D11DeviceContext*      d3d_ctx;
    IDXGIFactory2*            dxgi_factory;
    ID3D11VertexShader*       vs;
    ID3D11PixelShader*        ps;
    ID3D11PixelShader*        ps_nv12;
    ID3D11Buffer*             cbuf;
    ID3D11SamplerState*       sampler;
    ID3D11RasterizerState*    raster_state;
    sillicon_win32_window_t*  head;
    bool                      class_registered;
    bool                      menu_strip_class_registered;
    bool                      quit_requested;
};

/* Forward declarations for Windows 11 Fluent 2 DWM polish & Acrylic Mac Menu Strip */
static bool sillicon_win32_is_dark_theme(void);
static bool sillicon_win32_apply_dwm_polish(HWND hwnd, bool is_dark, bool enable_acrylic);
static bool sillicon_win32_is_terminal_bundle_id(const char* text);
static void sillicon_win32_show_menu_strip(sillicon_win32_window_t* rec, bool request_if_empty);
static void sillicon_win32_hide_menu_strip(sillicon_win32_window_t* rec);
static void sillicon_win32_reposition_menu_strip(sillicon_win32_window_t* rec);
static void sillicon_win32_refresh_window_theme(sillicon_win32_window_t* rec);
static void sillicon_win32_destroy_menu_strip(sillicon_win32_window_t* rec);
static void sillicon_win32_menu_strip_update_json(sillicon_win32_window_t* rec, const char* json_utf8);
static LRESULT CALLBACK sillicon_menu_strip_wndproc(HWND hwnd, UINT msg, WPARAM wparam, LPARAM lparam);

static uint16_t sillicon_win_vk_to_hid(WPARAM vk, LPARAM lparam) {
    if (vk >= 'A' && vk <= 'Z') return (uint16_t)(0x04 + (vk - 'A'));
    if (vk >= '1' && vk <= '9') return (uint16_t)(0x1E + (vk - '1'));
    if (vk == '0') return 0x27;
    if (vk >= VK_F1 && vk <= VK_F12) return (uint16_t)(0x3A + (vk - VK_F1));
    if (vk >= VK_NUMPAD1 && vk <= VK_NUMPAD9) return (uint16_t)(0x1E + (vk - VK_NUMPAD1));
    if (vk == VK_NUMPAD0) return 0x27;
    switch (vk) {
        case VK_RETURN:     return 0x28;
        case VK_ESCAPE:     return 0x29;
        case VK_BACK:       return 0x2A;
        case VK_TAB:        return 0x2B;
        case VK_SPACE:      return 0x2C;
        case VK_OEM_MINUS:  return 0x2D;
        case VK_OEM_PLUS:   return 0x2E;
        case VK_OEM_4:      return 0x2F;
        case VK_OEM_6:      return 0x30;
        case VK_OEM_5:      return 0x31;
        case VK_OEM_1:      return 0x33;
        case VK_OEM_7:      return 0x34;
        case VK_OEM_3:      return 0x35;
        case VK_OEM_COMMA:  return 0x36;
        case VK_OEM_PERIOD: return 0x37;
        case VK_OEM_2:      return 0x38;
        case VK_CAPITAL:    return 0x39;
        case VK_HOME:       return 0x4A;
        case VK_PRIOR:      return 0x4B;
        case VK_DELETE:     return 0x4C;
        case VK_END:        return 0x4D;
        case VK_NEXT:       return 0x4E;
        case VK_RIGHT:      return 0x4F;
        case VK_LEFT:       return 0x50;
        case VK_DOWN:       return 0x51;
        case VK_UP:         return 0x52;
        case VK_CONTROL:
            return (lparam & (1LL << 24)) ? 0xE4 : 0xE0;
        case VK_LCONTROL:   return 0xE0;
        case VK_RCONTROL:   return 0xE4;
        case VK_SHIFT: {
            UINT sc = (UINT)((lparam >> 16) & 0xFF);
            WPARAM ex = MapVirtualKeyW(sc, MAPVK_VSC_TO_VK_EX);
            return (ex == VK_RSHIFT) ? 0xE5 : 0xE1;
        }
        case VK_LSHIFT:     return 0xE1;
        case VK_RSHIFT:     return 0xE5;
        case VK_MENU:
            return (lparam & (1LL << 24)) ? 0xE6 : 0xE2;
        case VK_LMENU:      return 0xE2;
        case VK_RMENU:      return 0xE6;
        case VK_LWIN:       return 0xE3;
        case VK_RWIN:       return 0xE7;
        default: return 0;
    }
}

static bool sillicon_win_vk_is_printable(WPARAM vk) {
    if (vk >= 'A' && vk <= 'Z') return true;
    if (vk >= '0' && vk <= '9') return true;
    if (vk >= VK_NUMPAD0 && vk <= VK_DIVIDE) return true;
    switch (vk) {
        case VK_SPACE:
        case VK_OEM_1:
        case VK_OEM_PLUS:
        case VK_OEM_COMMA:
        case VK_OEM_MINUS:
        case VK_OEM_PERIOD:
        case VK_OEM_2:
        case VK_OEM_3:
        case VK_OEM_4:
        case VK_OEM_5:
        case VK_OEM_6:
        case VK_OEM_7:
        case VK_OEM_8:
        case VK_OEM_102:
            return true;
        default:
            return false;
    }
}

static bool sillicon_win_has_cmd_modifier(void) {
    return ((GetKeyState(VK_CONTROL) & 0x8000) != 0) ||
           ((GetKeyState(VK_MENU) & 0x8000) != 0) ||
           ((GetKeyState(VK_LWIN) & 0x8000) != 0) ||
           ((GetKeyState(VK_RWIN) & 0x8000) != 0);
}

static void update_video_viewport(sillicon_win32_window_t* rec) {
    if (!rec) return;
    float sw = (rec->swapchain_w > 0) ? (float)rec->swapchain_w : 1280.0f;
    float sh = (rec->swapchain_h > 0) ? (float)rec->swapchain_h : 800.0f;
    if (rec->last_video_w == 0 || rec->last_video_h == 0) {
        rec->content_vp_x = 0.0f;
        rec->content_vp_y = 0.0f;
        rec->content_vp_w = sw;
        rec->content_vp_h = sh;
        return;
    }
    float vid_aspect = (float)rec->last_video_w / (float)rec->last_video_h;
    float win_aspect = sw / sh;
    if (win_aspect > vid_aspect) {
        float vp_h = sh;
        float vp_w = sh * vid_aspect;
        rec->content_vp_x = (sw - vp_w) * 0.5f;
        rec->content_vp_y = 0.0f;
        rec->content_vp_w = vp_w;
        rec->content_vp_h = vp_h;
    } else {
        float vp_w = sw;
        float vp_h = sw / vid_aspect;
        rec->content_vp_x = 0.0f;
        rec->content_vp_y = (sh - vp_h) * 0.5f;
        rec->content_vp_w = vp_w;
        rec->content_vp_h = vp_h;
    }
}

static void emit_win_mouse(
    sillicon_win32_window_t* rec,
    int32_t kind,
    LPARAM lparam,
    uint8_t button,
    float delta_x,
    float delta_y
) {
    if (!rec || !rec->ctx || !rec->ctx->input_cb) return;
    RECT cr;
    GetClientRect(rec->hwnd, &cr);
    float w = (float)(cr.right - cr.left);
    float h = (float)(cr.bottom - cr.top);
    float x = (float)GET_X_LPARAM(lparam);
    float y = (float)GET_Y_LPARAM(lparam);
    float vx = rec->content_vp_x;
    float vy = rec->content_vp_y;
    float vw = (rec->content_vp_w > 1.0f) ? rec->content_vp_w : w;
    float vh = (rec->content_vp_h > 1.0f) ? rec->content_vp_h : h;
    float nx = (vw > 1.0f) ? ((x - vx) / vw) : 0.5f;
    float ny = (vh > 1.0f) ? ((y - vy) / vh) : 0.5f;
    if (nx < 0.0f) nx = 0.0f; else if (nx > 1.0f) nx = 1.0f;
    if (ny < 0.0f) ny = 0.0f; else if (ny > 1.0f) ny = 1.0f;
    rec->ctx->input_cb(
        rec->ctx->user_ctx, rec->window_id, kind, nx, ny, button, delta_x, delta_y, 0, NULL);
}

static int map_zone_to_nchittest(int32_t zone) {
    switch (zone) {
        case 1: return HTCLIENT;
        case 2: return HTCAPTION;
        case 3: return HTLEFT;
        case 4: return HTRIGHT;
        case 5: return HTTOP;
        case 6: return HTBOTTOM;
        case 7: return HTTOPLEFT;
        case 8: return HTTOPRIGHT;
        case 9: return HTBOTTOMLEFT;
        case 10: return HTBOTTOMRIGHT;
        default: return HTCLIENT;
    }
}

static LRESULT CALLBACK sillicon_wndproc(HWND hwnd, UINT msg, WPARAM wparam, LPARAM lparam) {
    sillicon_win32_window_t* rec =
        (sillicon_win32_window_t*)GetWindowLongPtrW(hwnd, GWLP_USERDATA);

    switch (msg) {
        case WM_ERASEBKGND: {
            return 1;
        }
        case WM_PAINT: {
            PAINTSTRUCT ps;
            BeginPaint(hwnd, &ps);
            EndPaint(hwnd, &ps);
            return 0;
        }
        case WM_SETTINGCHANGE: {
            if (rec != NULL && !rec->is_popup &&
                (lparam == 0 || wcscmp((const wchar_t*)lparam, L"ImmersiveColorSet") == 0)) {
                sillicon_win32_refresh_window_theme(rec);
            }
            break;
        }
        case WM_DPICHANGED: {
            const RECT* suggested = (const RECT*)lparam;
            if (suggested != NULL) {
                SetWindowPos(
                    hwnd,
                    NULL,
                    suggested->left,
                    suggested->top,
                    suggested->right - suggested->left,
                    suggested->bottom - suggested->top,
                    SWP_NOZORDER | SWP_NOACTIVATE);
            }
            if (rec != NULL && rec->menu_strip_visible) {
                sillicon_win32_reposition_menu_strip(rec);
            }
            return 0;
        }
        case WM_MOVE:
        case WM_MOVING: {
            if (rec != NULL && rec->menu_strip_visible) {
                sillicon_win32_reposition_menu_strip(rec);
            }
            break;
        }
        case WM_WINDOWPOSCHANGED: {
            if (rec != NULL && rec->menu_strip_visible) {
                if (IsIconic(hwnd) || !IsWindowVisible(hwnd)) {
                    sillicon_win32_hide_menu_strip(rec);
                } else {
                    sillicon_win32_reposition_menu_strip(rec);
                }
            }
            break;
        }
        case WM_NCCALCSIZE: {
            if (wparam == TRUE && rec != NULL && rec->is_popup) {
                return 0;
            }
            break;
        }
        case WM_NCHITTEST: {
            if (rec != NULL && rec->is_popup && rec->ctx != NULL && rec->ctx->hittest_cb != NULL) {
                RECT wr;
                GetWindowRect(hwnd, &wr);
                UINT dpi = GetDpiForWindow(hwnd);
                float scale = (dpi > 0) ? ((float)dpi / 96.0f) : 1.0f;
                float x_pt = ((float)GET_X_LPARAM(lparam) - (float)wr.left) / scale;
                float y_pt = ((float)GET_Y_LPARAM(lparam) - (float)wr.top) / scale;
                float w_pt = (float)(wr.right - wr.left) / scale;
                float h_pt = (float)(wr.bottom - wr.top) / scale;
                int32_t zone = rec->ctx->hittest_cb(
                    rec->ctx->user_ctx, rec->window_id, w_pt, h_pt, x_pt, y_pt);
                return map_zone_to_nchittest(zone);
            }
            break;
        }
        case WM_SIZE: {
            if (rec != NULL && wparam == SIZE_MINIMIZED) {
                sillicon_win32_hide_menu_strip(rec);
                return 0;
            }
            if (rec != NULL && rec->ctx != NULL && wparam != SIZE_MINIMIZED) {
                UINT cw = LOWORD(lparam);
                UINT ch = HIWORD(lparam);
                if (cw > 0 && ch > 0 && rec->swapchain != NULL &&
                    (cw != rec->swapchain_w || ch != rec->swapchain_h)) {
                    ID3D11DeviceContext_OMSetRenderTargets(rec->ctx->d3d_ctx, 0, NULL, NULL);
                    if (rec->rtv != NULL) {
                        ID3D11RenderTargetView_Release(rec->rtv);
                        rec->rtv = NULL;
                    }
                    ID3D11DeviceContext_Flush(rec->ctx->d3d_ctx);
                    if (SUCCEEDED(IDXGISwapChain1_ResizeBuffers(
                            rec->swapchain, 0, cw, ch, DXGI_FORMAT_UNKNOWN, 0))) {
                        rec->swapchain_w = cw;
                        rec->swapchain_h = ch;
                    }
                }
                update_video_viewport(rec);
                if (rec->menu_strip_visible) {
                    sillicon_win32_reposition_menu_strip(rec);
                }
                if (rec->ctx->resize_cb != NULL) {
                    UINT dpi = GetDpiForWindow(hwnd);
                    float scale = (dpi > 0) ? ((float)dpi / 96.0f) : 1.0f;
                    rec->ctx->resize_cb(
                        rec->ctx->user_ctx,
                        rec->window_id,
                        (float)cw / scale,
                        (float)ch / scale);
                }
            }
            return 0;
        }
        case WM_NCMOUSEMOVE: {
            if (rec != NULL && !rec->is_popup && GetForegroundWindow() == hwnd) {
                RECT wr;
                if (GetWindowRect(hwnd, &wr)) {
                    UINT dpi = GetDpiForWindow(hwnd);
                    int edge_px = MulDiv(SILLICON_MENU_STRIP_HOVER_EDGE_PX, (int)(dpi > 0 ? dpi : 96u), 96);
                    int sy = GET_Y_LPARAM(lparam);
                    if (sy >= wr.top && sy <= wr.top + edge_px) {
                        sillicon_win32_show_menu_strip(rec, true);
                    }
                }
            }
            break;
        }
        case WM_MOUSEMOVE: {
            if (rec != NULL && !rec->is_popup && GetForegroundWindow() == hwnd) {
                UINT dpi = GetDpiForWindow(hwnd);
                int edge_px = MulDiv(SILLICON_MENU_STRIP_HOVER_EDGE_PX, (int)(dpi > 0 ? dpi : 96u), 96);
                int cy = GET_Y_LPARAM(lparam);
                if (cy >= 0 && cy <= edge_px) {
                    sillicon_win32_show_menu_strip(rec, true);
                }
            }
            uint8_t btn_mask = ((wparam & MK_LBUTTON) ? 1u : 0u) |
                               ((wparam & MK_RBUTTON) ? 2u : 0u) |
                               ((wparam & MK_MBUTTON) ? 4u : 0u);
            emit_win_mouse(rec, SILLICON_INPUT_MOUSE_MOVE, lparam, btn_mask, 0.0f, 0.0f);
            return 0;
        }
        case WM_LBUTTONDOWN:
        case WM_LBUTTONDBLCLK: {
            SetFocus(hwnd);
            if (rec != NULL) {
                rec->alt_tap_candidate = false;
                if (rec->menu_strip_visible && !rec->menu_strip_popup_open) {
                    sillicon_win32_hide_menu_strip(rec);
                }
                if (rec->pressed_buttons_mask == 0) {
                    SetCapture(hwnd);
                }
                rec->pressed_buttons_mask |= 1u;
            }
            emit_win_mouse(rec, SILLICON_INPUT_MOUSE_DOWN, lparam, 1, 0.0f, 0.0f);
            return 0;
        }
        case WM_LBUTTONUP: {
            if (rec != NULL) {
                rec->pressed_buttons_mask &= (uint8_t)~1u;
                if (rec->pressed_buttons_mask == 0 && GetCapture() == hwnd) {
                    ReleaseCapture();
                }
            }
            emit_win_mouse(rec, SILLICON_INPUT_MOUSE_UP, lparam, 1, 0.0f, 0.0f);
            return 0;
        }
        case WM_RBUTTONDOWN:
        case WM_RBUTTONDBLCLK: {
            SetFocus(hwnd);
            if (rec != NULL) {
                rec->alt_tap_candidate = false;
                if (rec->menu_strip_visible && !rec->menu_strip_popup_open) {
                    sillicon_win32_hide_menu_strip(rec);
                }
                if (rec->pressed_buttons_mask == 0) {
                    SetCapture(hwnd);
                }
                rec->pressed_buttons_mask |= 2u;
            }
            emit_win_mouse(rec, SILLICON_INPUT_MOUSE_DOWN, lparam, 2, 0.0f, 0.0f);
            return 0;
        }
        case WM_RBUTTONUP: {
            if (rec != NULL) {
                rec->pressed_buttons_mask &= (uint8_t)~2u;
                if (rec->pressed_buttons_mask == 0 && GetCapture() == hwnd) {
                    ReleaseCapture();
                }
            }
            emit_win_mouse(rec, SILLICON_INPUT_MOUSE_UP, lparam, 2, 0.0f, 0.0f);
            return 0;
        }
        case WM_MBUTTONDOWN:
        case WM_MBUTTONDBLCLK: {
            SetFocus(hwnd);
            if (rec != NULL) {
                rec->alt_tap_candidate = false;
                if (rec->menu_strip_visible && !rec->menu_strip_popup_open) {
                    sillicon_win32_hide_menu_strip(rec);
                }
                if (rec->pressed_buttons_mask == 0) {
                    SetCapture(hwnd);
                }
                rec->pressed_buttons_mask |= 4u;
            }
            emit_win_mouse(rec, SILLICON_INPUT_MOUSE_DOWN, lparam, 3, 0.0f, 0.0f);
            return 0;
        }
        case WM_MBUTTONUP: {
            if (rec != NULL) {
                rec->pressed_buttons_mask &= (uint8_t)~4u;
                if (rec->pressed_buttons_mask == 0 && GetCapture() == hwnd) {
                    ReleaseCapture();
                }
            }
            emit_win_mouse(rec, SILLICON_INPUT_MOUSE_UP, lparam, 3, 0.0f, 0.0f);
            return 0;
        }
        case WM_MOUSEWHEEL: {
            POINT pt = {GET_X_LPARAM(lparam), GET_Y_LPARAM(lparam)};
            ScreenToClient(hwnd, &pt);
            float dy = (float)GET_WHEEL_DELTA_WPARAM(wparam) / 4.0f;
            emit_win_mouse(
                rec, SILLICON_INPUT_SCROLL, MAKELPARAM((WORD)(SHORT)pt.x, (WORD)(SHORT)pt.y), 0, 0.0f, dy);
            return 0;
        }
        case WM_MOUSEHWHEEL: {
            POINT pt = {GET_X_LPARAM(lparam), GET_Y_LPARAM(lparam)};
            ScreenToClient(hwnd, &pt);
            float dx = -(float)GET_WHEEL_DELTA_WPARAM(wparam) / 4.0f;
            emit_win_mouse(
                rec, SILLICON_INPUT_SCROLL, MAKELPARAM((WORD)(SHORT)pt.x, (WORD)(SHORT)pt.y), 0, dx, 0.0f);
            return 0;
        }
        case WM_CAPTURECHANGED: {
            if (rec != NULL && (HWND)lparam != hwnd) {
                rec->pressed_buttons_mask = 0;
            }
            return 0;
        }
        case WM_ACTIVATE: {
            if (rec != NULL && LOWORD(wparam) == WA_INACTIVE) {
                rec->alt_tap_candidate = false;
                HWND next_hwnd = (HWND)lparam;
                if (next_hwnd != rec->menu_strip_hwnd && !rec->menu_strip_popup_open) {
                    sillicon_win32_hide_menu_strip(rec);
                }
            }
            break;
        }
        case WM_KILLFOCUS: {
            if (rec != NULL) {
                rec->alt_tap_candidate = false;
                HWND next_focus = (HWND)wparam;
                if (next_focus != rec->menu_strip_hwnd && !rec->menu_strip_popup_open) {
                    sillicon_win32_hide_menu_strip(rec);
                }
                rec->pending_high_surrogate = 0;
                memset(rec->shortcut_key_sent, 0, sizeof(rec->shortcut_key_sent));
                if (rec->pressed_buttons_mask != 0) {
                    uint8_t mask = rec->pressed_buttons_mask;
                    rec->pressed_buttons_mask = 0;
                    if (GetCapture() == hwnd) {
                        ReleaseCapture();
                    }
                    if (rec->ctx != NULL && rec->ctx->input_cb != NULL) {
                        if (mask & 1u) {
                            rec->ctx->input_cb(
                                rec->ctx->user_ctx, rec->window_id, SILLICON_INPUT_MOUSE_UP,
                                0.5f, 0.5f, 1, 0.0f, 0.0f, 0, NULL);
                        }
                        if (mask & 2u) {
                            rec->ctx->input_cb(
                                rec->ctx->user_ctx, rec->window_id, SILLICON_INPUT_MOUSE_UP,
                                0.5f, 0.5f, 2, 0.0f, 0.0f, 0, NULL);
                        }
                        if (mask & 4u) {
                            rec->ctx->input_cb(
                                rec->ctx->user_ctx, rec->window_id, SILLICON_INPUT_MOUSE_UP,
                                0.5f, 0.5f, 3, 0.0f, 0.0f, 0, NULL);
                        }
                    }
                }
                if (rec->ctx != NULL && rec->ctx->input_cb != NULL) {
                    rec->ctx->input_cb(
                        rec->ctx->user_ctx, rec->window_id, SILLICON_INPUT_KEY_UP,
                        0.0f, 0.0f, 0, 0.0f, 0.0f, (uint16_t)SILLICON_KEY_RELEASE_ALL_MODIFIERS, NULL);
                }
            }
            return 0;
        }
        case WM_CHAR: {
            if (rec != NULL && rec->ctx != NULL && rec->ctx->input_cb != NULL) {
                if (sillicon_win_has_cmd_modifier()) {
                    rec->pending_high_surrogate = 0;
                    return 0;
                }
                wchar_t wch = (wchar_t)wparam;
                if (wch >= 0xD800 && wch <= 0xDBFF) {
                    rec->pending_high_surrogate = wch;
                    return 0;
                }
                wchar_t wbuf[3] = {0, 0, 0};
                int wlen = 0;
                if (wch >= 0xDC00 && wch <= 0xDFFF) {
                    if (rec->pending_high_surrogate != 0) {
                        wbuf[0] = rec->pending_high_surrogate;
                        wbuf[1] = wch;
                        wlen = 2;
                    }
                    rec->pending_high_surrogate = 0;
                } else {
                    rec->pending_high_surrogate = 0;
                    if (wch >= 32 && wch != 127) {
                        wbuf[0] = wch;
                        wlen = 1;
                    }
                }
                if (wlen > 0) {
                    char utf8[16] = {0};
                    if (WideCharToMultiByte(CP_UTF8, 0, wbuf, wlen, utf8, sizeof(utf8) - 1, NULL, NULL) > 0) {
                        rec->ctx->input_cb(
                            rec->ctx->user_ctx, rec->window_id, SILLICON_INPUT_UNICODE_TEXT,
                            0.0f, 0.0f, 0, 0.0f, 0.0f, 0, utf8);
                    }
                }
            }
            return 0;
        }
        case WM_SYSKEYDOWN:
            if (rec != NULL && !rec->is_popup) {
                if (wparam == VK_MENU) {
                    bool is_repeat = (lparam & (1LL << 30)) != 0;
                    if (!is_repeat) {
                        rec->alt_tap_candidate = true;
                    }
                } else {
                    rec->alt_tap_candidate = false;
                }
            }
            if ((GetKeyState(VK_MENU) & 0x8000) != 0 && (wparam == 'M' || wparam == 'm')) {
                if (rec != NULL && rec->ctx != NULL && rec->ctx->input_cb != NULL) {
                    rec->menu_strip_pending_fetch = true;
                    rec->ctx->input_cb(
                        rec->ctx->user_ctx, rec->window_id, SILLICON_INPUT_MENU_REQUEST,
                        0.0f, 0.0f, 0, 0.0f, 0.0f, 0, NULL);
                }
                return 0;
            }
            if (wparam == VK_F4) {
                break;
            }
            /* fallthrough */
        case WM_KEYDOWN: {
            if (rec != NULL && wparam != VK_MENU) {
                rec->alt_tap_candidate = false;
            }
            if (msg == WM_KEYDOWN && wparam == VK_ESCAPE &&
                rec != NULL && rec->menu_strip_visible && !rec->menu_strip_popup_open) {
                sillicon_win32_hide_menu_strip(rec);
                return 0;
            }
            if (rec != NULL && rec->ctx != NULL && rec->ctx->input_cb != NULL) {
                uint16_t hid = sillicon_win_vk_to_hid(wparam, lparam);
                bool is_repeat = (lparam & (1LL << 30)) != 0;
                if (sillicon_win_vk_is_printable(wparam)) {
                    if (hid != 0 && sillicon_win_has_cmd_modifier()) {
                        rec->shortcut_key_sent[wparam & 0xFF] = true;
                        rec->ctx->input_cb(
                            rec->ctx->user_ctx, rec->window_id, SILLICON_INPUT_KEY_DOWN,
                            0.0f, 0.0f, 0, 0.0f, 0.0f, hid, NULL);
                    }
                } else if (hid != 0) {
                    if (!(hid >= 0xE0 && hid <= 0xE7 && is_repeat)) {
                        rec->ctx->input_cb(
                            rec->ctx->user_ctx, rec->window_id, SILLICON_INPUT_KEY_DOWN,
                            0.0f, 0.0f, 0, 0.0f, 0.0f, hid, NULL);
                    }
                }
            }
            if (msg == WM_SYSKEYDOWN) {
                return 0;
            }
            break;
        }
        case WM_SYSKEYUP:
        case WM_KEYUP: {
            bool trigger_alt_tap = false;
            if (rec != NULL && !rec->is_popup && wparam == VK_MENU && rec->alt_tap_candidate) {
                rec->alt_tap_candidate = false;
                trigger_alt_tap = true;
            }
            if (rec != NULL && rec->ctx != NULL && rec->ctx->input_cb != NULL) {
                uint16_t hid = sillicon_win_vk_to_hid(wparam, lparam);
                if (sillicon_win_vk_is_printable(wparam)) {
                    if (rec->shortcut_key_sent[wparam & 0xFF]) {
                        rec->shortcut_key_sent[wparam & 0xFF] = false;
                        if (hid != 0) {
                            rec->ctx->input_cb(
                                rec->ctx->user_ctx, rec->window_id, SILLICON_INPUT_KEY_UP,
                                0.0f, 0.0f, 0, 0.0f, 0.0f, hid, NULL);
                        }
                    }
                } else if (hid != 0) {
                    rec->ctx->input_cb(
                        rec->ctx->user_ctx, rec->window_id, SILLICON_INPUT_KEY_UP,
                        0.0f, 0.0f, 0, 0.0f, 0.0f, hid, NULL);
                }
            }
            if (trigger_alt_tap) {
                if (rec->menu_strip_visible) {
                    sillicon_win32_hide_menu_strip(rec);
                } else {
                    sillicon_win32_show_menu_strip(rec, true);
                }
                return 0;
            }
            if (msg == WM_SYSKEYUP) {
                return 0;
            }
            break;
        }
        case WM_IME_STARTCOMPOSITION:
        case WM_IME_COMPOSITION: {
            if (rec != NULL) {
                sillicon_win32_apply_ime_caret(hwnd, rec);
            }
            break;
        }
        case WM_SYSCOMMAND: {
            if (((UINT)wparam & 0xFFF0u) == IDM_SILLICON_MAC_MENU) {
                if (rec != NULL && rec->ctx != NULL && rec->ctx->input_cb != NULL) {
                    rec->menu_strip_pending_fetch = true;
                    rec->ctx->input_cb(
                        rec->ctx->user_ctx, rec->window_id, SILLICON_INPUT_MENU_REQUEST,
                        0.0f, 0.0f, 0, 0.0f, 0.0f, 0, NULL);
                }
                return 0;
            }
            break;
        }
        case WM_SETCURSOR: {
            if (LOWORD(lparam) == HTCLIENT && rec != NULL && rec->current_cursor != NULL) {
                SetCursor(rec->current_cursor);
                return TRUE;
            }
            break;
        }
        case WM_DROPFILES: {
            if (rec != NULL && rec->ctx != NULL && rec->ctx->input_cb != NULL) {
                HDROP hdrop = (HDROP)wparam;
                UINT count = DragQueryFileW(hdrop, 0xFFFFFFFFu, NULL, 0);
                for (UINT i = 0; i < count; ++i) {
                    UINT wlen = DragQueryFileW(hdrop, i, NULL, 0);
                    if (wlen > 0 && wlen < 32768u) {
                        wchar_t* wpath = (wchar_t*)calloc((size_t)wlen + 1u, sizeof(wchar_t));
                        if (wpath != NULL) {
                            if (DragQueryFileW(hdrop, i, wpath, wlen + 1u) > 0) {
                                int ulen = WideCharToMultiByte(
                                    CP_UTF8, 0, wpath, -1, NULL, 0, NULL, NULL);
                                if (ulen > 1) {
                                    char* upath = (char*)calloc((size_t)ulen, 1u);
                                    if (upath != NULL) {
                                        WideCharToMultiByte(
                                            CP_UTF8, 0, wpath, -1, upath, ulen, NULL, NULL);
                                        rec->ctx->input_cb(
                                            rec->ctx->user_ctx,
                                            rec->window_id,
                                            SILLICON_INPUT_FILE_DROP,
                                            0.5f,
                                            0.5f,
                                            0,
                                            0.0f,
                                            0.0f,
                                            0,
                                            upath);
                                        free(upath);
                                    }
                                }
                            }
                            free(wpath);
                        }
                    }
                }
                DragFinish(hdrop);
            }
            return 0;
        }
        case WM_CLOSE: {
            if (rec != NULL && rec->is_popup) {
                DestroyWindow(hwnd);
                return 0;
            }
            PostQuitMessage(0);
            return 0;
        }
        case WM_DESTROY: {
            return 0;
        }
        default:
            break;
    }
    return DefWindowProcW(hwnd, msg, wparam, lparam);
}

static void apply_app_user_model_id(HWND hwnd, const char* aumid_utf8) {
    if (aumid_utf8 == NULL || aumid_utf8[0] == '\0') {
        return;
    }
    wchar_t wide_aumid[256];
    if (MultiByteToWideChar(CP_UTF8, 0, aumid_utf8, -1, wide_aumid, 256) <= 0) {
        return;
    }
    IPropertyStore* store = NULL;
    if (SUCCEEDED(SHGetPropertyStoreForWindow(hwnd, &IID_IPropertyStore, (void**)&store)) &&
        store != NULL) {
        PROPVARIANT pv;
        pv.vt      = VT_LPWSTR;
        pv.pwszVal = wide_aumid;
        IPropertyStore_SetValue(store, &PKEY_AppUserModel_ID, &pv);
        IPropertyStore_Commit(store);
        IPropertyStore_Release(store);
    }
}

sillicon_shell_ctx_t* sillicon_shell_create(
    sillicon_shell_hittest_cb hittest_cb,
    sillicon_shell_resize_cb  resize_cb,
    void*                     user_ctx
) {
    sillicon_shell_ctx_t* ctx = (sillicon_shell_ctx_t*)calloc(1, sizeof(*ctx));
    if (ctx == NULL) {
        return NULL;
    }
    ctx->hittest_cb = hittest_cb;
    ctx->resize_cb  = resize_cb;
    ctx->user_ctx   = user_ctx;

    D3D_FEATURE_LEVEL levels[] = {D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0};
    HRESULT hr = D3D11CreateDevice(
        NULL,
        D3D_DRIVER_TYPE_HARDWARE,
        NULL,
        D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
        levels,
        2,
        D3D11_SDK_VERSION,
        &ctx->device,
        NULL,
        &ctx->d3d_ctx);
    if (FAILED(hr) || ctx->device == NULL) {
        hr = D3D11CreateDevice(
            NULL,
            D3D_DRIVER_TYPE_HARDWARE,
            NULL,
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            levels,
            2,
            D3D11_SDK_VERSION,
            &ctx->device,
            NULL,
            &ctx->d3d_ctx);
    }
    if (FAILED(hr) || ctx->device == NULL) {
        free(ctx);
        return NULL;
    }

    ID3D10Multithread* mt = NULL;
    if (SUCCEEDED(ID3D11Device_QueryInterface(ctx->device, &SILLICON_IID_ID3D10Multithread, (void**)&mt)) &&
        mt != NULL) {
        ID3D10Multithread_SetMultithreadProtected(mt, TRUE);
        ID3D10Multithread_Release(mt);
    }

    IDXGIDevice* dxgi_dev = NULL;
    IDXGIAdapter* adapter = NULL;
    if (SUCCEEDED(ID3D11Device_QueryInterface(ctx->device, &SILLICON_IID_IDXGIDevice, (void**)&dxgi_dev))) {
        if (SUCCEEDED(IDXGIDevice_GetAdapter(dxgi_dev, &adapter))) {
            IDXGIAdapter_GetParent(adapter, &SILLICON_IID_IDXGIFactory2, (void**)&ctx->dxgi_factory);
            IDXGIAdapter_Release(adapter);
        }
        IDXGIDevice_Release(dxgi_dev);
    }

    ID3DBlob* vs_blob = NULL;
    ID3DBlob* ps_blob = NULL;
    if (SUCCEEDED(D3DCompile(kSilliconHlslVsSrc, strlen(kSilliconHlslVsSrc), NULL, NULL, NULL,
                             "vs_quad", "vs_5_0", 0, 0, &vs_blob, NULL)) && vs_blob != NULL) {
        ID3D11Device_CreateVertexShader(
            ctx->device, ID3D10Blob_GetBufferPointer(vs_blob),
            ID3D10Blob_GetBufferSize(vs_blob), NULL, &ctx->vs);
        ID3D10Blob_Release(vs_blob);
    }
    if (SUCCEEDED(D3DCompile(kSilliconHlslPsBgraSrc, strlen(kSilliconHlslPsBgraSrc), NULL, NULL, NULL,
                             "ps_uv_crop", "ps_5_0", 0, 0, &ps_blob, NULL)) && ps_blob != NULL) {
        ID3D11Device_CreatePixelShader(
            ctx->device, ID3D10Blob_GetBufferPointer(ps_blob),
            ID3D10Blob_GetBufferSize(ps_blob), NULL, &ctx->ps);
        ID3D10Blob_Release(ps_blob);
        ps_blob = NULL;
    }
    if (SUCCEEDED(D3DCompile(kSilliconHlslPsNv12Src, strlen(kSilliconHlslPsNv12Src), NULL, NULL, NULL,
                             "ps_uv_crop_nv12", "ps_5_0", 0, 0, &ps_blob, NULL)) && ps_blob != NULL) {
        ID3D11Device_CreatePixelShader(
            ctx->device, ID3D10Blob_GetBufferPointer(ps_blob),
            ID3D10Blob_GetBufferSize(ps_blob), NULL, &ctx->ps_nv12);
        ID3D10Blob_Release(ps_blob);
    }

    D3D11_RASTERIZER_DESC rd;
    memset(&rd, 0, sizeof(rd));
    rd.FillMode        = D3D11_FILL_SOLID;
    rd.CullMode        = D3D11_CULL_NONE;
    rd.DepthClipEnable = FALSE;
    ID3D11Device_CreateRasterizerState(ctx->device, &rd, &ctx->raster_state);

    D3D11_BUFFER_DESC cbd;
    memset(&cbd, 0, sizeof(cbd));
    cbd.ByteWidth      = sizeof(sillicon_hlsl_uniforms_t);
    cbd.Usage          = D3D11_USAGE_DYNAMIC;
    cbd.BindFlags      = D3D11_BIND_CONSTANT_BUFFER;
    cbd.CPUAccessFlags = D3D11_CPU_ACCESS_WRITE;
    ID3D11Device_CreateBuffer(ctx->device, &cbd, NULL, &ctx->cbuf);

    D3D11_SAMPLER_DESC sd;
    memset(&sd, 0, sizeof(sd));
    sd.Filter   = D3D11_FILTER_MIN_MAG_MIP_LINEAR;
    sd.AddressU = D3D11_TEXTURE_ADDRESS_CLAMP;
    sd.AddressV = D3D11_TEXTURE_ADDRESS_CLAMP;
    sd.AddressW = D3D11_TEXTURE_ADDRESS_CLAMP;
    ID3D11Device_CreateSamplerState(ctx->device, &sd, &ctx->sampler);

    WNDCLASSEXW wc;
    memset(&wc, 0, sizeof(wc));
    wc.cbSize        = sizeof(wc);
    wc.lpfnWndProc   = sillicon_wndproc;
    wc.hInstance     = GetModuleHandleW(NULL);
    wc.hCursor       = LoadCursorW(NULL, IDC_ARROW);
    wc.lpszClassName = L"SilliconCoherenceWindow";
    if (RegisterClassExW(&wc) != 0) {
        ctx->class_registered = true;
    }

    WNDCLASSEXW strip_wc;
    memset(&strip_wc, 0, sizeof(strip_wc));
    strip_wc.cbSize        = sizeof(strip_wc);
    strip_wc.style         = CS_HREDRAW | CS_VREDRAW;
    strip_wc.lpfnWndProc   = sillicon_menu_strip_wndproc;
    strip_wc.hInstance     = GetModuleHandleW(NULL);
    strip_wc.hCursor       = LoadCursorW(NULL, IDC_ARROW);
    strip_wc.lpszClassName = SILLICON_MENU_STRIP_CLASS_NAME;
    if (RegisterClassExW(&strip_wc) != 0) {
        ctx->menu_strip_class_registered = true;
    }

    return ctx;
}

void sillicon_shell_destroy(sillicon_shell_ctx_t* ctx) {
    if (ctx == NULL) {
        return;
    }
    sillicon_win32_window_t* cur = ctx->head;
    while (cur != NULL) {
        sillicon_win32_window_t* next = cur->next;
        sillicon_win32_destroy_menu_strip(cur);
        if (cur->rtv != NULL) ID3D11RenderTargetView_Release(cur->rtv);
        if (cur->swapchain != NULL) IDXGISwapChain1_Release(cur->swapchain);
        if (cur->hwnd != NULL) DestroyWindow(cur->hwnd);
        if (cur->hicon != NULL) DestroyIcon(cur->hicon);
        free(cur);
        cur = next;
    }
    if (ctx->raster_state) ID3D11RasterizerState_Release(ctx->raster_state);
    if (ctx->sampler) ID3D11SamplerState_Release(ctx->sampler);
    if (ctx->cbuf) ID3D11Buffer_Release(ctx->cbuf);
    if (ctx->ps_nv12) ID3D11PixelShader_Release(ctx->ps_nv12);
    if (ctx->ps) ID3D11PixelShader_Release(ctx->ps);
    if (ctx->vs) ID3D11VertexShader_Release(ctx->vs);
    if (ctx->dxgi_factory) IDXGIFactory2_Release(ctx->dxgi_factory);
    if (ctx->d3d_ctx) ID3D11DeviceContext_Release(ctx->d3d_ctx);
    if (ctx->device) ID3D11Device_Release(ctx->device);
    free(ctx);
}

void sillicon_shell_set_input_callback(
    sillicon_shell_ctx_t*   ctx,
    sillicon_shell_input_cb input_cb
) {
    if (ctx != NULL) {
        ctx->input_cb = input_cb;
    }
}

void* sillicon_shell_gpu_device(sillicon_shell_ctx_t* ctx) {
    return ctx ? (void*)ctx->device : NULL;
}

static sillicon_win32_window_t* find_window_record(sillicon_shell_ctx_t* ctx, uint64_t window_id) {
    for (sillicon_win32_window_t* cursor = ctx->head; cursor != NULL; cursor = cursor->next) {
        if (cursor->window_id == window_id) return cursor;
    }
    return NULL;
}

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
) {
    (void)parent_window_id;
    if (ctx == NULL || bounds_pt == NULL || uv_crop == NULL) {
        return -1;
    }
    sillicon_win32_window_t* rec = find_window_record(ctx, window_id);
    if (rec == NULL) {
        rec = (sillicon_win32_window_t*)calloc(1, sizeof(*rec));
        if (rec == NULL) return -1;
        rec->window_id                    = window_id;
        rec->ctx                          = ctx;
        rec->current_cursor               = LoadCursorW(NULL, IDC_ARROW);
        rec->hovered_menu_index           = -1;
        rec->active_menu_index            = -1;
        rec->menu_strip_remap_ctrl_to_cmd = !sillicon_win32_is_terminal_bundle_id(app_user_model_id_utf8);
        wcsncpy(rec->menu_strip_source_host, L"Mac", 127);

        DWORD style = is_overflow_popup ? (WS_POPUP | WS_THICKFRAME) : WS_OVERLAPPEDWINDOW;
        DWORD ex_style = is_overflow_popup ? (WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW)
                                           : WS_EX_APPWINDOW;
        rec->win_style    = style;
        rec->win_ex_style = ex_style;

        UINT dpi = GetDpiForSystem();
        float dpi_scale = (dpi > 0) ? ((float)dpi / 96.0f) : 1.0f;
        LONG client_w = 0;
        LONG client_h = 0;
        int outer_w = 0;
        int outer_h = 0;
        int init_x = 0;
        int init_y = 0;
        HWND owner_hwnd = NULL;

        if (is_overflow_popup) {
            client_w = (LONG)((bounds_pt->width * dpi_scale) + 0.5f);
            client_h = (LONG)((bounds_pt->height * dpi_scale) + 0.5f);
            if (client_w < 24) client_w = 24;
            if (client_h < 24) client_h = 24;
            outer_w = (int)client_w;
            outer_h = (int)client_h;
            init_x = (int)(bounds_pt->x * dpi_scale);
            init_y = (int)(bounds_pt->y * dpi_scale);
            if (parent_window_id != 0) {
                sillicon_win32_window_t* parent_rec = find_window_record(ctx, parent_window_id);
                if (parent_rec != NULL) {
                    owner_hwnd = parent_rec->hwnd;
                }
            }
        } else {
            RECT wa = {0, 0, 1920, 1040};
            SystemParametersInfoW(SPI_GETWORKAREA, 0, &wa, 0);
            float wa_w = (float)(wa.right - wa.left);
            float wa_h = (float)(wa.bottom - wa.top);

            float want_w = (bounds_pt->width > 100.0f ? bounds_pt->width : 1280.0f) * dpi_scale;
            float want_h = (bounds_pt->height > 100.0f ? bounds_pt->height : 800.0f) * dpi_scale;
            float max_w = wa_w * 0.86f;
            float max_h = wa_h * 0.86f;
            float fit = 1.0f;
            if (want_w > max_w || want_h > max_h) {
                float fw = max_w / want_w;
                float fh = max_h / want_h;
                fit = (fw < fh) ? fw : fh;
            } else if (want_w < wa_w * 0.52f && want_h < wa_h * 0.52f) {
                float fw = (wa_w * 0.72f) / want_w;
                float fh = (wa_h * 0.72f) / want_h;
                float up = (fw < fh) ? fw : fh;
                fit = (up > 1.25f) ? 1.25f : up;
            }
            client_w = (LONG)(want_w * fit);
            client_h = (LONG)(want_h * fit);
            if (client_w < 640) client_w = 640;
            if (client_h < 420) client_h = 420;

            RECT adj = {0, 0, client_w, client_h};
            AdjustWindowRectExForDpi(&adj, style, FALSE, ex_style, dpi);
            outer_w = (int)(adj.right - adj.left);
            outer_h = (int)(adj.bottom - adj.top);
            init_x = (int)wa.left + (int)((wa_w - (float)outer_w) * 0.5f);
            init_y = (int)wa.top + (int)((wa_h - (float)outer_h) * 0.5f);
            if (init_x < (int)wa.left) init_x = (int)wa.left;
            if (init_y < (int)wa.top) init_y = (int)wa.top;
        }

        wchar_t wtitle[256] = L"Sillicon";
        if (title_utf8 != NULL) {
            MultiByteToWideChar(CP_UTF8, 0, title_utf8, -1, wtitle, 256);
        }
        wcsncpy(rec->menu_strip_app_name, wtitle, 127);
        rec->menu_strip_app_name[127] = L'\0';

        rec->hwnd = CreateWindowExW(
            ex_style,
            L"SilliconCoherenceWindow",
            wtitle,
            style,
            init_x,
            init_y,
            outer_w,
            outer_h,
            owner_hwnd,
            NULL,
            GetModuleHandleW(NULL),
            NULL);
        if (rec->hwnd == NULL) {
            free(rec);
            return -2;
        }
        SetWindowLongPtrW(rec->hwnd, GWLP_USERDATA, (LONG_PTR)rec);
        if (!is_overflow_popup) {
            DragAcceptFiles(rec->hwnd, TRUE);
            HMENU sys_menu = GetSystemMenu(rec->hwnd, FALSE);
            if (sys_menu != NULL) {
                AppendMenuW(sys_menu, MF_SEPARATOR, 0, NULL);
                AppendMenuW(sys_menu, MF_STRING, (UINT_PTR)IDM_SILLICON_MAC_MENU, L"Mac 菜单 / Mac Menu\tAlt+M");
            }
        }

        bool is_dark = sillicon_win32_is_dark_theme();
        rec->menu_strip_dark_theme = is_dark;
        sillicon_win32_apply_dwm_polish(rec->hwnd, is_dark, false);
        apply_app_user_model_id(rec->hwnd, app_user_model_id_utf8);

        if (ctx->dxgi_factory != NULL) {
            RECT cr;
            GetClientRect(rec->hwnd, &cr);
            UINT cw = (cr.right > cr.left) ? (UINT)(cr.right - cr.left) : 0;
            UINT ch = (cr.bottom > cr.top) ? (UINT)(cr.bottom - cr.top) : 0;
            DXGI_SWAP_CHAIN_DESC1 scd;
            memset(&scd, 0, sizeof(scd));
            scd.Width       = cw > 1 ? cw : (UINT)client_w;
            scd.Height      = ch > 1 ? ch : (UINT)client_h;
            rec->swapchain_w = scd.Width;
            rec->swapchain_h = scd.Height;
            rec->content_vp_x = 0.0f;
            rec->content_vp_y = 0.0f;
            rec->content_vp_w = (float)scd.Width;
            rec->content_vp_h = (float)scd.Height;
            scd.Format      = DXGI_FORMAT_B8G8R8A8_UNORM;
            scd.SampleDesc.Count = 1;
            scd.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
            scd.BufferCount = 2;
            scd.SwapEffect  = DXGI_SWAP_EFFECT_FLIP_DISCARD;
            if (SUCCEEDED(IDXGIFactory2_CreateSwapChainForHwnd(
                    ctx->dxgi_factory, (IUnknown*)ctx->device, rec->hwnd, &scd, NULL, NULL, &rec->swapchain)) &&
                rec->swapchain != NULL) {
                ID3D11Texture2D* back = NULL;
                if (SUCCEEDED(IDXGISwapChain1_GetBuffer(rec->swapchain, 0, &SILLICON_IID_ID3D11Texture2D, (void**)&back)) && back != NULL) {
                    ID3D11Device_CreateRenderTargetView(ctx->device, (ID3D11Resource*)back, NULL, &rec->rtv);
                    ID3D11Texture2D_Release(back);
                }
                if (rec->rtv != NULL) {
                    const float init_col[4] = {0.08f, 0.09f, 0.11f, 1.0f};
                    ID3D11DeviceContext_ClearRenderTargetView(ctx->d3d_ctx, rec->rtv, init_col);
                    IDXGISwapChain1_Present(rec->swapchain, 0, 0);
                }
            }
        }

        rec->next = ctx->head;
        ctx->head = rec;
    } else if (is_overflow_popup) {
        UINT dpi = GetDpiForWindow(rec->hwnd);
        float dpi_scale = (dpi > 0) ? ((float)dpi / 96.0f) : 1.0f;
        int pw = (int)(bounds_pt->width * dpi_scale);
        int ph = (int)(bounds_pt->height * dpi_scale);
        if (pw < 24) pw = 24;
        if (ph < 24) ph = 24;
        SetWindowPos(
            rec->hwnd,
            HWND_TOPMOST,
            (int)(bounds_pt->x * dpi_scale),
            (int)(bounds_pt->y * dpi_scale),
            pw,
            ph,
            SWP_NOACTIVATE);
    }

    rec->uv_crop        = *uv_crop;
    rec->fake_minimized = fake_minimized_keepalive;
    rec->is_popup       = is_overflow_popup;

    if (fake_minimized_keepalive) {
        sillicon_win32_hide_menu_strip(rec);
        ShowWindow(rec->hwnd, SW_HIDE);
    } else if (is_overflow_popup) {
        ShowWindow(rec->hwnd, SW_SHOWNOACTIVATE);
    } else {
        ShowWindow(rec->hwnd, SW_SHOW);
    }
    return 0;
}

int32_t sillicon_shell_close_window(sillicon_shell_ctx_t* ctx, uint64_t window_id) {
    if (ctx == NULL) return -1;
    sillicon_win32_window_t** pp = &ctx->head;
    while (*pp != NULL) {
        if ((*pp)->window_id == window_id) {
            sillicon_win32_window_t* victim = *pp;
            *pp = victim->next;
            sillicon_win32_destroy_menu_strip(victim);
            if (victim->rtv) ID3D11RenderTargetView_Release(victim->rtv);
            if (victim->swapchain) IDXGISwapChain1_Release(victim->swapchain);
            if (victim->hwnd) DestroyWindow(victim->hwnd);
            if (victim->hicon) DestroyIcon(victim->hicon);
            free(victim);
            return 0;
        }
        pp = &((*pp)->next);
    }
    return 0;
}

static int32_t sillicon_win_prepare_srvs(
    sillicon_shell_ctx_t*       ctx,
    uint32_t                    chroma_format,
    uint32_t                    width_px,
    uint32_t                    height_px,
    uint64_t                    native_handle_or_iosurface_id,
    void*                       cv_pixel_buffer_ref,
    ID3D11ShaderResourceView*   out_srvs[2],
    UINT*                       out_srv_count,
    ID3D11PixelShader**         out_ps,
    uint32_t*                   out_active_w,
    uint32_t*                   out_active_h,
    float*                      out_crop_x,
    float*                      out_crop_y
) {
    out_srvs[0] = NULL;
    out_srvs[1] = NULL;
    *out_srv_count = 1;
    *out_ps = ctx->ps;

    ID3D11Texture2D* shared_tex = NULL;
    HRESULT hr = E_FAIL;
    if (native_handle_or_iosurface_id != 0) {
        ID3D11Device1* dev1 = NULL;
        if (SUCCEEDED(ID3D11Device_QueryInterface(ctx->device, &SILLICON_IID_ID3D11Device1, (void**)&dev1)) &&
            dev1 != NULL) {
            hr = ID3D11Device1_OpenSharedResource1(
                dev1,
                (HANDLE)(uintptr_t)native_handle_or_iosurface_id,
                &SILLICON_IID_ID3D11Texture2D,
                (void**)&shared_tex);
            ID3D11Device1_Release(dev1);
        }
        if (shared_tex == NULL) {
            hr = ID3D11Device_OpenSharedResource(
                ctx->device,
                (HANDLE)(uintptr_t)native_handle_or_iosurface_id,
                &SILLICON_IID_ID3D11Texture2D,
                (void**)&shared_tex);
        }
    }
    if (shared_tex == NULL && cv_pixel_buffer_ref != NULL) {
        shared_tex = (ID3D11Texture2D*)cv_pixel_buffer_ref;
        ID3D11Texture2D_AddRef(shared_tex);
    }
    if (shared_tex == NULL) {
        return -2;
    }

    D3D11_TEXTURE2D_DESC tdesc;
    memset(&tdesc, 0, sizeof(tdesc));
    ID3D11Texture2D_GetDesc(shared_tex, &tdesc);
    bool is_nv12 = (chroma_format == 1) || (tdesc.Format == DXGI_FORMAT_NV12);

    if (is_nv12 && ctx->ps_nv12 != NULL) {
        D3D11_SHADER_RESOURCE_VIEW_DESC y_desc;
        memset(&y_desc, 0, sizeof(y_desc));
        y_desc.Format              = DXGI_FORMAT_R8_UNORM;
        y_desc.ViewDimension       = D3D11_SRV_DIMENSION_TEXTURE2D;
        y_desc.Texture2D.MipLevels = 1;

        D3D11_SHADER_RESOURCE_VIEW_DESC uv_desc;
        memset(&uv_desc, 0, sizeof(uv_desc));
        uv_desc.Format              = DXGI_FORMAT_R8G8_UNORM;
        uv_desc.ViewDimension       = D3D11_SRV_DIMENSION_TEXTURE2D;
        uv_desc.Texture2D.MipLevels = 1;

        HRESULT hy = ID3D11Device_CreateShaderResourceView(
            ctx->device, (ID3D11Resource*)shared_tex, &y_desc, &out_srvs[0]);
        HRESULT huv = ID3D11Device_CreateShaderResourceView(
            ctx->device, (ID3D11Resource*)shared_tex, &uv_desc, &out_srvs[1]);
        if (SUCCEEDED(hy) && SUCCEEDED(huv) && out_srvs[0] != NULL && out_srvs[1] != NULL) {
            *out_srv_count = 2;
            *out_ps = ctx->ps_nv12;
        } else {
            if (out_srvs[0]) { ID3D11ShaderResourceView_Release(out_srvs[0]); out_srvs[0] = NULL; }
            if (out_srvs[1]) { ID3D11ShaderResourceView_Release(out_srvs[1]); out_srvs[1] = NULL; }
        }
    }

    if (out_srvs[0] == NULL) {
        hr = ID3D11Device_CreateShaderResourceView(
            ctx->device, (ID3D11Resource*)shared_tex, NULL, &out_srvs[0]);
        ID3D11Texture2D_Release(shared_tex);
        if (FAILED(hr) || out_srvs[0] == NULL) {
            return -3;
        }
        *out_srv_count = 1;
        *out_ps = ctx->ps;
    } else {
        ID3D11Texture2D_Release(shared_tex);
    }

    if (ctx->vs == NULL || *out_ps == NULL) {
        if (out_srvs[0]) ID3D11ShaderResourceView_Release(out_srvs[0]);
        if (out_srvs[1]) ID3D11ShaderResourceView_Release(out_srvs[1]);
        out_srvs[0] = NULL;
        out_srvs[1] = NULL;
        return -4;
    }

    *out_active_w = (width_px > 0 && width_px <= tdesc.Width) ? width_px : tdesc.Width;
    *out_active_h = (height_px > 0 && height_px <= tdesc.Height) ? height_px : tdesc.Height;
    *out_crop_x   = (tdesc.Width > 0) ? ((float)(*out_active_w) / (float)tdesc.Width) : 1.0f;
    *out_crop_y   = (tdesc.Height > 0) ? ((float)(*out_active_h) / (float)tdesc.Height) : 1.0f;
    return 0;
}

static void sillicon_win_draw_to_window(
    sillicon_shell_ctx_t*     ctx,
    sillicon_win32_window_t*  rec,
    ID3D11ShaderResourceView* srvs[2],
    UINT                      srv_count,
    ID3D11PixelShader*        active_ps,
    uint32_t                  active_w,
    uint32_t                  active_h,
    float                     crop_scale_x,
    float                     crop_scale_y,
    bool                      override_full_uv
) {
    rec->last_video_w = active_w;
    rec->last_video_h = active_h;

    if (!rec->fitted_to_video && !rec->is_popup && !IsZoomed(rec->hwnd) &&
        active_w > 0 && active_h > 0 && rec->swapchain_w > 0 && rec->swapchain_h > 0) {
        rec->fitted_to_video = true;
        float vid_aspect = (float)active_w / (float)active_h;
        float cur_aspect = (float)rec->swapchain_w / (float)rec->swapchain_h;
        float diff = (cur_aspect > vid_aspect) ? (cur_aspect - vid_aspect) : (vid_aspect - cur_aspect);
        if (diff > 0.02f) {
            RECT wa = {0, 0, 1920, 1040};
            SystemParametersInfoW(SPI_GETWORKAREA, 0, &wa, 0);
            HMONITOR mon = MonitorFromWindow(rec->hwnd, MONITOR_DEFAULTTONEAREST);
            if (mon != NULL) {
                MONITORINFO mi;
                memset(&mi, 0, sizeof(mi));
                mi.cbSize = sizeof(mi);
                if (GetMonitorInfoW(mon, &mi)) {
                    wa = mi.rcWork;
                }
            }
            float max_cw = (float)(wa.right - wa.left) * 0.86f;
            float max_ch = (float)(wa.bottom - wa.top) * 0.86f;
            float target_cw = (float)rec->swapchain_w;
            float target_ch = target_cw / vid_aspect;
            if (target_ch > max_ch) {
                target_ch = max_ch;
                target_cw = target_ch * vid_aspect;
            }
            if (target_cw > max_cw) {
                target_cw = max_cw;
                target_ch = target_cw / vid_aspect;
            }
            UINT dpi = GetDpiForWindow(rec->hwnd);
            if (dpi == 0) dpi = 96;
            RECT adj = {0, 0, (LONG)target_cw, (LONG)target_ch};
            AdjustWindowRectExForDpi(&adj, rec->win_style, FALSE, rec->win_ex_style, dpi);
            int ow = (int)(adj.right - adj.left);
            int oh = (int)(adj.bottom - adj.top);
            RECT wr;
            GetWindowRect(rec->hwnd, &wr);
            int nx = wr.left;
            int ny = wr.top;
            if (nx + ow > wa.right) nx = wa.right - ow;
            if (ny + oh > wa.bottom) ny = wa.bottom - oh;
            if (nx < wa.left) nx = wa.left;
            if (ny < wa.top) ny = wa.top;
            SetWindowPos(rec->hwnd, NULL, nx, ny, ow, oh, SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }
    update_video_viewport(rec);

    if (rec->rtv == NULL) {
        ID3D11Texture2D* back = NULL;
        if (SUCCEEDED(IDXGISwapChain1_GetBuffer(rec->swapchain, 0, &SILLICON_IID_ID3D11Texture2D, (void**)&back)) && back != NULL) {
            ID3D11Device_CreateRenderTargetView(ctx->device, (ID3D11Resource*)back, NULL, &rec->rtv);
            ID3D11Texture2D_Release(back);
        }
    }
    if (rec->rtv == NULL) return;

    D3D11_VIEWPORT vp = {rec->content_vp_x, rec->content_vp_y,
                         rec->content_vp_w > 1.0f ? rec->content_vp_w : (float)rec->swapchain_w,
                         rec->content_vp_h > 1.0f ? rec->content_vp_h : (float)rec->swapchain_h,
                         0.0f, 1.0f};
    ID3D11DeviceContext_RSSetViewports(ctx->d3d_ctx, 1, &vp);
    if (ctx->raster_state != NULL) {
        ID3D11DeviceContext_RSSetState(ctx->d3d_ctx, ctx->raster_state);
    }

    D3D11_MAPPED_SUBRESOURCE mapped;
    if (SUCCEEDED(ID3D11DeviceContext_Map(ctx->d3d_ctx, (ID3D11Resource*)ctx->cbuf, 0, D3D11_MAP_WRITE_DISCARD, 0, &mapped))) {
        sillicon_hlsl_uniforms_t* u = (sillicon_hlsl_uniforms_t*)mapped.pData;
        if (override_full_uv) {
            u->uv_offset[0] = 0.0f;
            u->uv_offset[1] = 0.0f;
            u->uv_scale[0]  = crop_scale_x;
            u->uv_scale[1]  = crop_scale_y;
        } else {
            u->uv_offset[0] = rec->uv_crop.u_min;
            u->uv_offset[1] = rec->uv_crop.v_min;
            u->uv_scale[0]  = (rec->uv_crop.u_max - rec->uv_crop.u_min) * crop_scale_x;
            u->uv_scale[1]  = (rec->uv_crop.v_max - rec->uv_crop.v_min) * crop_scale_y;
        }
        u->corner_radius_px     = rec->uv_crop.corner_radius_px;
        u->_pad0                = 0.0f;
        u->swapchain_size_px[0] = vp.Width;
        u->swapchain_size_px[1] = vp.Height;
        ID3D11DeviceContext_Unmap(ctx->d3d_ctx, (ID3D11Resource*)ctx->cbuf, 0);
    }

    const float clear_col[4] = {0.08f, 0.09f, 0.11f, 1.0f};
    ID3D11ShaderResourceView* null_srvs[2] = {NULL, NULL};
    ID3D11DeviceContext_OMSetRenderTargets(ctx->d3d_ctx, 1, &rec->rtv, NULL);
    ID3D11DeviceContext_ClearRenderTargetView(ctx->d3d_ctx, rec->rtv, clear_col);
    ID3D11DeviceContext_IASetInputLayout(ctx->d3d_ctx, NULL);
    ID3D11DeviceContext_IASetPrimitiveTopology(ctx->d3d_ctx, D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
    ID3D11DeviceContext_VSSetShader(ctx->d3d_ctx, ctx->vs, NULL, 0);
    ID3D11DeviceContext_PSSetShader(ctx->d3d_ctx, active_ps, NULL, 0);
    ID3D11DeviceContext_VSSetConstantBuffers(ctx->d3d_ctx, 0, 1, &ctx->cbuf);
    ID3D11DeviceContext_PSSetConstantBuffers(ctx->d3d_ctx, 0, 1, &ctx->cbuf);
    ID3D11DeviceContext_PSSetShaderResources(ctx->d3d_ctx, 0, srv_count, srvs);
    ID3D11DeviceContext_PSSetSamplers(ctx->d3d_ctx, 0, 1, &ctx->sampler);
    ID3D11DeviceContext_Draw(ctx->d3d_ctx, 4, 0);
    ID3D11DeviceContext_PSSetShaderResources(ctx->d3d_ctx, 0, 2, null_srvs);
    ID3D11DeviceContext_OMSetRenderTargets(ctx->d3d_ctx, 0, NULL, NULL);
    IDXGISwapChain1_Present(rec->swapchain, 0, 0);
}

int32_t sillicon_shell_present_surface(
    sillicon_shell_ctx_t* ctx,
    uint32_t              virtual_display_id,
    uint32_t              backend_kind,
    uint32_t              chroma_format,
    uint32_t              width_px,
    uint32_t              height_px,
    uint64_t              native_handle_or_iosurface_id,
    void*                 cv_pixel_buffer_ref
) {
    if (ctx == NULL || backend_kind != 1 ||
        (native_handle_or_iosurface_id == 0 && cv_pixel_buffer_ref == NULL)) {
        return -1;
    }

    ID3D11ShaderResourceView* srvs[2] = {NULL, NULL};
    UINT srv_count = 1;
    ID3D11PixelShader* active_ps = NULL;
    uint32_t active_w = 0;
    uint32_t active_h = 0;
    float crop_scale_x = 1.0f;
    float crop_scale_y = 1.0f;
    int32_t prep = sillicon_win_prepare_srvs(
        ctx, chroma_format, width_px, height_px, native_handle_or_iosurface_id,
        cv_pixel_buffer_ref, srvs, &srv_count, &active_ps, &active_w, &active_h,
        &crop_scale_x, &crop_scale_y);
    if (prep != 0) {
        return prep;
    }

    for (sillicon_win32_window_t* rec = ctx->head; rec != NULL; rec = rec->next) {
        if (rec->fake_minimized || rec->virtual_display_id != virtual_display_id || rec->swapchain == NULL) {
            continue;
        }
        sillicon_win_draw_to_window(
            ctx, rec, srvs, srv_count, active_ps, active_w, active_h,
            crop_scale_x, crop_scale_y, false);
    }

    if (srvs[0]) ID3D11ShaderResourceView_Release(srvs[0]);
    if (srvs[1]) ID3D11ShaderResourceView_Release(srvs[1]);
    return 0;
}

int32_t sillicon_shell_present_surface_to_window(
    sillicon_shell_ctx_t* ctx,
    uint64_t              window_id,
    uint32_t              backend_kind,
    uint32_t              chroma_format,
    uint32_t              width_px,
    uint32_t              height_px,
    uint64_t              native_handle_or_iosurface_id,
    void*                 cv_pixel_buffer_ref
) {
    if (ctx == NULL || backend_kind != 1 ||
        (native_handle_or_iosurface_id == 0 && cv_pixel_buffer_ref == NULL)) {
        return -1;
    }
    sillicon_win32_window_t* rec = find_window_record(ctx, window_id);
    if (rec == NULL || rec->fake_minimized || rec->swapchain == NULL) {
        return -3;
    }

    ID3D11ShaderResourceView* srvs[2] = {NULL, NULL};
    UINT srv_count = 1;
    ID3D11PixelShader* active_ps = NULL;
    uint32_t active_w = 0;
    uint32_t active_h = 0;
    float crop_scale_x = 1.0f;
    float crop_scale_y = 1.0f;
    int32_t prep = sillicon_win_prepare_srvs(
        ctx, chroma_format, width_px, height_px, native_handle_or_iosurface_id,
        cv_pixel_buffer_ref, srvs, &srv_count, &active_ps, &active_w, &active_h,
        &crop_scale_x, &crop_scale_y);
    if (prep != 0) {
        return prep;
    }

    sillicon_win_draw_to_window(
        ctx, rec, srvs, srv_count, active_ps, active_w, active_h,
        crop_scale_x, crop_scale_y, true);

    if (srvs[0]) ID3D11ShaderResourceView_Release(srvs[0]);
    if (srvs[1]) ID3D11ShaderResourceView_Release(srvs[1]);
    return 0;
}

int32_t sillicon_shell_attach_local_window_capture(
    sillicon_shell_ctx_t* ctx,
    uint64_t              target_cg_window_id,
    const char*           title_utf8,
    bool                  prefer_zh
) {
    (void)ctx;
    (void)target_cg_window_id;
    (void)title_utf8;
    (void)prefer_zh;
    return 0;
}

int32_t sillicon_shell_set_window_title(
    sillicon_shell_ctx_t* ctx,
    uint64_t              window_id,
    const char*           title_utf8
) {
    if (ctx == NULL || title_utf8 == NULL) {
        return -1;
    }
    sillicon_win32_window_t* rec = find_window_record(ctx, window_id);
    if (rec == NULL || rec->hwnd == NULL) {
        return -2;
    }
    wchar_t wtitle[256] = {0};
    if (MultiByteToWideChar(CP_UTF8, 0, title_utf8, -1, wtitle, 256) > 0) {
        SetWindowTextW(rec->hwnd, wtitle);
        if (!rec->menu_strip_app_name_explicit) {
            wcsncpy(rec->menu_strip_app_name, wtitle, 127);
            rec->menu_strip_app_name[127] = L'\0';
            if (rec->menu_strip_visible && rec->menu_strip_hwnd != NULL) {
                sillicon_win32_reposition_menu_strip(rec);
                InvalidateRect(rec->menu_strip_hwnd, NULL, FALSE);
            }
        }
    }
    return 0;
}

int32_t sillicon_shell_set_cursor(
    sillicon_shell_ctx_t* ctx,
    uint64_t              window_id,
    uint8_t               cursor_kind
) {
    if (ctx == NULL) {
        return -1;
    }
    sillicon_win32_window_t* rec = find_window_record(ctx, window_id);
    if (rec == NULL || rec->hwnd == NULL) {
        return -2;
    }
    HCURSOR cur = sillicon_win_cursor_for_kind(cursor_kind);
    if (cur != NULL && cur != rec->current_cursor) {
        rec->current_cursor = cur;
        POINT pt;
        RECT cr;
        if (GetCursorPos(&pt) && ScreenToClient(rec->hwnd, &pt) &&
            GetClientRect(rec->hwnd, &cr) && PtInRect(&cr, pt)) {
            SetCursor(cur);
        }
    }
    return 0;
}

int32_t sillicon_shell_set_window_icon_rgba(
    sillicon_shell_ctx_t* ctx,
    uint64_t              window_id,
    uint32_t              width_px,
    uint32_t              height_px,
    const uint8_t*        rgba_bytes,
    size_t                rgba_len
) {
    if (ctx == NULL || rgba_bytes == NULL || width_px == 0 || height_px == 0 ||
        rgba_len < (size_t)width_px * (size_t)height_px * 4u) {
        return -1;
    }
    sillicon_win32_window_t* rec = find_window_record(ctx, window_id);
    if (rec == NULL || rec->hwnd == NULL) {
        return -2;
    }

    BITMAPV5HEADER bi;
    memset(&bi, 0, sizeof(bi));
    bi.bV5Size        = sizeof(bi);
    bi.bV5Width       = (LONG)width_px;
    bi.bV5Height      = -(LONG)height_px;
    bi.bV5Planes      = 1;
    bi.bV5BitCount    = 32;
    bi.bV5Compression = BI_BITFIELDS;
    bi.bV5RedMask     = 0x00FF0000u;
    bi.bV5GreenMask   = 0x0000FF00u;
    bi.bV5BlueMask    = 0x000000FFu;
    bi.bV5AlphaMask   = 0xFF000000u;

    void* dib_bits = NULL;
    HDC hdc = GetDC(NULL);
    HBITMAP hcolor = CreateDIBSection(hdc, (BITMAPINFO*)&bi, DIB_RGB_COLORS, &dib_bits, NULL, 0);
    ReleaseDC(NULL, hdc);
    if (hcolor == NULL || dib_bits == NULL) {
        if (hcolor) DeleteObject(hcolor);
        return -3;
    }

    uint8_t* dst = (uint8_t*)dib_bits;
    size_t px_count = (size_t)width_px * (size_t)height_px;
    for (size_t i = 0; i < px_count; ++i) {
        dst[i * 4u + 0u] = rgba_bytes[i * 4u + 2u];
        dst[i * 4u + 1u] = rgba_bytes[i * 4u + 1u];
        dst[i * 4u + 2u] = rgba_bytes[i * 4u + 0u];
        dst[i * 4u + 3u] = rgba_bytes[i * 4u + 3u];
    }

    HBITMAP hmask = CreateBitmap((int)width_px, (int)height_px, 1, 1, NULL);
    ICONINFO ii;
    memset(&ii, 0, sizeof(ii));
    ii.fIcon    = TRUE;
    ii.hbmMask  = hmask;
    ii.hbmColor = hcolor;
    HICON hicon = CreateIconIndirect(&ii);
    if (hmask) DeleteObject(hmask);
    DeleteObject(hcolor);
    if (hicon == NULL) {
        return -4;
    }

    if (rec->hicon != NULL) {
        DestroyIcon(rec->hicon);
    }
    rec->hicon = hicon;
    SendMessageW(rec->hwnd, WM_SETICON, ICON_BIG, (LPARAM)hicon);
    SendMessageW(rec->hwnd, WM_SETICON, ICON_SMALL, (LPARAM)hicon);
    return 0;
}

int32_t sillicon_shell_get_window_screen_origin(
    sillicon_shell_ctx_t* ctx,
    uint64_t              window_id,
    float*                out_x_pt,
    float*                out_y_pt
) {
    if (ctx == NULL || out_x_pt == NULL || out_y_pt == NULL) {
        return -1;
    }
    sillicon_win32_window_t* rec = find_window_record(ctx, window_id);
    if (rec == NULL || rec->hwnd == NULL) {
        return -2;
    }
    POINT pt = {0, 0};
    ClientToScreen(rec->hwnd, &pt);
    UINT dpi = GetDpiForWindow(rec->hwnd);
    float scale = (dpi > 0) ? ((float)dpi / 96.0f) : 1.0f;
    *out_x_pt = (float)pt.x / scale;
    *out_y_pt = (float)pt.y / scale;
    return 0;
}

int32_t sillicon_shell_set_ime_caret(
    sillicon_shell_ctx_t* ctx,
    uint64_t              window_id,
    float                 x_norm,
    float                 y_norm,
    float                 h_norm
) {
    if (ctx == NULL) {
        return -1;
    }
    sillicon_win32_window_t* rec = find_window_record(ctx, window_id);
    if (rec == NULL || rec->hwnd == NULL) {
        return -2;
    }
    rec->ime_x_norm      = x_norm < 0.0f ? 0.0f : (x_norm > 1.0f ? 1.0f : x_norm);
    rec->ime_y_norm      = y_norm < 0.0f ? 0.0f : (y_norm > 1.0f ? 1.0f : y_norm);
    rec->ime_h_norm      = h_norm < 0.01f ? 0.02f : (h_norm > 0.5f ? 0.5f : h_norm);
    rec->ime_caret_valid = true;
    sillicon_win32_apply_ime_caret(rec->hwnd, rec);
    return 0;
}

#define SILLICON_MAX_MENU_ITEMS 512

typedef struct sillicon_win32_menu_command_table {
    char* paths[SILLICON_MAX_MENU_ITEMS];
    UINT  count;
} sillicon_win32_menu_command_table_t;

static void sillicon_json_skip_ws(const char** p) {
    while (**p == ' ' || **p == '\t' || **p == '\r' || **p == '\n') {
        ++(*p);
    }
}

static char* sillicon_json_parse_string(const char** p) {
    sillicon_json_skip_ws(p);
    if (**p != '"') {
        return NULL;
    }
    ++(*p);
    size_t cap = 64u;
    size_t len = 0u;
    char* buf = (char*)malloc(cap);
    if (buf == NULL) {
        return NULL;
    }
    while (**p != '\0' && **p != '"') {
        unsigned char ch = (unsigned char)**p;
        ++(*p);
        if (ch == '\\' && **p != '\0') {
            char esc = **p;
            ++(*p);
            if (esc == 'n') ch = '\n';
            else if (esc == 'r') ch = '\r';
            else if (esc == 't') ch = '\t';
            else ch = (unsigned char)esc;
        }
        if (len + 2u >= cap) {
            cap *= 2u;
            char* nb = (char*)realloc(buf, cap);
            if (nb == NULL) {
                free(buf);
                return NULL;
            }
            buf = nb;
        }
        buf[len++] = (char)ch;
    }
    if (**p == '"') {
        ++(*p);
    }
    buf[len] = '\0';
    return buf;
}

static void sillicon_json_skip_value(const char** p);

static void sillicon_json_skip_compound(const char** p, char open_ch, char close_ch) {
    if (**p != open_ch) {
        return;
    }
    ++(*p);
    int depth = 1;
    while (**p != '\0' && depth > 0) {
        char c = **p;
        if (c == '"') {
            char* tmp = sillicon_json_parse_string(p);
            free(tmp);
            continue;
        }
        if (c == open_ch) depth++;
        else if (c == close_ch) depth--;
        ++(*p);
    }
}

static void sillicon_json_skip_value(const char** p) {
    sillicon_json_skip_ws(p);
    char c = **p;
    if (c == '"') {
        char* tmp = sillicon_json_parse_string(p);
        free(tmp);
    } else if (c == '{') {
        sillicon_json_skip_compound(p, '{', '}');
    } else if (c == '[') {
        sillicon_json_skip_compound(p, '[', ']');
    } else {
        while (**p != '\0' && **p != ',' && **p != '}' && **p != ']') {
            ++(*p);
        }
    }
}

static bool sillicon_win32_is_dark_theme(void) {
    HKEY key = NULL;
    LONG status = RegOpenKeyExW(
        HKEY_CURRENT_USER,
        L"Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize",
        0,
        KEY_READ,
        &key);
    if (status != ERROR_SUCCESS || key == NULL) {
        return false;
    }
    DWORD value = 1;
    DWORD type = 0;
    DWORD size = sizeof(value);
    status = RegQueryValueExW(
        key,
        L"AppsUseLightTheme",
        NULL,
        &type,
        (LPBYTE)&value,
        &size);
    RegCloseKey(key);
    if (status == ERROR_SUCCESS && type == REG_DWORD) {
        return value == 0;
    }
    return false;
}

static bool sillicon_win32_apply_dwm_polish(HWND hwnd, bool is_dark, bool enable_acrylic) {
    if (hwnd == NULL) {
        return false;
    }
    BOOL dark_mode = is_dark ? TRUE : FALSE;
    HRESULT hr_dark = DwmSetWindowAttribute(
        hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark_mode, sizeof(dark_mode));
    if (FAILED(hr_dark)) {
        DwmSetWindowAttribute(
            hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE_BEFORE_20H1, &dark_mode, sizeof(dark_mode));
    }

    DWORD corner = DWMWCP_ROUND;
    DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &corner, sizeof(corner));

    if (!enable_acrylic) {
        return false;
    }

    DWORD backdrop = DWMSBT_TRANSIENTWINDOW;
    HRESULT hr_backdrop = DwmSetWindowAttribute(
        hwnd, DWMWA_SYSTEMBACKDROP_TYPE, &backdrop, sizeof(backdrop));
    if (SUCCEEDED(hr_backdrop)) {
        MARGINS margins = {-1, -1, -1, -1};
        DwmExtendFrameIntoClientArea(hwnd, &margins);
        return true;
    }
    return false;
}

static bool sillicon_ascii_strcasestr(const char* haystack, const char* needle) {
    if (haystack == NULL || needle == NULL || needle[0] == '\0') {
        return false;
    }
    size_t nlen = strlen(needle);
    for (const char* p = haystack; *p != '\0'; ++p) {
        size_t i = 0;
        while (i < nlen && p[i] != '\0') {
            char a = p[i];
            char b = needle[i];
            if (a >= 'A' && a <= 'Z') a = (char)(a - 'A' + 'a');
            if (b >= 'A' && b <= 'Z') b = (char)(b - 'A' + 'a');
            if (a != b) break;
            ++i;
        }
        if (i == nlen) {
            return true;
        }
    }
    return false;
}

static bool sillicon_win32_is_terminal_bundle_id(const char* text) {
    if (text == NULL || text[0] == '\0') {
        return false;
    }
    return sillicon_ascii_strcasestr(text, "com.apple.terminal") ||
           sillicon_ascii_strcasestr(text, "com.googlecode.iterm2") ||
           sillicon_ascii_strcasestr(text, "dev.warp.warp-stable") ||
           sillicon_ascii_strcasestr(text, "net.kovidgoyal.kitty") ||
           sillicon_ascii_strcasestr(text, "com.github.wez.wezterm");
}

static bool sillicon_token_ieq(const char* s, size_t len, const char* lit) {
    size_t llen = strlen(lit);
    if (len != llen) {
        return false;
    }
    for (size_t i = 0; i < len; ++i) {
        char a = s[i];
        char b = lit[i];
        if (a >= 'A' && a <= 'Z') a = (char)(a - 'A' + 'a');
        if (b >= 'A' && b <= 'Z') b = (char)(b - 'A' + 'a');
        if (a != b) return false;
    }
    return true;
}

static void sillicon_append_part(char* out, size_t out_cap, size_t* pos, const char* part) {
    if (part == NULL || part[0] == '\0' || *pos + 1u >= out_cap) {
        return;
    }
    if (*pos > 0u) {
        out[(*pos)++] = '+';
    }
    size_t len = strlen(part);
    if (*pos + len >= out_cap) {
        len = (out_cap - 1u) - *pos;
    }
    if (len > 0u) {
        memcpy(out + *pos, part, len);
        *pos += len;
    }
    out[*pos] = '\0';
}

static void sillicon_win32_format_mapped_shortcut(
    const char* mac_shortcut,
    bool        remap_ctrl_to_cmd,
    char*       out,
    size_t      out_cap
) {
    if (out == NULL || out_cap == 0u) {
        return;
    }
    out[0] = '\0';
    if (mac_shortcut == NULL) {
        return;
    }
    const char* p = mac_shortcut;
    while (*p == ' ' || *p == '\t') ++p;
    size_t total_len = strlen(p);
    while (total_len > 0u && (p[total_len - 1u] == ' ' || p[total_len - 1u] == '\t')) {
        --total_len;
    }
    if (total_len == 0u) {
        return;
    }

    bool has_cmd   = false;
    bool has_ctrl  = false;
    bool has_opt   = false;
    bool has_shift = false;

    const char* end = p + total_len;
    char key_buf[64];
    key_buf[0] = '\0';

    /* Strip leading Unicode modifier glyphs (⌘ ⌃ ⌥ ⇧) and whitespace */
    while (p < end) {
        if (*p == ' ' || *p == '\t') {
            ++p;
            continue;
        }
        if ((size_t)(end - p) >= 3u && (unsigned char)p[0] == 0xE2u) {
            unsigned char b1 = (unsigned char)p[1];
            unsigned char b2 = (unsigned char)p[2];
            if (b1 == 0x8Cu && b2 == 0x98u) { has_cmd = true; p += 3; continue; }   /* ⌘ */
            if (b1 == 0x8Cu && b2 == 0x83u) { has_ctrl = true; p += 3; continue; }  /* ⌃ */
            if (b1 == 0x8Cu && b2 == 0xA5u) { has_opt = true; p += 3; continue; }   /* ⌥ */
            if (b1 == 0x87u && b2 == 0xA7u) { has_shift = true; p += 3; continue; } /* ⇧ */
        }
        break;
    }

    /* Also parse optional text modifier prefixes separated by '+' or '-' (e.g. Cmd+Shift+Z) */
    while (p < end) {
        const char* plus = NULL;
        for (const char* q = p; q < end; ++q) {
            if (*q == '+') {
                plus = q;
                break;
            }
        }
        if (plus == NULL || plus == p) {
            break;
        }
        const char* ts = p;
        const char* te = plus;
        while (ts < te && (*ts == ' ' || *ts == '\t')) ++ts;
        while (te > ts && (te[-1] == ' ' || te[-1] == '\t')) --te;
        size_t tlen = (size_t)(te - ts);

        if (sillicon_token_ieq(ts, tlen, "cmd") || sillicon_token_ieq(ts, tlen, "command") ||
            sillicon_token_ieq(ts, tlen, "meta") || sillicon_token_ieq(ts, tlen, "super") ||
            sillicon_token_ieq(ts, tlen, "win")) {
            has_cmd = true;
            p = plus + 1;
        } else if (sillicon_token_ieq(ts, tlen, "ctrl") || sillicon_token_ieq(ts, tlen, "control")) {
            has_ctrl = true;
            p = plus + 1;
        } else if (sillicon_token_ieq(ts, tlen, "opt") || sillicon_token_ieq(ts, tlen, "option") ||
                   sillicon_token_ieq(ts, tlen, "alt")) {
            has_opt = true;
            p = plus + 1;
        } else if (sillicon_token_ieq(ts, tlen, "shift")) {
            has_shift = true;
            p = plus + 1;
        } else {
            break;
        }
        while (p < end && (*p == ' ' || *p == '\t')) ++p;
    }

    size_t klen = (size_t)(end - p);
    if (klen == 3u && (unsigned char)p[0] == 0xE2u) {
        unsigned char b1 = (unsigned char)p[1];
        unsigned char b2 = (unsigned char)p[2];
        if (b1 == 0x8Cu && b2 == 0xABu) snprintf(key_buf, sizeof(key_buf), "Backspace");       /* ⌫ */
        else if (b1 == 0x8Cu && b2 == 0xA6u) snprintf(key_buf, sizeof(key_buf), "Del");        /* ⌦ */
        else if (b1 == 0x86u && b2 == 0xA9u) snprintf(key_buf, sizeof(key_buf), "Enter");      /* ↩ */
        else if (b1 == 0x8Fu && b2 == 0x8Eu) snprintf(key_buf, sizeof(key_buf), "Enter");      /* ⏎ */
        else if (b1 == 0x8Cu && b2 == 0xA4u) snprintf(key_buf, sizeof(key_buf), "Enter");      /* ⌤ */
        else if (b1 == 0x8Eu && b2 == 0x8Bu) snprintf(key_buf, sizeof(key_buf), "Esc");        /* ⎋ */
        else if (b1 == 0x87u && b2 == 0xA5u) snprintf(key_buf, sizeof(key_buf), "Tab");        /* ⇥ */
        else if (b1 == 0x90u && b2 == 0xA3u) snprintf(key_buf, sizeof(key_buf), "Space");      /* ␣ */
        else if (b1 == 0x86u && b2 == 0x91u) snprintf(key_buf, sizeof(key_buf), "Up");         /* ↑ */
        else if (b1 == 0x86u && b2 == 0x93u) snprintf(key_buf, sizeof(key_buf), "Down");       /* ↓ */
        else if (b1 == 0x86u && b2 == 0x90u) snprintf(key_buf, sizeof(key_buf), "Left");       /* ← */
        else if (b1 == 0x86u && b2 == 0x92u) snprintf(key_buf, sizeof(key_buf), "Right");      /* → */
        else if (b1 == 0x86u && b2 == 0x96u) snprintf(key_buf, sizeof(key_buf), "Home");       /* ↖ */
        else if (b1 == 0x86u && b2 == 0x98u) snprintf(key_buf, sizeof(key_buf), "End");        /* ↘ */
        else if (b1 == 0x87u && b2 == 0x9Eu) snprintf(key_buf, sizeof(key_buf), "PgUp");       /* ⇞ */
        else if (b1 == 0x87u && b2 == 0x9Fu) snprintf(key_buf, sizeof(key_buf), "PgDn");       /* ⇟ */
    }
    if (key_buf[0] == '\0' && klen > 0u) {
        if (klen == 1u && p[0] >= 'a' && p[0] <= 'z') {
            key_buf[0] = (char)(p[0] - 'a' + 'A');
            key_buf[1] = '\0';
        } else {
            size_t copy_len = klen < (sizeof(key_buf) - 1u) ? klen : (sizeof(key_buf) - 1u);
            memcpy(key_buf, p, copy_len);
            key_buf[copy_len] = '\0';
        }
    }

    bool win_ctrl  = remap_ctrl_to_cmd ? has_cmd  : has_ctrl;
    bool win_meta  = remap_ctrl_to_cmd ? has_ctrl : has_cmd;
    bool win_alt   = has_opt;
    bool win_shift = has_shift;

    size_t pos = 0u;
    if (win_ctrl)  sillicon_append_part(out, out_cap, &pos, "Ctrl");
    if (win_meta)  sillicon_append_part(out, out_cap, &pos, "Win");
    if (win_alt)   sillicon_append_part(out, out_cap, &pos, "Alt");
    if (win_shift) sillicon_append_part(out, out_cap, &pos, "Shift");
    if (key_buf[0] != '\0') {
        sillicon_append_part(out, out_cap, &pos, key_buf);
    }
}

static void sillicon_win32_populate_menu_array(
    const char**                          p,
    HMENU                                 menu,
    const char*                           prefix_path,
    sillicon_win32_menu_command_table_t*  command_table,
    bool                                  remap_ctrl_to_cmd,
    int                                   depth
) {
    if (depth > 4) {
        sillicon_json_skip_value(p);
        return;
    }
    sillicon_json_skip_ws(p);
    if (**p != '[') {
        return;
    }
    ++(*p);
    while (**p != '\0') {
        sillicon_json_skip_ws(p);
        if (**p == ']') {
            ++(*p);
            return;
        }
        if (**p == ',') {
            ++(*p);
            continue;
        }
        if (**p != '{') {
            sillicon_json_skip_value(p);
            continue;
        }
        ++(*p);

        char* title    = NULL;
        char* shortcut = NULL;
        bool  enabled  = true;
        HMENU submenu  = NULL;
        char* cur_path_pre = NULL;

        /* Pre-read fields; if children appears before title, track submenu separately */
        const char* children_ptr = NULL;
        while (**p != '\0') {
            sillicon_json_skip_ws(p);
            if (**p == '}') {
                ++(*p);
                break;
            }
            if (**p == ',') {
                ++(*p);
                continue;
            }
            char* key = sillicon_json_parse_string(p);
            sillicon_json_skip_ws(p);
            if (**p == ':') {
                ++(*p);
            }
            sillicon_json_skip_ws(p);
            if (key != NULL && strcmp(key, "title") == 0) {
                free(title);
                title = sillicon_json_parse_string(p);
            } else if (key != NULL && strcmp(key, "shortcut") == 0) {
                if (**p == '"') {
                    free(shortcut);
                    shortcut = sillicon_json_parse_string(p);
                } else {
                    sillicon_json_skip_value(p);
                }
            } else if (key != NULL && strcmp(key, "enabled") == 0) {
                enabled = (**p == 't');
                sillicon_json_skip_value(p);
            } else if (key != NULL && strcmp(key, "children") == 0) {
                if (**p == '[') {
                    children_ptr = *p;
                }
                sillicon_json_skip_value(p);
            } else {
                sillicon_json_skip_value(p);
            }
            free(key);
        }

        if (title != NULL && title[0] != '\0') {
            if (strcmp(title, "-") == 0 || strcmp(title, "---") == 0) {
                AppendMenuW(menu, MF_SEPARATOR, 0, NULL);
                free(title);
                free(shortcut);
                continue;
            }

            size_t plen = prefix_path ? strlen(prefix_path) : 0u;
            size_t tlen = strlen(title);
            cur_path_pre = (char*)malloc(plen + 1u + tlen + 1u);
            if (cur_path_pre != NULL) {
                if (plen > 0u) {
                    memcpy(cur_path_pre, prefix_path, plen);
                    cur_path_pre[plen] = '\x1F';
                    memcpy(cur_path_pre + plen + 1u, title, tlen + 1u);
                } else {
                    memcpy(cur_path_pre, title, tlen + 1u);
                }
            }

            if (children_ptr != NULL && cur_path_pre != NULL) {
                const char* cp = children_ptr;
                const char* peek = cp + 1;
                sillicon_json_skip_ws(&peek);
                if (*peek != ']') {
                    submenu = CreatePopupMenu();
                    if (submenu != NULL) {
                        sillicon_win32_populate_menu_array(
                            &cp, submenu, cur_path_pre, command_table, remap_ctrl_to_cmd, depth + 1);
                    }
                }
            }

            char mapped_shortcut[96];
            mapped_shortcut[0] = '\0';
            if (shortcut != NULL && shortcut[0] != '\0') {
                sillicon_win32_format_mapped_shortcut(
                    shortcut, remap_ctrl_to_cmd, mapped_shortcut, sizeof(mapped_shortcut));
            }
            const char* disp_shortcut = (mapped_shortcut[0] != '\0') ? mapped_shortcut : shortcut;

            size_t disp_len = tlen + (disp_shortcut ? (strlen(disp_shortcut) + 2u) : 0u) + 1u;
            char* disp_utf8 = (char*)malloc(disp_len);
            if (disp_utf8 != NULL) {
                if (disp_shortcut != NULL && disp_shortcut[0] != '\0') {
                    snprintf(disp_utf8, disp_len, "%s\t%s", title, disp_shortcut);
                } else {
                    snprintf(disp_utf8, disp_len, "%s", title);
                }
                int wlen = MultiByteToWideChar(CP_UTF8, 0, disp_utf8, -1, NULL, 0);
                wchar_t* wdisp = wlen > 0 ? (wchar_t*)calloc((size_t)wlen, sizeof(wchar_t)) : NULL;
                if (wdisp != NULL) {
                    MultiByteToWideChar(CP_UTF8, 0, disp_utf8, -1, wdisp, wlen);
                    UINT flags = MF_STRING | (enabled ? MF_ENABLED : MF_GRAYED);
                    if (submenu != NULL) {
                        AppendMenuW(menu, flags | MF_POPUP, (UINT_PTR)submenu, wdisp);
                        free(cur_path_pre);
                        cur_path_pre = NULL;
                    } else if (command_table->count < SILLICON_MAX_MENU_ITEMS && cur_path_pre != NULL) {
                        UINT cmd_id = 0x2000u + command_table->count;
                        command_table->paths[command_table->count++] = cur_path_pre;
                        cur_path_pre = NULL;
                        AppendMenuW(menu, flags, (UINT_PTR)cmd_id, wdisp);
                    }
                    free(wdisp);
                }
                free(disp_utf8);
            }
        }
        free(cur_path_pre);
        free(title);
        free(shortcut);
    }
}

static void sillicon_win32_clear_top_menus(sillicon_win32_window_t* rec) {
    if (rec == NULL) {
        return;
    }
    for (int i = 0; i < rec->top_menu_count; ++i) {
        free(rec->top_menus[i].title_utf8);
        free(rec->top_menus[i].children_json);
        rec->top_menus[i].title_utf8 = NULL;
        rec->top_menus[i].children_json = NULL;
    }
    rec->top_menu_count = 0;
    rec->hovered_menu_index = -1;
    rec->active_menu_index = -1;
}

static void sillicon_win32_menu_strip_update_json(
    sillicon_win32_window_t* rec,
    const char*              json_utf8
) {
    if (rec == NULL || json_utf8 == NULL) {
        return;
    }
    size_t jlen = strlen(json_utf8);
    char* copy = (char*)malloc(jlen + 1u);
    if (copy == NULL) {
        return;
    }
    memcpy(copy, json_utf8, jlen + 1u);
    free(rec->menu_strip_json);
    rec->menu_strip_json = copy;
    sillicon_win32_clear_top_menus(rec);

    const char* cursor = rec->menu_strip_json;
    sillicon_json_skip_ws(&cursor);
    if (*cursor == '{') {
        if (!rec->menu_strip_remap_explicit) {
            const char* bpos = strstr(cursor, "\"bundleId\"");
            if (bpos != NULL) {
                const char* colon = strchr(bpos, ':');
                if (colon != NULL) {
                    const char* bp = colon + 1;
                    char* bid = sillicon_json_parse_string(&bp);
                    if (bid != NULL) {
                        rec->menu_strip_remap_ctrl_to_cmd = !sillicon_win32_is_terminal_bundle_id(bid);
                        free(bid);
                    }
                }
            }
        }
        const char* items_pos = strstr(cursor, "\"items\"");
        if (items_pos != NULL) {
            const char* arr = strchr(items_pos, '[');
            if (arr != NULL) {
                cursor = arr;
            }
        }
    }
    if (*cursor != '[') {
        return;
    }
    ++cursor;
    while (*cursor != '\0' && rec->top_menu_count < SILLICON_MAX_TOP_MENUS) {
        sillicon_json_skip_ws(&cursor);
        if (*cursor == ']') {
            break;
        }
        if (*cursor == ',') {
            ++cursor;
            continue;
        }
        if (*cursor != '{') {
            sillicon_json_skip_value(&cursor);
            continue;
        }
        ++cursor;

        char* title = NULL;
        bool enabled = true;
        const char* children_start = NULL;
        const char* children_end = NULL;

        while (*cursor != '\0') {
            sillicon_json_skip_ws(&cursor);
            if (*cursor == '}') {
                ++cursor;
                break;
            }
            if (*cursor == ',') {
                ++cursor;
                continue;
            }
            char* key = sillicon_json_parse_string(&cursor);
            sillicon_json_skip_ws(&cursor);
            if (*cursor == ':') {
                ++cursor;
            }
            sillicon_json_skip_ws(&cursor);
            if (key != NULL && strcmp(key, "title") == 0) {
                free(title);
                title = sillicon_json_parse_string(&cursor);
            } else if (key != NULL && strcmp(key, "enabled") == 0) {
                enabled = (*cursor == 't');
                sillicon_json_skip_value(&cursor);
            } else if (key != NULL && strcmp(key, "children") == 0) {
                if (*cursor == '[') {
                    children_start = cursor;
                    sillicon_json_skip_value(&cursor);
                    children_end = cursor;
                } else {
                    sillicon_json_skip_value(&cursor);
                }
            } else {
                sillicon_json_skip_value(&cursor);
            }
            free(key);
        }

        if (title != NULL && title[0] != '\0') {
            bool is_apple_glyph = (strcmp(title, "Apple") == 0) ||
                                  ((unsigned char)title[0] == 0xEFu &&
                                   (unsigned char)title[1] == 0xA3u &&
                                   (unsigned char)title[2] == 0xBFu &&
                                   title[3] == '\0');
            if (!is_apple_glyph) {
                sillicon_win32_top_menu_t* slot = &rec->top_menus[rec->top_menu_count];
                memset(slot, 0, sizeof(*slot));
                MultiByteToWideChar(CP_UTF8, 0, title, -1, slot->title, 64);
                slot->title[63] = L'\0';
                slot->title_utf8 = title;
                title = NULL;
                slot->enabled = enabled;
                if (children_start != NULL && children_end > children_start) {
                    size_t clen = (size_t)(children_end - children_start);
                    slot->children_json = (char*)malloc(clen + 1u);
                    if (slot->children_json != NULL) {
                        memcpy(slot->children_json, children_start, clen);
                        slot->children_json[clen] = '\0';
                    }
                }
                rec->top_menu_count++;
            }
        }
        free(title);
    }
}

static HFONT sillicon_win32_create_strip_font(UINT dpi, int px_at_96, int weight) {
    int h = -MulDiv(px_at_96, (int)(dpi > 0 ? dpi : 96u), 96);
    HFONT f = CreateFontW(
        h, 0, 0, 0, weight, FALSE, FALSE, FALSE,
        DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS,
        ANTIALIASED_QUALITY, DEFAULT_PITCH | FF_SWISS, L"Segoe UI");
    if (f == NULL) {
        f = CreateFontW(
            h, 0, 0, 0, weight, FALSE, FALSE, FALSE,
            DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS,
            ANTIALIASED_QUALITY, DEFAULT_PITCH | FF_SWISS, L"Microsoft YaHei UI");
    }
    return f;
}

static void sillicon_win32_layout_menu_strip(sillicon_win32_window_t* rec) {
    if (rec == NULL || rec->hwnd == NULL) {
        return;
    }
    UINT dpi = GetDpiForWindow(rec->hwnd);
    if (dpi == 0) dpi = 96;
    int s = (int)dpi;

    int strip_h  = MulDiv(SILLICON_MENU_STRIP_HEIGHT_PX, s, 96);
    int pad_x    = MulDiv(14, s, 96);
    int icon_sz  = MulDiv(16, s, 96);
    int icon_gap = MulDiv(8, s, 96);
    int app_gap  = MulDiv(10, s, 96);
    int item_pad = MulDiv(10, s, 96);
    int item_gap = MulDiv(2, s, 96);
    int item_h   = MulDiv(28, s, 96);
    int item_y   = (strip_h - item_h) / 2;

    HDC hdc = GetDC(rec->hwnd);
    HFONT bold_font = sillicon_win32_create_strip_font(dpi, 13, FW_SEMIBOLD);
    HFONT reg_font  = sillicon_win32_create_strip_font(dpi, 13, FW_NORMAL);
    HFONT cap_font  = sillicon_win32_create_strip_font(dpi, 12, FW_NORMAL);

    int x = pad_x + icon_sz + icon_gap;
    SIZE sz = {0, 0};

    const wchar_t* app_name = (rec->menu_strip_app_name[0] != L'\0')
                                  ? rec->menu_strip_app_name
                                  : L"Mac";
    HGDIOBJ old_font = SelectObject(hdc, bold_font);
    GetTextExtentPoint32W(hdc, app_name, (int)wcslen(app_name), &sz);
    x += sz.cx + app_gap;

    SelectObject(hdc, reg_font);
    for (int i = 0; i < rec->top_menu_count; ++i) {
        SIZE isz = {0, 0};
        GetTextExtentPoint32W(hdc, rec->top_menus[i].title, (int)wcslen(rec->top_menus[i].title), &isz);
        int w = isz.cx + item_pad * 2;
        rec->top_menus[i].item_rect.left   = x;
        rec->top_menus[i].item_rect.top    = item_y;
        rec->top_menus[i].item_rect.right  = x + w;
        rec->top_menus[i].item_rect.bottom = item_y + item_h;
        x += w + item_gap;
    }

    int badge_extra = MulDiv(12, s, 96);
    if (rec->menu_strip_source_host[0] != L'\0') {
        SelectObject(hdc, cap_font);
        SIZE bsz = {0, 0};
        GetTextExtentPoint32W(
            hdc, rec->menu_strip_source_host, (int)wcslen(rec->menu_strip_source_host), &bsz);
        /* divider + gap + mac icon + gap + host text */
        badge_extra = MulDiv(10, s, 96) + 1 + MulDiv(12, s, 96) + MulDiv(14, s, 96) + MulDiv(6, s, 96) + bsz.cx;
    }

    SelectObject(hdc, old_font);
    if (bold_font) DeleteObject(bold_font);
    if (reg_font) DeleteObject(reg_font);
    if (cap_font) DeleteObject(cap_font);
    ReleaseDC(rec->hwnd, hdc);

    int total_w = x + badge_extra + pad_x;
    int min_w = MulDiv(240, s, 96);
    if (total_w < min_w) total_w = min_w;
    rec->menu_strip_width_px = total_w;
}

static void sillicon_dib_blend_pixel(
    uint32_t* px,
    uint8_t   sr,
    uint8_t   sg,
    uint8_t   sb,
    uint8_t   sa
) {
    if (sa == 0u) return;
    uint32_t dst = *px;
    uint32_t da = (dst >> 24) & 0xFFu;
    uint32_t dr = (dst >> 16) & 0xFFu;
    uint32_t dg = (dst >> 8)  & 0xFFu;
    uint32_t db =  dst        & 0xFFu;

    uint32_t spr = ((uint32_t)sr * (uint32_t)sa + 127u) / 255u;
    uint32_t spg = ((uint32_t)sg * (uint32_t)sa + 127u) / 255u;
    uint32_t spb = ((uint32_t)sb * (uint32_t)sa + 127u) / 255u;
    uint32_t inv = 255u - (uint32_t)sa;

    uint32_t oa = (uint32_t)sa + (da * inv + 127u) / 255u;
    uint32_t or_ = spr + (dr * inv + 127u) / 255u;
    uint32_t og = spg + (dg * inv + 127u) / 255u;
    uint32_t ob = spb + (db * inv + 127u) / 255u;
    if (oa > 255u) oa = 255u;
    if (or_ > 255u) or_ = 255u;
    if (og > 255u) og = 255u;
    if (ob > 255u) ob = 255u;
    *px = (oa << 24) | (or_ << 16) | (og << 8) | ob;
}

static void sillicon_dib_fill_round_rect(
    uint32_t* pixels,
    int       w,
    int       h,
    RECT      r,
    int       radius,
    uint8_t   cr,
    uint8_t   cg,
    uint8_t   cb,
    uint8_t   ca
) {
    if (pixels == NULL || ca == 0u) return;
    int x0 = r.left < 0 ? 0 : r.left;
    int y0 = r.top < 0 ? 0 : r.top;
    int x1 = r.right > w ? w : r.right;
    int y1 = r.bottom > h ? h : r.bottom;
    if (x0 >= x1 || y0 >= y1) return;

    int rw = r.right - r.left;
    int rh = r.bottom - r.top;
    if (radius * 2 > rw) radius = rw / 2;
    if (radius * 2 > rh) radius = rh / 2;
    if (radius < 0) radius = 0;
    float rf = (float)radius;

    for (int y = y0; y < y1; ++y) {
        for (int x = x0; x < x1; ++x) {
            float dx = 0.0f;
            float dy = 0.0f;
            if (radius > 0) {
                float lx = (float)(x - r.left) + 0.5f;
                float ly = (float)(y - r.top) + 0.5f;
                if (lx < rf) dx = rf - lx;
                else if (lx > (float)rw - rf) dx = lx - ((float)rw - rf);
                if (ly < rf) dy = rf - ly;
                else if (ly > (float)rh - rf) dy = ly - ((float)rh - rf);
                if (dx > 0.0f && dy > 0.0f) {
                    float dist_sq = dx * dx + dy * dy;
                    if (dist_sq > (rf + 0.5f) * (rf + 0.5f)) {
                        continue;
                    }
                    if (dist_sq > (rf - 0.5f) * (rf - 0.5f)) {
                        float edge_cov = rf + 0.5f - (dist_sq / (rf > 0.5f ? rf : 1.0f));
                        if (edge_cov < 0.0f) edge_cov = 0.0f;
                        if (edge_cov > 1.0f) edge_cov = 1.0f;
                        uint8_t ea = (uint8_t)((float)ca * edge_cov);
                        sillicon_dib_blend_pixel(&pixels[y * w + x], cr, cg, cb, ea);
                        continue;
                    }
                }
            }
            sillicon_dib_blend_pixel(&pixels[y * w + x], cr, cg, cb, ca);
        }
    }
}

static void sillicon_dib_draw_text_aa(
    uint32_t*      dst_pixels,
    int            w,
    int            h,
    HFONT          font,
    const wchar_t* text,
    RECT           r,
    UINT           fmt,
    uint8_t        cr,
    uint8_t        cg,
    uint8_t        cb,
    uint8_t        ca
) {
    if (dst_pixels == NULL || font == NULL || text == NULL || text[0] == L'\0') {
        return;
    }
    int x0 = r.left < 0 ? 0 : r.left;
    int y0 = r.top < 0 ? 0 : r.top;
    int x1 = r.right > w ? w : r.right;
    int y1 = r.bottom > h ? h : r.bottom;
    int tw = x1 - x0;
    int th = y1 - y0;
    if (tw <= 0 || th <= 0) {
        return;
    }

    BITMAPINFO bmi;
    memset(&bmi, 0, sizeof(bmi));
    bmi.bmiHeader.biSize        = sizeof(BITMAPINFOHEADER);
    bmi.bmiHeader.biWidth       = tw;
    bmi.bmiHeader.biHeight      = -th;
    bmi.bmiHeader.biPlanes      = 1;
    bmi.bmiHeader.biBitCount    = 32;
    bmi.bmiHeader.biCompression = BI_RGB;

    uint32_t* mask_pixels = NULL;
    HDC mem_dc = CreateCompatibleDC(NULL);
    HBITMAP hbm = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, (void**)&mask_pixels, NULL, 0);
    if (mem_dc == NULL || hbm == NULL || mask_pixels == NULL) {
        if (hbm) DeleteObject(hbm);
        if (mem_dc) DeleteDC(mem_dc);
        return;
    }
    HGDIOBJ old_bm = SelectObject(mem_dc, hbm);
    HGDIOBJ old_f  = SelectObject(mem_dc, font);
    memset(mask_pixels, 0, (size_t)tw * (size_t)th * sizeof(uint32_t));
    SetBkMode(mem_dc, TRANSPARENT);
    SetTextColor(mem_dc, RGB(255, 255, 255));

    RECT local_r = {r.left - x0, r.top - y0, r.right - x0, r.bottom - y0};
    DrawTextW(mem_dc, text, -1, &local_r, fmt);
    GdiFlush();

    for (int y = 0; y < th; ++y) {
        for (int x = 0; x < tw; ++x) {
            uint32_t m = mask_pixels[y * tw + x];
            uint8_t cov = (uint8_t)((m >> 8) & 0xFFu);
            if (cov > 0u) {
                uint8_t eff_a = (uint8_t)(((uint32_t)cov * (uint32_t)ca + 127u) / 255u);
                sillicon_dib_blend_pixel(&dst_pixels[(y0 + y) * w + (x0 + x)], cr, cg, cb, eff_a);
            }
        }
    }

    SelectObject(mem_dc, old_f);
    SelectObject(mem_dc, old_bm);
    DeleteObject(hbm);
    DeleteDC(mem_dc);
}

static void sillicon_win32_paint_menu_strip(HWND hwnd, sillicon_win32_window_t* rec) {
    PAINTSTRUCT ps;
    HDC hdc = BeginPaint(hwnd, &ps);
    if (rec == NULL) {
        EndPaint(hwnd, &ps);
        return;
    }

    RECT cr;
    GetClientRect(hwnd, &cr);
    int w = cr.right - cr.left;
    int h = cr.bottom - cr.top;
    if (w <= 0 || h <= 0) {
        EndPaint(hwnd, &ps);
        return;
    }

    UINT dpi = GetDpiForWindow(hwnd);
    if (dpi == 0) dpi = 96;
    int s = (int)dpi;
    bool is_dark = rec->menu_strip_dark_theme;

    BITMAPINFO bmi;
    memset(&bmi, 0, sizeof(bmi));
    bmi.bmiHeader.biSize        = sizeof(BITMAPINFOHEADER);
    bmi.bmiHeader.biWidth       = w;
    bmi.bmiHeader.biHeight      = -h;
    bmi.bmiHeader.biPlanes      = 1;
    bmi.bmiHeader.biBitCount    = 32;
    bmi.bmiHeader.biCompression = BI_RGB;

    uint32_t* pixels = NULL;
    HDC mem_dc = CreateCompatibleDC(hdc);
    HBITMAP hbm = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, (void**)&pixels, NULL, 0);
    if (mem_dc == NULL || hbm == NULL || pixels == NULL) {
        if (hbm) DeleteObject(hbm);
        if (mem_dc) DeleteDC(mem_dc);
        EndPaint(hwnd, &ps);
        return;
    }
    HGDIOBJ old_bm = SelectObject(mem_dc, hbm);

    if (rec->menu_strip_acrylic_active) {
        /* Transparent surface so Win11 DWM DWMSBT_TRANSIENTWINDOW Acrylic shines cleanly through */
        memset(pixels, 0, (size_t)w * (size_t)h * sizeof(uint32_t));
    } else {
        /* Safe Fluent 2 fallback surface on Windows 10 / pre-22H2 */
        uint32_t bg = is_dark ? 0xFF2C2C2Cu : 0xFFF9F9F9u;
        uint32_t bd = is_dark ? 0xFF454545u : 0xFFDADADAu;
        for (int y = 0; y < h; ++y) {
            for (int x = 0; x < w; ++x) {
                bool edge = (x == 0 || y == 0 || x == w - 1 || y == h - 1);
                pixels[y * w + x] = edge ? bd : bg;
            }
        }
    }

    uint8_t fg_r = is_dark ? 255u : 26u;
    uint8_t fg_g = is_dark ? 255u : 26u;
    uint8_t fg_b = is_dark ? 255u : 26u;
    uint8_t sec_r = is_dark ? 200u : 97u;
    uint8_t sec_g = is_dark ? 200u : 97u;
    uint8_t sec_b = is_dark ? 200u : 97u;
    uint8_t acc_r = is_dark ? 96u : 0u;
    uint8_t acc_g = is_dark ? 205u : 95u;
    uint8_t acc_b = is_dark ? 255u : 184u;

    int pad_x    = MulDiv(14, s, 96);
    int icon_sz  = MulDiv(16, s, 96);
    int icon_gap = MulDiv(8, s, 96);
    int pill_rad = MulDiv(4, s, 96);

    /* Left app glyph pill (matching Fluent 2 / mockup 06) */
    RECT icon_r = {pad_x, (h - icon_sz) / 2, pad_x + icon_sz, (h + icon_sz) / 2};
    sillicon_dib_fill_round_rect(pixels, w, h, icon_r, MulDiv(4, s, 96), acc_r, acc_g, acc_b, 230u);
    RECT inner_bar = {
        icon_r.left + MulDiv(3, s, 96),
        icon_r.top + MulDiv(3, s, 96),
        icon_r.right - MulDiv(3, s, 96),
        icon_r.top + MulDiv(6, s, 96)
    };
    sillicon_dib_fill_round_rect(pixels, w, h, inner_bar, 1, 255u, 255u, 255u, 235u);

    HFONT bold_font = sillicon_win32_create_strip_font(dpi, 13, FW_SEMIBOLD);
    HFONT reg_font  = sillicon_win32_create_strip_font(dpi, 13, FW_NORMAL);
    HFONT cap_font  = sillicon_win32_create_strip_font(dpi, 12, FW_NORMAL);

    const wchar_t* app_name = (rec->menu_strip_app_name[0] != L'\0')
                                  ? rec->menu_strip_app_name
                                  : L"Mac";
    int app_x = pad_x + icon_sz + icon_gap;
    int app_right = (rec->top_menu_count > 0) ? rec->top_menus[0].item_rect.left - MulDiv(6, s, 96) : (w - pad_x);
    RECT app_r = {app_x, 0, app_right, h};
    sillicon_dib_draw_text_aa(
        pixels, w, h, bold_font, app_name, app_r,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
        fg_r, fg_g, fg_b, 245u);

    /* Top-level remote app menu headers with Fluent 2 hover/active fills */
    for (int i = 0; i < rec->top_menu_count; ++i) {
        RECT ir = rec->top_menus[i].item_rect;
        if (i == rec->active_menu_index) {
            if (is_dark) {
                sillicon_dib_fill_round_rect(pixels, w, h, ir, pill_rad, 255u, 255u, 255u, 28u);
            } else {
                sillicon_dib_fill_round_rect(pixels, w, h, ir, pill_rad, 0u, 0u, 0u, 20u);
            }
        } else if (i == rec->hovered_menu_index) {
            if (is_dark) {
                sillicon_dib_fill_round_rect(pixels, w, h, ir, pill_rad, 255u, 255u, 255u, 17u);
            } else {
                sillicon_dib_fill_round_rect(pixels, w, h, ir, pill_rad, 0u, 0u, 0u, 12u);
            }
        }
        uint8_t item_a = rec->top_menus[i].enabled ? 240u : 115u;
        sillicon_dib_draw_text_aa(
            pixels, w, h, reg_font, rec->top_menus[i].title, ir,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            fg_r, fg_g, fg_b, item_a);
    }

    /* Right-aligned source Mac badge (subtle divider + monochrome Mac glyph + host name) */
    if (rec->menu_strip_source_host[0] != L'\0') {
        HGDIOBJ old_f = SelectObject(mem_dc, cap_font);
        SIZE bsz = {0, 0};
        GetTextExtentPoint32W(
            mem_dc, rec->menu_strip_source_host, (int)wcslen(rec->menu_strip_source_host), &bsz);
        SelectObject(mem_dc, old_f);

        int badge_text_x = w - pad_x - bsz.cx;
        int mac_icon_w   = MulDiv(13, s, 96);
        int mac_icon_h   = MulDiv(10, s, 96);
        int mac_icon_x   = badge_text_x - MulDiv(6, s, 96) - mac_icon_w;
        int div_x        = mac_icon_x - MulDiv(12, s, 96);

        if (div_x > app_x + MulDiv(24, s, 96)) {
            int div_h = MulDiv(16, s, 96);
            RECT div_r = {div_x, (h - div_h) / 2, div_x + 1, (h + div_h) / 2};
            if (is_dark) {
                sillicon_dib_fill_round_rect(pixels, w, h, div_r, 0, 255u, 255u, 255u, 22u);
            } else {
                sillicon_dib_fill_round_rect(pixels, w, h, div_r, 0, 0u, 0u, 0u, 21u);
            }

            RECT mac_r = {mac_icon_x, (h - mac_icon_h) / 2, mac_icon_x + mac_icon_w, (h + mac_icon_h) / 2};
            sillicon_dib_fill_round_rect(pixels, w, h, mac_r, MulDiv(2, s, 96), sec_r, sec_g, sec_b, 215u);
            RECT mac_scr = {mac_r.left + 2, mac_r.top + 2, mac_r.right - 2, mac_r.bottom - 2};
            sillicon_dib_fill_round_rect(
                pixels, w, h, mac_scr, 1,
                is_dark ? 40u : 244u, is_dark ? 40u : 244u, is_dark ? 40u : 244u, 220u);

            RECT badge_r = {badge_text_x, 0, w - pad_x + 2, h};
            sillicon_dib_draw_text_aa(
                pixels, w, h, cap_font, rec->menu_strip_source_host, badge_r,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
                sec_r, sec_g, sec_b, 230u);
        }
    }

    if (bold_font) DeleteObject(bold_font);
    if (reg_font) DeleteObject(reg_font);
    if (cap_font) DeleteObject(cap_font);

    BitBlt(hdc, 0, 0, w, h, mem_dc, 0, 0, SRCCOPY);
    SelectObject(mem_dc, old_bm);
    DeleteObject(hbm);
    DeleteDC(mem_dc);
    EndPaint(hwnd, &ps);
}

static bool sillicon_win32_ensure_menu_strip_hwnd(sillicon_win32_window_t* rec) {
    if (rec == NULL || rec->hwnd == NULL || rec->is_popup || rec->ctx == NULL) {
        return false;
    }
    if (rec->menu_strip_hwnd != NULL) {
        return true;
    }
    if (!rec->ctx->menu_strip_class_registered) {
        return false;
    }

    DWORD style = WS_POPUP;
    DWORD ex_style = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
    HWND strip = CreateWindowExW(
        ex_style,
        SILLICON_MENU_STRIP_CLASS_NAME,
        L"",
        style,
        0,
        0,
        320,
        SILLICON_MENU_STRIP_HEIGHT_PX,
        rec->hwnd,
        NULL,
        GetModuleHandleW(NULL),
        NULL);
    if (strip == NULL) {
        return false;
    }
    SetWindowLongPtrW(strip, GWLP_USERDATA, (LONG_PTR)rec);
    rec->menu_strip_hwnd = strip;
    rec->menu_strip_dark_theme = sillicon_win32_is_dark_theme();
    rec->menu_strip_acrylic_active = sillicon_win32_apply_dwm_polish(
        strip, rec->menu_strip_dark_theme, true);
    if (!rec->menu_strip_acrylic_active) {
        LONG_PTR ex = GetWindowLongPtrW(strip, GWL_EXSTYLE);
        SetWindowLongPtrW(strip, GWL_EXSTYLE, ex | WS_EX_LAYERED);
        SetLayeredWindowAttributes(strip, 0, 244, LWA_ALPHA);
    }
    return true;
}

static void sillicon_win32_reposition_menu_strip(sillicon_win32_window_t* rec) {
    if (rec == NULL || rec->hwnd == NULL || rec->menu_strip_hwnd == NULL) {
        return;
    }
    sillicon_win32_layout_menu_strip(rec);

    RECT wr;
    if (!GetWindowRect(rec->hwnd, &wr)) {
        return;
    }
    UINT dpi = GetDpiForWindow(rec->hwnd);
    if (dpi == 0) dpi = 96;
    int strip_h = MulDiv(SILLICON_MENU_STRIP_HEIGHT_PX, (int)dpi, 96);
    int gap_px  = MulDiv(SILLICON_MENU_STRIP_DOCK_GAP_PX, (int)dpi, 96);
    int strip_w = rec->menu_strip_width_px > 0 ? rec->menu_strip_width_px : MulDiv(320, (int)dpi, 96);

    RECT wa = {0, 0, 1920, 1040};
    SystemParametersInfoW(SPI_GETWORKAREA, 0, &wa, 0);
    HMONITOR mon = MonitorFromWindow(rec->hwnd, MONITOR_DEFAULTTONEAREST);
    if (mon != NULL) {
        MONITORINFO mi;
        memset(&mi, 0, sizeof(mi));
        mi.cbSize = sizeof(mi);
        if (GetMonitorInfoW(mon, &mi)) {
            wa = mi.rcWork;
        }
    }

    int max_w = (wa.right - wa.left) - MulDiv(16, (int)dpi, 96);
    if (max_w > 120 && strip_w > max_w) {
        strip_w = max_w;
    }

    int x = wr.left;
    int y = wr.top - gap_px - strip_h;
    if (y < wa.top) {
        y = wa.top;
    }
    if (x + strip_w > wa.right) {
        x = wa.right - strip_w;
    }
    if (x < wa.left) {
        x = wa.left;
    }

    SetWindowPos(
        rec->menu_strip_hwnd,
        HWND_TOP,
        x,
        y,
        strip_w,
        strip_h,
        SWP_NOACTIVATE);
}

static void sillicon_win32_show_menu_strip(sillicon_win32_window_t* rec, bool request_if_empty) {
    if (rec == NULL || rec->is_popup || rec->fake_minimized || rec->hwnd == NULL) {
        return;
    }
    if (!sillicon_win32_ensure_menu_strip_hwnd(rec)) {
        return;
    }
    rec->menu_strip_visible = true;
    sillicon_win32_reposition_menu_strip(rec);
    ShowWindow(rec->menu_strip_hwnd, SW_SHOWNOACTIVATE);
    InvalidateRect(rec->menu_strip_hwnd, NULL, FALSE);

    if (request_if_empty && rec->top_menu_count == 0 && !rec->menu_strip_pending_fetch &&
        rec->ctx != NULL && rec->ctx->input_cb != NULL) {
        rec->menu_strip_pending_fetch = true;
        rec->ctx->input_cb(
            rec->ctx->user_ctx,
            rec->window_id,
            SILLICON_INPUT_MENU_REQUEST,
            0.0f,
            0.0f,
            0,
            0.0f,
            0.0f,
            0,
            NULL);
    }
}

static void sillicon_win32_hide_menu_strip(sillicon_win32_window_t* rec) {
    if (rec == NULL) {
        return;
    }
    rec->menu_strip_visible = false;
    rec->menu_strip_pending_fetch = false;
    rec->hovered_menu_index = -1;
    rec->active_menu_index = -1;
    if (rec->menu_strip_hwnd != NULL) {
        ShowWindow(rec->menu_strip_hwnd, SW_HIDE);
    }
}

static void sillicon_win32_refresh_window_theme(sillicon_win32_window_t* rec) {
    if (rec == NULL) {
        return;
    }
    bool is_dark = sillicon_win32_is_dark_theme();
    rec->menu_strip_dark_theme = is_dark;
    if (rec->hwnd != NULL) {
        sillicon_win32_apply_dwm_polish(rec->hwnd, is_dark, false);
    }
    if (rec->menu_strip_hwnd != NULL) {
        rec->menu_strip_acrylic_active = sillicon_win32_apply_dwm_polish(
            rec->menu_strip_hwnd, is_dark, true);
        if (rec->menu_strip_visible) {
            InvalidateRect(rec->menu_strip_hwnd, NULL, FALSE);
        }
    }
}

static void sillicon_win32_destroy_menu_strip(sillicon_win32_window_t* rec) {
    if (rec == NULL) {
        return;
    }
    if (rec->menu_strip_hwnd != NULL) {
        SetWindowLongPtrW(rec->menu_strip_hwnd, GWLP_USERDATA, 0);
        DestroyWindow(rec->menu_strip_hwnd);
        rec->menu_strip_hwnd = NULL;
    }
    rec->menu_strip_visible = false;
    sillicon_win32_clear_top_menus(rec);
    free(rec->menu_strip_json);
    rec->menu_strip_json = NULL;
}

static void sillicon_win32_open_top_menu_popup(sillicon_win32_window_t* rec, int index) {
    if (rec == NULL || index < 0 || index >= rec->top_menu_count || rec->menu_strip_hwnd == NULL) {
        return;
    }
    sillicon_win32_top_menu_t* item = &rec->top_menus[index];
    if (!item->enabled) {
        return;
    }

    if (item->children_json == NULL || item->children_json[0] == '\0') {
        if (item->title_utf8 != NULL && rec->ctx != NULL && rec->ctx->input_cb != NULL) {
            sillicon_win32_hide_menu_strip(rec);
            rec->ctx->input_cb(
                rec->ctx->user_ctx,
                rec->window_id,
                SILLICON_INPUT_MENU_INVOKE,
                0.0f,
                0.0f,
                0,
                0.0f,
                0.0f,
                0,
                item->title_utf8);
        }
        return;
    }

    HMENU popup = CreatePopupMenu();
    if (popup == NULL) {
        return;
    }
    sillicon_win32_menu_command_table_t command_table;
    memset(&command_table, 0, sizeof(command_table));
    const char* cp = item->children_json;
    sillicon_win32_populate_menu_array(
        &cp, popup, item->title_utf8, &command_table, rec->menu_strip_remap_ctrl_to_cmd, 0);

    RECT cr;
    GetClientRect(rec->menu_strip_hwnd, &cr);
    POINT pt = {item->item_rect.left, cr.bottom + 2};
    ClientToScreen(rec->menu_strip_hwnd, &pt);

    rec->active_menu_index = index;
    rec->menu_strip_popup_open = true;
    InvalidateRect(rec->menu_strip_hwnd, NULL, FALSE);
    UpdateWindow(rec->menu_strip_hwnd);

    SetForegroundWindow(rec->hwnd);
    UINT chosen_cmd = (UINT)TrackPopupMenuEx(
        popup,
        TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RETURNCMD | TPM_NONOTIFY,
        pt.x,
        pt.y,
        rec->hwnd,
        NULL);
    DestroyMenu(popup);

    rec->menu_strip_popup_open = false;
    rec->active_menu_index = -1;

    if (chosen_cmd >= 0x2000u && (chosen_cmd - 0x2000u) < command_table.count) {
        const char* chosen_path = command_table.paths[chosen_cmd - 0x2000u];
        sillicon_win32_hide_menu_strip(rec);
        if (chosen_path != NULL && rec->ctx != NULL && rec->ctx->input_cb != NULL) {
            rec->ctx->input_cb(
                rec->ctx->user_ctx,
                rec->window_id,
                SILLICON_INPUT_MENU_INVOKE,
                0.0f,
                0.0f,
                0,
                0.0f,
                0.0f,
                0,
                chosen_path);
        }
    } else if (rec->menu_strip_visible) {
        HWND fg = GetForegroundWindow();
        if (fg != rec->hwnd && fg != rec->menu_strip_hwnd) {
            sillicon_win32_hide_menu_strip(rec);
        } else if (rec->menu_strip_hwnd != NULL) {
            InvalidateRect(rec->menu_strip_hwnd, NULL, FALSE);
        }
    }

    for (UINT i = 0; i < command_table.count; ++i) {
        free(command_table.paths[i]);
    }
}

static int sillicon_win32_hit_test_top_menu(const sillicon_win32_window_t* rec, int x, int y) {
    if (rec == NULL) {
        return -1;
    }
    POINT pt = {x, y};
    for (int i = 0; i < rec->top_menu_count; ++i) {
        if (PtInRect(&rec->top_menus[i].item_rect, pt)) {
            return i;
        }
    }
    return -1;
}

static LRESULT CALLBACK sillicon_menu_strip_wndproc(
    HWND   hwnd,
    UINT   msg,
    WPARAM wparam,
    LPARAM lparam
) {
    sillicon_win32_window_t* rec =
        (sillicon_win32_window_t*)GetWindowLongPtrW(hwnd, GWLP_USERDATA);

    switch (msg) {
        case WM_ERASEBKGND:
            return 1;
        case WM_MOUSEACTIVATE:
            return MA_NOACTIVATE;
        case WM_PAINT:
            sillicon_win32_paint_menu_strip(hwnd, rec);
            return 0;
        case WM_MOUSEMOVE: {
            if (rec != NULL) {
                if (!rec->strip_mouse_tracking) {
                    TRACKMOUSEEVENT tme;
                    memset(&tme, 0, sizeof(tme));
                    tme.cbSize    = sizeof(tme);
                    tme.dwFlags   = TME_LEAVE;
                    tme.hwndTrack = hwnd;
                    if (TrackMouseEvent(&tme)) {
                        rec->strip_mouse_tracking = true;
                    }
                }
                int idx = sillicon_win32_hit_test_top_menu(
                    rec, GET_X_LPARAM(lparam), GET_Y_LPARAM(lparam));
                if (idx != rec->hovered_menu_index) {
                    rec->hovered_menu_index = idx;
                    InvalidateRect(hwnd, NULL, FALSE);
                }
            }
            return 0;
        }
        case WM_MOUSELEAVE: {
            if (rec != NULL) {
                rec->strip_mouse_tracking = false;
                if (rec->hovered_menu_index != -1) {
                    rec->hovered_menu_index = -1;
                    InvalidateRect(hwnd, NULL, FALSE);
                }
            }
            return 0;
        }
        case WM_LBUTTONDOWN: {
            if (rec != NULL) {
                int idx = sillicon_win32_hit_test_top_menu(
                    rec, GET_X_LPARAM(lparam), GET_Y_LPARAM(lparam));
                if (idx >= 0) {
                    sillicon_win32_open_top_menu_popup(rec, idx);
                } else if (rec->top_menu_count == 0 && rec->ctx != NULL && rec->ctx->input_cb != NULL) {
                    rec->menu_strip_pending_fetch = true;
                    rec->ctx->input_cb(
                        rec->ctx->user_ctx,
                        rec->window_id,
                        SILLICON_INPUT_MENU_REQUEST,
                        0.0f,
                        0.0f,
                        0,
                        0.0f,
                        0.0f,
                        0,
                        NULL);
                }
            }
            return 0;
        }
        case WM_KEYDOWN: {
            if (wparam == VK_ESCAPE && rec != NULL) {
                sillicon_win32_hide_menu_strip(rec);
                return 0;
            }
            break;
        }
        default:
            break;
    }
    return DefWindowProcW(hwnd, msg, wparam, lparam);
}

int32_t sillicon_shell_configure_menu_strip(
    sillicon_shell_ctx_t* ctx,
    uint64_t              window_id,
    const char*           app_name_utf8,
    const char*           source_host_utf8,
    bool                  remap_ctrl_to_cmd,
    const char*           menu_json_utf8
) {
    if (ctx == NULL) {
        return -1;
    }
    sillicon_win32_window_t* rec = find_window_record(ctx, window_id);
    if (rec == NULL || rec->hwnd == NULL) {
        return -2;
    }

    if (app_name_utf8 != NULL && app_name_utf8[0] != '\0') {
        MultiByteToWideChar(CP_UTF8, 0, app_name_utf8, -1, rec->menu_strip_app_name, 128);
        rec->menu_strip_app_name[127] = L'\0';
        rec->menu_strip_app_name_explicit = true;
    }
    if (source_host_utf8 != NULL) {
        MultiByteToWideChar(CP_UTF8, 0, source_host_utf8, -1, rec->menu_strip_source_host, 128);
        rec->menu_strip_source_host[127] = L'\0';
    }
    rec->menu_strip_remap_ctrl_to_cmd = remap_ctrl_to_cmd;
    rec->menu_strip_remap_explicit = true;

    if (menu_json_utf8 != NULL && menu_json_utf8[0] != '\0') {
        sillicon_win32_menu_strip_update_json(rec, menu_json_utf8);
    }
    if (rec->menu_strip_visible && rec->menu_strip_hwnd != NULL) {
        sillicon_win32_reposition_menu_strip(rec);
        InvalidateRect(rec->menu_strip_hwnd, NULL, FALSE);
    }
    return 0;
}

int32_t sillicon_shell_set_menu_strip_visible(
    sillicon_shell_ctx_t* ctx,
    uint64_t              window_id,
    bool                  visible
) {
    if (ctx == NULL) {
        return -1;
    }
    sillicon_win32_window_t* rec = find_window_record(ctx, window_id);
    if (rec == NULL || rec->hwnd == NULL) {
        return -2;
    }
    if (visible) {
        sillicon_win32_show_menu_strip(rec, false);
    } else {
        sillicon_win32_hide_menu_strip(rec);
    }
    return 0;
}

int32_t sillicon_shell_show_native_menu(
    sillicon_shell_ctx_t* ctx,
    uint64_t              window_id,
    const char*           menu_json_utf8
) {
    if (ctx == NULL || menu_json_utf8 == NULL) {
        return -1;
    }
    sillicon_win32_window_t* window_record = find_window_record(ctx, window_id);
    if (window_record == NULL || window_record->hwnd == NULL) {
        return -2;
    }

    sillicon_win32_menu_strip_update_json(window_record, menu_json_utf8);
    if (window_record->menu_strip_visible || window_record->menu_strip_pending_fetch) {
        window_record->menu_strip_pending_fetch = false;
        sillicon_win32_show_menu_strip(window_record, false);
        return 0;
    }

    const char* cursor = menu_json_utf8;
    sillicon_json_skip_ws(&cursor);
    if (*cursor == '{') {
        const char* items_pos = strstr(cursor, "\"items\"");
        if (items_pos != NULL) {
            const char* arr = strchr(items_pos, '[');
            if (arr != NULL) {
                cursor = arr;
            }
        }
    }
    if (*cursor != '[') {
        return -3;
    }

    HMENU root_menu = CreatePopupMenu();
    if (root_menu == NULL) {
        return -4;
    }
    sillicon_win32_menu_command_table_t command_table;
    memset(&command_table, 0, sizeof(command_table));
    sillicon_win32_populate_menu_array(
        &cursor, root_menu, NULL, &command_table, window_record->menu_strip_remap_ctrl_to_cmd, 0);

    POINT popup_pt = {16, 48};
    ClientToScreen(window_record->hwnd, &popup_pt);
    SetForegroundWindow(window_record->hwnd);
    UINT chosen_cmd = (UINT)TrackPopupMenuEx(
        root_menu,
        TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RETURNCMD | TPM_NONOTIFY,
        popup_pt.x,
        popup_pt.y,
        window_record->hwnd,
        NULL);
    DestroyMenu(root_menu);

    if (chosen_cmd >= 0x2000u && (chosen_cmd - 0x2000u) < command_table.count) {
        const char* chosen_path = command_table.paths[chosen_cmd - 0x2000u];
        if (chosen_path != NULL && ctx->input_cb != NULL) {
            ctx->input_cb(
                ctx->user_ctx,
                window_record->window_id,
                SILLICON_INPUT_MENU_INVOKE,
                0.0f,
                0.0f,
                0,
                0.0f,
                0.0f,
                0,
                chosen_path);
        }
    }
    for (UINT i = 0; i < command_table.count; ++i) {
        free(command_table.paths[i]);
    }
    return 0;
}

static bool sillicon_win_wic_dib_to_png(
    const BITMAPINFOHEADER* bih,
    size_t                  dib_total_bytes,
    uint8_t**               out_png,
    size_t*                 out_png_len
) {
    if (bih == NULL || bih->biWidth <= 0 || bih->biHeight == 0 || dib_total_bytes < sizeof(*bih)) {
        return false;
    }
    UINT w = (UINT)bih->biWidth;
    UINT h = (UINT)(bih->biHeight < 0 ? -bih->biHeight : bih->biHeight);
    bool top_down = bih->biHeight < 0;
    WORD bpp = bih->biBitCount;
    if (bpp != 24 && bpp != 32) {
        return false;
    }
    size_t hdr_bytes = (size_t)bih->biSize;
    if (bih->biCompression == BI_BITFIELDS && bih->biSize == sizeof(BITMAPINFOHEADER)) {
        hdr_bytes += 12u;
    }
    size_t row_stride = (((size_t)w * (size_t)bpp + 31u) / 32u) * 4u;
    if (dib_total_bytes < hdr_bytes + row_stride * (size_t)h) {
        return false;
    }

    size_t bgra_bytes = (size_t)w * (size_t)h * 4u;
    uint8_t* bgra = (uint8_t*)malloc(bgra_bytes);
    if (bgra == NULL) {
        return false;
    }
    const uint8_t* src_base = ((const uint8_t*)bih) + hdr_bytes;
    for (UINT y = 0; y < h; ++y) {
        UINT src_y = top_down ? y : (h - 1u - y);
        const uint8_t* srow = src_base + (size_t)src_y * row_stride;
        uint8_t* drow = bgra + (size_t)y * (size_t)w * 4u;
        for (UINT x = 0; x < w; ++x) {
            if (bpp == 32) {
                drow[x * 4u + 0u] = srow[x * 4u + 0u];
                drow[x * 4u + 1u] = srow[x * 4u + 1u];
                drow[x * 4u + 2u] = srow[x * 4u + 2u];
                drow[x * 4u + 3u] = (srow[x * 4u + 3u] == 0) ? 255u : srow[x * 4u + 3u];
            } else {
                drow[x * 4u + 0u] = srow[x * 3u + 0u];
                drow[x * 4u + 1u] = srow[x * 3u + 1u];
                drow[x * 4u + 2u] = srow[x * 3u + 2u];
                drow[x * 4u + 3u] = 255u;
            }
        }
    }

    HRESULT com_hr = CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    bool com_inited = SUCCEEDED(com_hr);
    IWICImagingFactory* factory = NULL;
    IWICBitmapEncoder* encoder = NULL;
    IWICBitmapFrameEncode* frame = NULL;
    IStream* stream = NULL;
    bool ok = false;

    if (SUCCEEDED(CoCreateInstance(
            &CLSID_WICImagingFactory, NULL, CLSCTX_INPROC_SERVER,
            &IID_IWICImagingFactory, (void**)&factory)) && factory != NULL &&
        SUCCEEDED(CreateStreamOnHGlobal(NULL, TRUE, &stream)) && stream != NULL &&
        SUCCEEDED(IWICImagingFactory_CreateEncoder(
            factory, &GUID_ContainerFormatPng, NULL, &encoder)) && encoder != NULL &&
        SUCCEEDED(IWICBitmapEncoder_Initialize(encoder, stream, WICBitmapEncoderNoCache)) &&
        SUCCEEDED(IWICBitmapEncoder_CreateNewFrame(encoder, &frame, NULL)) && frame != NULL &&
        SUCCEEDED(IWICBitmapFrameEncode_Initialize(frame, NULL)) &&
        SUCCEEDED(IWICBitmapFrameEncode_SetSize(frame, w, h))) {
        WICPixelFormatGUID pf = GUID_WICPixelFormat32bppBGRA;
        if (SUCCEEDED(IWICBitmapFrameEncode_SetPixelFormat(frame, &pf)) &&
            SUCCEEDED(IWICBitmapFrameEncode_WritePixels(
                frame, h, w * 4u, (UINT)bgra_bytes, bgra)) &&
            SUCCEEDED(IWICBitmapFrameEncode_Commit(frame)) &&
            SUCCEEDED(IWICBitmapEncoder_Commit(encoder))) {
            HGLOBAL hg = NULL;
            if (SUCCEEDED(GetHGlobalFromStream(stream, &hg)) && hg != NULL) {
                SIZE_T sz = GlobalSize(hg);
                void* p = GlobalLock(hg);
                if (p != NULL && sz > 0 && sz <= 16u * 1024u * 1024u) {
                    uint8_t* copy = (uint8_t*)malloc(sz);
                    if (copy != NULL) {
                        memcpy(copy, p, sz);
                        *out_png = copy;
                        *out_png_len = (size_t)sz;
                        ok = true;
                    }
                }
                if (p != NULL) GlobalUnlock(hg);
            }
        }
    }

    if (frame) IWICBitmapFrameEncode_Release(frame);
    if (encoder) IWICBitmapEncoder_Release(encoder);
    if (stream) IStream_Release(stream);
    if (factory) IWICImagingFactory_Release(factory);
    if (com_inited) CoUninitialize();
    free(bgra);
    return ok;
}

static HGLOBAL sillicon_win_wic_png_to_dib_hglobal(const uint8_t* png_bytes, size_t png_len) {
    if (png_bytes == NULL || png_len == 0) {
        return NULL;
    }
    HGLOBAL in_hg = GlobalAlloc(GMEM_MOVEABLE, png_len);
    if (in_hg == NULL) {
        return NULL;
    }
    void* in_ptr = GlobalLock(in_hg);
    if (in_ptr == NULL) {
        GlobalFree(in_hg);
        return NULL;
    }
    memcpy(in_ptr, png_bytes, png_len);
    GlobalUnlock(in_hg);

    HRESULT com_hr = CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    bool com_inited = SUCCEEDED(com_hr);
    IStream* in_stream = NULL;
    IWICImagingFactory* factory = NULL;
    IWICBitmapDecoder* decoder = NULL;
    IWICBitmapFrameDecode* frame = NULL;
    IWICFormatConverter* conv = NULL;
    HGLOBAL dib_hg = NULL;

    if (SUCCEEDED(CreateStreamOnHGlobal(in_hg, TRUE, &in_stream)) && in_stream != NULL) {
        in_hg = NULL; /* owned by IStream */
        if (SUCCEEDED(CoCreateInstance(
                &CLSID_WICImagingFactory, NULL, CLSCTX_INPROC_SERVER,
                &IID_IWICImagingFactory, (void**)&factory)) && factory != NULL &&
            SUCCEEDED(IWICImagingFactory_CreateDecoderFromStream(
                factory, in_stream, NULL, WICDecodeMetadataCacheOnLoad, &decoder)) && decoder != NULL &&
            SUCCEEDED(IWICBitmapDecoder_GetFrame(decoder, 0, &frame)) && frame != NULL &&
            SUCCEEDED(IWICImagingFactory_CreateFormatConverter(factory, &conv)) && conv != NULL &&
            SUCCEEDED(IWICFormatConverter_Initialize(
                conv, (IWICBitmapSource*)frame, &GUID_WICPixelFormat32bppBGRA,
                WICBitmapDitherTypeNone, NULL, 0.0, WICBitmapPaletteTypeCustom))) {
            UINT w = 0;
            UINT h = 0;
            if (SUCCEEDED(IWICFormatConverter_GetSize(conv, &w, &h)) && w > 0 && h > 0) {
                size_t px_bytes = (size_t)w * (size_t)h * 4u;
                uint8_t* tmp = (uint8_t*)malloc(px_bytes);
                if (tmp != NULL) {
                    if (SUCCEEDED(IWICBitmapSource_CopyPixels(
                            (IWICBitmapSource*)conv, NULL, w * 4u, (UINT)px_bytes, tmp))) {
                        size_t total = sizeof(BITMAPINFOHEADER) + px_bytes;
                        dib_hg = GlobalAlloc(GMEM_MOVEABLE, total);
                        if (dib_hg != NULL) {
                            uint8_t* out = (uint8_t*)GlobalLock(dib_hg);
                            if (out != NULL) {
                                BITMAPINFOHEADER* bih = (BITMAPINFOHEADER*)out;
                                memset(bih, 0, sizeof(*bih));
                                bih->biSize        = sizeof(*bih);
                                bih->biWidth       = (LONG)w;
                                bih->biHeight      = (LONG)h; /* bottom-up DIB */
                                bih->biPlanes      = 1;
                                bih->biBitCount    = 32;
                                bih->biCompression = BI_RGB;
                                bih->biSizeImage   = (DWORD)px_bytes;
                                uint8_t* dst = out + sizeof(*bih);
                                for (UINT y = 0; y < h; ++y) {
                                    memcpy(
                                        dst + (size_t)(h - 1u - y) * (size_t)w * 4u,
                                        tmp + (size_t)y * (size_t)w * 4u,
                                        (size_t)w * 4u);
                                }
                                GlobalUnlock(dib_hg);
                            } else {
                                GlobalFree(dib_hg);
                                dib_hg = NULL;
                            }
                        }
                    }
                    free(tmp);
                }
            }
        }
    }

    if (conv) IWICFormatConverter_Release(conv);
    if (frame) IWICBitmapFrameDecode_Release(frame);
    if (decoder) IWICBitmapDecoder_Release(decoder);
    if (factory) IWICImagingFactory_Release(factory);
    if (in_stream) IStream_Release(in_stream);
    if (in_hg) GlobalFree(in_hg);
    if (com_inited) CoUninitialize();
    return dib_hg;
}

int32_t sillicon_clipboard_poll(
    uint64_t* inout_seq,
    uint8_t** out_utf8,
    size_t*   out_utf8_len,
    uint8_t** out_png,
    size_t*   out_png_len
) {
    if (inout_seq == NULL || out_utf8 == NULL || out_utf8_len == NULL ||
        out_png == NULL || out_png_len == NULL) {
        return -1;
    }
    *out_utf8     = NULL;
    *out_utf8_len = 0;
    *out_png      = NULL;
    *out_png_len  = 0;

    uint64_t seq = (uint64_t)GetClipboardSequenceNumber();
    if (*inout_seq == seq) {
        return 0;
    }
    if (!OpenClipboard(NULL)) {
        return 0;
    }
    *inout_seq = seq;

    if (IsClipboardFormatAvailable(CF_UNICODETEXT)) {
        HANDLE h = GetClipboardData(CF_UNICODETEXT);
        if (h != NULL) {
            const wchar_t* wstr = (const wchar_t*)GlobalLock(h);
            if (wstr != NULL) {
                int ulen = WideCharToMultiByte(CP_UTF8, 0, wstr, -1, NULL, 0, NULL, NULL);
                if (ulen > 1 && ulen <= 4 * 1024 * 1024) {
                    uint8_t* ubuf = (uint8_t*)malloc((size_t)(ulen - 1));
                    if (ubuf != NULL) {
                        int written = WideCharToMultiByte(
                            CP_UTF8, 0, wstr, -1, (char*)ubuf, ulen, NULL, NULL);
                        if (written > 1) {
                            *out_utf8 = ubuf;
                            *out_utf8_len = (size_t)(written - 1);
                        } else {
                            free(ubuf);
                        }
                    }
                }
                GlobalUnlock(h);
            }
        }
    }

    UINT png_fmt = RegisterClipboardFormatW(L"PNG");
    if (png_fmt != 0 && IsClipboardFormatAvailable(png_fmt)) {
        HANDLE hp = GetClipboardData(png_fmt);
        if (hp != NULL) {
            SIZE_T sz = GlobalSize(hp);
            void* p = GlobalLock(hp);
            if (p != NULL && sz > 0 && sz <= 16u * 1024u * 1024u) {
                uint8_t* pbuf = (uint8_t*)malloc(sz);
                if (pbuf != NULL) {
                    memcpy(pbuf, p, sz);
                    *out_png = pbuf;
                    *out_png_len = (size_t)sz;
                }
            }
            if (p != NULL) GlobalUnlock(hp);
        }
    } else if (IsClipboardFormatAvailable(CF_DIB)) {
        HANDLE hd = GetClipboardData(CF_DIB);
        if (hd != NULL) {
            SIZE_T sz = GlobalSize(hd);
            const BITMAPINFOHEADER* bih = (const BITMAPINFOHEADER*)GlobalLock(hd);
            if (bih != NULL) {
                sillicon_win_wic_dib_to_png(bih, (size_t)sz, out_png, out_png_len);
                GlobalUnlock(hd);
            }
        }
    }

    CloseClipboard();
    return 1;
}

void sillicon_clipboard_free(void* ptr) {
    free(ptr);
}

int32_t sillicon_clipboard_set_text(const char* utf8_text) {
    if (utf8_text == NULL) {
        return -1;
    }
    int wlen = MultiByteToWideChar(CP_UTF8, 0, utf8_text, -1, NULL, 0);
    if (wlen <= 0) {
        return -2;
    }
    HGLOBAL hg = GlobalAlloc(GMEM_MOVEABLE, (size_t)wlen * sizeof(wchar_t));
    if (hg == NULL) {
        return -3;
    }
    wchar_t* dst = (wchar_t*)GlobalLock(hg);
    if (dst == NULL) {
        GlobalFree(hg);
        return -3;
    }
    MultiByteToWideChar(CP_UTF8, 0, utf8_text, -1, dst, wlen);
    GlobalUnlock(hg);

    if (!OpenClipboard(NULL)) {
        GlobalFree(hg);
        return -4;
    }
    EmptyClipboard();
    if (SetClipboardData(CF_UNICODETEXT, hg) == NULL) {
        GlobalFree(hg);
    }
    CloseClipboard();
    return 0;
}

int32_t sillicon_clipboard_set_png(const uint8_t* png_bytes, size_t png_len) {
    if (png_bytes == NULL || png_len == 0) {
        return -1;
    }
    UINT png_fmt = RegisterClipboardFormatW(L"PNG");
    HGLOBAL png_hg = GlobalAlloc(GMEM_MOVEABLE, png_len);
    if (png_hg == NULL) {
        return -2;
    }
    void* dst = GlobalLock(png_hg);
    if (dst == NULL) {
        GlobalFree(png_hg);
        return -2;
    }
    memcpy(dst, png_bytes, png_len);
    GlobalUnlock(png_hg);

    HGLOBAL dib_hg = sillicon_win_wic_png_to_dib_hglobal(png_bytes, png_len);

    if (!OpenClipboard(NULL)) {
        GlobalFree(png_hg);
        if (dib_hg) GlobalFree(dib_hg);
        return -3;
    }
    EmptyClipboard();
    if (png_fmt != 0) {
        if (SetClipboardData(png_fmt, png_hg) == NULL) {
            GlobalFree(png_hg);
        }
    } else {
        GlobalFree(png_hg);
    }
    if (dib_hg != NULL) {
        if (SetClipboardData(CF_DIB, dib_hg) == NULL) {
            GlobalFree(dib_hg);
        }
    }
    CloseClipboard();
    return 0;
}

bool sillicon_shell_pump_events(sillicon_shell_ctx_t* ctx) {
    if (ctx == NULL || ctx->quit_requested) {
        return false;
    }
    MSG msg;
    while (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) {
        if (msg.message == WM_QUIT) {
            ctx->quit_requested = true;
            return false;
        }
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    return true;
}
#endif /* _WIN32 */
