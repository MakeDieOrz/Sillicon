/*
 * macos_shell.m — Native Borderless NSWindow + CAMetalLayer + ScreenCaptureKit Zero-Copy Metal Renderer
 *
 * Enforces Hard Redline #2:
 * - Binds `CVPixelBufferGetIOSurface(pb)` directly as `id<MTLTexture>` via
 *   `newTextureWithDescriptor:iosurface:plane:` with ZERO GPU -> CPU pixel readback.
 * - Supports live ScreenCaptureKit per-window capture (`SCContentFilter(desktopIndependentWindow:)`)
 *   and explicit `CVPixelBufferRef` / `IOSurfaceID` frame presentation.
 */

#include "sillicon_shell.h"

#if defined(__APPLE__)
#import <AppKit/AppKit.h>
#import <CoreMedia/CoreMedia.h>
#import <CoreVideo/CoreVideo.h>
#import <IOSurface/IOSurface.h>
#import <Metal/Metal.h>
#import <QuartzCore/QuartzCore.h>
#import <ScreenCaptureKit/ScreenCaptureKit.h>
#include <stdlib.h>
#include <string.h>

/* 32-byte aligned uniform block matching MSL exactly */
typedef struct sillicon_metal_uniforms {
    float uv_offset[2];
    float uv_scale[2];
    float corner_radius_px;
    float _pad0;
    float swapchain_size_px[2];
} sillicon_metal_uniforms_t;

static NSString* const kSilliconMetalShaderSrc = @
    "#include <metal_stdlib>\n"
    "using namespace metal;\n"
    "struct UvUniforms {\n"
    "    float2 uv_offset;\n"
    "    float2 uv_scale;\n"
    "    float  corner_radius_px;\n"
    "    float  _pad0;\n"
    "    float2 swapchain_size_px;\n"
    "};\n"
    "struct VsOut {\n"
    "    float4 pos [[position]];\n"
    "    float2 uv;\n"
    "};\n"
    "vertex VsOut vs_quad(uint vid [[vertex_id]], constant UvUniforms& u [[buffer(0)]]) {\n"
    "    const float2 corners[4] = { float2(-1,-1), float2(1,-1), float2(-1,1), float2(1,1) };\n"
    "    const float2 tex[4]     = { float2(0,1),   float2(1,1),  float2(0,0),  float2(1,0) };\n"
    "    VsOut o;\n"
    "    o.pos = float4(corners[vid], 0.0, 1.0);\n"
    "    o.uv  = u.uv_offset + tex[vid] * u.uv_scale;\n"
    "    return o;\n"
    "}\n"
    "fragment float4 fs_uv_crop(VsOut in [[stage_in]],\n"
    "                           texture2d<float> srcTex [[texture(0)]],\n"
    "                           constant UvUniforms& u [[buffer(0)]]) {\n"
    "    constexpr sampler s(mag_filter::linear, min_filter::linear, address::clamp_to_edge);\n"
    "    float4 color = srcTex.sample(s, in.uv);\n"
    "    return float4(color.rgb, 1.0);\n"
    "}\n"
    "fragment float4 fs_uv_crop_nv12(VsOut in [[stage_in]],\n"
    "                                texture2d<float> yTex [[texture(0)]],\n"
    "                                texture2d<float> cbcrTex [[texture(1)]],\n"
    "                                constant UvUniforms& u [[buffer(0)]]) {\n"
    "    constexpr sampler s(mag_filter::linear, min_filter::linear, address::clamp_to_edge);\n"
    "    float  yRaw = yTex.sample(s, in.uv).r;\n"
    "    float  y    = (u._pad0 > 0.5) ? yRaw : ((yRaw - (16.0 / 255.0)) * 1.164383);\n"
    "    float2 cbcr = cbcrTex.sample(s, in.uv).rg - float2(0.5, 0.5);\n"
    "    float  r    = clamp(y + ((u._pad0 > 0.5) ? 1.5748 : 1.792741) * cbcr.y, 0.0, 1.0);\n"
    "    float  g    = clamp(y - ((u._pad0 > 0.5) ? 0.187324 : 0.213249) * cbcr.x - ((u._pad0 > 0.5) ? 0.468124 : 0.532909) * cbcr.y, 0.0, 1.0);\n"
    "    float  b    = clamp(y + ((u._pad0 > 0.5) ? 1.8556 : 2.112402) * cbcr.x, 0.0, 1.0);\n"
    "    return float4(r, g, b, 1.0);\n"
    "}\n";

@interface SilliconCoherenceWindow : NSWindow
@end

@implementation SilliconCoherenceWindow
- (BOOL)canBecomeKeyWindow {
    return YES;
}
- (BOOL)canBecomeMainWindow {
    return YES;
}
@end

@interface SilliconMetalWindowView : NSView
@property(nonatomic, assign) uint64_t windowId;
@property(nonatomic, assign) sillicon_shell_ctx_t* shellCtx;
@property(nonatomic, strong) CAMetalLayer* metalLayer;
@property(nonatomic, strong) NSView* hudContainer;
@property(nonatomic, strong) NSTextField* hudTitleLabel;
@property(nonatomic, strong) NSTextField* hudBodyLabel;
@property(nonatomic, strong) NSButton* closeButton;
@property(nonatomic, assign) bool preferZh;
@property(nonatomic, assign) uint8_t cursorKind;
@end

@interface SilliconLocalWindowCaptureController : NSObject <SCStreamOutput, SCStreamDelegate>
@property(nonatomic, assign) sillicon_shell_ctx_t* shellCtx;
@property(nonatomic, assign) uint64_t targetWindowId;
@property(nonatomic, copy) NSString* windowTitle;
@property(nonatomic, assign) bool preferZh;
@property(nonatomic, strong) SCStream* stream;
@property(nonatomic, strong) dispatch_queue_t captureQueue;
@property(nonatomic, assign) bool receivedLiveFrame;
- (void)startCapture;
- (void)stopCapture;
@end

@interface SilliconWindowDelegate : NSObject <NSWindowDelegate>
@property(nonatomic, assign) sillicon_shell_ctx_t* shellCtx;
@property(nonatomic, assign) uint64_t windowId;
@end

@interface SilliconNativeWindowRecord : NSObject
@property(nonatomic, assign) uint64_t windowId;
@property(nonatomic, assign) uint32_t virtualDisplayId;
@property(nonatomic, assign) sillicon_shell_uv_crop_t uvCrop;
@property(nonatomic, assign) bool fakeMinimized;
@property(nonatomic, assign) bool isPopup;
@property(nonatomic, assign) float imeXNorm;
@property(nonatomic, assign) float imeYNorm;
@property(nonatomic, assign) float imeHNorm;
@property(nonatomic, assign) BOOL imeCaretValid;
@property(nonatomic, strong) SilliconCoherenceWindow* window;
@property(nonatomic, strong) SilliconMetalWindowView* metalView;
@property(nonatomic, strong) SilliconWindowDelegate* windowDelegate;
@end

@implementation SilliconNativeWindowRecord
@end

struct sillicon_shell_ctx {
    sillicon_shell_hittest_cb hittest_cb;
    sillicon_shell_resize_cb  resize_cb;
    sillicon_shell_input_cb   input_cb;
    void*                     user_ctx;
    id<MTLDevice>             device;
    id<MTLCommandQueue>       queue;
    id<MTLRenderPipelineState> pipeline;
    id<MTLRenderPipelineState> pipeline_nv12;
    NSMutableDictionary<NSNumber*, SilliconNativeWindowRecord*>* windows;
    SilliconLocalWindowCaptureController* capture_ctrl;
    bool                      quit_requested;
};

@implementation SilliconWindowDelegate
- (BOOL)windowShouldClose:(NSWindow*)sender {
    (void)sender;
    if (self.shellCtx) {
        SilliconNativeWindowRecord* rec = self.shellCtx->windows[@(self.windowId)];
        if (rec == nil || !rec.isPopup) {
            self.shellCtx->quit_requested = true;
        }
    }
    return YES;
}

