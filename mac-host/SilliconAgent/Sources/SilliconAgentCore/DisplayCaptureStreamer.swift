// SPDX-License-Identifier: Apache-2.0 OR LicenseRef-Sillicon-Commercial
import CoreGraphics
import CoreMedia
import CoreVideo
import Foundation
@preconcurrency import ScreenCaptureKit
import VideoToolbox

public struct EncodedFrameSample: Sendable {
    public let annexBData: Data
    public let ptsUs: UInt64
    public let isKeyframe: Bool
    public let isHevc: Bool
    public let is444: Bool
    public let widthPx: UInt32
    public let heightPx: UInt32

    public init(
        annexBData: Data,
        ptsUs: UInt64,
        isKeyframe: Bool,
        isHevc: Bool = false,
        is444: Bool = false,
        widthPx: UInt32 = 0,
        heightPx: UInt32 = 0
    ) {
        self.annexBData = annexBData
        self.ptsUs = ptsUs
        self.isKeyframe = isKeyframe
        self.isHevc = isHevc
        self.is444 = is444
        self.widthPx = widthPx
        self.heightPx = heightPx
    }
}

/// Shared Annex-B NALU extractor converting CoreMedia AVCC/HVCC sample buffers to start-code NALUs.
enum AnnexBExtractor {
    static func extract(from sampleBuffer: CMSampleBuffer, useHevc: Bool) -> (
        annexB: Data, ptsUs: UInt64, isKeyframe: Bool
    ) {
        var annexB = Data()
        let startCode = Data([0x00, 0x00, 0x00, 0x01])

        var isKey = false
        if let attachments = CMSampleBufferGetSampleAttachmentsArray(
            sampleBuffer, createIfNecessary: false) as? [[CFString: Any]],
            let first = attachments.first
        {
            let notSync = (first[kCMSampleAttachmentKey_NotSync] as? Bool) ?? false
            isKey = !notSync
        }

        if isKey, let fmt = CMSampleBufferGetFormatDescription(sampleBuffer) {
            var count: Int = 0
            if useHevc {
                CMVideoFormatDescriptionGetHEVCParameterSetAtIndex(
                    fmt, parameterSetIndex: 0, parameterSetPointerOut: nil,
                    parameterSetSizeOut: nil, parameterSetCountOut: &count,
                    nalUnitHeaderLengthOut: nil)
                for idx in 0..<count {
                    var ptr: UnsafePointer<UInt8>?
                    var size: Int = 0
                    if CMVideoFormatDescriptionGetHEVCParameterSetAtIndex(
                        fmt, parameterSetIndex: idx, parameterSetPointerOut: &ptr,
                        parameterSetSizeOut: &size, parameterSetCountOut: nil,
                        nalUnitHeaderLengthOut: nil) == noErr,
                        let ptr
                    {
                        annexB.append(startCode)
                        annexB.append(ptr, count: size)
                    }
                }
            } else {
                CMVideoFormatDescriptionGetH264ParameterSetAtIndex(
                    fmt, parameterSetIndex: 0, parameterSetPointerOut: nil,
                    parameterSetSizeOut: nil, parameterSetCountOut: &count,
                    nalUnitHeaderLengthOut: nil)
                for idx in 0..<count {
                    var ptr: UnsafePointer<UInt8>?
                    var size: Int = 0
                    if CMVideoFormatDescriptionGetH264ParameterSetAtIndex(
                        fmt, parameterSetIndex: idx, parameterSetPointerOut: &ptr,
                        parameterSetSizeOut: &size, parameterSetCountOut: nil,
                        nalUnitHeaderLengthOut: nil) == noErr,
                        let ptr
                    {
                        annexB.append(startCode)
                        annexB.append(ptr, count: size)
                    }
                }
            }
        }

        if let dataBuf = CMSampleBufferGetDataBuffer(sampleBuffer) {
            var totalLen: Int = 0
            var ptr: UnsafeMutablePointer<Int8>?
            if CMBlockBufferGetDataPointer(
                dataBuf, atOffset: 0, lengthAtOffsetOut: nil, totalLengthOut: &totalLen,
                dataPointerOut: &ptr) == noErr,
                let ptr
            {
                let raw = UnsafeRawBufferPointer(start: ptr, count: totalLen)
                var offset = 0
                while offset + 4 <= totalLen {
                    let len =
                        (Int(raw[offset]) << 24)
                        | (Int(raw[offset + 1]) << 16)
                        | (Int(raw[offset + 2]) << 8)
                        | Int(raw[offset + 3])
                    offset += 4
                    if len > 0 && offset + len <= totalLen {
                        annexB.append(startCode)
                        annexB.append(contentsOf: raw[offset..<(offset + len)])
                    }
                    offset += len
                }
            }
        }

        let pts = CMSampleBufferGetPresentationTimeStamp(sampleBuffer)
        let ptsUs = UInt64(max(0.0, CMTimeGetSeconds(pts) * 1_000_000.0))
        return (annexB, ptsUs, isKey)
    }
}

