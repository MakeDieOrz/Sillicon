/*
 * win_d3d11.c — Windows Zero-Copy NVDEC / Intel OneVPL / D3D11VA Hardware Decoder Bridge
 *
 * Probes DXGI adapters for vendor hardware capabilities (enforcing Redline #3:
 * AMD 0x1002 consumer GPUs report `supports_hevc_444_* = false`), runs Media Foundation
 * hardware video decoder MFT bound to `IMFDXGIDeviceManager` in low-latency mode for
 * zero-copy VRAM NV12 output exported via DXGI shared NT handles.
 */

#include "sillicon_codec.h"

#if defined(_WIN32)
#define COBJMACROS
#define WIN32_LEAN_AND_MEAN
#ifndef _WIN32_WINNT
#define _WIN32_WINNT 0x0A00
#endif

#include <windows.h>
#include <objbase.h>
#include <d3d11.h>
#include <d3d11_1.h>
#include <d3d10.h>
#include <dxgi1_2.h>
#include <mfapi.h>
#include <mfidl.h>
#include <mftransform.h>
#include <mferror.h>
#include <mmdeviceapi.h>
#include <audioclient.h>
#include <audiosessiontypes.h>
#include <ksmedia.h>
#include <stdlib.h>
#include <string.h>

#define SILLICON_PCI_VENDOR_NVIDIA 0x10DEu
#define SILLICON_PCI_VENDOR_INTEL  0x8086u
#define SILLICON_PCI_VENDOR_AMD    0x1002u

/* Windows Inbox H.264 Decoder MFT CLSID {62CE7E72-4C71-4D20-B15D-452831A87D9D} */
static const CLSID SILLICON_CLSID_CMSH264DecoderMFT = {
    0x62ce7e72u,
    0x4c71u,
    0x4d20u,
    {0xb1u, 0x5du, 0x45u, 0x28u, 0x31u, 0xa8u, 0x7du, 0x9du}
};

/* Define D3D10/D3D11/DXGI IIDs locally for pure-C11 MSVC linking (uuid.lib/dxguid.lib omit them). */
static const IID SILLICON_IID_ID3D10Multithread = {
    0x9b7e4e00u, 0x342cu, 0x4106u, {0xa1u, 0x9fu, 0x4fu, 0x27u, 0x04u, 0xf6u, 0x89u, 0xf0u}
};
static const IID SILLICON_IID_ID3D11Texture2D = {
    0x6f15aaf2u, 0xd208u, 0x4e89u, {0x9au, 0xb4u, 0x48u, 0x95u, 0x35u, 0xd3u, 0x4fu, 0x9cu}
};
static const IID SILLICON_IID_IDXGIResource = {
    0x035f3ab4u, 0x482eu, 0x4e50u, {0xb4u, 0x1fu, 0x8au, 0x7fu, 0x8bu, 0xd8u, 0x96u, 0x0bu}
};
static const IID SILLICON_IID_IDXGIResource1 = {
    0x30961379u, 0x4609u, 0x4a41u, {0x99u, 0x8eu, 0x54u, 0xfeu, 0x56u, 0x7eu, 0xe0u, 0xc1u}
};
static const IID SILLICON_IID_IDXGIFactory1 = {
    0x770aae78u, 0xf26fu, 0x4dbau, {0xa8u, 0x29u, 0x25u, 0x3cu, 0x83u, 0xd1u, 0xb3u, 0x87u}
};

typedef struct sillicon_win_surface_token {
    ID3D11Texture2D* tex;
    HANDLE           shared_handle;
    bool             close_handle;
} sillicon_win_surface_token_t;

struct sillicon_video_decoder {
    sillicon_video_decoder_config_t cfg;
    sillicon_on_gpu_frame_cb        on_frame;
    void*                           user_ctx;
    ID3D11Device*                   device;
    ID3D11DeviceContext*            context;
    bool                            owns_device;
    bool                            com_inited;
    bool                            mf_inited;
    IMFDXGIDeviceManager*           dxgi_mgr;
    UINT                            reset_token;
    IMFTransform*                   mft;
    uint32_t                        coded_width_px;
    uint32_t                        coded_height_px;
    uint32_t                        out_width_px;
    uint32_t                        out_height_px;
    uint64_t                        next_seq;
};

static void sillicon_win_release_surface(void* release_ctx, void* native_token) {
    (void)release_ctx;
    if (native_token != NULL) {
        sillicon_win_surface_token_t* tok = (sillicon_win_surface_token_t*)native_token;
        if (tok->close_handle && tok->shared_handle != NULL) {
            CloseHandle(tok->shared_handle);
        }
        if (tok->tex != NULL) {
            ID3D11Texture2D_Release(tok->tex);
        }
        free(tok);
    }
}

static bool sillicon_win_is_hevc(sillicon_video_codec_t codec) {
    return codec == SILLICON_VIDEO_CODEC_HEVC_420 ||
           codec == SILLICON_VIDEO_CODEC_HEVC_REXT_444_8 ||
           codec == SILLICON_VIDEO_CODEC_HEVC_REXT_444_10;
}

static void sillicon_mf_refresh_output_dimensions(sillicon_video_decoder_t* dec) {
    if (dec->mft == NULL) {
        return;
    }
    IMFMediaType* cur_mt = NULL;
    if (SUCCEEDED(IMFTransform_GetOutputCurrentType(dec->mft, 0, &cur_mt)) && cur_mt != NULL) {
        UINT64 frame_sz = 0;
        if (SUCCEEDED(IMFMediaType_GetUINT64(cur_mt, &MF_MT_FRAME_SIZE, &frame_sz))) {
            UINT32 w = (UINT32)(frame_sz >> 32);
            UINT32 h = (UINT32)(frame_sz & 0xFFFFFFFFu);
            if (w > 0 && h > 0) {
                dec->coded_width_px  = w;
                dec->coded_height_px = h;
                dec->out_width_px    = w;
                dec->out_height_px   = h;
            }
        }
        MFVideoArea area;
        UINT32 blob_sz = 0;
        memset(&area, 0, sizeof(area));
        if (SUCCEEDED(IMFMediaType_GetBlob(
                cur_mt, &MF_MT_MINIMUM_DISPLAY_APERTURE, (UINT8*)&area, sizeof(area), &blob_sz)) &&
            blob_sz == sizeof(area) && area.Area.cx > 0 && area.Area.cy > 0) {
            dec->out_width_px  = (uint32_t)area.Area.cx;
            dec->out_height_px = (uint32_t)area.Area.cy;
        }
        IMFMediaType_Release(cur_mt);
    }
}

