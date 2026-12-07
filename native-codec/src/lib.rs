//! Rust FFI bindings to `native-codec/include/sillicon_codec.h`.
//!
//! Enforces Redline #1 (pluggable audio ABI) and Redline #2 (zero-copy VRAM
//! GPU surface handles without CPU readback).

#![allow(non_camel_case_types)]

use core::ffi::c_void;

pub const SILLICON_CODEC_ABI_VERSION: u32 = 0x0001_0000;

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum sillicon_status_t {
    SILLICON_OK = 0,
    SILLICON_ERR_INVALID_ARG = -1,
    SILLICON_ERR_UNSUPPORTED_CODEC = -2,
    SILLICON_ERR_HW_DEVICE_LOST = -3,
    SILLICON_ERR_NEED_KEYFRAME = -4,
    SILLICON_ERR_OUT_OF_VRAM = -5,
    SILLICON_ERR_AUDIO_PLUGIN_MISSING = -6,
    SILLICON_ERR_INTERNAL = -99,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum sillicon_gpu_vendor_t {
    SILLICON_GPU_VENDOR_UNKNOWN = 0,
    SILLICON_GPU_VENDOR_APPLE = 1,
    SILLICON_GPU_VENDOR_NVIDIA = 2,
    SILLICON_GPU_VENDOR_INTEL = 3,
    SILLICON_GPU_VENDOR_AMD = 4,
    SILLICON_GPU_VENDOR_QUALCOMM = 5,
    SILLICON_GPU_VENDOR_MEDIATEK = 6,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum sillicon_video_codec_t {
    SILLICON_VIDEO_CODEC_AVC_420 = 1,
    SILLICON_VIDEO_CODEC_HEVC_420 = 2,
    SILLICON_VIDEO_CODEC_HEVC_REXT_444_8 = 3,
    SILLICON_VIDEO_CODEC_HEVC_REXT_444_10 = 4,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum sillicon_surface_backend_t {
    SILLICON_SURFACE_BACKEND_NONE = 0,
    SILLICON_SURFACE_BACKEND_WIN_DXGI_SHARED_HANDLE = 1,
    SILLICON_SURFACE_BACKEND_APPLE_IOSURFACE = 2,
    SILLICON_SURFACE_BACKEND_ANDROID_AHARDWAREBUFFER = 3,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum sillicon_chroma_format_t {
    SILLICON_CHROMA_420_NV12 = 1,
    SILLICON_CHROMA_420_P010 = 2,
    SILLICON_CHROMA_444_AYUV = 3,
    SILLICON_CHROMA_444_BGRA = 4,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct sillicon_hw_caps_t {
    pub abi_version: u32,
    pub vendor: sillicon_gpu_vendor_t,
    pub pci_vendor_id: u32,
    pub pci_device_id: u32,
    pub supports_avc_420_hw: bool,
    pub supports_hevc_420_hw: bool,
    pub supports_hevc_444_8bit_hw: bool,
    pub supports_hevc_444_10bit_hw: bool,
    pub max_width_px: u32,
    pub max_height_px: u32,
}

impl Default for sillicon_hw_caps_t {
    fn default() -> Self {
        Self {
            abi_version: SILLICON_CODEC_ABI_VERSION,
            vendor: sillicon_gpu_vendor_t::SILLICON_GPU_VENDOR_UNKNOWN,
            pci_vendor_id: 0,
            pci_device_id: 0,
            supports_avc_420_hw: false,
            supports_hevc_420_hw: false,
            supports_hevc_444_8bit_hw: false,
            supports_hevc_444_10bit_hw: false,
            max_width_px: 0,
            max_height_px: 0,
        }
    }
}

pub type sillicon_surface_release_fn =
    Option<unsafe extern "C" fn(release_ctx: *mut c_void, native_token: *mut c_void)>;

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct sillicon_apple_iosurface_handle_t {
    pub iosurface_id: u32,
    pub cv_pixel_buffer_ref: *mut c_void,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub union sillicon_gpu_surface_raw_handle_t {
    pub win_dxgi_shared_handle: *mut c_void,
    pub apple_iosurface: sillicon_apple_iosurface_handle_t,
    pub android_ahardware_buffer: *mut c_void,
}

impl core::fmt::Debug for sillicon_gpu_surface_raw_handle_t {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("sillicon_gpu_surface_raw_handle_t(..)")
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct sillicon_gpu_surface_desc_t {
    pub backend: sillicon_surface_backend_t,
    pub chroma: sillicon_chroma_format_t,
    pub width_px: u32,
    pub height_px: u32,
    pub virtual_display_id: u32,
    pub pts_us: u64,
    pub frame_seq: u64,
    pub full_range_color: bool,
    pub handle: sillicon_gpu_surface_raw_handle_t,
    pub release_fn: sillicon_surface_release_fn,
    pub release_ctx: *mut c_void,
    pub native_token: *mut c_void,
}

pub type sillicon_on_gpu_frame_cb = Option<
    unsafe extern "C" fn(user_ctx: *mut c_void, surface: *const sillicon_gpu_surface_desc_t),
>;

#[repr(C)]
pub struct sillicon_video_decoder_t {
    _opaque: [u8; 0],
}

impl core::fmt::Debug for sillicon_video_decoder_t {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("sillicon_video_decoder_t")
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct sillicon_video_decoder_config_t {
    pub abi_version: u32,
    pub codec: sillicon_video_codec_t,
    pub coded_width_px: u32,
    pub coded_height_px: u32,
    pub virtual_display_id: u32,
    pub shared_gpu_device: *mut c_void,
    pub low_latency_realtime: bool,
}

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "windows", target_os = "android"))]
unsafe extern "C" {
    pub fn sillicon_codec_probe_hw_caps(out_caps: *mut sillicon_hw_caps_t) -> sillicon_status_t;

    pub fn sillicon_video_decoder_create(
        cfg: *const sillicon_video_decoder_config_t,
        on_frame: sillicon_on_gpu_frame_cb,
        user_ctx: *mut c_void,
        out_decoder: *mut *mut sillicon_video_decoder_t,
    ) -> sillicon_status_t;

    pub fn sillicon_video_decoder_submit_au(
        decoder: *mut sillicon_video_decoder_t,
        bitstream_data: *const u8,
        bitstream_len: usize,
        pts_us: u64,
        is_keyframe: bool,
    ) -> sillicon_status_t;

    pub fn sillicon_video_decoder_flush(
        decoder: *mut sillicon_video_decoder_t,
    ) -> sillicon_status_t;

    pub fn sillicon_video_decoder_destroy(decoder: *mut sillicon_video_decoder_t);

    pub fn sillicon_codec_create_synthetic_gpu_surface(
        width_px: u32,
        height_px: u32,
        virtual_display_id: u32,
        frame_seq: u64,
        shared_gpu_device: *mut c_void,
        out_desc: *mut sillicon_gpu_surface_desc_t,
    ) -> sillicon_status_t;
}

#[repr(C)]
pub struct sillicon_audio_decoder_t {
    _opaque: [u8; 0],
}

impl core::fmt::Debug for sillicon_audio_decoder_t {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("sillicon_audio_decoder_t")
    }
}

#[repr(C)]
pub struct sillicon_audio_player_t {
    _opaque: [u8; 0],
}

impl core::fmt::Debug for sillicon_audio_player_t {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("sillicon_audio_player_t")
    }
}

pub type sillicon_on_audio_pcm_cb = Option<
    unsafe extern "C" fn(
        user_ctx: *mut c_void,
        interleaved_f32: *const f32,
        frame_count: u32,
        channels: u32,
        sample_rate_hz: u32,
        pts_us: u64,
    ),
>;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct sillicon_audio_decoder_vtable_t {
    pub abi_version: u32,
    pub create: Option<
        unsafe extern "C" fn(
            asc_bytes: *const u8,
            asc_len: usize,
            sample_rate_hz: u32,
            channels: u32,
            on_pcm: sillicon_on_audio_pcm_cb,
            user_ctx: *mut c_void,
            out_decoder: *mut *mut sillicon_audio_decoder_t,
        ) -> sillicon_status_t,
    >,
    pub decode_au: Option<
        unsafe extern "C" fn(
            decoder: *mut sillicon_audio_decoder_t,
            au_bytes: *const u8,
            au_len: usize,
            pts_us: u64,
        ) -> sillicon_status_t,
    >,
    pub destroy: Option<unsafe extern "C" fn(decoder: *mut sillicon_audio_decoder_t)>,
}

impl core::fmt::Debug for sillicon_audio_decoder_vtable_t {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("sillicon_audio_decoder_vtable_t")
            .field("abi_version", &self.abi_version)
            .finish()
    }
}

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "windows", target_os = "android"))]
unsafe extern "C" {
    pub fn sillicon_audio_system_vtable() -> *const sillicon_audio_decoder_vtable_t;

    pub fn sillicon_audio_player_create(
        sample_rate_hz: u32,
        channels: u32,
        out_player: *mut *mut sillicon_audio_player_t,
    ) -> sillicon_status_t;

    pub fn sillicon_audio_player_push_f32(
        player: *mut sillicon_audio_player_t,
        interleaved_f32: *const f32,
        frame_count: u32,
    ) -> sillicon_status_t;

    pub fn sillicon_audio_player_destroy(player: *mut sillicon_audio_player_t);
}