/// Hardware `VTCompressionSession` Annex-B encoder for Track B & local self-test pipelines.
/// Encodes IOSurface-backed `CVPixelBuffer` frames without any CPU RGBA readback.
public final class DisplayCaptureStreamer: @unchecked Sendable {
    private var session: VTCompressionSession?
    private let width: Int32
    private let height: Int32
    private let useHevc: Bool
    private var active444: Bool = false
    private var encodedSamples: [EncodedFrameSample] = []
    private let lock = NSLock()

    public init(
        width: Int32 = 1280, height: Int32 = 720, useHevc: Bool = false, use444: Bool = false
    ) throws {
        self.width = max(64, width & ~1)
        self.height = max(64, height & ~1)
        self.useHevc = useHevc

        var sess: VTCompressionSession?
        let codecType = useHevc ? kCMVideoCodecType_HEVC : kCMVideoCodecType_H264
        let refcon = Unmanaged.passUnretained(self).toOpaque()
        let status = VTCompressionSessionCreate(
            allocator: kCFAllocatorDefault,
            width: self.width,
            height: self.height,
            codecType: codecType,
            encoderSpecification: nil,
            imageBufferAttributes: nil,
            compressedDataAllocator: nil,
            outputCallback: DisplayCaptureStreamer.compressionCallback,
            refcon: refcon,
            compressionSessionOut: &sess
        )
        guard status == noErr, let created = sess else {
            throw NSError(domain: "SilliconVT", code: Int(status))
        }
        VTSessionSetProperty(created, key: kVTCompressionPropertyKey_RealTime, value: kCFBooleanTrue)
        VTSessionSetProperty(
            created, key: kVTCompressionPropertyKey_AllowFrameReordering, value: kCFBooleanFalse)
        VTSessionSetProperty(
            created, key: kVTCompressionPropertyKey_MaxKeyFrameInterval, value: 60 as CFNumber)
        if useHevc {
            if use444,
                VTSessionSetProperty(
                    created, key: kVTCompressionPropertyKey_ProfileLevel,
                    value: "HEVC_Main444_AutoLevel" as CFString) == noErr
            {
                self.active444 = true
            } else {
                VTSessionSetProperty(
                    created, key: kVTCompressionPropertyKey_ProfileLevel,
                    value: kVTProfileLevel_HEVC_Main_AutoLevel)
                self.active444 = false
            }
        } else {
            VTSessionSetProperty(
                created, key: kVTCompressionPropertyKey_ProfileLevel,
                value: kVTProfileLevel_H264_High_AutoLevel)
        }
        VTCompressionSessionPrepareToEncodeFrames(created)
        self.session = created
    }

    deinit {
        if let s = session {
            VTCompressionSessionInvalidate(s)
        }
    }

    public static func hasScreenRecordingPermission() -> Bool {
        CGPreflightScreenCaptureAccess()
    }

