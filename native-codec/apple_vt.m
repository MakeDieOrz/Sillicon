/*
 * apple_vt.m — macOS & iOS Zero-Copy VideoToolbox + AudioToolbox Bridge
 *
 * Decodes Annex-B H.264 / HEVC 4:2:0 / HEVC RExt 4:4:4 directly into IOSurface-backed
 * CVPixelBuffers for zero-copy Metal `MTLTexture` binding without CPU pixel readback.
 */

#include "sillicon_codec.h"

#if defined(__APPLE__)
#include <AudioToolbox/AudioToolbox.h>
#include <CoreFoundation/CoreFoundation.h>
#include <CoreMedia/CoreMedia.h>
#include <CoreVideo/CoreVideo.h>
#include <IOSurface/IOSurface.h>
#include <TargetConditionals.h>
#include <VideoToolbox/VideoToolbox.h>
#import <Metal/Metal.h>
#include <pthread.h>
#include <stdlib.h>
#include <string.h>

#define SILLICON_MAX_PS_BYTES 2048

struct sillicon_video_decoder {
    sillicon_video_decoder_config_t cfg;
    sillicon_on_gpu_frame_cb        on_frame;
    void*                           user_ctx;
    CMVideoFormatDescriptionRef     format_desc;
    VTDecompressionSessionRef       vt_session;
    uint64_t                        next_seq;
    uint8_t                         sps[SILLICON_MAX_PS_BYTES];
    size_t                          sps_len;
    uint8_t                         pps[SILLICON_MAX_PS_BYTES];
    size_t                          pps_len;
    uint8_t                         vps[SILLICON_MAX_PS_BYTES];
    size_t                          vps_len;
};

static void sillicon_apple_release_cvpixelbuffer(void* release_ctx, void* native_token) {
    (void)release_ctx;
    if (native_token != NULL) {
        CVPixelBufferRef pb = (CVPixelBufferRef)native_token;
        CVPixelBufferRelease(pb);
    }
}

static void sillicon_vt_output_callback(
    void* decompressionOutputRefCon,
    void* sourceFrameRefCon,
    OSStatus status,
    VTDecodeInfoFlags infoFlags,
    CVImageBufferRef imageBuffer,
    CMTime presentationTimeStamp,
    CMTime presentationDuration
) {
    (void)sourceFrameRefCon;
    (void)infoFlags;
    (void)presentationDuration;

    if (status != noErr || imageBuffer == NULL || decompressionOutputRefCon == NULL) {
        return;
    }

    sillicon_video_decoder_t* dec = (sillicon_video_decoder_t*)decompressionOutputRefCon;
    CVPixelBufferRef pb = (CVPixelBufferRef)imageBuffer;
    IOSurfaceRef surface = CVPixelBufferGetIOSurface(pb);
    if (surface == NULL) {
        return;
    }

    CVPixelBufferRetain(pb);

    sillicon_gpu_surface_desc_t desc;
    memset(&desc, 0, sizeof(desc));
    desc.backend = SILLICON_SURFACE_BACKEND_APPLE_IOSURFACE;

    OSType pix_fmt = CVPixelBufferGetPixelFormatType(pb);
    if (pix_fmt == kCVPixelFormatType_32BGRA) {
        desc.chroma = SILLICON_CHROMA_444_BGRA;
    } else if (pix_fmt == kCVPixelFormatType_444YpCbCr8BiPlanarVideoRange ||
               pix_fmt == kCVPixelFormatType_444YpCbCr8BiPlanarFullRange) {
        desc.chroma = SILLICON_CHROMA_444_AYUV;
    } else {
        desc.chroma = SILLICON_CHROMA_420_NV12;
    }

    desc.width_px           = (uint32_t)CVPixelBufferGetWidth(pb);
    desc.height_px          = (uint32_t)CVPixelBufferGetHeight(pb);
    desc.virtual_display_id = dec->cfg.virtual_display_id;
    desc.pts_us             = (uint64_t)(CMTimeGetSeconds(presentationTimeStamp) * 1000000.0);
    desc.frame_seq          = ++dec->next_seq;
    desc.full_range_color   = true;
    desc.handle.apple_iosurface.iosurface_id        = IOSurfaceGetID(surface);
    desc.handle.apple_iosurface.cv_pixel_buffer_ref = (void*)pb;
    desc.release_fn   = sillicon_apple_release_cvpixelbuffer;
    desc.release_ctx  = NULL;
    desc.native_token = (void*)pb;

    dec->on_frame(dec->user_ctx, &desc);
}