/// Safe wrapper to query local hardware video decoder capabilities via C11 ABI.
pub fn probe_local_hardware_caps() -> Result<sillicon_hw_caps_t, sillicon_status_t> {
    #[cfg(any(target_os = "macos", target_os = "ios", target_os = "windows", target_os = "android"))]
    {
        let mut caps = sillicon_hw_caps_t::default();
        // SAFETY: `caps` is a valid stack-allocated `sillicon_hw_caps_t` exclusively
        // borrowed for the synchronous duration of `sillicon_codec_probe_hw_caps`.
        let status = unsafe { sillicon_codec_probe_hw_caps(&raw mut caps) };
        if status == sillicon_status_t::SILLICON_OK {
            Ok(caps)
        } else {
            Err(status)
        }
    }
    #[cfg(not(any(
        target_os = "macos",
        target_os = "ios",
        target_os = "windows",
        target_os = "android"
    )))]
    {
        Ok(sillicon_hw_caps_t::default())
    }
}

/// Safe wrapper allocating a zero-copy GPU-backed surface (`IOSurface` on Apple, DXGI shared
/// `ID3D11Texture2D` on Windows) for automated swapchain verification without CPU readback.
pub fn create_synthetic_gpu_surface(
    width_px: u32,
    height_px: u32,
    virtual_display_id: u32,
    frame_seq: u64,
    shared_gpu_device: *mut c_void,
) -> Result<sillicon_gpu_surface_desc_t, sillicon_status_t> {
    #[cfg(any(target_os = "macos", target_os = "ios", target_os = "windows"))]
    {
        let mut desc = core::mem::MaybeUninit::<sillicon_gpu_surface_desc_t>::zeroed();
        // SAFETY: `desc` points to writable uninitialized storage for `sillicon_gpu_surface_desc_t`.
        let st = unsafe {
            sillicon_codec_create_synthetic_gpu_surface(
                width_px,
                height_px,
                virtual_display_id,
                frame_seq,
                shared_gpu_device,
                desc.as_mut_ptr(),
            )
        };
        if st == sillicon_status_t::SILLICON_OK {
            // SAFETY: C11 implementation initialized all fields of `desc` upon returning `SILLICON_OK`.
            Ok(unsafe { desc.assume_init() })
        } else {
            Err(st)
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "windows")))]
    {
        let _ = (width_px, height_px, virtual_display_id, frame_seq, shared_gpu_device);
        Err(sillicon_status_t::SILLICON_ERR_UNSUPPORTED_CODEC)
    }
}