    /// Encodes `count` IOSurface-backed GPU frames via `VTCompressionSession` and returns
    /// Annex-B H.264/HEVC access units.
    public func encodeSyntheticHardwareTestFrames(count: Int = 3) -> [EncodedFrameSample] {
        guard let session else { return [] }

        let attrs: [CFString: Any] = [
            kCVPixelBufferIOSurfacePropertiesKey: [:] as CFDictionary,
            kCVPixelBufferMetalCompatibilityKey: true,
        ]
        var pbOut: CVPixelBuffer?
        let cvStatus = CVPixelBufferCreate(
            kCFAllocatorDefault,
            Int(width),
            Int(height),
            kCVPixelFormatType_32BGRA,
            attrs as CFDictionary,
            &pbOut
        )
        guard cvStatus == kCVReturnSuccess, let pixelBuffer = pbOut else {
            return []
        }

        for idx in 0..<count {
            let pts = CMTime(value: CMTimeValue(idx) * 16667, timescale: 1_000_000)
            let dur = CMTime(value: 16667, timescale: 1_000_000)
            var flagsOut = VTEncodeInfoFlags()
            VTCompressionSessionEncodeFrame(
                session,
                imageBuffer: pixelBuffer,
                presentationTimeStamp: pts,
                duration: dur,
                frameProperties: nil,
                sourceFrameRefcon: nil,
                infoFlagsOut: &flagsOut
            )
        }
        VTCompressionSessionCompleteFrames(session, untilPresentationTimeStamp: .invalid)

        lock.lock()
        let out = encodedSamples
        encodedSamples.removeAll()
        lock.unlock()
        return out
    }

    private static let compressionCallback: VTCompressionOutputCallback = {
        outputCallbackRefCon, _, status, _, sampleBuffer in
        guard status == noErr,
            let refCon = outputCallbackRefCon,
            let sampleBuffer
        else { return }
        let owner = Unmanaged<DisplayCaptureStreamer>.fromOpaque(refCon).takeUnretainedValue()
        owner.handleEncodedSampleBuffer(sampleBuffer)
    }

    private func handleEncodedSampleBuffer(_ sampleBuffer: CMSampleBuffer) {
        let extracted = AnnexBExtractor.extract(from: sampleBuffer, useHevc: useHevc)
        guard !extracted.annexB.isEmpty else { return }
        lock.lock()
        encodedSamples.append(
            EncodedFrameSample(
                annexBData: extracted.annexB,
                ptsUs: extracted.ptsUs,
                isKeyframe: extracted.isKeyframe,
                isHevc: useHevc,
                is444: active444,
                widthPx: UInt32(width),
                heightPx: UInt32(height)
            )
        )
        lock.unlock()
    }
}

/// Real zero-copy single-window live capture + VideoToolbox hardware encoder using ScreenCaptureKit.
public final class LiveWindowCaptureEncoder: NSObject, SCStreamOutput, @unchecked Sendable {
    public let windowId: UInt32
    private let requestedWidthPx: Int32
    private let requestedHeightPx: Int32
    private var codedWidthPx: Int32
    private var codedHeightPx: Int32
    private let fps: Int
    private let useHevc: Bool
    private let use444: Bool
    private var active444: Bool = false
    private let onFrame: @Sendable (EncodedFrameSample) -> Void

    private let captureQueue = DispatchQueue(label: "com.sillicon.sc-window-capture")
    private let stateLock = NSLock()
    private var stream: SCStream?
    private var vtSession: VTCompressionSession?
    private var stopped = false
    private var deliveredLiveFrame = false
    private var fallbackTimer: DispatchSourceTimer?
    private var keepaliveTimer: DispatchSourceTimer?
    private var lastImageBuffer: CVImageBuffer?
    private var lastLiveFrameNs: UInt64 = 0
    private var encodedFrameCounter: UInt64 = 0