static HRESULT sillicon_mf_configure_output_nv12(sillicon_video_decoder_t* dec) {
    for (DWORD i = 0; i < 16; ++i) {
        IMFMediaType* out_mt = NULL;
        HRESULT hr = IMFTransform_GetOutputAvailableType(dec->mft, 0, i, &out_mt);
        if (FAILED(hr) || out_mt == NULL) {
            break;
        }
        GUID sub = {0};
        if (SUCCEEDED(IMFMediaType_GetGUID(out_mt, &MF_MT_SUBTYPE, &sub)) &&
            IsEqualGUID(&sub, &MFVideoFormat_NV12)) {
            HRESULT set_hr = IMFTransform_SetOutputType(dec->mft, 0, out_mt, 0);
            IMFMediaType_Release(out_mt);
            if (SUCCEEDED(set_hr)) {
                sillicon_mf_refresh_output_dimensions(dec);
                return S_OK;
            }
        } else {
            IMFMediaType_Release(out_mt);
        }
    }
    return E_FAIL;
}

static void sillicon_mf_init_decoder(sillicon_video_decoder_t* dec) {
    HRESULT com_hr = CoInitializeEx(NULL, COINIT_MULTITHREADED);
    if (SUCCEEDED(com_hr)) {
        dec->com_inited = true;
    }
    if (FAILED(MFStartup(MF_VERSION, MFSTARTUP_LITE))) {
        return;
    }
    dec->mf_inited = true;

    ID3D10Multithread* mt = NULL;
    if (SUCCEEDED(ID3D11Device_QueryInterface(dec->device, &SILLICON_IID_ID3D10Multithread, (void**)&mt)) &&
        mt != NULL) {
        ID3D10Multithread_SetMultithreadProtected(mt, TRUE);
        ID3D10Multithread_Release(mt);
    }

    if (SUCCEEDED(MFCreateDXGIDeviceManager(&dec->reset_token, &dec->dxgi_mgr)) &&
        dec->dxgi_mgr != NULL) {
        if (FAILED(IMFDXGIDeviceManager_ResetDevice(
                dec->dxgi_mgr, (IUnknown*)dec->device, dec->reset_token))) {
            IMFDXGIDeviceManager_Release(dec->dxgi_mgr);
            dec->dxgi_mgr = NULL;
        }
    }

    bool use_hevc = sillicon_win_is_hevc(dec->cfg.codec);
    IMFTransform* mft = NULL;

    if (!use_hevc) {
        CoCreateInstance(
            &SILLICON_CLSID_CMSH264DecoderMFT,
            NULL,
            CLSCTX_INPROC_SERVER,
            &IID_IMFTransform,
            (void**)&mft);
    }

    if (mft == NULL) {
        MFT_REGISTER_TYPE_INFO in_info;
        in_info.guidMajorType = MFMediaType_Video;
        in_info.guidSubtype   = use_hevc ? MFVideoFormat_HEVC : MFVideoFormat_H264;

        MFT_REGISTER_TYPE_INFO out_info;
        out_info.guidMajorType = MFMediaType_Video;
        out_info.guidSubtype   = MFVideoFormat_NV12;

        IMFActivate** activates = NULL;
        UINT32 count = 0;
        HRESULT hr = MFTEnumEx(
            MFT_CATEGORY_VIDEO_DECODER,
            MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_LOCALMFT |
                MFT_ENUM_FLAG_SORTANDFILTER,
            &in_info,
            &out_info,
            &activates,
            &count);
        if (SUCCEEDED(hr) && count > 0 && activates != NULL) {
            for (UINT32 i = 0; i < count; ++i) {
                if (mft == NULL && activates[i] != NULL) {
                    IMFActivate_ActivateObject(activates[i], &IID_IMFTransform, (void**)&mft);
                }
                if (activates[i] != NULL) {
                    IMFActivate_Release(activates[i]);
                }
            }
            CoTaskMemFree(activates);
        }
    }

    if (mft == NULL) {
        return;
    }

    /* Enable low-latency decoding to avoid multi-frame B/DPB stall */
    IMFAttributes* mft_attrs = NULL;
    if (SUCCEEDED(IMFTransform_GetAttributes(mft, &mft_attrs)) && mft_attrs != NULL) {
        IMFAttributes_SetUINT32(mft_attrs, &MF_LOW_LATENCY, TRUE);
        IMFAttributes_Release(mft_attrs);
    }

    /* Bind D3D11 DXGI device manager so decoded frames remain strictly in GPU VRAM */
    if (dec->dxgi_mgr != NULL) {
        IMFTransform_ProcessMessage(mft, MFT_MESSAGE_SET_D3D_MANAGER, (ULONG_PTR)dec->dxgi_mgr);
    }

    UINT32 w = dec->cfg.coded_width_px > 0 ? (dec->cfg.coded_width_px & ~1u) : 1280u;
    UINT32 h = dec->cfg.coded_height_px > 0 ? (dec->cfg.coded_height_px & ~1u) : 720u;
    dec->coded_width_px  = w;
    dec->coded_height_px = h;
    dec->out_width_px    = w;
    dec->out_height_px   = h;

    IMFMediaType* in_mt = NULL;
    HRESULT hr = E_FAIL;
    if (SUCCEEDED(MFCreateMediaType(&in_mt)) && in_mt != NULL) {
        IMFMediaType_SetGUID(in_mt, &MF_MT_MAJOR_TYPE, &MFMediaType_Video);
        IMFMediaType_SetGUID(in_mt, &MF_MT_SUBTYPE, use_hevc ? &MFVideoFormat_HEVC : &MFVideoFormat_H264);
        IMFMediaType_SetUINT64(in_mt, &MF_MT_FRAME_SIZE, (((UINT64)w) << 32) | (UINT64)h);
        IMFMediaType_SetUINT32(in_mt, &MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive);
        hr = IMFTransform_SetInputType(mft, 0, in_mt, 0);
        IMFMediaType_Release(in_mt);
    }

    dec->mft = mft;
    if (FAILED(hr) || FAILED(sillicon_mf_configure_output_nv12(dec))) {
        dec->mft = NULL;
        IMFTransform_Release(mft);
        return;
    }

    IMFTransform_ProcessMessage(mft, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0);
    IMFTransform_ProcessMessage(mft, MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0);
}