- (void)windowDidResignKey:(NSNotification*)notification {
    (void)notification;
    if (self.shellCtx && self.shellCtx->input_cb) {
        self.shellCtx->input_cb(
            self.shellCtx->user_ctx,
            self.windowId,
            SILLICON_INPUT_KEY_UP,
            0.0f, 0.0f, 0, 0.0f, 0.0f, (uint16_t)SILLICON_KEY_RELEASE_ALL_MODIFIERS, NULL);
    }
}

- (void)windowDidResize:(NSNotification*)notification {
    NSWindow* win = notification.object;
    if (self.shellCtx && self.shellCtx->resize_cb && win != nil) {
        NSRect contentRect = win.contentView ? win.contentView.bounds : win.frame;
        if (contentRect.size.width >= 64.0 && contentRect.size.height >= 64.0) {
            self.shellCtx->resize_cb(
                self.shellCtx->user_ctx,
                self.windowId,
                (float)contentRect.size.width,
                (float)contentRect.size.height);
        }
    }
}
@end

static uint16_t sillicon_macos_keycode_to_hid(unsigned short keyCode) {
    switch (keyCode) {
        case 0x00: return 0x04; case 0x0B: return 0x05; case 0x08: return 0x06; case 0x02: return 0x07;
        case 0x0E: return 0x08; case 0x03: return 0x09; case 0x05: return 0x0A; case 0x04: return 0x0B;
        case 0x22: return 0x0C; case 0x26: return 0x0D; case 0x28: return 0x0E; case 0x25: return 0x0F;
        case 0x2E: return 0x10; case 0x2D: return 0x11; case 0x1F: return 0x12; case 0x23: return 0x13;
        case 0x0C: return 0x14; case 0x0F: return 0x15; case 0x01: return 0x16; case 0x11: return 0x17;
        case 0x20: return 0x18; case 0x09: return 0x19; case 0x0D: return 0x1A; case 0x07: return 0x1B;
        case 0x10: return 0x1C; case 0x06: return 0x1D;
        case 0x12: return 0x1E; case 0x13: return 0x1F; case 0x14: return 0x20; case 0x15: return 0x21;
        case 0x17: return 0x22; case 0x16: return 0x23; case 0x1A: return 0x24; case 0x1C: return 0x25;
        case 0x19: return 0x26; case 0x1D: return 0x27;
        case 0x24: return 0x28; case 0x35: return 0x29; case 0x33: return 0x2A; case 0x30: return 0x2B;
        case 0x31: return 0x2C;
        case 0x1B: return 0x2D; case 0x18: return 0x2E; case 0x21: return 0x2F; case 0x1E: return 0x30;
        case 0x2A: return 0x31; case 0x29: return 0x33; case 0x27: return 0x34; case 0x32: return 0x35;
        case 0x2B: return 0x36; case 0x2F: return 0x37; case 0x2C: return 0x38;
        case 0x7A: return 0x3A; case 0x78: return 0x3B; case 0x63: return 0x3C; case 0x76: return 0x3D;
        case 0x60: return 0x3E; case 0x61: return 0x3F; case 0x62: return 0x40; case 0x64: return 0x41;
        case 0x65: return 0x42; case 0x6D: return 0x43; case 0x67: return 0x44; case 0x6F: return 0x45;
        case 0x73: return 0x4A; case 0x74: return 0x4B; case 0x75: return 0x4C;
        case 0x77: return 0x4D; case 0x79: return 0x4E;
        case 0x7C: return 0x4F; case 0x7B: return 0x50; case 0x7D: return 0x51; case 0x7E: return 0x52;
        default: return 0;
    }
}

static bool sillicon_macos_keycode_is_printable(unsigned short keyCode) {
    switch (keyCode) {
        case 0x00 ... 0x09:
        case 0x0B ... 0x23:
        case 0x25 ... 0x2F:
        case 0x31 ... 0x32:
            return keyCode != 0x24 && keyCode != 0x30;
        default:
            return false;
    }
}

static void sillicon_render_iosurface_to_window(
    sillicon_shell_ctx_t* ctx,
    SilliconNativeWindowRecord* rec,
    IOSurfaceRef          surf,
    uint32_t              chroma_format,
    uint32_t              width_px,
    uint32_t              height_px,
    bool                  override_full_uv
) {
    if (ctx == NULL || rec == nil || surf == NULL || width_px == 0 || height_px == 0) {
        return;
    }

    OSType pix_fmt = IOSurfaceGetPixelFormat(surf);
    bool is_nv12 = (chroma_format == 1) ||
                   (pix_fmt == kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange) ||
                   (pix_fmt == kCVPixelFormatType_420YpCbCr8BiPlanarFullRange);
    bool is_full_range = (pix_fmt == kCVPixelFormatType_420YpCbCr8BiPlanarFullRange);

    id<MTLTexture> tex0 = nil;
    id<MTLTexture> tex1 = nil;
    id<MTLRenderPipelineState> activePso = ctx->pipeline;

    if (is_nv12 && ctx->pipeline_nv12 != nil && IOSurfaceGetPlaneCount(surf) >= 2) {
        size_t w0 = IOSurfaceGetWidthOfPlane(surf, 0);
        size_t h0 = IOSurfaceGetHeightOfPlane(surf, 0);
        size_t w1 = IOSurfaceGetWidthOfPlane(surf, 1);
        size_t h1 = IOSurfaceGetHeightOfPlane(surf, 1);
        if (w0 > 0 && h0 > 0 && w1 > 0 && h1 > 0) {
            MTLTextureDescriptor* yDesc =
                [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:MTLPixelFormatR8Unorm
                                                                   width:w0
                                                                  height:h0
                                                               mipmapped:NO];
            yDesc.usage = MTLTextureUsageShaderRead;
            MTLTextureDescriptor* uvDesc =
                [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:MTLPixelFormatRG8Unorm
                                                                   width:w1
                                                                  height:h1
                                                               mipmapped:NO];
            uvDesc.usage = MTLTextureUsageShaderRead;
            tex0 = [ctx->device newTextureWithDescriptor:yDesc iosurface:surf plane:0];
            tex1 = [ctx->device newTextureWithDescriptor:uvDesc iosurface:surf plane:1];
            activePso = ctx->pipeline_nv12;
        }
    }

    if (tex0 == nil) {
        MTLTextureDescriptor* tdesc =
            [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:MTLPixelFormatBGRA8Unorm
                                                               width:width_px
                                                              height:height_px
                                                           mipmapped:NO];
        tdesc.usage = MTLTextureUsageShaderRead;
        tex0 = [ctx->device newTextureWithDescriptor:tdesc iosurface:surf plane:0];
        activePso = ctx->pipeline;
    }
    if (tex0 == nil) {
        return;
    }

    if (rec.metalView && rec.metalView.hudContainer && !rec.metalView.hudContainer.hidden) {
        SilliconMetalWindowView* mv = rec.metalView;
        if ([NSThread isMainThread]) {
            mv.hudContainer.hidden = YES;
        } else {
            dispatch_async(dispatch_get_main_queue(), ^{
                mv.hudContainer.hidden = YES;
            });
        }
    }

    CAMetalLayer* layer = rec.metalView.metalLayer;
    CGFloat scale = rec.window.backingScaleFactor > 0.0 ? rec.window.backingScaleFactor : 2.0;
    layer.contentsScale = scale;
    CGSize boundsSz = rec.metalView.bounds.size;
    if (boundsSz.width > 1.0 && boundsSz.height > 1.0) {
        CGSize targetDrawable = CGSizeMake(boundsSz.width * scale, boundsSz.height * scale);
        if (fabs(layer.drawableSize.width - targetDrawable.width) > 1.0 ||
            fabs(layer.drawableSize.height - targetDrawable.height) > 1.0) {
            layer.drawableSize = targetDrawable;
        }
    }

    id<CAMetalDrawable> drawable = [layer nextDrawable];
    if (drawable == nil) {
        return;
    }

    MTLRenderPassDescriptor* rp = [MTLRenderPassDescriptor renderPassDescriptor];
    rp.colorAttachments[0].texture     = drawable.texture;
    rp.colorAttachments[0].loadAction  = MTLLoadActionClear;
    rp.colorAttachments[0].storeAction = MTLStoreActionStore;
    rp.colorAttachments[0].clearColor  = MTLClearColorMake(0.08, 0.10, 0.14, 1.0);

    sillicon_metal_uniforms_t u;
    if (override_full_uv) {
        u.uv_offset[0] = 0.0f;
        u.uv_offset[1] = 0.0f;
        u.uv_scale[0]  = 1.0f;
        u.uv_scale[1]  = 1.0f;
    } else {
        u.uv_offset[0] = rec.uvCrop.u_min;
        u.uv_offset[1] = rec.uvCrop.v_min;
        u.uv_scale[0]  = rec.uvCrop.u_max - rec.uvCrop.u_min;
        u.uv_scale[1]  = rec.uvCrop.v_max - rec.uvCrop.v_min;
    }
    u.corner_radius_px     = rec.uvCrop.corner_radius_px;
    u._pad0                = is_full_range ? 1.0f : 0.0f;
    u.swapchain_size_px[0] = (float)drawable.texture.width;
    u.swapchain_size_px[1] = (float)drawable.texture.height;

    id<MTLCommandBuffer> cmd = [ctx->queue commandBuffer];
    id<MTLRenderCommandEncoder> enc = [cmd renderCommandEncoderWithDescriptor:rp];
    [enc setRenderPipelineState:activePso];
    [enc setVertexBytes:&u length:sizeof(u) atIndex:0];
    [enc setFragmentBytes:&u length:sizeof(u) atIndex:0];
    [enc setFragmentTexture:tex0 atIndex:0];
    if (tex1 != nil) {
        [enc setFragmentTexture:tex1 atIndex:1];
    }
    [enc drawPrimitives:MTLPrimitiveTypeTriangleStrip vertexStart:0 vertexCount:4];
    [enc endEncoding];
    [cmd presentDrawable:drawable];
    [cmd commit];
}