    public init(
        windowId: UInt32,
        widthPx: UInt32,
        heightPx: UInt32,
        fps: UInt32 = 30,
        useHevc: Bool = false,
        use444: Bool = false,
        onFrame: @escaping @Sendable (EncodedFrameSample) -> Void
    ) throws {
        self.windowId = windowId
        let initW = max(64, Int32(min(widthPx, 3840)) & ~1)
        let initH = max(64, Int32(min(heightPx, 2160)) & ~1)
        self.requestedWidthPx = initW
        self.requestedHeightPx = initH
        self.codedWidthPx = initW
        self.codedHeightPx = initH
        self.fps = Int(max(5, min(fps, 60)))
        self.useHevc = useHevc
        self.use444 = use444
        self.onFrame = onFrame
        super.init()
    }

    private func ensureCompressionSessionLocked(width: Int32, height: Int32) throws -> VTCompressionSession {
        if let existing = vtSession, codedWidthPx == width, codedHeightPx == height {
            return existing
        }
        if let old = vtSession {
            VTCompressionSessionInvalidate(old)
            vtSession = nil
        }

        var sess: VTCompressionSession?
        let codecType = useHevc ? kCMVideoCodecType_HEVC : kCMVideoCodecType_H264
        let refcon = Unmanaged.passUnretained(self).toOpaque()
        let status = VTCompressionSessionCreate(
            allocator: kCFAllocatorDefault,
            width: width,
            height: height,
            codecType: codecType,
            encoderSpecification: nil,
            imageBufferAttributes: nil,
            compressedDataAllocator: nil,
            outputCallback: LiveWindowCaptureEncoder.vtOutputCallback,
            refcon: refcon,
            compressionSessionOut: &sess
        )
        guard status == noErr, let created = sess else {
            throw NSError(domain: "SilliconLiveVT", code: Int(status))
        }
        VTSessionSetProperty(created, key: kVTCompressionPropertyKey_RealTime, value: kCFBooleanTrue)
        VTSessionSetProperty(
            created, key: kVTCompressionPropertyKey_AllowFrameReordering, value: kCFBooleanFalse)
        VTSessionSetProperty(
            created, key: kVTCompressionPropertyKey_MaxKeyFrameInterval,
            value: (self.fps * 2) as CFNumber)
        VTSessionSetProperty(
            created, key: kVTCompressionPropertyKey_ExpectedFrameRate,
            value: self.fps as CFNumber)
        VTSessionSetProperty(
            created, key: kVTCompressionPropertyKey_MaxFrameDelayCount,
            value: 1 as CFNumber)
        let bitrate = useHevc ? 18_000_000 : 14_000_000
        VTSessionSetProperty(
            created, key: kVTCompressionPropertyKey_AverageBitRate,
            value: bitrate as CFNumber)
        if useHevc {
            if use444,
                VTSessionSetProperty(
                    created, key: kVTCompressionPropertyKey_ProfileLevel,
                    value: "HEVC_Main444_AutoLevel" as CFString) == noErr
            {
                self.active444 = true
            } else {
                VTSessionSetProperty(
                    created, key: kVTCompressionPropertyKey_ProfileLevel,
                    value: kVTProfileLevel_HEVC_Main_AutoLevel)
                self.active444 = false
            }
        } else {
            self.active444 = false
            VTSessionSetProperty(
                created, key: kVTCompressionPropertyKey_ProfileLevel,
                value: kVTProfileLevel_H264_High_AutoLevel)
        }
        VTCompressionSessionPrepareToEncodeFrames(created)
        self.codedWidthPx = width
        self.codedHeightPx = height
        self.vtSession = created
        return created
    }

    private func buildStreamConfiguration(width: Int32, height: Int32, useBgra: Bool)
        -> SCStreamConfiguration
    {
        let config = SCStreamConfiguration()
        config.width = Int(width)
        config.height = Int(height)
        config.scalesToFit = true
        config.ignoreShadowsSingleWindow = true
        config.shouldBeOpaque = true
        config.minimumFrameInterval = CMTime(value: 1, timescale: CMTimeScale(self.fps))
        config.pixelFormat = useBgra
            ? kCVPixelFormatType_32BGRA
            : kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange
        config.showsCursor = false
        config.queueDepth = 4
        return config
    }