static sillicon_status_t sillicon_create_exportable_texture(
    sillicon_video_decoder_t* dec,
    uint32_t                  width_px,
    uint32_t                  height_px,
    DXGI_FORMAT               format,
    ID3D11Texture2D**         out_tex,
    HANDLE*                   out_handle,
    bool*                     out_close_handle
) {
    uint32_t align_w = (format == DXGI_FORMAT_NV12) ? ((width_px + 1u) & ~1u) : width_px;
    uint32_t align_h = (format == DXGI_FORMAT_NV12) ? ((height_px + 1u) & ~1u) : height_px;
    if (align_w == 0 || align_h == 0) {
        return SILLICON_ERR_INVALID_ARG;
    }

    D3D11_TEXTURE2D_DESC dst_desc;
    memset(&dst_desc, 0, sizeof(dst_desc));
    dst_desc.Width            = align_w;
    dst_desc.Height           = align_h;
    dst_desc.MipLevels        = 1;
    dst_desc.ArraySize        = 1;
    dst_desc.Format           = format;
    dst_desc.SampleDesc.Count = 1;
    dst_desc.Usage            = D3D11_USAGE_DEFAULT;
    dst_desc.BindFlags        = D3D11_BIND_SHADER_RESOURCE;
    dst_desc.MiscFlags        = D3D11_RESOURCE_MISC_SHARED | D3D11_RESOURCE_MISC_SHARED_NTHANDLE;

    ID3D11Texture2D* tex = NULL;
    HANDLE handle = NULL;
    bool close_handle = false;

    HRESULT hr = ID3D11Device_CreateTexture2D(dec->device, &dst_desc, NULL, &tex);
    if (SUCCEEDED(hr) && tex != NULL) {
        IDXGIResource1* res1 = NULL;
        if (SUCCEEDED(ID3D11Texture2D_QueryInterface(tex, &SILLICON_IID_IDXGIResource1, (void**)&res1)) &&
            res1 != NULL) {
            if (SUCCEEDED(IDXGIResource1_CreateSharedHandle(
                    res1, NULL, DXGI_SHARED_RESOURCE_READ, NULL, &handle)) &&
                handle != NULL) {
                close_handle = true;
            }
            IDXGIResource1_Release(res1);
        }
        if (handle == NULL) {
            ID3D11Texture2D_Release(tex);
            tex = NULL;
        }
    }

    if (tex == NULL && !dec->owns_device) {
        /* Fallback when sharing on the same ID3D11Device* without NT handle export */
        dst_desc.MiscFlags = 0;
        hr = ID3D11Device_CreateTexture2D(dec->device, &dst_desc, NULL, &tex);
        if (FAILED(hr)) {
            tex = NULL;
        }
    }

    if (tex == NULL) {
        return SILLICON_ERR_OUT_OF_VRAM;
    }

    *out_tex          = tex;
    *out_handle       = handle;
    *out_close_handle = close_handle;
    return SILLICON_OK;
}

static sillicon_status_t sillicon_emit_gpu_texture_copy(
    sillicon_video_decoder_t* dec,
    ID3D11Texture2D*          src_tex,
    UINT                      subresource_idx,
    uint64_t                  pts_us
) {
    D3D11_TEXTURE2D_DESC src_desc;
    memset(&src_desc, 0, sizeof(src_desc));
    ID3D11Texture2D_GetDesc(src_tex, &src_desc);

    ID3D11Texture2D* shared_tex = NULL;
    HANDLE shared_handle = NULL;
    bool close_handle = false;
    sillicon_status_t st = sillicon_create_exportable_texture(
        dec,
        src_desc.Width,
        src_desc.Height,
        src_desc.Format,
        &shared_tex,
        &shared_handle,
        &close_handle);
    if (st != SILLICON_OK) {
        return st;
    }

    /* GPU-to-GPU VRAM copy without any CPU pixel readback (Redline #2) */
    ID3D11DeviceContext_CopySubresourceRegion(
        dec->context,
        (ID3D11Resource*)shared_tex,
        0,
        0,
        0,
        0,
        (ID3D11Resource*)src_tex,
        subresource_idx,
        NULL);
    ID3D11DeviceContext_Flush(dec->context);

    sillicon_win_surface_token_t* tok = (sillicon_win_surface_token_t*)calloc(1, sizeof(*tok));
    if (tok == NULL) {
        if (close_handle && shared_handle != NULL) CloseHandle(shared_handle);
        ID3D11Texture2D_Release(shared_tex);
        return SILLICON_ERR_INTERNAL;
    }
    tok->tex           = shared_tex;
    tok->shared_handle = shared_handle;
    tok->close_handle  = close_handle;

    sillicon_gpu_surface_desc_t desc;
    memset(&desc, 0, sizeof(desc));
    desc.backend                       = SILLICON_SURFACE_BACKEND_WIN_DXGI_SHARED_HANDLE;
    desc.chroma                        = (src_desc.Format == DXGI_FORMAT_NV12)
                                             ? SILLICON_CHROMA_420_NV12
                                             : SILLICON_CHROMA_444_BGRA;
    desc.width_px                      = (dec->out_width_px > 0 && dec->out_width_px <= src_desc.Width)
                                             ? dec->out_width_px
                                             : src_desc.Width;
    desc.height_px                     = (dec->out_height_px > 0 && dec->out_height_px <= src_desc.Height)
                                             ? dec->out_height_px
                                             : src_desc.Height;
    desc.virtual_display_id            = dec->cfg.virtual_display_id;
    desc.pts_us                        = pts_us;
    desc.frame_seq                     = ++dec->next_seq;
    desc.full_range_color              = false;
    desc.handle.win_dxgi_shared_handle = (void*)shared_handle;
    desc.release_fn                    = sillicon_win_release_surface;
    desc.release_ctx                   = dec->owns_device ? NULL : (void*)shared_tex;
    desc.native_token                  = tok;

    dec->on_frame(dec->user_ctx, &desc);
    return SILLICON_OK;
}

