/*
 * sillicon_codec.h — Cross-Platform Zero-Copy Hardware Media Codec C11 ABI
 *
 * Project: makedieorz/sillicon
 * License: Apache-2.0 OR LicenseRef-Sillicon-Commercial
 *
 * REDLINE COMPLIANCE:
 * 1. Zero-Copy VRAM Only: Decoded video frames MUST remain in GPU memory
 *    (DXGI Shared HANDLE / Apple IOSurface / Android AHardwareBuffer).
 *    CPU pixel readback (RGBA/NV12 memcpy) is strictly prohibited.
 * 2. Patent-Clean Audio (PT=101 AAC-ELD-SBR): macOS/iOS bridges directly to
 *    system AudioToolbox; Windows/Android dynamically loads compliant OS or
 *    licensed decoders via `sillicon_audio_decoder_vtable_t`.
 */

#ifndef SILLICON_CODEC_H
#define SILLICON_CODEC_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define SILLICON_CODEC_ABI_VERSION 0x00010000u

typedef enum sillicon_status {
    SILLICON_OK                        = 0,
    SILLICON_ERR_INVALID_ARG           = -1,
    SILLICON_ERR_UNSUPPORTED_CODEC     = -2,
    SILLICON_ERR_HW_DEVICE_LOST        = -3,
    SILLICON_ERR_NEED_KEYFRAME         = -4,
    SILLICON_ERR_OUT_OF_VRAM           = -5,
    SILLICON_ERR_AUDIO_PLUGIN_MISSING  = -6,
    SILLICON_ERR_INTERNAL              = -99
} sillicon_status_t;

typedef enum sillicon_gpu_vendor {
    SILLICON_GPU_VENDOR_UNKNOWN  = 0,
    SILLICON_GPU_VENDOR_APPLE    = 1,
    SILLICON_GPU_VENDOR_NVIDIA   = 2,
    SILLICON_GPU_VENDOR_INTEL    = 3,
    SILLICON_GPU_VENDOR_AMD      = 4,
    SILLICON_GPU_VENDOR_QUALCOMM = 5,
    SILLICON_GPU_VENDOR_MEDIATEK = 6
} sillicon_gpu_vendor_t;

typedef enum sillicon_video_codec {
    SILLICON_VIDEO_CODEC_AVC_420          = 1,
    SILLICON_VIDEO_CODEC_HEVC_420         = 2,
    SILLICON_VIDEO_CODEC_HEVC_REXT_444_8  = 3,
    SILLICON_VIDEO_CODEC_HEVC_REXT_444_10 = 4
} sillicon_video_codec_t;

typedef enum sillicon_surface_backend {
    SILLICON_SURFACE_BACKEND_NONE                    = 0,
    SILLICON_SURFACE_BACKEND_WIN_DXGI_SHARED_HANDLE  = 1,
    SILLICON_SURFACE_BACKEND_APPLE_IOSURFACE         = 2,
    SILLICON_SURFACE_BACKEND_ANDROID_AHARDWAREBUFFER = 3
} sillicon_surface_backend_t;

typedef enum sillicon_chroma_format {
    SILLICON_CHROMA_420_NV12 = 1,
    SILLICON_CHROMA_420_P010 = 2,
    SILLICON_CHROMA_444_AYUV = 3,
    SILLICON_CHROMA_444_BGRA = 4
} sillicon_chroma_format_t;

typedef struct sillicon_hw_caps {
    uint32_t              abi_version;
    sillicon_gpu_vendor_t vendor;
    uint32_t              pci_vendor_id;
    uint32_t              pci_device_id;
    bool                  supports_avc_420_hw;
    bool                  supports_hevc_420_hw;
    bool                  supports_hevc_444_8bit_hw;
    bool                  supports_hevc_444_10bit_hw;
    uint32_t              max_width_px;
    uint32_t              max_height_px;
} sillicon_hw_caps_t;

typedef void (*sillicon_surface_release_fn)(void* release_ctx, void* native_token);