static bool sillicon_is_hevc(sillicon_video_codec_t codec) {
    return codec == SILLICON_VIDEO_CODEC_HEVC_420 ||
           codec == SILLICON_VIDEO_CODEC_HEVC_REXT_444_8 ||
           codec == SILLICON_VIDEO_CODEC_HEVC_REXT_444_10;
}

static sillicon_status_t sillicon_ensure_vt_session(sillicon_video_decoder_t* dec) {
    if (dec->vt_session != NULL) {
        return SILLICON_OK;
    }
    bool is_hevc = sillicon_is_hevc(dec->cfg.codec);
    if (is_hevc && (dec->vps_len == 0 || dec->sps_len == 0 || dec->pps_len == 0)) {
        return SILLICON_ERR_NEED_KEYFRAME;
    }
    if (!is_hevc && (dec->sps_len == 0 || dec->pps_len == 0)) {
        return SILLICON_ERR_NEED_KEYFRAME;
    }

    CMVideoFormatDescriptionRef fmt = NULL;
    OSStatus os_err = noErr;
    if (is_hevc) {
        const uint8_t* ptrs[3] = {dec->vps, dec->sps, dec->pps};
        const size_t sizes[3]  = {dec->vps_len, dec->sps_len, dec->pps_len};
        os_err = CMVideoFormatDescriptionCreateFromHEVCParameterSets(
            kCFAllocatorDefault, 3, ptrs, sizes, 4, NULL, &fmt);
    } else {
        const uint8_t* ptrs[2] = {dec->sps, dec->pps};
        const size_t sizes[2]  = {dec->sps_len, dec->pps_len};
        os_err = CMVideoFormatDescriptionCreateFromH264ParameterSets(
            kCFAllocatorDefault, 2, ptrs, sizes, 4, &fmt);
    }

    if (os_err != noErr || fmt == NULL) {
        return SILLICON_ERR_UNSUPPORTED_CODEC;
    }

    OSType out_pix_fmt = kCVPixelFormatType_420YpCbCr8BiPlanarFullRange;
    if (dec->cfg.codec == SILLICON_VIDEO_CODEC_HEVC_REXT_444_8 ||
        dec->cfg.codec == SILLICON_VIDEO_CODEC_HEVC_REXT_444_10) {
        out_pix_fmt = kCVPixelFormatType_32BGRA;
    }

    CFMutableDictionaryRef io_props = CFDictionaryCreateMutable(
        kCFAllocatorDefault, 0, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
    CFMutableDictionaryRef dst_attrs = CFDictionaryCreateMutable(
        kCFAllocatorDefault, 4, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);

    int32_t fmt_num = (int32_t)out_pix_fmt;
    CFNumberRef cf_fmt = CFNumberCreate(kCFAllocatorDefault, kCFNumberSInt32Type, &fmt_num);
    CFDictionarySetValue(dst_attrs, kCVPixelBufferPixelFormatTypeKey, cf_fmt);
    CFDictionarySetValue(dst_attrs, kCVPixelBufferIOSurfacePropertiesKey, io_props);
    CFDictionarySetValue(dst_attrs, kCVPixelBufferMetalCompatibilityKey, kCFBooleanTrue);

    VTDecompressionOutputCallbackRecord cb_rec;
    cb_rec.decompressionOutputCallback = sillicon_vt_output_callback;
    cb_rec.decompressionOutputRefCon   = dec;

    VTDecompressionSessionRef session = NULL;
    os_err = VTDecompressionSessionCreate(
        kCFAllocatorDefault,
        fmt,
        NULL,
        dst_attrs,
        &cb_rec,
        &session);

    CFRelease(cf_fmt);
    CFRelease(dst_attrs);
    CFRelease(io_props);

    if (os_err != noErr || session == NULL) {
        CFRelease(fmt);
        return SILLICON_ERR_HW_DEVICE_LOST;
    }

    VTSessionSetProperty(session, kVTDecompressionPropertyKey_RealTime,
                         dec->cfg.low_latency_realtime ? kCFBooleanTrue : kCFBooleanFalse);
    dec->format_desc = fmt;
    dec->vt_session  = session;
    return SILLICON_OK;
}

sillicon_status_t sillicon_codec_probe_hw_caps(sillicon_hw_caps_t* out_caps) {
    if (out_caps == NULL) {
        return SILLICON_ERR_INVALID_ARG;
    }
    memset(out_caps, 0, sizeof(*out_caps));
    out_caps->abi_version = SILLICON_CODEC_ABI_VERSION;

    id<MTLDevice> device = MTLCreateSystemDefaultDevice();
    if (device == nil) {
        out_caps->vendor = SILLICON_GPU_VENDOR_UNKNOWN;
        return SILLICON_OK;
    }

    NSString* name = [device name];
    bool is_paravirt = (name != nil) &&
        ([name localizedCaseInsensitiveContainsString:@"Paravirt"] ||
         [name localizedCaseInsensitiveContainsString:@"Reims"]);
    bool is_apple_silicon = false;
#if TARGET_CPU_ARM64
    is_apple_silicon = !is_paravirt;
    out_caps->vendor = is_paravirt ? SILLICON_GPU_VENDOR_UNKNOWN : SILLICON_GPU_VENDOR_APPLE;
#else
    (void)is_paravirt;
    if ([name localizedCaseInsensitiveContainsString:@"AMD"] ||
        [name localizedCaseInsensitiveContainsString:@"Radeon"]) {
        out_caps->vendor = SILLICON_GPU_VENDOR_AMD;
    } else if ([name localizedCaseInsensitiveContainsString:@"Intel"]) {
        out_caps->vendor = SILLICON_GPU_VENDOR_INTEL;
    } else {
        out_caps->vendor = SILLICON_GPU_VENDOR_UNKNOWN;
    }
#endif

    out_caps->supports_avc_420_hw  = VTIsHardwareDecodeSupported(kCMVideoCodecType_H264);
    out_caps->supports_hevc_420_hw = VTIsHardwareDecodeSupported(kCMVideoCodecType_HEVC);
    out_caps->supports_hevc_444_8bit_hw  = is_apple_silicon && out_caps->supports_hevc_420_hw;
    out_caps->supports_hevc_444_10bit_hw = is_apple_silicon && out_caps->supports_hevc_420_hw;
    out_caps->max_width_px  = 7680u;
    out_caps->max_height_px = 4320u;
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
    *out_decoder  = dec;
    return SILLICON_OK;
}

sillicon_status_t sillicon_video_decoder_submit_au(
    sillicon_video_decoder_t* decoder,
    const uint8_t*            bitstream_data,
    size_t                    bitstream_len,
    uint64_t                  pts_us,
    bool                      is_keyframe
) {
    (void)is_keyframe;
    if (decoder == NULL || bitstream_data == NULL || bitstream_len < 4) {
        return SILLICON_ERR_INVALID_ARG;
    }

    bool is_hevc = sillicon_is_hevc(decoder->cfg.codec);
    bool ps_changed = false;
    /* Convert Annex-B NALUs into AVCC/HVCC 4-byte length-prefixed sample buffer while
     * caching VPS/SPS/PPS parameter sets for VTDecompressionSession initialization. */
    uint8_t* avcc_buf = (uint8_t*)malloc(bitstream_len + 64);
    if (avcc_buf == NULL) {
        return SILLICON_ERR_INTERNAL;
    }
    size_t avcc_len = 0;

    size_t i = 0;
    while (i + 3 < bitstream_len) {
        size_t start_code_len = 0;
        if (bitstream_data[i] == 0 && bitstream_data[i + 1] == 0) {
            if (bitstream_data[i + 2] == 1) {
                start_code_len = 3;
            } else if (i + 3 < bitstream_len && bitstream_data[i + 2] == 0 && bitstream_data[i + 3] == 1) {
                start_code_len = 4;
            }
        }
        if (start_code_len == 0) {
            i++;
            continue;
        }

        size_t nal_start = i + start_code_len;
        size_t nal_end   = bitstream_len;
        for (size_t j = nal_start; j + 2 < bitstream_len; j++) {
            if (bitstream_data[j] == 0 && bitstream_data[j + 1] == 0 &&
                (bitstream_data[j + 2] == 1 ||
                 (j + 3 < bitstream_len && bitstream_data[j + 2] == 0 && bitstream_data[j + 3] == 1))) {
                nal_end = j;
                break;
            }
        }

        if (nal_end > nal_start) {
            const uint8_t* nal = bitstream_data + nal_start;
            size_t nal_len     = nal_end - nal_start;
            bool is_param_set  = false;

            if (is_hevc) {
                uint8_t ntype = (nal[0] >> 1) & 0x3F;
                if (ntype == 32 && nal_len <= SILLICON_MAX_PS_BYTES) {
                    if (decoder->vps_len != nal_len || memcmp(decoder->vps, nal, nal_len) != 0) {
                        memcpy(decoder->vps, nal, nal_len);
                        decoder->vps_len = nal_len;
                        ps_changed = true;
                    }
                    is_param_set = true;
                } else if (ntype == 33 && nal_len <= SILLICON_MAX_PS_BYTES) {
                    if (decoder->sps_len != nal_len || memcmp(decoder->sps, nal, nal_len) != 0) {
                        memcpy(decoder->sps, nal, nal_len);
                        decoder->sps_len = nal_len;
                        ps_changed = true;
                    }
                    is_param_set = true;
                } else if (ntype == 34 && nal_len <= SILLICON_MAX_PS_BYTES) {
                    if (decoder->pps_len != nal_len || memcmp(decoder->pps, nal, nal_len) != 0) {
                        memcpy(decoder->pps, nal, nal_len);
                        decoder->pps_len = nal_len;
                        ps_changed = true;
                    }
                    is_param_set = true;
                }
            } else {
                uint8_t ntype = nal[0] & 0x1F;
                if (ntype == 7 && nal_len <= SILLICON_MAX_PS_BYTES) {
                    if (decoder->sps_len != nal_len || memcmp(decoder->sps, nal, nal_len) != 0) {
                        memcpy(decoder->sps, nal, nal_len);
                        decoder->sps_len = nal_len;
                        ps_changed = true;
                    }
                    is_param_set = true;
                } else if (ntype == 8 && nal_len <= SILLICON_MAX_PS_BYTES) {
                    if (decoder->pps_len != nal_len || memcmp(decoder->pps, nal, nal_len) != 0) {
                        memcpy(decoder->pps, nal, nal_len);
                        decoder->pps_len = nal_len;
                        ps_changed = true;
                    }
                    is_param_set = true;
                }
            }

            if (!is_param_set) {
                uint32_t be_len = CFSwapInt32HostToBig((uint32_t)nal_len);
                memcpy(avcc_buf + avcc_len, &be_len, 4);
                memcpy(avcc_buf + avcc_len + 4, nal, nal_len);
                avcc_len += 4 + nal_len;
            }
        }

        i = nal_end;
    }

    if (avcc_len == 0) {
        free(avcc_buf);
        return SILLICON_OK;
    }

    if (ps_changed && decoder->vt_session != NULL) {
        VTDecompressionSessionWaitForAsynchronousFrames(decoder->vt_session);
        VTDecompressionSessionInvalidate(decoder->vt_session);
        CFRelease(decoder->vt_session);
        decoder->vt_session = NULL;
        if (decoder->format_desc != NULL) {
            CFRelease(decoder->format_desc);
            decoder->format_desc = NULL;
        }
    }

    sillicon_status_t st = sillicon_ensure_vt_session(decoder);
    if (st != SILLICON_OK) {
        free(avcc_buf);
        return st;
    }

    CMBlockBufferRef block_buf = NULL;
    OSStatus os_err = CMBlockBufferCreateWithMemoryBlock(
        kCFAllocatorDefault,
        avcc_buf,
        avcc_len,
        kCFAllocatorMalloc,
        NULL,
        0,
        avcc_len,
        0,
        &block_buf);
    if (os_err != noErr || block_buf == NULL) {
        free(avcc_buf);
        return SILLICON_ERR_INTERNAL;
    }

    CMSampleBufferRef sample_buf = NULL;
    CMSampleTimingInfo timing;
    timing.duration              = CMTimeMake(1, 60);
    timing.presentationTimeStamp = CMTimeMake((int64_t)pts_us, 1000000);
    timing.decodeTimeStamp       = kCMTimeInvalid;

    os_err = CMSampleBufferCreateReady(
        kCFAllocatorDefault,
        block_buf,
        decoder->format_desc,
        1,
        1,
        &timing,
        1,
        &avcc_len,
        &sample_buf);
    CFRelease(block_buf);
    if (os_err != noErr || sample_buf == NULL) {
        return SILLICON_ERR_INTERNAL;
    }

    VTDecodeFrameFlags flags = kVTDecodeFrame_EnableAsynchronousDecompression;
    VTDecodeInfoFlags info_flags = 0;
    os_err = VTDecompressionSessionDecodeFrame(
        decoder->vt_session, sample_buf, flags, NULL, &info_flags);
    CFRelease(sample_buf);

    return (os_err == noErr) ? SILLICON_OK : SILLICON_ERR_INTERNAL;
}

sillicon_status_t sillicon_video_decoder_flush(sillicon_video_decoder_t* decoder) {
    if (decoder == NULL) {
        return SILLICON_ERR_INVALID_ARG;
    }
    if (decoder->vt_session != NULL) {
        VTDecompressionSessionWaitForAsynchronousFrames(decoder->vt_session);
    }
    return SILLICON_OK;
}

void sillicon_video_decoder_destroy(sillicon_video_decoder_t* decoder) {
    if (decoder == NULL) {
        return;
    }
    if (decoder->vt_session != NULL) {
        VTDecompressionSessionInvalidate(decoder->vt_session);
        CFRelease(decoder->vt_session);
        decoder->vt_session = NULL;
    }
    if (decoder->format_desc != NULL) {
        CFRelease(decoder->format_desc);
        decoder->format_desc = NULL;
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
    (void)shared_gpu_device;
    if (out_desc == NULL || width_px == 0 || height_px == 0) {
        return SILLICON_ERR_INVALID_ARG;
    }

    CFMutableDictionaryRef io_props = CFDictionaryCreateMutable(
        kCFAllocatorDefault, 0, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
    CFMutableDictionaryRef attrs = CFDictionaryCreateMutable(
        kCFAllocatorDefault, 2, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
    CFDictionarySetValue(attrs, kCVPixelBufferIOSurfacePropertiesKey, io_props);
    CFDictionarySetValue(attrs, kCVPixelBufferMetalCompatibilityKey, kCFBooleanTrue);

    CVPixelBufferRef pb = NULL;
    CVReturn cv_ret = CVPixelBufferCreate(
        kCFAllocatorDefault,
        width_px,
        height_px,
        kCVPixelFormatType_32BGRA,
        attrs,
        &pb);
    CFRelease(attrs);
    CFRelease(io_props);

    if (cv_ret != kCVReturnSuccess || pb == NULL) {
        return SILLICON_ERR_OUT_OF_VRAM;
    }
    IOSurfaceRef surf = CVPixelBufferGetIOSurface(pb);
    if (surf == NULL) {
        CVPixelBufferRelease(pb);
        return SILLICON_ERR_OUT_OF_VRAM;
    }

    memset(out_desc, 0, sizeof(*out_desc));
    out_desc->backend            = SILLICON_SURFACE_BACKEND_APPLE_IOSURFACE;
    out_desc->chroma             = SILLICON_CHROMA_444_BGRA;
    out_desc->width_px           = width_px;
    out_desc->height_px          = height_px;
    out_desc->virtual_display_id = virtual_display_id;
    out_desc->pts_us             = frame_seq * 16667ull;
    out_desc->frame_seq          = frame_seq;
    out_desc->full_range_color   = true;
    out_desc->handle.apple_iosurface.iosurface_id        = IOSurfaceGetID(surf);
    out_desc->handle.apple_iosurface.cv_pixel_buffer_ref = (void*)pb;
    out_desc->release_fn   = sillicon_apple_release_cvpixelbuffer;
    out_desc->release_ctx  = NULL;
    out_desc->native_token = (void*)pb;
    return SILLICON_OK;
}

/* System AudioToolbox PT=101 AAC-ELD-SBR bridge */
struct sillicon_audio_decoder {
    AudioConverterRef        converter;
    sillicon_on_audio_pcm_cb on_pcm;
    void*                    user_ctx;
    uint32_t                 sample_rate_hz;
    uint32_t                 channels;
};

static sillicon_status_t apple_audio_create(
    const uint8_t*             asc_bytes,
    size_t                     asc_len,
    uint32_t                   sample_rate_hz,
    uint32_t                   channels,
    sillicon_on_audio_pcm_cb   on_pcm,
    void*                      user_ctx,
    sillicon_audio_decoder_t** out_decoder
) {
    (void)asc_bytes;
    (void)asc_len;
    if (on_pcm == NULL || out_decoder == NULL || sample_rate_hz == 0 || channels == 0) {
        return SILLICON_ERR_INVALID_ARG;
    }
    sillicon_audio_decoder_t* adec = (sillicon_audio_decoder_t*)calloc(1, sizeof(*adec));
    if (adec == NULL) {
        return SILLICON_ERR_INTERNAL;
    }
    adec->on_pcm         = on_pcm;
    adec->user_ctx       = user_ctx;
    adec->sample_rate_hz = sample_rate_hz;
    adec->channels       = channels;

    AudioStreamBasicDescription in_fmt;
    memset(&in_fmt, 0, sizeof(in_fmt));
    in_fmt.mSampleRate       = (Float64)sample_rate_hz;
    in_fmt.mFormatID         = kAudioFormatMPEG4AAC_ELD_SBR;
    in_fmt.mChannelsPerFrame = channels;
    in_fmt.mFramesPerPacket  = 960;

    AudioStreamBasicDescription out_fmt;
    memset(&out_fmt, 0, sizeof(out_fmt));
    out_fmt.mSampleRate       = (Float64)sample_rate_hz;
    out_fmt.mFormatID         = kAudioFormatLinearPCM;
    out_fmt.mFormatFlags      = kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked;
    out_fmt.mChannelsPerFrame = channels;
    out_fmt.mFramesPerPacket  = 1;
    out_fmt.mBitsPerChannel   = 32;
    out_fmt.mBytesPerFrame    = 4 * channels;
    out_fmt.mBytesPerPacket   = 4 * channels;

    OSStatus cst = AudioConverterNew(&in_fmt, &out_fmt, &adec->converter);
    if (cst != noErr || adec->converter == NULL) {
        free(adec);
        return SILLICON_ERR_UNSUPPORTED_CODEC;
    }
    if (asc_bytes != NULL && asc_len > 0) {
        OSStatus mst = AudioConverterSetProperty(
            adec->converter,
            kAudioConverterDecompressionMagicCookie,
            (UInt32)asc_len,
            asc_bytes);
        if (mst != noErr) {
            AudioConverterDispose(adec->converter);
            free(adec);
            return SILLICON_ERR_UNSUPPORTED_CODEC;
        }
    }
    *out_decoder = adec;
    return SILLICON_OK;
}

typedef struct apple_audio_feed_ctx {
    const uint8_t*               au_bytes;
    UInt32                       au_len;
    bool                         consumed;
    AudioStreamPacketDescription pkt_desc;
} apple_audio_feed_ctx_t;

#define SILLICON_AUDIO_FEED_DONE_ERR ((OSStatus)0x73696C64)

static OSStatus apple_audio_complex_input_proc(
    AudioConverterRef             inAudioConverter,
    UInt32*                       ioNumberDataPackets,
    AudioBufferList*              ioData,
    AudioStreamPacketDescription** outDataPacketDescription,
    void*                         inUserData
) {
    (void)inAudioConverter;
    apple_audio_feed_ctx_t* feed = (apple_audio_feed_ctx_t*)inUserData;
    if (feed == NULL || feed->consumed || *ioNumberDataPackets == 0) {
        *ioNumberDataPackets = 0;
        if (ioData != NULL && ioData->mNumberBuffers > 0) {
            ioData->mBuffers[0].mDataByteSize = 0;
            ioData->mBuffers[0].mData = NULL;
        }
        return SILLICON_AUDIO_FEED_DONE_ERR;
    }

    feed->consumed = true;
    *ioNumberDataPackets = 1;
    ioData->mNumberBuffers = 1;
    ioData->mBuffers[0].mNumberChannels = 0;
    ioData->mBuffers[0].mDataByteSize   = feed->au_len;
    ioData->mBuffers[0].mData           = (void*)feed->au_bytes;

    if (outDataPacketDescription != NULL) {
        memset(&feed->pkt_desc, 0, sizeof(feed->pkt_desc));
        feed->pkt_desc.mDataByteSize = feed->au_len;
        *outDataPacketDescription = &feed->pkt_desc;
    }
    return noErr;
}

static sillicon_status_t apple_audio_decode_au(
    sillicon_audio_decoder_t* decoder,
    const uint8_t*            au_bytes,
    size_t                    au_len,
    uint64_t                  pts_us
) {
    if (decoder == NULL || decoder->converter == NULL || au_bytes == NULL || au_len == 0 ||
        decoder->channels == 0 || decoder->channels > 8) {
        return SILLICON_ERR_INVALID_ARG;
    }

    float out_pcm[2048 * 8];
    UInt32 io_frames = 2048u;

    AudioBufferList abl;
    abl.mNumberBuffers = 1;
    abl.mBuffers[0].mNumberChannels = decoder->channels;
    abl.mBuffers[0].mDataByteSize   = io_frames * 4u * decoder->channels;
    abl.mBuffers[0].mData           = out_pcm;

    apple_audio_feed_ctx_t feed;
    memset(&feed, 0, sizeof(feed));
    feed.au_bytes = au_bytes;
    feed.au_len   = (UInt32)au_len;
    feed.consumed = false;

    OSStatus st = AudioConverterFillComplexBuffer(
        decoder->converter,
        apple_audio_complex_input_proc,
        &feed,
        &io_frames,
        &abl,
        NULL);
    if (st != noErr && st != SILLICON_AUDIO_FEED_DONE_ERR) {
        return SILLICON_OK;
    }
    if (io_frames > 0 && decoder->on_pcm != NULL) {
        decoder->on_pcm(
            decoder->user_ctx,
            out_pcm,
            io_frames,
            decoder->channels,
            decoder->sample_rate_hz,
            pts_us);
    }
    return SILLICON_OK;
}

static void apple_audio_destroy(sillicon_audio_decoder_t* decoder) {
    if (decoder == NULL) {
        return;
    }
    if (decoder->converter != NULL) {
        AudioConverterDispose(decoder->converter);
    }
    free(decoder);
}

static const sillicon_audio_decoder_vtable_t k_apple_audiotoolbox_vtable = {
    .abi_version = SILLICON_CODEC_ABI_VERSION,
    .create      = apple_audio_create,
    .decode_au   = apple_audio_decode_au,
    .destroy     = apple_audio_destroy,
};

const sillicon_audio_decoder_vtable_t* sillicon_audio_system_vtable(void) {
    return &k_apple_audiotoolbox_vtable;
}

/* ========================================================================== *
 * CoreAudio AudioQueue Low-Latency PCM Sink                                  *
 * ========================================================================== */

#define SILLICON_AQ_RING_FRAMES 24000u
#define SILLICON_AQ_CHUNK_FRAMES 960u
#define SILLICON_AQ_NUM_BUFFERS 4u

struct sillicon_audio_player {
    pthread_mutex_t     mu;
    AudioQueueRef       queue;
    AudioQueueBufferRef buffers[SILLICON_AQ_NUM_BUFFERS];
    float*              ring;
    size_t              ring_cap_samples;
    size_t              head;
    size_t              count;
    uint32_t            sample_rate_hz;
    uint32_t            channels;
    bool                started;
    bool                stopping;
};

static void apple_aq_output_cb(void* user_data, AudioQueueRef aq, AudioQueueBufferRef buf) {
    sillicon_audio_player_t* pl = (sillicon_audio_player_t*)user_data;
    if (pl == NULL || buf == NULL) {
        return;
    }
    size_t want_samples = (size_t)SILLICON_AQ_CHUNK_FRAMES * (size_t)pl->channels;
    size_t want_bytes = want_samples * sizeof(float);
    float* dst = (float*)buf->mAudioData;

    pthread_mutex_lock(&pl->mu);
    if (pl->stopping) {
        pthread_mutex_unlock(&pl->mu);
        return;
    }
    size_t avail = (pl->count < want_samples) ? pl->count : want_samples;
    if (avail > 0 && pl->ring != NULL) {
        size_t first = pl->ring_cap_samples - pl->head;
        if (first > avail) {
            first = avail;
        }
        memcpy(dst, pl->ring + pl->head, first * sizeof(float));
        if (avail > first) {
            memcpy(dst + first, pl->ring, (avail - first) * sizeof(float));
        }
        pl->head = (pl->head + avail) % pl->ring_cap_samples;
        pl->count -= avail;
    }
    pthread_mutex_unlock(&pl->mu);

    if (avail < want_samples) {
        memset(dst + avail, 0, (want_samples - avail) * sizeof(float));
    }
    buf->mAudioDataByteSize = (UInt32)want_bytes;
    AudioQueueEnqueueBuffer(aq, buf, 0, NULL);
}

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
    pthread_mutex_init(&pl->mu, NULL);
    pl->sample_rate_hz   = sample_rate_hz;
    pl->channels         = channels;
    pl->ring_cap_samples = (size_t)SILLICON_AQ_RING_FRAMES * (size_t)channels;
    pl->ring             = (float*)calloc(pl->ring_cap_samples, sizeof(float));
    if (pl->ring == NULL) {
        pthread_mutex_destroy(&pl->mu);
        free(pl);
        return SILLICON_ERR_INTERNAL;
    }

    AudioStreamBasicDescription fmt;
    memset(&fmt, 0, sizeof(fmt));
    fmt.mSampleRate       = (Float64)sample_rate_hz;
    fmt.mFormatID         = kAudioFormatLinearPCM;
    fmt.mFormatFlags      = kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked;
    fmt.mChannelsPerFrame = channels;
    fmt.mFramesPerPacket  = 1;
    fmt.mBitsPerChannel   = 32;
    fmt.mBytesPerFrame    = 4 * channels;
    fmt.mBytesPerPacket   = 4 * channels;

    OSStatus st = AudioQueueNewOutput(&fmt, apple_aq_output_cb, pl, NULL, NULL, 0, &pl->queue);
    if (st == noErr && pl->queue != NULL) {
        UInt32 buf_bytes = (UInt32)(SILLICON_AQ_CHUNK_FRAMES * 4u * channels);
        bool alloc_ok = true;
        for (UInt32 i = 0; i < SILLICON_AQ_NUM_BUFFERS; ++i) {
            if (AudioQueueAllocateBuffer(pl->queue, buf_bytes, &pl->buffers[i]) != noErr ||
                pl->buffers[i] == NULL) {
                alloc_ok = false;
                break;
            }
            memset(pl->buffers[i]->mAudioData, 0, buf_bytes);
            pl->buffers[i]->mAudioDataByteSize = buf_bytes;
            AudioQueueEnqueueBuffer(pl->queue, pl->buffers[i], 0, NULL);
        }
        if (alloc_ok && AudioQueueStart(pl->queue, NULL) == noErr) {
            pl->started = true;
        } else {
            AudioQueueDispose(pl->queue, true);
            pl->queue = NULL;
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
    if (frame_count == 0 || !player->started || player->ring == NULL) {
        return SILLICON_OK;
    }

    size_t ch = (size_t)player->channels;
    size_t in_samples = (size_t)frame_count * ch;
    const float* src = interleaved_f32;
    if (in_samples > player->ring_cap_samples) {
        src += (in_samples - player->ring_cap_samples);
        in_samples = player->ring_cap_samples;
    }

    pthread_mutex_lock(&player->mu);
    size_t free_space = player->ring_cap_samples - player->count;
    if (in_samples > free_space) {
        size_t drop = in_samples - free_space;
        player->head = (player->head + drop) % player->ring_cap_samples;
        player->count -= drop;
    }
    size_t tail = (player->head + player->count) % player->ring_cap_samples;
    size_t first = player->ring_cap_samples - tail;
    if (first > in_samples) {
        first = in_samples;
    }
    memcpy(player->ring + tail, src, first * sizeof(float));
    if (in_samples > first) {
        memcpy(player->ring, src + first, (in_samples - first) * sizeof(float));
    }
    player->count += in_samples;

    /* Clamp live latency under 120ms by trimming stale backlog to ~40ms. */
    size_t max_backlog = (size_t)5760u * ch;
    size_t target_backlog = (size_t)1920u * ch;
    if (player->count > max_backlog && max_backlog > target_backlog) {
        size_t trim = player->count - target_backlog;
        player->head = (player->head + trim) % player->ring_cap_samples;
        player->count -= trim;
    }
    pthread_mutex_unlock(&player->mu);
    return SILLICON_OK;
}

void sillicon_audio_player_destroy(sillicon_audio_player_t* player) {
    if (player == NULL) {
        return;
    }
    pthread_mutex_lock(&player->mu);
    player->stopping = true;
    pthread_mutex_unlock(&player->mu);

    if (player->queue != NULL) {
        AudioQueueStop(player->queue, true);
        AudioQueueDispose(player->queue, true);
        player->queue = NULL;
    }
    free(player->ring);
    player->ring = NULL;
    pthread_mutex_destroy(&player->mu);
    free(player);
}
#endif /* __APPLE__ */