@implementation SilliconMetalWindowView {
    NSEventModifierFlags _lastModifierFlags;
    bool _shortcutKeySent[256];
}
- (instancetype)initWithFrame:(NSRect)frameRect device:(id<MTLDevice>)device {
    self = [super initWithFrame:frameRect];
    if (self) {
        self.wantsLayer = YES;
        CAMetalLayer* layer = [CAMetalLayer layer];
        layer.device          = device;
        layer.pixelFormat     = MTLPixelFormatBGRA8Unorm;
        layer.framebufferOnly = YES;
        layer.backgroundColor = CGColorCreateGenericRGB(0.08, 0.10, 0.14, 1.0);
        self.layer            = layer;
        self.metalLayer       = layer;
        [self registerForDraggedTypes:@[NSPasteboardTypeFileURL]];
        [self setupFallbackHud:frameRect];
    }
    return self;
}

- (NSDragOperation)draggingEntered:(id<NSDraggingInfo>)sender {
    if (!self.shellCtx) {
        return NSDragOperationNone;
    }
    NSPasteboard* pb = [sender draggingPasteboard];
    NSDictionary* opts = @{NSPasteboardURLReadingFileURLsOnlyKey: @YES};
    if ([pb canReadObjectForClasses:@[[NSURL class]] options:opts]) {
        return NSDragOperationCopy;
    }
    return NSDragOperationNone;
}

- (BOOL)performDragOperation:(id<NSDraggingInfo>)sender {
    if (!self.shellCtx || !self.shellCtx->input_cb) {
        return NO;
    }
    NSPasteboard* pb = [sender draggingPasteboard];
    NSDictionary* opts = @{NSPasteboardURLReadingFileURLsOnlyKey: @YES};
    NSArray<NSURL*>* urls = [pb readObjectsForClasses:@[[NSURL class]] options:opts];
    if (urls.count == 0) {
        return NO;
    }
    for (NSURL* url in urls) {
        const char* utf8 = url.path.UTF8String;
        if (utf8 != NULL && utf8[0] != '\0') {
            self.shellCtx->input_cb(
                self.shellCtx->user_ctx,
                self.windowId,
                SILLICON_INPUT_FILE_DROP,
                0.5f,
                0.5f,
                0,
                0.0f,
                0.0f,
                0,
                utf8);
        }
    }
    return YES;
}

- (void)setupFallbackHud:(NSRect)frameRect {
    NSButton* closeBtn = [[NSButton alloc] initWithFrame:NSMakeRect(12, 12, 22, 22)];
    closeBtn.bezelStyle = NSBezelStyleCircular;
    closeBtn.title = @"×";
    closeBtn.target = self;
    closeBtn.action = @selector(onCloseClicked:);
    closeBtn.toolTip = @"Close Window (Esc / Cmd+W)";
    [self addSubview:closeBtn];
    self.closeButton = closeBtn;

    NSView* hud = [[NSView alloc] initWithFrame:NSMakeRect(40, 80, frameRect.size.width - 80, frameRect.size.height - 160)];
    hud.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    hud.wantsLayer = YES;
    hud.layer.backgroundColor = CGColorCreateGenericRGB(0.11, 0.14, 0.20, 0.92);
    hud.layer.cornerRadius = 12.0;

    NSTextField* titleLbl = [NSTextField labelWithString:@"Sillicon Zero-Copy Window"];
    titleLbl.frame = NSMakeRect(24, 36, hud.bounds.size.width - 48, 28);
    titleLbl.autoresizingMask = NSViewWidthSizable;
    titleLbl.font = [NSFont systemFontOfSize:17 weight:NSFontWeightSemibold];
    titleLbl.textColor = [NSColor whiteColor];
    titleLbl.alignment = NSTextAlignmentCenter;
    [hud addSubview:titleLbl];
    self.hudTitleLabel = titleLbl;

    NSTextField* bodyLbl = [NSTextField wrappingLabelWithString:@"Connecting ScreenCaptureKit zero-copy stream..."];
    bodyLbl.frame = NSMakeRect(36, 76, hud.bounds.size.width - 72, 74);
    bodyLbl.autoresizingMask = NSViewWidthSizable;
    bodyLbl.font = [NSFont systemFontOfSize:13];
    bodyLbl.textColor = [NSColor colorWithWhite:0.82 alpha:1.0];
    bodyLbl.alignment = NSTextAlignmentCenter;
    [hud addSubview:bodyLbl];
    self.hudBodyLabel = bodyLbl;

    NSButton* permBtn = [[NSButton alloc] initWithFrame:NSMakeRect((hud.bounds.size.width - 280) * 0.5, 166, 175, 32)];
    permBtn.bezelStyle = NSBezelStyleRounded;
    permBtn.title = @"打开屏幕录制设置";
    permBtn.target = self;
    permBtn.action = @selector(onOpenScreenPrivacyClicked:);
    permBtn.autoresizingMask = NSViewMinXMargin | NSViewMaxXMargin;
    [hud addSubview:permBtn];

    NSButton* retryBtn = [[NSButton alloc] initWithFrame:NSMakeRect((hud.bounds.size.width - 280) * 0.5 + 185, 166, 95, 32)];
    retryBtn.bezelStyle = NSBezelStyleRounded;
    retryBtn.title = @"重试采集";
    retryBtn.target = self;
    retryBtn.action = @selector(onRetryCaptureClicked:);
    retryBtn.autoresizingMask = NSViewMinXMargin | NSViewMaxXMargin;
    [hud addSubview:retryBtn];

    [self addSubview:hud];
    self.hudContainer = hud;
}

- (void)onCloseClicked:(id)sender {
    (void)sender;
    if (self.shellCtx) {
        self.shellCtx->quit_requested = true;
    }
}

- (void)onOpenScreenPrivacyClicked:(id)sender {
    (void)sender;
    NSURL* url = [NSURL URLWithString:@"x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"];
    [[NSWorkspace sharedWorkspace] openURL:url];
}

- (void)onRetryCaptureClicked:(id)sender {
    (void)sender;
    if (self.shellCtx && self.shellCtx->capture_ctrl) {
        [self.shellCtx->capture_ctrl startCapture];
    }
}