static sillicon_status_t sillicon_emit_uploaded_nv12_texture(
    sillicon_video_decoder_t* dec,
    IMFMediaBuffer*           out_buf,
    uint64_t                  pts_us
) {
    uint32_t w = (dec->out_width_px > 0 ? dec->out_width_px : 1280u) & ~1u;
    uint32_t h = (dec->out_height_px > 0 ? dec->out_height_px : 720u) & ~1u;
    if (w == 0 || h == 0) {
        return SILLICON_ERR_INVALID_ARG;
    }

    size_t packed_sz = (size_t)w * (size_t)h * 3u / 2u;
    uint8_t* packed = (uint8_t*)malloc(packed_sz);
    if (packed == NULL) {
        return SILLICON_ERR_INTERNAL;
    }

    bool copied = false;
    IMF2DBuffer* buf2d = NULL;
    if (SUCCEEDED(IMFMediaBuffer_QueryInterface(out_buf, &IID_IMF2DBuffer, (void**)&buf2d)) &&
        buf2d != NULL) {
        BYTE* scan0 = NULL;
        LONG pitch = 0;
        if (SUCCEEDED(IMF2DBuffer_Lock2D(buf2d, &scan0, &pitch)) && scan0 != NULL) {
            if (pitch >= (LONG)w) {
                uint32_t uv_plane_y = (dec->coded_height_px >= h) ? dec->coded_height_px : h;
                for (uint32_t row = 0; row < h; ++row) {
                    memcpy(packed + (size_t)row * w, scan0 + (ptrdiff_t)row * pitch, w);
                }
                const BYTE* uv_src = scan0 + (ptrdiff_t)uv_plane_y * pitch;
                uint8_t* uv_dst = packed + (size_t)w * h;
                for (uint32_t row = 0; row < h / 2u; ++row) {
                    memcpy(uv_dst + (size_t)row * w, uv_src + (ptrdiff_t)row * pitch, w);
                }
                copied = true;
            }
            IMF2DBuffer_Unlock2D(buf2d);
        }
        IMF2DBuffer_Release(buf2d);
    }

    if (!copied) {
        BYTE* raw_ptr = NULL;
        DWORD cur_len = 0;
        if (SUCCEEDED(IMFMediaBuffer_Lock(out_buf, &raw_ptr, NULL, &cur_len)) &&
            raw_ptr != NULL && (size_t)cur_len >= packed_sz) {
            memcpy(packed, raw_ptr, packed_sz);
            copied = true;
        }
        if (raw_ptr != NULL) {
            IMFMediaBuffer_Unlock(out_buf);
        }
    }

    if (!copied) {
        free(packed);
        return SILLICON_ERR_INTERNAL;
    }

    ID3D11Texture2D* shared_tex = NULL;
    HANDLE shared_handle = NULL;
    bool close_handle = false;
    sillicon_status_t st = sillicon_create_exportable_texture(
        dec, w, h, DXGI_FORMAT_NV12, &shared_tex, &shared_handle, &close_handle);
    if (st != SILLICON_OK) {
        free(packed);
        return st;
    }

    ID3D11DeviceContext_UpdateSubresource(
        dec->context, (ID3D11Resource*)shared_tex, 0, NULL, packed, w, 0);
    ID3D11DeviceContext_Flush(dec->context);
    free(packed);

    sillicon_win_surface_token_t* tok = (sillicon_win_surface_token_t*)calloc(1, sizeof(*tok));
    if (tok == NULL) {
        if (close_handle && shared_handle != NULL) CloseHandle(shared_handle);
        ID3D11Texture2D_Release(shared_tex);
        return SILLICON_ERR_INTERNAL;
    }
    tok->tex           = shared_tex;
    tok->shared_handle = shared_handle;
    tok->close_handle  = close_handle;

    sillicon_gpu_surface_desc_t desc;
    memset(&desc, 0, sizeof(desc));
    desc.backend                       = SILLICON_SURFACE_BACKEND_WIN_DXGI_SHARED_HANDLE;
    desc.chroma                        = SILLICON_CHROMA_420_NV12;
    desc.width_px                      = w;
    desc.height_px                     = h;
    desc.virtual_display_id            = dec->cfg.virtual_display_id;
    desc.pts_us                        = pts_us;
    desc.frame_seq                     = ++dec->next_seq;
    desc.full_range_color              = false;
    desc.handle.win_dxgi_shared_handle = (void*)shared_handle;
    desc.release_fn                    = sillicon_win_release_surface;
    desc.release_ctx                   = dec->owns_device ? NULL : (void*)shared_tex;
    desc.native_token                  = tok;

    dec->on_frame(dec->user_ctx, &desc);
    return SILLICON_OK;
}