/// Safe RAII wrapper over the native CoreAudio (`AudioQueue`) / Windows WASAPI low-latency PCM sink.
#[derive(Debug)]
pub struct AudioPlayer {
    raw: *mut sillicon_audio_player_t,
    channels: usize,
    scratch: Vec<f32>,
}

// SAFETY: `AudioPlayer` synchronizes internal ring buffers via mutex/WASAPI COM and is single-owner via `&mut self`.
unsafe impl Send for AudioPlayer {}

impl AudioPlayer {
    pub fn new(sample_rate_hz: u32, channels: u32) -> Result<Self, sillicon_status_t> {
        #[cfg(any(target_os = "macos", target_os = "ios", target_os = "windows"))]
        {
            let mut raw: *mut sillicon_audio_player_t = core::ptr::null_mut();
            // SAFETY: `raw` is a stack-allocated out-pointer valid for this synchronous FFI call.
            let st = unsafe { sillicon_audio_player_create(sample_rate_hz, channels, &raw mut raw) };
            if st == sillicon_status_t::SILLICON_OK && !raw.is_null() {
                Ok(Self {
                    raw,
                    channels: channels as usize,
                    scratch: Vec::with_capacity(4096),
                })
            } else {
                Err(st)
            }
        }
        #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "windows")))]
        {
            let _ = (sample_rate_hz, channels);
            Err(sillicon_status_t::SILLICON_ERR_AUDIO_PLUGIN_MISSING)
        }
    }