    public func updateCaptureResolution(widthPt: Double, heightPt: Double) {
        let fw = max(64.0, widthPt)
        let fh = max(64.0, heightPt)
        let fitScale = min(2.0, min(2560.0 / fw, 1600.0 / fh))
        let capW = max(64, Int32((fw * fitScale).rounded()) & ~1)
        let capH = max(64, Int32((fh * fitScale).rounded()) & ~1)

        stateLock.lock()
        let active = !stopped
        let existingStream = stream
        let useBgra = active444
        if active && (codedWidthPx != capW || codedHeightPx != capH) {
            _ = try? ensureCompressionSessionLocked(width: capW, height: capH)
        }
        stateLock.unlock()

        guard active, let existingStream else { return }
        let cfg = buildStreamConfiguration(width: capW, height: capH, useBgra: useBgra)
        existingStream.updateConfiguration(cfg) { _ in }
        requestKeyframe()
    }

    deinit {
        stop()
    }

    public func start() {
        let winId = self.windowId
        SCShareableContent.getExcludingDesktopWindows(false, onScreenWindowsOnly: false) {
            [weak self] content, error in
            guard let self else { return }
            if let error {
                fputs("[SilliconAgent] SCShareableContent error: \(error)\n", stderr)
                self.startFallbackTimerIfNeeded()
                return
            }
            guard let content,
                let scWin = content.windows.first(where: { $0.windowID == winId })
            else {
                fputs("[SilliconAgent] SCWindow wid=\(winId) not found; refusing to stream unrelated window\n", stderr)
                return
            }

            let fw = max(64.0, scWin.frame.width)
            let fh = max(64.0, scWin.frame.height)
            let fitScale = min(2.0, min(2560.0 / fw, 1600.0 / fh))
            let capW = max(64, Int32((fw * fitScale).rounded()) & ~1)
            let capH = max(64, Int32((fh * fitScale).rounded()) & ~1)

            self.stateLock.lock()
            let stoppedNow = self.stopped
            if !stoppedNow {
                _ = try? self.ensureCompressionSessionLocked(width: capW, height: capH)
            }
            let useBgra = self.active444
            self.stateLock.unlock()
            if stoppedNow { return }

            let filter = SCContentFilter(desktopIndependentWindow: scWin)
            let config = self.buildStreamConfiguration(width: capW, height: capH, useBgra: useBgra)

            let stream = SCStream(filter: filter, configuration: config, delegate: nil)
            do {
                try stream.addStreamOutput(self, type: .screen, sampleHandlerQueue: self.captureQueue)
            } catch {
                fputs("[SilliconAgent] SCStream addStreamOutput error: \(error)\n", stderr)
                self.startFallbackTimerIfNeeded()
                return
            }

            self.stateLock.lock()
            let alreadyStopped = self.stopped
            if !alreadyStopped {
                self.stream = stream
            }
            self.stateLock.unlock()
            if alreadyStopped { return }

            stream.startCapture { [weak self] startErr in
                guard let self else { return }
                if let startErr {
                    fputs("[SilliconAgent] SCStream startCapture failed: \(startErr)\n", stderr)
                    self.startFallbackTimerIfNeeded()
                }
            }
        }
    }

    public func stop() {
        stateLock.lock()
        if stopped {
            stateLock.unlock()
            return
        }
        stopped = true
        let s = stream
        stream = nil
        let t = fallbackTimer
        fallbackTimer = nil
        let kt = keepaliveTimer
        keepaliveTimer = nil
        lastImageBuffer = nil
        let vt = vtSession
        vtSession = nil
        stateLock.unlock()

        t?.cancel()
        kt?.cancel()
        if let s {
            s.stopCapture { _ in }
        }
        if let vt {
            VTCompressionSessionInvalidate(vt)
        }
    }