typedef struct sillicon_gpu_surface_desc {
    sillicon_surface_backend_t backend;
    sillicon_chroma_format_t   chroma;
    uint32_t                   width_px;
    uint32_t                   height_px;
    uint32_t                   virtual_display_id;
    uint64_t                   pts_us;
    uint64_t                   frame_seq;
    bool                       full_range_color;

    union {
        void* win_dxgi_shared_handle;
        struct {
            uint32_t iosurface_id;
            void*    cv_pixel_buffer_ref;
        } apple_iosurface;
        void* android_ahardware_buffer;
    } handle;

    sillicon_surface_release_fn release_fn;
    void*                       release_ctx;
    void*                       native_token;
} sillicon_gpu_surface_desc_t;

typedef void (*sillicon_on_gpu_frame_cb)(
    void*                              user_ctx,
    const sillicon_gpu_surface_desc_t* surface
);

typedef struct sillicon_video_decoder sillicon_video_decoder_t;

typedef struct sillicon_video_decoder_config {
    uint32_t               abi_version;
    sillicon_video_codec_t codec;
    uint32_t               coded_width_px;
    uint32_t               coded_height_px;
    uint32_t               virtual_display_id;
    void*                  shared_gpu_device;
    bool                   low_latency_realtime;
} sillicon_video_decoder_config_t;

sillicon_status_t sillicon_codec_probe_hw_caps(sillicon_hw_caps_t* out_caps);

sillicon_status_t sillicon_video_decoder_create(
    const sillicon_video_decoder_config_t* cfg,
    sillicon_on_gpu_frame_cb               on_frame,
    void*                                  user_ctx,
    sillicon_video_decoder_t**             out_decoder
);

sillicon_status_t sillicon_video_decoder_submit_au(
    sillicon_video_decoder_t* decoder,
    const uint8_t*            bitstream_data,
    size_t                    bitstream_len,
    uint64_t                  pts_us,
    bool                      is_keyframe
);

sillicon_status_t sillicon_video_decoder_flush(sillicon_video_decoder_t* decoder);

void sillicon_video_decoder_destroy(sillicon_video_decoder_t* decoder);

/**
 * Allocates a zero-copy GPU-backed surface (IOSurface on Apple, DXGI shared Texture2D
 * on Windows) for automated integration testing without any CPU pixel readback.
 */
sillicon_status_t sillicon_codec_create_synthetic_gpu_surface(
    uint32_t                     width_px,
    uint32_t                     height_px,
    uint32_t                     virtual_display_id,
    uint64_t                     frame_seq,
    void*                        shared_gpu_device,
    sillicon_gpu_surface_desc_t* out_desc
);

/* ========================================================================== *
 * Pluggable Patent-Clean Audio Decoder ABI (PT=101 AAC-ELD-SBR)              *
 * ========================================================================== */

typedef void (*sillicon_on_audio_pcm_cb)(
    void*        user_ctx,
    const float* interleaved_f32,
    uint32_t     frame_count,
    uint32_t     channels,
    uint32_t     sample_rate_hz,
    uint64_t     pts_us
);

typedef struct sillicon_audio_decoder sillicon_audio_decoder_t;

typedef struct sillicon_audio_decoder_vtable {
    uint32_t abi_version;
    sillicon_status_t (*create)(
        const uint8_t*             asc_bytes,
        size_t                     asc_len,
        uint32_t                   sample_rate_hz,
        uint32_t                   channels,
        sillicon_on_audio_pcm_cb   on_pcm,
        void*                      user_ctx,
        sillicon_audio_decoder_t** out_decoder
    );
    sillicon_status_t (*decode_au)(
        sillicon_audio_decoder_t* decoder,
        const uint8_t*            au_bytes,
        size_t                    au_len,
        uint64_t                  pts_us
    );
    void (*destroy)(sillicon_audio_decoder_t* decoder);
} sillicon_audio_decoder_vtable_t;

const sillicon_audio_decoder_vtable_t* sillicon_audio_system_vtable(void);

typedef struct sillicon_audio_player sillicon_audio_player_t;

sillicon_status_t sillicon_audio_player_create(
    uint32_t                 sample_rate_hz,
    uint32_t                 channels,
    sillicon_audio_player_t** out_player
);

sillicon_status_t sillicon_audio_player_push_f32(
    sillicon_audio_player_t* player,
    const float*             interleaved_f32,
    uint32_t                 frame_count
);

void sillicon_audio_player_destroy(sillicon_audio_player_t* player);

#ifdef __cplusplus
}
#endif

#endif /* SILLICON_CODEC_H */