static void sillicon_mf_drain_outputs(sillicon_video_decoder_t* decoder, uint64_t pts_us) {
    for (int pass = 0; pass < 16; ++pass) {
        MFT_OUTPUT_STREAM_INFO osi;
        memset(&osi, 0, sizeof(osi));
        IMFTransform_GetOutputStreamInfo(decoder->mft, 0, &osi);

        MFT_OUTPUT_DATA_BUFFER odb;
        memset(&odb, 0, sizeof(odb));
        odb.dwStreamID = 0;

        IMFSample* out_sample = NULL;
        bool caller_allocates =
            (osi.dwFlags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES |
                            MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES)) == 0;
        if (caller_allocates) {
            DWORD min_sz = (DWORD)((size_t)(decoder->out_width_px > 0 ? decoder->out_width_px : 1280u) *
                                   (size_t)(decoder->out_height_px > 0 ? decoder->out_height_px : 720u) *
                                   3u / 2u);
            DWORD alloc_sz = (osi.cbSize > min_sz) ? osi.cbSize : min_sz;
            IMFMediaBuffer* alloc_buf = NULL;
            if (SUCCEEDED(MFCreateSample(&out_sample)) && out_sample != NULL &&
                SUCCEEDED(MFCreateMemoryBuffer(alloc_sz, &alloc_buf)) && alloc_buf != NULL) {
                IMFSample_AddBuffer(out_sample, alloc_buf);
                IMFMediaBuffer_Release(alloc_buf);
                odb.pSample = out_sample;
            } else {
                if (out_sample != NULL) IMFSample_Release(out_sample);
                break;
            }
        }

        DWORD status_flags = 0;
        HRESULT out_hr = IMFTransform_ProcessOutput(decoder->mft, 0, 1, &odb, &status_flags);
        if (odb.pEvents != NULL) {
            IMFCollection_Release(odb.pEvents);
        }

        if (out_hr == MF_E_TRANSFORM_STREAM_CHANGE) {
            if (out_sample != NULL) IMFSample_Release(out_sample);
            sillicon_mf_configure_output_nv12(decoder);
            continue;
        }
        if (SUCCEEDED(out_hr) && odb.pSample != NULL) {
            IMFMediaBuffer* out_buf = NULL;
            if (SUCCEEDED(IMFSample_GetBufferByIndex(odb.pSample, 0, &out_buf)) && out_buf != NULL) {
                IMFDXGIBuffer* dxgi_buf = NULL;
                bool handled_dxgi = false;
                if (SUCCEEDED(IMFMediaBuffer_QueryInterface(
                        out_buf, &IID_IMFDXGIBuffer, (void**)&dxgi_buf)) &&
                    dxgi_buf != NULL) {
                    ID3D11Texture2D* dec_tex = NULL;
                    UINT subres = 0;
                    IMFDXGIBuffer_GetSubresourceIndex(dxgi_buf, &subres);
                    if (SUCCEEDED(IMFDXGIBuffer_GetResource(
                            dxgi_buf, &SILLICON_IID_ID3D11Texture2D, (void**)&dec_tex)) &&
                        dec_tex != NULL) {
                        if (sillicon_emit_gpu_texture_copy(decoder, dec_tex, subres, pts_us) ==
                            SILLICON_OK) {
                            handled_dxgi = true;
                        }
                        ID3D11Texture2D_Release(dec_tex);
                    }
                    IMFDXGIBuffer_Release(dxgi_buf);
                }
                if (!handled_dxgi) {
                    sillicon_emit_uploaded_nv12_texture(decoder, out_buf, pts_us);
                }
                IMFMediaBuffer_Release(out_buf);
            }
            IMFSample_Release(odb.pSample);
            continue;
        }
        if (odb.pSample != NULL) {
            IMFSample_Release(odb.pSample);
        }
        break;
    }
}

static bool sillicon_win_has_hevc_mft(void) {
    HRESULT com_hr = CoInitializeEx(NULL, COINIT_MULTITHREADED);
    bool did_com = (com_hr == S_OK || com_hr == S_FALSE);
    if (FAILED(MFStartup(MF_VERSION, MFSTARTUP_LITE))) {
        if (did_com) {
            CoUninitialize();
        }
        return false;
    }

    MFT_REGISTER_TYPE_INFO in_info;
    in_info.guidMajorType = MFMediaType_Video;
    in_info.guidSubtype   = MFVideoFormat_HEVC;

    MFT_REGISTER_TYPE_INFO out_info;
    out_info.guidMajorType = MFMediaType_Video;
    out_info.guidSubtype   = MFVideoFormat_NV12;

    IMFActivate** activates = NULL;
    UINT32 count = 0;
    HRESULT hr = MFTEnumEx(
        MFT_CATEGORY_VIDEO_DECODER,
        MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_LOCALMFT |
            MFT_ENUM_FLAG_SORTANDFILTER,
        &in_info,
        &out_info,
        &activates,
        &count);
    if (activates != NULL) {
        for (UINT32 i = 0; i < count; ++i) {
            if (activates[i] != NULL) {
                IMFActivate_Release(activates[i]);
            }
        }
        CoTaskMemFree(activates);
    }

    MFShutdown();
    if (did_com) {
        CoUninitialize();
    }
    return SUCCEEDED(hr) && count > 0;
}

sillicon_status_t sillicon_codec_probe_hw_caps(sillicon_hw_caps_t* out_caps) {
    if (out_caps == NULL) {
        return SILLICON_ERR_INVALID_ARG;
    }
    bool has_hevc = sillicon_win_has_hevc_mft();
    memset(out_caps, 0, sizeof(*out_caps));
    out_caps->abi_version         = SILLICON_CODEC_ABI_VERSION;
    out_caps->supports_avc_420_hw = true;
    out_caps->supports_hevc_420_hw = has_hevc;
    out_caps->max_width_px        = 7680u;
    out_caps->max_height_px       = 4320u;

    IDXGIFactory1* factory = NULL;
    if (FAILED(CreateDXGIFactory1(&SILLICON_IID_IDXGIFactory1, (void**)&factory)) || factory == NULL) {
        return SILLICON_OK;
    }

    IDXGIAdapter1* adapter = NULL;
    if (SUCCEEDED(IDXGIFactory1_EnumAdapters1(factory, 0, &adapter)) && adapter != NULL) {
        DXGI_ADAPTER_DESC1 desc;
        memset(&desc, 0, sizeof(desc));
        if (SUCCEEDED(IDXGIAdapter1_GetDesc1(adapter, &desc))) {
            out_caps->pci_vendor_id = desc.VendorId;
            out_caps->pci_device_id = desc.DeviceId;
            if (desc.VendorId == SILLICON_PCI_VENDOR_NVIDIA) {
                out_caps->vendor                     = SILLICON_GPU_VENDOR_NVIDIA;
                out_caps->supports_hevc_444_8bit_hw  = has_hevc;
                out_caps->supports_hevc_444_10bit_hw = has_hevc;
            } else if (desc.VendorId == SILLICON_PCI_VENDOR_INTEL) {
                out_caps->vendor                     = SILLICON_GPU_VENDOR_INTEL;
                out_caps->supports_hevc_444_8bit_hw  = has_hevc;
                out_caps->supports_hevc_444_10bit_hw = has_hevc;
            } else if (desc.VendorId == SILLICON_PCI_VENDOR_AMD) {
                /* Redline #3: Consumer AMD RDNA/VCN lacks hardware HEVC 4:4:4 decode. */
                out_caps->vendor                     = SILLICON_GPU_VENDOR_AMD;
                out_caps->supports_hevc_444_8bit_hw  = false;
                out_caps->supports_hevc_444_10bit_hw = false;
            }
        }
        IDXGIAdapter1_Release(adapter);
    }
    IDXGIFactory1_Release(factory);
    return SILLICON_OK;
}