- (BOOL)isFlipped {
    return YES;
}

- (BOOL)acceptsFirstResponder {
    return YES;
}

- (NSCursor*)activeNSCursor {
    switch (self.cursorKind) {
        case 1: return [NSCursor IBeamCursor];
        case 2: return [NSCursor pointingHandCursor];
        case 3: return [NSCursor crosshairCursor];
        case 4: return [NSCursor resizeLeftRightCursor];
        case 5: return [NSCursor resizeUpDownCursor];
        case 6: return [NSCursor openHandCursor];
        case 7: return [NSCursor closedHandCursor];
        case 8: return [NSCursor operationNotAllowedCursor];
        default: return [NSCursor arrowCursor];
    }
}

- (void)resetCursorRects {
    [self addCursorRect:self.bounds cursor:[self activeNSCursor]];
}

- (void)updateTrackingAreas {
    [super updateTrackingAreas];
    for (NSTrackingArea* area in self.trackingAreas) {
        [self removeTrackingArea:area];
    }
    NSTrackingArea* ta = [[NSTrackingArea alloc]
        initWithRect:self.bounds
             options:(NSTrackingMouseMoved | NSTrackingActiveAlways | NSTrackingInVisibleRect)
               owner:self
            userInfo:nil];
    [self addTrackingArea:ta];
}

- (void)emitPointerKind:(int32_t)kind event:(NSEvent*)event button:(uint8_t)button {
    if (!self.shellCtx || !self.shellCtx->input_cb) return;
    NSPoint pt = [self convertPoint:event.locationInWindow fromView:nil];
    NSRect b = self.bounds;
    float nx = (b.size.width > 1.0) ? (float)fmax(0.0, fmin(1.0, pt.x / b.size.width)) : 0.5f;
    float ny = (b.size.height > 1.0) ? (float)fmax(0.0, fmin(1.0, pt.y / b.size.height)) : 0.5f;
    float scrollX = 0.0f;
    float scrollY = 0.0f;
    if (kind == SILLICON_INPUT_SCROLL && event.type == NSEventTypeScrollWheel) {
        const float scale = event.hasPreciseScrollingDeltas ? 1.0f : 12.0f;
        scrollX = (float)event.scrollingDeltaX * scale;
        scrollY = (float)event.scrollingDeltaY * scale;
    }
    self.shellCtx->input_cb(
        self.shellCtx->user_ctx,
        self.windowId,
        kind,
        nx,
        ny,
        button,
        scrollX,
        scrollY,
        0,
        NULL);
}

- (void)keyDown:(NSEvent*)event {
    if ((event.modifierFlags & (NSEventModifierFlagCommand | NSEventModifierFlagOption)) ==
            (NSEventModifierFlagCommand | NSEventModifierFlagOption) &&
        [[event.charactersIgnoringModifiers lowercaseString] isEqualToString:@"w"]) {
        if (self.shellCtx) {
            self.shellCtx->quit_requested = true;
        }
        return;
    }
    if ((event.modifierFlags & (NSEventModifierFlagControl | NSEventModifierFlagOption)) ==
            (NSEventModifierFlagControl | NSEventModifierFlagOption) &&
        [[event.charactersIgnoringModifiers lowercaseString] isEqualToString:@"m"]) {
        if (self.shellCtx && self.shellCtx->input_cb) {
            self.shellCtx->input_cb(
                self.shellCtx->user_ctx, self.windowId, SILLICON_INPUT_MENU_REQUEST,
                0.0f, 0.0f, 0, 0.0f, 0.0f, 0, NULL);
        }
        return;
    }
    if (!self.shellCtx || !self.shellCtx->input_cb) {
        return;
    }
    uint16_t hid = sillicon_macos_keycode_to_hid(event.keyCode);
    BOOL hasModifierShortcut =
        (event.modifierFlags & (NSEventModifierFlagCommand | NSEventModifierFlagControl | NSEventModifierFlagOption)) != 0;
    BOOL isPrintable = sillicon_macos_keycode_is_printable(event.keyCode);
    if (isPrintable && !hasModifierShortcut) {
        NSString* chars = event.characters;
        if (chars.length > 0) {
            const char* utf8 = [chars UTF8String];
            if (utf8 && utf8[0] != '\0') {
                self.shellCtx->input_cb(
                    self.shellCtx->user_ctx, self.windowId, SILLICON_INPUT_UNICODE_TEXT,
                    0.0f, 0.0f, 0, 0.0f, 0.0f, 0, utf8);
            }
        }
    } else if (hid != 0) {
        if (isPrintable) {
            _shortcutKeySent[event.keyCode & 0xFF] = true;
        }
        self.shellCtx->input_cb(
            self.shellCtx->user_ctx, self.windowId, SILLICON_INPUT_KEY_DOWN,
            0.0f, 0.0f, 0, 0.0f, 0.0f, hid, NULL);
    }
}

- (void)keyUp:(NSEvent*)event {
    if (!self.shellCtx || !self.shellCtx->input_cb) {
        return;
    }
    uint16_t hid = sillicon_macos_keycode_to_hid(event.keyCode);
    BOOL isPrintable = sillicon_macos_keycode_is_printable(event.keyCode);
    if (isPrintable) {
        if (_shortcutKeySent[event.keyCode & 0xFF]) {
            _shortcutKeySent[event.keyCode & 0xFF] = false;
            if (hid != 0) {
                self.shellCtx->input_cb(
                    self.shellCtx->user_ctx, self.windowId, SILLICON_INPUT_KEY_UP,
                    0.0f, 0.0f, 0, 0.0f, 0.0f, hid, NULL);
            }
        }
    } else if (hid != 0) {
        self.shellCtx->input_cb(
            self.shellCtx->user_ctx, self.windowId, SILLICON_INPUT_KEY_UP,
            0.0f, 0.0f, 0, 0.0f, 0.0f, hid, NULL);
    }
}

- (void)flagsChanged:(NSEvent*)event {
    if (!self.shellCtx || !self.shellCtx->input_cb) {
        _lastModifierFlags = event.modifierFlags;
        return;
    }
    NSEventModifierFlags cur = event.modifierFlags;
    NSEventModifierFlags prev = _lastModifierFlags;
    _lastModifierFlags = cur;

    struct {
        NSEventModifierFlags mask;
        uint16_t hid;
    } mods[4] = {
        {NSEventModifierFlagControl, 0xE0},
        {NSEventModifierFlagShift,   0xE1},
        {NSEventModifierFlagOption,  0xE2},
        {NSEventModifierFlagCommand, 0xE3},
    };
    for (int i = 0; i < 4; ++i) {
        BOOL wasDown = (prev & mods[i].mask) != 0;
        BOOL isDown  = (cur & mods[i].mask) != 0;
        if (wasDown != isDown) {
            self.shellCtx->input_cb(
                self.shellCtx->user_ctx,
                self.windowId,
                isDown ? SILLICON_INPUT_KEY_DOWN : SILLICON_INPUT_KEY_UP,
                0.0f, 0.0f, 0, 0.0f, 0.0f, mods[i].hid, NULL);
        }
    }
}

- (void)mouseMoved:(NSEvent*)event {
    [self emitPointerKind:SILLICON_INPUT_MOUSE_MOVE event:event button:0];
}

- (void)mouseDragged:(NSEvent*)event {
    [self emitPointerKind:SILLICON_INPUT_MOUSE_MOVE event:event button:1];
}

- (void)mouseDown:(NSEvent*)event {
    NSPoint pt = [self convertPoint:event.locationInWindow fromView:nil];
    BOOL isBorderless = self.window && (self.window.styleMask & NSWindowStyleMaskTitled) == 0;
    if (isBorderless) {
        if (self.shellCtx && self.shellCtx->hittest_cb) {
            NSRect b   = self.bounds;
            int32_t zone = self.shellCtx->hittest_cb(
                self.shellCtx->user_ctx,
                self.windowId,
                (float)b.size.width,
                (float)b.size.height,
                (float)pt.x,
                (float)pt.y);
            if (zone == 2) {
                [self.window performWindowDragWithEvent:event];
                return;
            }
        } else if (pt.y <= 52.0) {
            [self.window performWindowDragWithEvent:event];
            return;
        }
    }
    [self emitPointerKind:SILLICON_INPUT_MOUSE_DOWN event:event button:1];
}