    pub fn push_f32(&mut self, interleaved_f32: &[f32]) -> Result<(), sillicon_status_t> {
        if self.channels == 0 || interleaved_f32.is_empty() {
            return Ok(());
        }
        #[cfg(any(target_os = "macos", target_os = "ios", target_os = "windows"))]
        {
            let frames = (interleaved_f32.len() / self.channels) as u32;
            if frames == 0 {
                return Ok(());
            }
            // SAFETY: `self.raw` is valid for `&mut self` and `interleaved_f32` spans `frames * channels` floats.
            let st = unsafe {
                sillicon_audio_player_push_f32(self.raw, interleaved_f32.as_ptr(), frames)
            };
            if st == sillicon_status_t::SILLICON_OK {
                Ok(())
            } else {
                Err(st)
            }
        }
        #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "windows")))]
        {
            let _ = interleaved_f32;
            Err(sillicon_status_t::SILLICON_ERR_AUDIO_PLUGIN_MISSING)
        }
    }

    pub fn push_i16_le(&mut self, pcm_bytes: &[u8]) -> Result<(), sillicon_status_t> {
        let sample_count = pcm_bytes.len() / 2;
        if sample_count == 0 {
            return Ok(());
        }
        self.scratch.clear();
        self.scratch.reserve(sample_count);
        for chunk in pcm_bytes.chunks_exact(2) {
            let s = i16::from_le_bytes([chunk[0], chunk[1]]);
            self.scratch.push(f32::from(s) / 32768.0);
        }
        let samples = core::mem::take(&mut self.scratch);
        let res = self.push_f32(&samples);
        self.scratch = samples;
        res
    }
}

impl Drop for AudioPlayer {
    fn drop(&mut self) {
        #[cfg(any(target_os = "macos", target_os = "ios", target_os = "windows"))]
        if !self.raw.is_null() {
            // SAFETY: `self.raw` is owned by `AudioPlayer` and destroyed once in `Drop`.
            unsafe { sillicon_audio_player_destroy(self.raw) };
            self.raw = core::ptr::null_mut();
        }
    }
}

unsafe extern "C" fn collect_decoded_pcm(
    user_ctx: *mut c_void,
    interleaved_f32: *const f32,
    frame_count: u32,
    channels: u32,
    _sample_rate_hz: u32,
    _pts_us: u64,
) {
    if user_ctx.is_null() || interleaved_f32.is_null() || frame_count == 0 || channels == 0 {
        return;
    }
    let total = (frame_count as usize).saturating_mul(channels as usize);
    // SAFETY: Callback is invoked synchronously inside `decode_au` while `&mut Vec<f32>` is pinned via `user_ctx`.
    let dst = unsafe { &mut *(user_ctx as *mut Vec<f32>) };
    // SAFETY: `interleaved_f32` points to `frame_count * channels` initialized floats from C11 codec.
    let slice = unsafe { core::slice::from_raw_parts(interleaved_f32, total) };
    dst.extend_from_slice(slice);
}

/// Safe RAII wrapper over the patent-clean pluggable AAC-ELD-SBR decoder (`AudioToolbox` or OS DLL).
#[derive(Debug)]
pub struct SystemAudioDecoder {
    raw: *mut sillicon_audio_decoder_t,
    vtable: &'static sillicon_audio_decoder_vtable_t,
    pcm_buf: Box<Vec<f32>>,
}

// SAFETY: `SystemAudioDecoder` owns its opaque C handle and pinned callback vector exclusively via `&mut self`.
unsafe impl Send for SystemAudioDecoder {}