    public func stream(
        _ stream: SCStream, didOutputSampleBuffer sampleBuffer: CMSampleBuffer,
        of type: SCStreamOutputType
    ) {
        guard type == .screen else { return }
        guard let imageBuffer = CMSampleBufferGetImageBuffer(sampleBuffer) else { return }
        let pbW = max(64, Int32(CVPixelBufferGetWidth(imageBuffer)) & ~1)
        let pbH = max(64, Int32(CVPixelBufferGetHeight(imageBuffer)) & ~1)

        stateLock.lock()
        var resized = false
        if !stopped && (vtSession == nil || pbW != codedWidthPx || pbH != codedHeightPx) {
            _ = try? ensureCompressionSessionLocked(width: pbW, height: pbH)
            resized = true
        }
        let activeSession = stopped ? nil : vtSession
        deliveredLiveFrame = true
        lastImageBuffer = imageBuffer
        lastLiveFrameNs = DispatchTime.now().uptimeNanoseconds
        let forceKey = (encodedFrameCounter == 0) || resized
        encodedFrameCounter += 1
        let timer = fallbackTimer
        fallbackTimer = nil
        let needKeepalive = (keepaliveTimer == nil && !stopped)
        stateLock.unlock()
        timer?.cancel()
        if needKeepalive {
            startKeepaliveTimer()
        }

        guard let activeSession else { return }
        let pts = CMSampleBufferGetPresentationTimeStamp(sampleBuffer)
        let dur = CMTime(value: 1, timescale: CMTimeScale(fps))
        let props: CFDictionary? = forceKey
            ? ([kVTEncodeFrameOptionKey_ForceKeyFrame: kCFBooleanTrue] as CFDictionary)
            : nil
        var flagsOut = VTEncodeInfoFlags()
        VTCompressionSessionEncodeFrame(
            activeSession,
            imageBuffer: imageBuffer,
            presentationTimeStamp: pts,
            duration: dur,
            frameProperties: props,
            sourceFrameRefcon: nil,
            infoFlagsOut: &flagsOut
        )
    }

    /// Forces an immediate IDR keyframe from the most recent captured buffer for newly attached viewers.
    public func requestKeyframe() {
        captureQueue.async { [weak self] in
            guard let self else { return }
            self.stateLock.lock()
            let active = !self.stopped
            let session = self.vtSession
            let buf = self.lastImageBuffer
            self.stateLock.unlock()
            guard active, let session, let buf else { return }
            let nowNs = DispatchTime.now().uptimeNanoseconds
            let pts = CMTime(value: Int64(nowNs / 1_000), timescale: 1_000_000)
            let dur = CMTime(value: 1, timescale: CMTimeScale(self.fps))
            let props = [kVTEncodeFrameOptionKey_ForceKeyFrame: kCFBooleanTrue] as CFDictionary
            var flagsOut = VTEncodeInfoFlags()
            VTCompressionSessionEncodeFrame(
                session,
                imageBuffer: buf,
                presentationTimeStamp: pts,
                duration: dur,
                frameProperties: props,
                sourceFrameRefcon: nil,
                infoFlagsOut: &flagsOut
            )
        }
    }