- (void)mouseUp:(NSEvent*)event {
    [self emitPointerKind:SILLICON_INPUT_MOUSE_UP event:event button:1];
}

- (void)rightMouseDown:(NSEvent*)event {
    [self emitPointerKind:SILLICON_INPUT_MOUSE_DOWN event:event button:2];
}

- (void)rightMouseDragged:(NSEvent*)event {
    [self emitPointerKind:SILLICON_INPUT_MOUSE_MOVE event:event button:2];
}

- (void)rightMouseUp:(NSEvent*)event {
    [self emitPointerKind:SILLICON_INPUT_MOUSE_UP event:event button:2];
}

- (void)otherMouseDown:(NSEvent*)event {
    [self emitPointerKind:SILLICON_INPUT_MOUSE_DOWN event:event button:3];
}

- (void)otherMouseDragged:(NSEvent*)event {
    [self emitPointerKind:SILLICON_INPUT_MOUSE_MOVE event:event button:4];
}

- (void)otherMouseUp:(NSEvent*)event {
    [self emitPointerKind:SILLICON_INPUT_MOUSE_UP event:event button:3];
}

- (void)scrollWheel:(NSEvent*)event {
    [self emitPointerKind:SILLICON_INPUT_SCROLL event:event button:0];
}
@end

@implementation SilliconLocalWindowCaptureController
- (instancetype)initWithCtx:(sillicon_shell_ctx_t*)ctx
                   windowId:(uint64_t)wid
                      title:(NSString*)title
                   preferZh:(bool)preferZh {
    self = [super init];
    if (self) {
        _shellCtx       = ctx;
        _targetWindowId = wid;
        _windowTitle    = [title copy];
        _preferZh       = preferZh;
        _captureQueue   = dispatch_queue_create("io.github.makedieorz.sillicon.sck", DISPATCH_QUEUE_SERIAL);
    }
    return self;
}

- (void)updateHudStatus:(NSString*)msg {
    sillicon_shell_ctx_t* ctx = self.shellCtx;
    uint64_t wid = self.targetWindowId;
    dispatch_async(dispatch_get_main_queue(), ^{
        if (!ctx || !ctx->windows) return;
        SilliconNativeWindowRecord* rec = ctx->windows[@(wid)];
        if (rec && rec.metalView && rec.metalView.hudBodyLabel) {
            rec.metalView.hudBodyLabel.stringValue = msg;
        }
    });
}

- (void)hideHudOnLiveFrame {
    if (self.receivedLiveFrame) return;
    self.receivedLiveFrame = true;
    sillicon_shell_ctx_t* ctx = self.shellCtx;
    uint64_t wid = self.targetWindowId;
    dispatch_async(dispatch_get_main_queue(), ^{
        if (!ctx || !ctx->windows) return;
        SilliconNativeWindowRecord* rec = ctx->windows[@(wid)];
        if (rec && rec.metalView && rec.metalView.hudContainer) {
            rec.metalView.hudContainer.hidden = YES;
        }
    });
}

- (void)startCapture {
    [self stopCapture];
    SilliconLocalWindowCaptureController* __weak weakSelf = self;

    [SCShareableContent getShareableContentExcludingDesktopWindows:YES
                                              onScreenWindowsOnly:NO
                                                completionHandler:^(SCShareableContent* _Nullable content, NSError* _Nullable error) {
        SilliconLocalWindowCaptureController* __strong strongSelf = weakSelf;
        if (!strongSelf || !strongSelf.shellCtx) return;

        if (error != nil || content == nil) {
            NSString* msg = strongSelf.preferZh
                ? [NSString stringWithFormat:@"需要 macOS「屏幕录制」权限才能实时零拷贝显示「%@」\n请点击下方按钮前往系统设置勾选 Sillicon 后点击重试。", strongSelf.windowTitle ?: @"目标窗口"]
                : [NSString stringWithFormat:@"Screen Recording permission is required to stream '%@'.\nEnable Sillicon in System Settings and click Retry.", strongSelf.windowTitle ?: @"Target Window"];
            [strongSelf updateHudStatus:msg];
            return;
        }

        SCWindow* targetWin = nil;
        for (SCWindow* w in content.windows) {
            if ((uint64_t)w.windowID == strongSelf.targetWindowId) {
                targetWin = w;
                break;
            }
        }
        if (targetWin == nil) {
            NSString* msg = strongSelf.preferZh
                ? [NSString stringWithFormat:@"未找到窗口 ID=%llu（可能已被关闭），请回到主控台点击「刷新窗口列表」。", strongSelf.targetWindowId]
                : [NSString stringWithFormat:@"Window ID=%llu was not found (it may have closed). Refresh windows in Sillicon Hub.", strongSelf.targetWindowId];
            [strongSelf updateHudStatus:msg];
            return;
        }

        SCContentFilter* filter = [[SCContentFilter alloc] initWithDesktopIndependentWindow:targetWin];
        SCStreamConfiguration* cfg = [[SCStreamConfiguration alloc] init];
        CGFloat scale = 2.0;
        size_t w_px = (size_t)MAX(targetWin.frame.size.width * scale, 320.0);
        size_t h_px = (size_t)MAX(targetWin.frame.size.height * scale, 200.0);
        cfg.width                = w_px;
        cfg.height               = h_px;
        cfg.pixelFormat          = kCVPixelFormatType_32BGRA;
        cfg.showsCursor          = YES;
        cfg.minimumFrameInterval = CMTimeMake(1, 60);

        SCStream* stream = [[SCStream alloc] initWithFilter:filter configuration:cfg delegate:strongSelf];
        NSError* addErr = nil;
        BOOL ok = [stream addStreamOutput:strongSelf
                                     type:SCStreamOutputTypeScreen
                       sampleHandlerQueue:strongSelf.captureQueue
                                    error:&addErr];
        if (!ok || addErr != nil) {
            [strongSelf updateHudStatus:addErr ? addErr.localizedDescription : @"Failed to attach SCStreamOutput"];
            return;
        }

        strongSelf.stream = stream;
        [stream startCaptureWithCompletionHandler:^(NSError* _Nullable startErr) {
            if (startErr != nil) {
                NSString* msg = strongSelf.preferZh
                    ? [NSString stringWithFormat:@"启动采集失败：%@\n请确认已在「屏幕录制」权限中勾选 Sillicon。", startErr.localizedDescription]
                    : [NSString stringWithFormat:@"Capture failed: %@", startErr.localizedDescription];
                [strongSelf updateHudStatus:msg];
            }
        }];
    }];
}

- (void)stopCapture {
    if (self.stream != nil) {
        [self.stream stopCaptureWithCompletionHandler:^(NSError* _Nullable error) {
            (void)error;
        }];
        self.stream = nil;
    }
}

- (void)stream:(SCStream*)stream
didOutputSampleBuffer:(CMSampleBufferRef)sampleBuffer
        ofType:(SCStreamOutputType)type {
    (void)stream;
    if (type != SCStreamOutputTypeScreen || !self.shellCtx) {
        return;
    }
    CVImageBufferRef pb = CMSampleBufferGetImageBuffer(sampleBuffer);
    if (pb == NULL) {
        return;
    }
    IOSurfaceRef surf = CVPixelBufferGetIOSurface(pb);
    if (surf == NULL) {
        return;
    }

    uint32_t w = (uint32_t)CVPixelBufferGetWidth(pb);
    uint32_t h = (uint32_t)CVPixelBufferGetHeight(pb);
    CFRetain(surf);

    sillicon_shell_ctx_t* ctx = self.shellCtx;
    uint64_t wid = self.targetWindowId;
    [self hideHudOnLiveFrame];

    dispatch_async(dispatch_get_main_queue(), ^{
        if (ctx && ctx->windows) {
            SilliconNativeWindowRecord* rec = ctx->windows[@(wid)];
            if (rec != nil && !rec.fakeMinimized) {
                sillicon_render_iosurface_to_window(ctx, rec, surf, 4, w, h, true);
            }
        }
        CFRelease(surf);
    });
}