impl SystemAudioDecoder {
    pub fn is_available() -> bool {
        #[cfg(any(target_os = "macos", target_os = "ios", target_os = "windows", target_os = "android"))]
        {
            // SAFETY: Queries static/plugin vtable pointer without mutating state.
            let vt_ptr = unsafe { sillicon_audio_system_vtable() };
            !vt_ptr.is_null()
        }
        #[cfg(not(any(
            target_os = "macos",
            target_os = "ios",
            target_os = "windows",
            target_os = "android"
        )))]
        {
            false
        }
    }

    pub fn new(
        asc_bytes: &[u8],
        sample_rate_hz: u32,
        channels: u32,
    ) -> Result<Self, sillicon_status_t> {
        #[cfg(any(target_os = "macos", target_os = "ios", target_os = "windows", target_os = "android"))]
        {
            // SAFETY: Returns static/plugin vtable valid for process lifetime or null.
            let vt_ptr = unsafe { sillicon_audio_system_vtable() };
            if vt_ptr.is_null() {
                return Err(sillicon_status_t::SILLICON_ERR_AUDIO_PLUGIN_MISSING);
            }
            // SAFETY: Non-null vtable pointer lives for `'static`.
            let vtable = unsafe { &*vt_ptr };
            let Some(create_fn) = vtable.create else {
                return Err(sillicon_status_t::SILLICON_ERR_AUDIO_PLUGIN_MISSING);
            };
            let mut pcm_buf = Box::new(Vec::with_capacity(4096));
            let user_ctx = (&raw mut *pcm_buf) as *mut c_void;
            let mut raw: *mut sillicon_audio_decoder_t = core::ptr::null_mut();
            let asc_ptr = if asc_bytes.is_empty() {
                core::ptr::null()
            } else {
                asc_bytes.as_ptr()
            };
            // SAFETY: All pointers remain valid during synchronous `vtable.create`.
            let st = unsafe {
                create_fn(
                    asc_ptr,
                    asc_bytes.len(),
                    sample_rate_hz,
                    channels,
                    Some(collect_decoded_pcm),
                    user_ctx,
                    &raw mut raw,
                )
            };
            if st == sillicon_status_t::SILLICON_OK && !raw.is_null() {
                Ok(Self {
                    raw,
                    vtable,
                    pcm_buf,
                })
            } else {
                Err(st)
            }
        }
        #[cfg(not(any(
            target_os = "macos",
            target_os = "ios",
            target_os = "windows",
            target_os = "android"
        )))]
        {
            let _ = (asc_bytes, sample_rate_hz, channels, collect_decoded_pcm);
            Err(sillicon_status_t::SILLICON_ERR_AUDIO_PLUGIN_MISSING)
        }
    }

    pub fn decode_au(&mut self, au_bytes: &[u8], pts_us: u64) -> Result<Vec<f32>, sillicon_status_t> {
        let Some(decode_fn) = self.vtable.decode_au else {
            return Err(sillicon_status_t::SILLICON_ERR_AUDIO_PLUGIN_MISSING);
        };
        self.pcm_buf.clear();
        // SAFETY: `self.raw` and `au_bytes` stay valid and `collect_decoded_pcm` runs synchronously.
        let st = unsafe { decode_fn(self.raw, au_bytes.as_ptr(), au_bytes.len(), pts_us) };
        if st == sillicon_status_t::SILLICON_OK {
            Ok(core::mem::take(&mut *self.pcm_buf))
        } else {
            Err(st)
        }
    }
}

impl Drop for SystemAudioDecoder {
    fn drop(&mut self) {
        if !self.raw.is_null() {
            if let Some(destroy_fn) = self.vtable.destroy {
                // SAFETY: `self.raw` is destroyed once before `pcm_buf` drops.
                unsafe { destroy_fn(self.raw) };
            }
            self.raw = core::ptr::null_mut();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_hw_caps_succeeds() {
        let caps = probe_local_hardware_caps().expect("C11 hw probe should return SILLICON_OK");
        assert_eq!(caps.abi_version, SILLICON_CODEC_ABI_VERSION);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn synthetic_iosurface_gpu_lease_creates_and_releases() {
        let desc = create_synthetic_gpu_surface(640, 360, 0, 1, core::ptr::null_mut())
            .expect("Apple synthetic IOSurface surface creation");
        assert_eq!(
            desc.backend,
            sillicon_surface_backend_t::SILLICON_SURFACE_BACKEND_APPLE_IOSURFACE
        );
        // SAFETY: `desc.handle.apple_iosurface` is valid when backend is `APPLE_IOSURFACE`.
        let iosurf_id = unsafe { desc.handle.apple_iosurface.iosurface_id };
        assert_ne!(iosurf_id, 0);
        if let Some(release) = desc.release_fn {
            // SAFETY: Releases the retained CVPixelBuffer exactly once.
            unsafe { release(desc.release_ctx, desc.native_token) };
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn audio_player_and_system_decoder_vtable_probe() {
        assert!(SystemAudioDecoder::is_available());
        let mut player = AudioPlayer::new(48_000, 2).expect("AudioPlayer init succeeds");
        let silence_f32 = vec![0.0_f32; 960 * 2];
        player.push_f32(&silence_f32).expect("push_f32 succeeds");
        let silence_i16 = vec![0_u8; 960 * 2 * 2];
        player.push_i16_le(&silence_i16).expect("push_i16_le succeeds");
    }
}