    private func startKeepaliveTimer() {
        stateLock.lock()
        if stopped || keepaliveTimer != nil {
            stateLock.unlock()
            return
        }
        let kt = DispatchSource.makeTimerSource(queue: captureQueue)
        kt.schedule(deadline: .now() + .seconds(1), repeating: .seconds(1))
        var keepaliveSeq: UInt64 = 0
        kt.setEventHandler { [weak self] in
            guard let self else { return }
            let nowNs = DispatchTime.now().uptimeNanoseconds
            self.stateLock.lock()
            let active = !self.stopped && self.deliveredLiveFrame
            let session = self.vtSession
            let buf = self.lastImageBuffer
            let elapsed = nowNs &- self.lastLiveFrameNs
            let forceKey = keepaliveSeq < 2
            keepaliveSeq += 1
            self.stateLock.unlock()

            guard active, elapsed >= 900_000_000, let session, let buf else { return }
            let pts = CMTime(value: Int64(nowNs / 1_000), timescale: 1_000_000)
            let dur = CMTime(value: 1, timescale: CMTimeScale(self.fps))
            let props: CFDictionary? = forceKey
                ? ([kVTEncodeFrameOptionKey_ForceKeyFrame: kCFBooleanTrue] as CFDictionary)
                : nil
            var flagsOut = VTEncodeInfoFlags()
            VTCompressionSessionEncodeFrame(
                session,
                imageBuffer: buf,
                presentationTimeStamp: pts,
                duration: dur,
                frameProperties: props,
                sourceFrameRefcon: nil,
                infoFlagsOut: &flagsOut
            )
        }
        keepaliveTimer = kt
        stateLock.unlock()
        kt.resume()
    }

    private func startFallbackTimerIfNeeded() {
        stateLock.lock()
        if stopped || deliveredLiveFrame || fallbackTimer != nil {
            stateLock.unlock()
            return
        }
        _ = try? ensureCompressionSessionLocked(width: requestedWidthPx, height: requestedHeightPx)
        let timer = DispatchSource.makeTimerSource(queue: captureQueue)
        timer.schedule(deadline: .now(), repeating: .milliseconds(200))
        var seq: Int64 = 0
        timer.setEventHandler { [weak self] in
            guard let self else { return }
            self.stateLock.lock()
            let active = !self.stopped && !self.deliveredLiveFrame
            let session = self.vtSession
            let capW = Int(self.codedWidthPx)
            let capH = Int(self.codedHeightPx)
            self.stateLock.unlock()
            guard active, let session else { return }

            let attrs: [CFString: Any] = [
                kCVPixelBufferIOSurfacePropertiesKey: [:] as CFDictionary,
                kCVPixelBufferMetalCompatibilityKey: true,
            ]
            var pbOut: CVPixelBuffer?
            guard
                CVPixelBufferCreate(
                    kCFAllocatorDefault, capW, capH,
                    kCVPixelFormatType_32BGRA, attrs as CFDictionary, &pbOut) == kCVReturnSuccess,
                let pb = pbOut
            else { return }
            let pts = CMTime(value: seq * 200_000, timescale: 1_000_000)
            let dur = CMTime(value: 200_000, timescale: 1_000_000)
            seq += 1
            var flagsOut = VTEncodeInfoFlags()
            VTCompressionSessionEncodeFrame(
                session, imageBuffer: pb, presentationTimeStamp: pts, duration: dur,
                frameProperties: nil, sourceFrameRefcon: nil, infoFlagsOut: &flagsOut)
        }
        fallbackTimer = timer
        stateLock.unlock()
        timer.resume()
    }

    private static let vtOutputCallback: VTCompressionOutputCallback = {
        refCon, _, status, _, sampleBuffer in
        guard status == noErr, let refCon, let sampleBuffer else { return }
        let owner = Unmanaged<LiveWindowCaptureEncoder>.fromOpaque(refCon).takeUnretainedValue()
        let extracted = AnnexBExtractor.extract(from: sampleBuffer, useHevc: owner.useHevc)
        guard !extracted.annexB.isEmpty else { return }
        owner.stateLock.lock()
        let outW = UInt32(owner.codedWidthPx)
        let outH = UInt32(owner.codedHeightPx)
        let out444 = owner.active444
        owner.stateLock.unlock()
        owner.onFrame(
            EncodedFrameSample(
                annexBData: extracted.annexB,
                ptsUs: extracted.ptsUs,
                isKeyframe: extracted.isKeyframe,
                isHevc: owner.useHevc,
                is444: out444,
                widthPx: outW,
                heightPx: outH
            )
        )
    }
}