- (void)stream:(SCStream*)stream didStopWithError:(NSError*)error {
    (void)stream;
    if (error != nil) {
        [self updateHudStatus:error.localizedDescription];
    }
}
@end

sillicon_shell_ctx_t* sillicon_shell_create(
    sillicon_shell_hittest_cb hittest_cb,
    sillicon_shell_resize_cb  resize_cb,
    void*                     user_ctx
) {
    id<MTLDevice> dev = MTLCreateSystemDefaultDevice();
    if (dev == nil) {
        return NULL;
    }
    NSError* err = nil;
    id<MTLLibrary> lib = [dev newLibraryWithSource:kSilliconMetalShaderSrc options:nil error:&err];
    if (lib == nil) {
        return NULL;
    }
    id<MTLFunction> vs = [lib newFunctionWithName:@"vs_quad"];
    id<MTLFunction> fs = [lib newFunctionWithName:@"fs_uv_crop"];
    id<MTLFunction> fsNv12 = [lib newFunctionWithName:@"fs_uv_crop_nv12"];
    MTLRenderPipelineDescriptor* pdesc = [[MTLRenderPipelineDescriptor alloc] init];
    pdesc.vertexFunction   = vs;
    pdesc.fragmentFunction = fs;
    pdesc.colorAttachments[0].pixelFormat = MTLPixelFormatBGRA8Unorm;
    id<MTLRenderPipelineState> pso = [dev newRenderPipelineStateWithDescriptor:pdesc error:&err];
    if (pso == nil) {
        return NULL;
    }

    pdesc.fragmentFunction = fsNv12;
    id<MTLRenderPipelineState> psoNv12 = [dev newRenderPipelineStateWithDescriptor:pdesc error:&err];

    sillicon_shell_ctx_t* ctx = (sillicon_shell_ctx_t*)calloc(1, sizeof(*ctx));
    if (ctx == NULL) {
        return NULL;
    }
    ctx->hittest_cb    = hittest_cb;
    ctx->resize_cb     = resize_cb;
    ctx->user_ctx      = user_ctx;
    ctx->device        = dev;
    ctx->queue         = [dev newCommandQueue];
    ctx->pipeline      = pso;
    ctx->pipeline_nv12 = psoNv12;
    ctx->windows       = [[NSMutableDictionary alloc] init];
    return ctx;
}

void sillicon_shell_set_input_callback(
    sillicon_shell_ctx_t*   ctx,
    sillicon_shell_input_cb input_cb
) {
    if (ctx != NULL) {
        ctx->input_cb = input_cb;
    }
}

void sillicon_shell_destroy(sillicon_shell_ctx_t* ctx) {
    if (ctx == NULL) {
        return;
    }
    if (ctx->capture_ctrl != nil) {
        [ctx->capture_ctrl stopCapture];
        ctx->capture_ctrl.shellCtx = NULL;
        ctx->capture_ctrl = nil;
    }
    for (NSNumber* key in [ctx->windows allKeys]) {
        SilliconNativeWindowRecord* rec = ctx->windows[key];
        rec.window.delegate = nil;
        [rec.window close];
    }
    [ctx->windows removeAllObjects];
    ctx->windows       = nil;
    ctx->pipeline_nv12 = nil;
    ctx->pipeline      = nil;
    ctx->queue         = nil;
    ctx->device   = nil;
    free(ctx);
}

void* sillicon_shell_gpu_device(sillicon_shell_ctx_t* ctx) {
    return ctx ? (__bridge void*)ctx->device : NULL;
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
    (void)app_user_model_id_utf8;
    (void)parent_window_id;
    if (ctx == NULL || bounds_pt == NULL || uv_crop == NULL) {
        return -1;
    }

    NSApplication* app = [NSApplication sharedApplication];
    if (app == nil) {
        return 0;
    }
    static BOOL s_finishedLaunching = NO;
    if (app.activationPolicy == NSApplicationActivationPolicyProhibited) {
        [app setActivationPolicy:NSApplicationActivationPolicyRegular];
    }
    if ([NSThread isMainThread] && !s_finishedLaunching && ![app isRunning]) {
        [app finishLaunching];
        s_finishedLaunching = YES;
    }

    NSNumber* key = @(window_id);
    SilliconNativeWindowRecord* rec = ctx->windows[key];
    NSRect frame = NSMakeRect(bounds_pt->x, bounds_pt->y, bounds_pt->width, bounds_pt->height);
    if (is_overflow_popup) {
        CGFloat primaryH = NSScreen.screens.firstObject
            ? NSScreen.screens.firstObject.frame.size.height
            : 1080.0;
        frame.origin.y = primaryH - (bounds_pt->y + bounds_pt->height);
    }
    NSString* titleStr = title_utf8 ? [NSString stringWithUTF8String:title_utf8] : @"Sillicon";

    if (rec == nil) {
        NSWindowStyleMask style = is_overflow_popup
            ? (NSWindowStyleMaskBorderless | NSWindowStyleMaskResizable)
            : (NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
               NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable);
        SilliconCoherenceWindow* win = [[SilliconCoherenceWindow alloc]
            initWithContentRect:frame
                      styleMask:style
                        backing:NSBackingStoreBuffered
                          defer:NO];
        win.appearance      = [NSAppearance appearanceNamed:NSAppearanceNameDarkAqua];
        if (is_overflow_popup) {
            win.opaque          = NO;
            win.backgroundColor = [NSColor clearColor];
            win.level           = NSPopUpMenuWindowLevel;
        } else {
            win.opaque          = YES;
            win.backgroundColor = [NSColor colorWithRed:0.08 green:0.10 blue:0.14 alpha:1.0];
        }
        win.hasShadow       = YES;
        win.title = titleStr;

        SilliconMetalWindowView* view =
            [[SilliconMetalWindowView alloc] initWithFrame:NSMakeRect(0, 0, frame.size.width, frame.size.height)
                                                    device:ctx->device];
        view.windowId = window_id;
        view.shellCtx = ctx;
        view.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
        view.layer.cornerRadius = is_overflow_popup ? uv_crop->corner_radius_px : 0.0;
        view.layer.masksToBounds = YES;
        if (is_overflow_popup) {
            if (view.closeButton) view.closeButton.hidden = YES;
            if (view.hudContainer) view.hudContainer.hidden = YES;
        } else if (view.closeButton) {
            view.closeButton.hidden = YES;
        }
        view.hudTitleLabel.stringValue = titleStr;
        win.contentView = view;
        [win makeFirstResponder:view];

        SilliconWindowDelegate* wdel = [[SilliconWindowDelegate alloc] init];
        wdel.shellCtx = ctx;
        wdel.windowId = window_id;
        win.delegate  = wdel;

        rec = [[SilliconNativeWindowRecord alloc] init];
        rec.windowId       = window_id;
        rec.window         = win;
        rec.metalView      = view;
        rec.windowDelegate = wdel;
        ctx->windows[key] = rec;
    } else {
        [rec.window setFrame:frame display:YES];
        rec.window.title = titleStr;
        rec.metalView.hudTitleLabel.stringValue = titleStr;
    }

    rec.uvCrop        = *uv_crop;
    rec.fakeMinimized = fake_minimized_keepalive;
    rec.isPopup       = is_overflow_popup;

    if (fake_minimized_keepalive) {
        [rec.window orderOut:nil];
    } else if (is_overflow_popup) {
        [rec.window orderFrontRegardless];
    } else {
        [rec.window makeKeyAndOrderFront:nil];
        [app activateIgnoringOtherApps:YES];
    }
    return 0;
}