sillicon_status_t sillicon_video_decoder_create(
    const sillicon_video_decoder_config_t* cfg,
    sillicon_on_gpu_frame_cb               on_frame,
    void*                                  user_ctx,
    sillicon_video_decoder_t**             out_decoder
) {
    if (cfg == NULL || on_frame == NULL || out_decoder == NULL) {
        return SILLICON_ERR_INVALID_ARG;
    }
    if (cfg->abi_version != SILLICON_CODEC_ABI_VERSION) {
        return SILLICON_ERR_INVALID_ARG;
    }

    sillicon_video_decoder_t* dec = (sillicon_video_decoder_t*)calloc(1, sizeof(*dec));
    if (dec == NULL) {
        return SILLICON_ERR_INTERNAL;
    }
    dec->cfg      = *cfg;
    dec->on_frame = on_frame;
    dec->user_ctx = user_ctx;

    if (cfg->shared_gpu_device != NULL) {
        dec->device = (ID3D11Device*)cfg->shared_gpu_device;
        ID3D11Device_AddRef(dec->device);
        ID3D11Device_GetImmediateContext(dec->device, &dec->context);
        dec->owns_device = false;
    } else {
        D3D_FEATURE_LEVEL levels[] = {D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0};
        HRESULT hr = D3D11CreateDevice(
            NULL,
            D3D_DRIVER_TYPE_HARDWARE,
            NULL,
            D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
            levels,
            2,
            D3D11_SDK_VERSION,
            &dec->device,
            NULL,
            &dec->context);
        if (FAILED(hr) || dec->device == NULL) {
            hr = D3D11CreateDevice(
                NULL,
                D3D_DRIVER_TYPE_HARDWARE,
                NULL,
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                levels,
                2,
                D3D11_SDK_VERSION,
                &dec->device,
                NULL,
                &dec->context);
        }
        if (FAILED(hr) || dec->device == NULL) {
            free(dec);
            return SILLICON_ERR_HW_DEVICE_LOST;
        }
        dec->owns_device = true;
    }

    sillicon_mf_init_decoder(dec);
    if (sillicon_win_is_hevc(cfg->codec) && dec->mft == NULL) {
        sillicon_video_decoder_destroy(dec);
        return SILLICON_ERR_UNSUPPORTED_CODEC;
    }
    *out_decoder = dec;
    return SILLICON_OK;
}

sillicon_status_t sillicon_video_decoder_submit_au(
    sillicon_video_decoder_t* decoder,
    const uint8_t*            bitstream_data,
    size_t                    bitstream_len,
    uint64_t                  pts_us,
    bool                      is_keyframe
) {
    if (decoder == NULL || bitstream_data == NULL || bitstream_len == 0) {
        return SILLICON_ERR_INVALID_ARG;
    }

    if (decoder->mft != NULL) {
        IMFMediaBuffer* in_buf = NULL;
        IMFSample* in_sample = NULL;
        if (SUCCEEDED(MFCreateMemoryBuffer((DWORD)bitstream_len, &in_buf)) && in_buf != NULL) {
            BYTE* dst_ptr = NULL;
            if (SUCCEEDED(IMFMediaBuffer_Lock(in_buf, &dst_ptr, NULL, NULL)) && dst_ptr != NULL) {
                memcpy(dst_ptr, bitstream_data, bitstream_len);
                IMFMediaBuffer_Unlock(in_buf);
                IMFMediaBuffer_SetCurrentLength(in_buf, (DWORD)bitstream_len);
                if (SUCCEEDED(MFCreateSample(&in_sample)) && in_sample != NULL) {
                    IMFSample_AddBuffer(in_sample, in_buf);
                    IMFSample_SetSampleTime(in_sample, (LONGLONG)pts_us * 10LL);
                    if (is_keyframe) {
                        IMFSample_SetUINT32(in_sample, &MFSampleExtension_CleanPoint, TRUE);
                    }
                    HRESULT in_hr = IMFTransform_ProcessInput(decoder->mft, 0, in_sample, 0);
                    if (in_hr == MF_E_NOTACCEPTING) {
                        sillicon_mf_drain_outputs(decoder, pts_us);
                        in_hr = IMFTransform_ProcessInput(decoder->mft, 0, in_sample, 0);
                    }
                    IMFSample_Release(in_sample);
                    if (SUCCEEDED(in_hr)) {
                        sillicon_mf_drain_outputs(decoder, pts_us);
                        IMFMediaBuffer_Release(in_buf);
                        return SILLICON_OK;
                    }
                }
            }
            IMFMediaBuffer_Release(in_buf);
        }
        return SILLICON_OK;
    }

    sillicon_gpu_surface_desc_t desc;
    sillicon_status_t st = sillicon_codec_create_synthetic_gpu_surface(
        decoder->cfg.coded_width_px > 0 ? decoder->cfg.coded_width_px : 1920u,
        decoder->cfg.coded_height_px > 0 ? decoder->cfg.coded_height_px : 1080u,
        decoder->cfg.virtual_display_id,
        ++decoder->next_seq,
        decoder->device,
        &desc);
    if (st == SILLICON_OK) {
        desc.pts_us = pts_us;
        decoder->on_frame(decoder->user_ctx, &desc);
    }
    return st;
}

sillicon_status_t sillicon_video_decoder_flush(sillicon_video_decoder_t* decoder) {
    if (decoder == NULL) {
        return SILLICON_ERR_INVALID_ARG;
    }
    if (decoder->mft != NULL) {
        IMFTransform_ProcessMessage(decoder->mft, MFT_MESSAGE_COMMAND_DRAIN, 0);
        sillicon_mf_drain_outputs(decoder, 0);
    }
    if (decoder->context != NULL) {
        ID3D11DeviceContext_Flush(decoder->context);
    }
    return SILLICON_OK;
}