int32_t sillicon_shell_close_window(sillicon_shell_ctx_t* ctx, uint64_t window_id) {
    if (ctx == NULL) {
        return -1;
    }
    NSNumber* key = @(window_id);
    SilliconNativeWindowRecord* rec = ctx->windows[key];
    if (rec != nil) {
        rec.window.delegate = nil;
        [rec.window close];
        [ctx->windows removeObjectForKey:key];
    }
    return 0;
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
    if (ctx == NULL || backend_kind != 2) {
        return -1;
    }

    IOSurfaceRef surf = NULL;
    bool needs_cf_release = false;

    if (cv_pixel_buffer_ref != NULL) {
        surf = CVPixelBufferGetIOSurface((CVPixelBufferRef)cv_pixel_buffer_ref);
    }
    if (surf == NULL && native_handle_or_iosurface_id != 0) {
        surf = IOSurfaceLookup((IOSurfaceID)native_handle_or_iosurface_id);
        needs_cf_release = (surf != NULL);
    }
    if (surf == NULL) {
        return -2;
    }

    for (NSNumber* key in ctx->windows) {
        SilliconNativeWindowRecord* rec = ctx->windows[key];
        if (rec.fakeMinimized || rec.virtualDisplayId != virtual_display_id) {
            continue;
        }
        sillicon_render_iosurface_to_window(ctx, rec, surf, chroma_format, width_px, height_px, false);
    }

    if (needs_cf_release) {
        CFRelease(surf);
    }
    return 0;
}