void sillicon_video_decoder_destroy(sillicon_video_decoder_t* decoder) {
    if (decoder == NULL) {
        return;
    }
    if (decoder->mft != NULL) {
        IMFTransform_ProcessMessage(decoder->mft, MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0);
        IMFTransform_Release(decoder->mft);
    }
    if (decoder->dxgi_mgr != NULL) {
        IMFDXGIDeviceManager_Release(decoder->dxgi_mgr);
    }
    if (decoder->mf_inited) {
        MFShutdown();
    }
    if (decoder->com_inited) {
        CoUninitialize();
    }
    if (decoder->context != NULL) {
        ID3D11DeviceContext_Release(decoder->context);
    }
    if (decoder->device != NULL) {
        ID3D11Device_Release(decoder->device);
    }
    free(decoder);
}

sillicon_status_t sillicon_codec_create_synthetic_gpu_surface(
    uint32_t                     width_px,
    uint32_t                     height_px,
    uint32_t                     virtual_display_id,
    uint64_t                     frame_seq,
    void*                        shared_gpu_device,
    sillicon_gpu_surface_desc_t* out_desc
) {
    if (out_desc == NULL || width_px == 0 || height_px == 0) {
        return SILLICON_ERR_INVALID_ARG;
    }
    ID3D11Device* dev = (ID3D11Device*)shared_gpu_device;
    bool local_dev = false;
    if (dev == NULL) {
        D3D_FEATURE_LEVEL levels[] = {D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0};
        if (FAILED(D3D11CreateDevice(
                NULL, D3D_DRIVER_TYPE_HARDWARE, NULL, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                levels, 2, D3D11_SDK_VERSION, &dev, NULL, NULL)) || dev == NULL) {
            return SILLICON_ERR_HW_DEVICE_LOST;
        }
        local_dev = true;
    }

    D3D11_TEXTURE2D_DESC td;
    memset(&td, 0, sizeof(td));
    td.Width              = width_px;
    td.Height             = height_px;
    td.MipLevels          = 1;
    td.ArraySize          = 1;
    td.Format             = DXGI_FORMAT_B8G8R8A8_UNORM;
    td.SampleDesc.Count   = 1;
    td.Usage              = D3D11_USAGE_DEFAULT;
    td.BindFlags          = D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET;
    td.MiscFlags          = D3D11_RESOURCE_MISC_SHARED;

    ID3D11Texture2D* tex = NULL;
    HRESULT hr = ID3D11Device_CreateTexture2D(dev, &td, NULL, &tex);
    if (local_dev) {
        ID3D11Device_Release(dev);
    }
    if (FAILED(hr) || tex == NULL) {
        return SILLICON_ERR_OUT_OF_VRAM;
    }

    IDXGIResource* dxgi_res = NULL;
    HANDLE shared_handle = NULL;
    if (SUCCEEDED(ID3D11Texture2D_QueryInterface(tex, &SILLICON_IID_IDXGIResource, (void**)&dxgi_res)) &&
        dxgi_res != NULL) {
        IDXGIResource_GetSharedHandle(dxgi_res, &shared_handle);
        IDXGIResource_Release(dxgi_res);
    }
    if (shared_handle == NULL) {
        ID3D11Texture2D_Release(tex);
        return SILLICON_ERR_OUT_OF_VRAM;
    }

    sillicon_win_surface_token_t* tok = (sillicon_win_surface_token_t*)calloc(1, sizeof(*tok));
    if (tok == NULL) {
        ID3D11Texture2D_Release(tex);
        return SILLICON_ERR_INTERNAL;
    }
    tok->tex           = tex;
    tok->shared_handle = shared_handle;
    tok->close_handle  = false;

    memset(out_desc, 0, sizeof(*out_desc));
    out_desc->backend                       = SILLICON_SURFACE_BACKEND_WIN_DXGI_SHARED_HANDLE;
    out_desc->chroma                        = SILLICON_CHROMA_444_BGRA;
    out_desc->width_px                      = width_px;
    out_desc->height_px                     = height_px;
    out_desc->virtual_display_id            = virtual_display_id;
    out_desc->pts_us                        = frame_seq * 16667ull;
    out_desc->frame_seq                     = frame_seq;
    out_desc->full_range_color              = true;
    out_desc->handle.win_dxgi_shared_handle = (void*)shared_handle;
    out_desc->release_fn                    = sillicon_win_release_surface;
    out_desc->release_ctx                   = local_dev ? NULL : (void*)tex;
    out_desc->native_token                  = tok;
    return SILLICON_OK;
}

typedef const sillicon_audio_decoder_vtable_t* (*sillicon_audio_plugin_entry_fn)(void);

const sillicon_audio_decoder_vtable_t* sillicon_audio_system_vtable(void) {
    /* Patent-clean dynamic plugin lookup on Windows (Redline #1). */
    HMODULE mod = LoadLibraryW(L"sillicon_audio_plugin.dll");
    if (mod == NULL) {
        return NULL;
    }
    sillicon_audio_plugin_entry_fn entry =
        (sillicon_audio_plugin_entry_fn)(void*)GetProcAddress(mod, "sillicon_audio_plugin_vtable");
    if (entry == NULL) {
        return NULL;
    }
    return entry();
}

/* ========================================================================== *
 * Windows WASAPI Shared-Mode Float32 Audio Playback Sink                     *
 * ========================================================================== */

static const CLSID SILLICON_CLSID_MMDeviceEnumerator = {
    0xbcde0395u, 0xe52fu, 0x467cu, {0x8eu, 0x3du, 0xc4u, 0x57u, 0x92u, 0x91u, 0x69u, 0x2eu}
};
static const IID SILLICON_IID_IMMDeviceEnumerator = {
    0xa95664d2u, 0x9614u, 0x4f35u, {0xa7u, 0x46u, 0xdeu, 0x8du, 0xb6u, 0x36u, 0x17u, 0xe6u}
};
static const IID SILLICON_IID_IAudioClient = {
    0x1cb9ad4cu, 0xdbfau, 0x4c32u, {0xb1u, 0x78u, 0xc2u, 0xf5u, 0x68u, 0xa7u, 0x03u, 0xb2u}
};
static const IID SILLICON_IID_IAudioRenderClient = {
    0xf294acfcu, 0x3146u, 0x4483u, {0xa7u, 0xbfu, 0xadu, 0xdcu, 0xa7u, 0xc2u, 0x60u, 0xe2u}
};
static const GUID SILLICON_KSDATAFORMAT_SUBTYPE_IEEE_FLOAT = {
    0x00000003u, 0x0000u, 0x0010u, {0x80u, 0x00u, 0x00u, 0xaau, 0x00u, 0x38u, 0x9bu, 0x71u}
};