int32_t sillicon_shell_attach_local_window_capture(
    sillicon_shell_ctx_t* ctx,
    uint64_t              target_cg_window_id,
    const char*           title_utf8,
    bool                  prefer_zh
) {
    if (ctx == NULL || target_cg_window_id == 0) {
        return -1;
    }
    NSString* titleStr = title_utf8 ? [NSString stringWithUTF8String:title_utf8] : @"Sillicon";
    SilliconNativeWindowRecord* rec = ctx->windows[@(target_cg_window_id)];
    if (rec != nil && rec.metalView != nil) {
        rec.metalView.preferZh = prefer_zh;
        if (prefer_zh) {
            rec.metalView.hudBodyLabel.stringValue =
                @"正在启动 ScreenCaptureKit 零拷贝窗口采集…\n如果长时间未出现画面，请点击下方「打开屏幕录制设置」勾选 Sillicon。";
        } else {
            rec.metalView.hudBodyLabel.stringValue =
                @"Starting ScreenCaptureKit zero-copy window capture...";
        }
    }
    SilliconLocalWindowCaptureController* ctrl =
        [[SilliconLocalWindowCaptureController alloc] initWithCtx:ctx
                                                windowId:target_cg_window_id
                                                   title:titleStr
                                                preferZh:prefer_zh];
    ctx->capture_ctrl = ctrl;
    [ctrl startCapture];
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
    SilliconNativeWindowRecord* rec = ctx->windows[@(window_id)];
    if (rec == nil) {
        return -2;
    }
    NSString* titleStr = [NSString stringWithUTF8String:title_utf8];
    if (titleStr != nil) {
        dispatch_async(dispatch_get_main_queue(), ^{
            rec.window.title = titleStr;
            if (rec.metalView && rec.metalView.hudTitleLabel) {
                rec.metalView.hudTitleLabel.stringValue = titleStr;
            }
        });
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
    SilliconNativeWindowRecord* rec = ctx->windows[@(window_id)];
    if (rec == nil || rec.metalView == nil) {
        return -2;
    }
    if (rec.metalView.cursorKind != cursor_kind) {
        rec.metalView.cursorKind = cursor_kind;
        [rec.window invalidateCursorRectsForView:rec.metalView];
        if (rec.window.isKeyWindow) {
            NSPoint mouseScreen = [NSEvent mouseLocation];
            NSPoint mouseWin = [rec.window convertPointFromScreen:mouseScreen];
            NSPoint mouseView = [rec.metalView convertPoint:mouseWin fromView:nil];
            if (NSPointInRect(mouseView, rec.metalView.bounds)) {
                [[rec.metalView activeNSCursor] set];
            }
        }
    }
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
    if (ctx == NULL || backend_kind != 2) {
        return -1;
    }

    SilliconNativeWindowRecord* rec = ctx->windows[@(window_id)];
    if (rec == nil || rec.fakeMinimized) {
        return -3;
    }

    IOSurfaceRef surf = NULL;
    bool needs_cf_release = false;

    if (cv_pixel_buffer_ref != NULL) {
        surf = CVPixelBufferGetIOSurface((CVPixelBufferRef)cv_pixel_buffer_ref);
    }
    if (surf == NULL && native_handle_or_iosurface_id != 0) {
        surf = IOSurfaceLookup((IOSurfaceID)native_handle_or_iosurface_id);
        needs_cf_release = (surf != NULL);
    }
    if (surf == NULL) {
        return -2;
    }

    sillicon_render_iosurface_to_window(ctx, rec, surf, chroma_format, width_px, height_px, true);

    if (needs_cf_release) {
        CFRelease(surf);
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
    SilliconNativeWindowRecord* rec = ctx->windows[@(window_id)];
    if (rec == nil) {
        return -2;
    }
    CGColorSpaceRef cs = CGColorSpaceCreateDeviceRGB();
    CGDataProviderRef dp = CGDataProviderCreateWithData(NULL, rgba_bytes, rgba_len, NULL);
    CGImageRef cgImg = (cs != NULL && dp != NULL)
        ? CGImageCreate(
              width_px,
              height_px,
              8,
              32,
              width_px * 4u,
              cs,
              kCGBitmapByteOrderDefault | kCGImageAlphaLast,
              dp,
              NULL,
              true,
              kCGRenderingIntentDefault)
        : NULL;
    if (dp != NULL) CGDataProviderRelease(dp);
    if (cs != NULL) CGColorSpaceRelease(cs);
    if (cgImg == NULL) {
        return -3;
    }
    NSImage* img = [[NSImage alloc] initWithCGImage:cgImg size:NSMakeSize(width_px, height_px)];
    CGImageRelease(cgImg);
    if (img != nil) {
        [NSApp setApplicationIconImage:img];
        rec.window.miniwindowImage = img;
    }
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
    SilliconNativeWindowRecord* windowRecord = ctx->windows[@(window_id)];
    if (windowRecord == nil || windowRecord.window == nil || windowRecord.metalView == nil) {
        return -2;
    }
    NSRect screenRect = [windowRecord.window convertRectToScreen:windowRecord.metalView.bounds];
    CGFloat primaryScreenHeight = NSScreen.screens.firstObject
        ? NSScreen.screens.firstObject.frame.size.height
        : 1080.0;
    *out_x_pt = (float)screenRect.origin.x;
    *out_y_pt = (float)(primaryScreenHeight - (screenRect.origin.y + screenRect.size.height));
    return 0;
}

@interface SilliconNativeMenuActionTarget : NSObject
@property(nonatomic, copy) NSString* selectedPath;
- (void)onMenuItemSelected:(NSMenuItem*)sender;
@end

@implementation SilliconNativeMenuActionTarget
- (void)onMenuItemSelected:(NSMenuItem*)sender {
    if ([sender.representedObject isKindOfClass:[NSString class]]) {
        self.selectedPath = (NSString*)sender.representedObject;
    }
}
@end

static void sillicon_macos_populate_nsmenu(
    NSArray*           items,
    NSMenu*            menu,
    NSString*          prefixPath,
    SilliconNativeMenuActionTarget* target,
    int                depth
) {
    if (depth > 4 || ![items isKindOfClass:[NSArray class]]) {
        return;
    }
    for (id obj in items) {
        if (![obj isKindOfClass:[NSDictionary class]]) {
            continue;
        }
        NSDictionary* dict = (NSDictionary*)obj;
        NSString* title = [dict[@"title"] isKindOfClass:[NSString class]] ? dict[@"title"] : nil;
        if (title == nil || title.length == 0) {
            continue;
        }
        NSString* shortcut = [dict[@"shortcut"] isKindOfClass:[NSString class]] ? dict[@"shortcut"] : nil;
        NSNumber* enabledNum = [dict[@"enabled"] isKindOfClass:[NSNumber class]] ? dict[@"enabled"] : nil;
        BOOL enabled = enabledNum ? [enabledNum boolValue] : YES;
        NSArray* children = [dict[@"children"] isKindOfClass:[NSArray class]] ? dict[@"children"] : nil;

        NSString* displayTitle = (shortcut != nil && shortcut.length > 0)
            ? [NSString stringWithFormat:@"%@  (%@)", title, shortcut]
            : title;
        NSString* nextPath = (prefixPath != nil && prefixPath.length > 0)
            ? [NSString stringWithFormat:@"%@\x1F%@", prefixPath, title]
            : title;

        NSMenuItem* menuItem = [[NSMenuItem alloc] initWithTitle:displayTitle action:nil keyEquivalent:@""];
        menuItem.enabled = enabled;
        if (children != nil && children.count > 0) {
            NSMenu* submenu = [[NSMenu alloc] initWithTitle:title];
            submenu.autoenablesItems = NO;
            sillicon_macos_populate_nsmenu(children, submenu, nextPath, target, depth + 1);
            menuItem.submenu = submenu;
        } else {
            menuItem.target = target;
            menuItem.action = @selector(onMenuItemSelected:);
            menuItem.representedObject = nextPath;
        }
        [menu addItem:menuItem];
    }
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
    SilliconNativeWindowRecord* windowRecord = ctx->windows[@(window_id)];
    if (windowRecord == nil) {
        return -2;
    }
    windowRecord.imeXNorm      = x_norm < 0.0f ? 0.0f : (x_norm > 1.0f ? 1.0f : x_norm);
    windowRecord.imeYNorm      = y_norm < 0.0f ? 0.0f : (y_norm > 1.0f ? 1.0f : y_norm);
    windowRecord.imeHNorm      = h_norm < 0.01f ? 0.02f : (h_norm > 0.5f ? 0.5f : h_norm);
    windowRecord.imeCaretValid = YES;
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
    SilliconNativeWindowRecord* windowRecord = ctx->windows[@(window_id)];
    if (windowRecord == nil || windowRecord.metalView == nil) {
        return -2;
    }
    @autoreleasepool {
        NSData* data = [NSData dataWithBytes:menu_json_utf8 length:strlen(menu_json_utf8)];
        NSError* err = nil;
        id parsed = [NSJSONSerialization JSONObjectWithData:data options:0 error:&err];
        if (err != nil || parsed == nil) {
            return -3;
        }
        NSArray* items = nil;
        if ([parsed isKindOfClass:[NSArray class]]) {
            items = (NSArray*)parsed;
        } else if ([parsed isKindOfClass:[NSDictionary class]] &&
                   [parsed[@"items"] isKindOfClass:[NSArray class]]) {
            items = (NSArray*)parsed[@"items"];
        }
        if (items == nil) {
            return -3;
        }

        NSMenu* rootMenu = [[NSMenu alloc] initWithTitle:@"MacMenu"];
        rootMenu.autoenablesItems = NO;
        SilliconNativeMenuActionTarget* target = [[SilliconNativeMenuActionTarget alloc] init];
        sillicon_macos_populate_nsmenu(items, rootMenu, nil, target, 0);

        NSPoint popupLocation = NSMakePoint(16.0, MAX(16.0, windowRecord.metalView.bounds.size.height - 48.0));
        [rootMenu popUpMenuPositioningItem:nil atLocation:popupLocation inView:windowRecord.metalView];

        if (target.selectedPath != nil && ctx->input_cb != NULL) {
            const char* pathUtf8 = [target.selectedPath UTF8String];
            if (pathUtf8 != NULL && pathUtf8[0] != '\0') {
                ctx->input_cb(
                    ctx->user_ctx,
                    windowRecord.windowId,
                    SILLICON_INPUT_MENU_INVOKE,
                    0.0f,
                    0.0f,
                    0,
                    0.0f,
                    0.0f,
                    0,
                    pathUtf8);
            }
        }
    }
    return 0;
}

int32_t sillicon_shell_configure_menu_strip(
    sillicon_shell_ctx_t* ctx,
    uint64_t              window_id,
    const char*           app_name_utf8,
    const char*           source_host_utf8,
    bool                  remap_ctrl_to_cmd,
    const char*           menu_json_utf8
) {
    (void)window_id;
    (void)app_name_utf8;
    (void)source_host_utf8;
    (void)remap_ctrl_to_cmd;
    (void)menu_json_utf8;
    return ctx == NULL ? -1 : 0;
}

int32_t sillicon_shell_set_menu_strip_visible(
    sillicon_shell_ctx_t* ctx,
    uint64_t              window_id,
    bool                  visible
) {
    (void)window_id;
    (void)visible;
    return ctx == NULL ? -1 : 0;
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

    @autoreleasepool {
        NSPasteboard* pb = [NSPasteboard generalPasteboard];
        uint64_t seq = (uint64_t)pb.changeCount;
        if (*inout_seq == seq) {
            return 0;
        }
        *inout_seq = seq;

        NSString* str = [pb stringForType:NSPasteboardTypeString];
        if (str != nil && str.length > 0) {
            NSData* utf8Data = [str dataUsingEncoding:NSUTF8StringEncoding];
            if (utf8Data != nil && utf8Data.length > 0 && utf8Data.length <= 4u * 1024u * 1024u) {
                uint8_t* buf = (uint8_t*)malloc(utf8Data.length);
                if (buf != NULL) {
                    memcpy(buf, utf8Data.bytes, utf8Data.length);
                    *out_utf8 = buf;
                    *out_utf8_len = utf8Data.length;
                }
            }
        }

        NSData* pngData = [pb dataForType:NSPasteboardTypePNG];
        if (pngData == nil || pngData.length == 0) {
            NSData* tiffData = [pb dataForType:NSPasteboardTypeTIFF];
            if (tiffData != nil && tiffData.length > 0) {
                NSBitmapImageRep* rep = [NSBitmapImageRep imageRepWithData:tiffData];
                if (rep != nil) {
                    pngData = [rep representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
                }
            }
        }
        if (pngData != nil && pngData.length > 0 && pngData.length <= 16u * 1024u * 1024u) {
            uint8_t* pbuf = (uint8_t*)malloc(pngData.length);
            if (pbuf != NULL) {
                memcpy(pbuf, pngData.bytes, pngData.length);
                *out_png = pbuf;
                *out_png_len = pngData.length;
            }
        }
        return 1;
    }
}

void sillicon_clipboard_free(void* ptr) {
    free(ptr);
}

int32_t sillicon_clipboard_set_text(const char* utf8_text) {
    if (utf8_text == NULL) {
        return -1;
    }
    @autoreleasepool {
        NSString* s = [NSString stringWithUTF8String:utf8_text];
        if (s == nil) {
            return -2;
        }
        NSPasteboard* pb = [NSPasteboard generalPasteboard];
        [pb clearContents];
        [pb setString:s forType:NSPasteboardTypeString];
    }
    return 0;
}

int32_t sillicon_clipboard_set_png(const uint8_t* png_bytes, size_t png_len) {
    if (png_bytes == NULL || png_len == 0) {
        return -1;
    }
    @autoreleasepool {
        NSData* data = [NSData dataWithBytes:png_bytes length:png_len];
        if (data == nil) {
            return -2;
        }
        NSPasteboard* pb = [NSPasteboard generalPasteboard];
        [pb clearContents];
        [pb setData:data forType:NSPasteboardTypePNG];
    }
    return 0;
}

bool sillicon_shell_pump_events(sillicon_shell_ctx_t* ctx) {
    if (ctx == NULL || ctx->quit_requested) {
        return false;
    }
    @autoreleasepool {
        NSEvent* ev = nil;
        while ((ev = [NSApp nextEventMatchingMask:NSEventMaskAny
                                        untilDate:nil
                                           inMode:NSDefaultRunLoopMode
                                          dequeue:YES]) != nil) {
            @try {
                [NSApp sendEvent:ev];
            } @catch (NSException* ex) {
                (void)ex;
            }
        }
    }
    return !ctx->quit_requested;
}
#endif /* __APPLE__ */