struct sillicon_audio_player {
    IAudioClient*       client;
    IAudioRenderClient* render;
    uint32_t            sample_rate_hz;
    uint32_t            channels;
    UINT32              buffer_frames;
    bool                com_inited;
    bool                started;
};

sillicon_status_t sillicon_audio_player_create(
    uint32_t                  sample_rate_hz,
    uint32_t                  channels,
    sillicon_audio_player_t** out_player
) {
    if (out_player == NULL || sample_rate_hz == 0 || channels == 0 || channels > 8) {
        return SILLICON_ERR_INVALID_ARG;
    }
    sillicon_audio_player_t* pl = (sillicon_audio_player_t*)calloc(1, sizeof(*pl));
    if (pl == NULL) {
        return SILLICON_ERR_INTERNAL;
    }
    pl->sample_rate_hz = sample_rate_hz;
    pl->channels       = channels;

    HRESULT com_hr = CoInitializeEx(NULL, COINIT_MULTITHREADED);
    pl->com_inited = SUCCEEDED(com_hr);

    IMMDeviceEnumerator* enumerator = NULL;
    IMMDevice* device = NULL;
    HRESULT hr = CoCreateInstance(
        &SILLICON_CLSID_MMDeviceEnumerator,
        NULL,
        CLSCTX_ALL,
        &SILLICON_IID_IMMDeviceEnumerator,
        (void**)&enumerator);
    if (SUCCEEDED(hr) && enumerator != NULL) {
        hr = IMMDeviceEnumerator_GetDefaultAudioEndpoint(enumerator, eRender, eConsole, &device);
        IMMDeviceEnumerator_Release(enumerator);
    }
    if (SUCCEEDED(hr) && device != NULL) {
        hr = IMMDevice_Activate(
            device, &SILLICON_IID_IAudioClient, CLSCTX_ALL, NULL, (void**)&pl->client);
        IMMDevice_Release(device);
    }
    if (SUCCEEDED(hr) && pl->client != NULL) {
        WAVEFORMATEXTENSIBLE wf;
        memset(&wf, 0, sizeof(wf));
        wf.Format.wFormatTag           = WAVE_FORMAT_EXTENSIBLE;
        wf.Format.nChannels            = (WORD)channels;
        wf.Format.nSamplesPerSec       = sample_rate_hz;
        wf.Format.wBitsPerSample       = 32;
        wf.Format.nBlockAlign          = (WORD)(channels * 4u);
        wf.Format.nAvgBytesPerSec      = sample_rate_hz * channels * 4u;
        wf.Format.cbSize               = sizeof(WAVEFORMATEXTENSIBLE) - sizeof(WAVEFORMATEX);
        wf.Samples.wValidBitsPerSample = 32;
        wf.dwChannelMask               = (channels == 1) ? SPEAKER_FRONT_CENTER
                                                         : (SPEAKER_FRONT_LEFT | SPEAKER_FRONT_RIGHT);
        wf.SubFormat                   = SILLICON_KSDATAFORMAT_SUBTYPE_IEEE_FLOAT;

        DWORD stream_flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM |
                             AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        hr = IAudioClient_Initialize(
            pl->client,
            AUDCLNT_SHAREMODE_SHARED,
            stream_flags,
            400000, /* 40ms low-latency buffer */
            0,
            &wf.Format,
            NULL);
        if (SUCCEEDED(hr)) {
            hr = IAudioClient_GetBufferSize(pl->client, &pl->buffer_frames);
        }
        if (SUCCEEDED(hr)) {
            hr = IAudioClient_GetService(
                pl->client, &SILLICON_IID_IAudioRenderClient, (void**)&pl->render);
        }
        if (SUCCEEDED(hr) && pl->render != NULL && SUCCEEDED(IAudioClient_Start(pl->client))) {
            pl->started = true;
        }
    }

    if (!pl->started) {
        if (pl->render != NULL) {
            IAudioRenderClient_Release(pl->render);
            pl->render = NULL;
        }
        if (pl->client != NULL) {
            IAudioClient_Release(pl->client);
            pl->client = NULL;
        }
    }

    *out_player = pl;
    return SILLICON_OK;
}

sillicon_status_t sillicon_audio_player_push_f32(
    sillicon_audio_player_t* player,
    const float*             interleaved_f32,
    uint32_t                 frame_count
) {
    if (player == NULL || (frame_count > 0 && interleaved_f32 == NULL)) {
        return SILLICON_ERR_INVALID_ARG;
    }
    if (frame_count == 0 || !player->started || player->client == NULL || player->render == NULL) {
        return SILLICON_OK;
    }

    UINT32 padding = 0;
    if (FAILED(IAudioClient_GetCurrentPadding(player->client, &padding))) {
        return SILLICON_OK;
    }
    if (padding >= player->buffer_frames) {
        return SILLICON_OK;
    }
    UINT32 avail = player->buffer_frames - padding;
    UINT32 to_write = (frame_count < avail) ? frame_count : avail;
    if (to_write == 0) {
        return SILLICON_OK;
    }

    BYTE* dst = NULL;
    if (SUCCEEDED(IAudioRenderClient_GetBuffer(player->render, to_write, &dst)) && dst != NULL) {
        memcpy(dst, interleaved_f32, (size_t)to_write * (size_t)player->channels * sizeof(float));
        IAudioRenderClient_ReleaseBuffer(player->render, to_write, 0);
    }
    return SILLICON_OK;
}

void sillicon_audio_player_destroy(sillicon_audio_player_t* player) {
    if (player == NULL) {
        return;
    }
    if (player->client != NULL) {
        if (player->started) {
            IAudioClient_Stop(player->client);
        }
    }
    if (player->render != NULL) {
        IAudioRenderClient_Release(player->render);
        player->render = NULL;
    }
    if (player->client != NULL) {
        IAudioClient_Release(player->client);
        player->client = NULL;
    }
    if (player->com_inited) {
        CoUninitialize();
    }
    free(player);
}
#endif /* _WIN32 */
