// SPDX-License-Identifier: Apache-2.0 OR LicenseRef-Sillicon-Commercial
import AudioToolbox
import CoreMedia
import Foundation
@preconcurrency import ScreenCaptureKit

public struct RawAudioSample: Sendable {
    public let ptsUs: UInt64
    /// 0 = PCM Int16 LE, 1 = AAC-ELD-SBR
    public let codec: UInt8
    public let channels: UInt8
    public let sampleRateHz: UInt32
    public let magicCookie: Data
    public let payload: Data

    public init(
        ptsUs: UInt64,
        codec: UInt8,
        channels: UInt8,
        sampleRateHz: UInt32,
        magicCookie: Data,
        payload: Data
    ) {
        self.ptsUs = ptsUs
        self.codec = codec
        self.channels = channels
        self.sampleRateHz = sampleRateHz
        self.magicCookie = magicCookie
        self.payload = payload
    }
}

private struct AacEncoderInputBufferContext {
    var pcmBase: UnsafeRawPointer
    var pcmByteLen: UInt32
    var consumed: Bool
}

private let kAacFeedDoneErr: OSStatus = 0x7369_6C65 // 'sile'

private func aacEldEncodeInputProc(
    _ inAudioConverter: AudioConverterRef,
    _ ioNumberDataPackets: UnsafeMutablePointer<UInt32>,
    _ ioData: UnsafeMutablePointer<AudioBufferList>,
    _ outDataPacketDescription: UnsafeMutablePointer<UnsafeMutablePointer<AudioStreamPacketDescription>?>?,
    _ inUserData: UnsafeMutableRawPointer?
) -> OSStatus {
    guard let inUserData else {
        ioNumberDataPackets.pointee = 0
        return kAacFeedDoneErr
    }
    let ctx = inUserData.assumingMemoryBound(to: AacEncoderInputBufferContext.self)
    if ctx.pointee.consumed || ctx.pointee.pcmByteLen == 0 {
        ioNumberDataPackets.pointee = 0
        ioData.pointee.mNumberBuffers = 1
        ioData.pointee.mBuffers.mDataByteSize = 0
        ioData.pointee.mBuffers.mData = nil
        return kAacFeedDoneErr
    }
    ctx.pointee.consumed = true
    ioData.pointee.mNumberBuffers = 1
    ioData.pointee.mBuffers.mNumberChannels = 2
    ioData.pointee.mBuffers.mDataByteSize = ctx.pointee.pcmByteLen
    ioData.pointee.mBuffers.mData = UnsafeMutableRawPointer(mutating: ctx.pointee.pcmBase)
    ioNumberDataPackets.pointee = ctx.pointee.pcmByteLen / 8
    outDataPacketDescription?.pointee = nil
    return noErr
}

/// Hardware/system `AudioToolbox` AAC-ELD-SBR encoder (`48kHz`, stereo, `960` frames / packet).
public final class AacEldAudioEncoder: @unchecked Sendable {
    public let sampleRateHz: UInt32 = 48_000
    public let channels: UInt8 = 2
    public let framesPerPacket: Int = 960
    public let magicCookie: Data

    private var converter: AudioConverterRef?
    private let maxPacketSize: Int
    private let lock = NSLock()

    public init() throws {
        var inFmt = AudioStreamBasicDescription(
            mSampleRate: 48_000,
            mFormatID: kAudioFormatLinearPCM,
            mFormatFlags: kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked,
            mBytesPerPacket: 8,
            mFramesPerPacket: 1,
            mBytesPerFrame: 8,
            mChannelsPerFrame: 2,
            mBitsPerChannel: 32,
            mReserved: 0
        )
        var outFmt = AudioStreamBasicDescription(
            mSampleRate: 48_000,
            mFormatID: kAudioFormatMPEG4AAC_ELD_SBR,
            mFormatFlags: 0,
            mBytesPerPacket: 0,
            mFramesPerPacket: 960,
            mBytesPerFrame: 0,
            mChannelsPerFrame: 2,
            mBitsPerChannel: 0,
            mReserved: 0
        )
        var conv: AudioConverterRef?
        let st = AudioConverterNew(&inFmt, &outFmt, &conv)
        guard st == noErr, let created = conv else {
            throw NSError(domain: "SilliconAudio", code: Int(st))
        }

        var bitRate: UInt32 = 128_000
        _ = AudioConverterSetProperty(
            created,
            kAudioConverterEncodeBitRate,
            UInt32(MemoryLayout<UInt32>.size),
            &bitRate
        )

        var maxPkt: UInt32 = 1536
        var maxPktSz = UInt32(MemoryLayout<UInt32>.size)
        _ = AudioConverterGetProperty(
            created,
            kAudioConverterPropertyMaximumOutputPacketSize,
            &maxPktSz,
            &maxPkt
        )
        self.maxPacketSize = max(Int(maxPkt), 1536)

        var cookieSz: UInt32 = 0
        var cookie = Data()
        if AudioConverterGetPropertyInfo(
            created, kAudioConverterCompressionMagicCookie, &cookieSz, nil) == noErr,
            cookieSz > 0
        {
            cookie = Data(count: Int(cookieSz))
            cookie.withUnsafeMutableBytes { buf in
                if let base = buf.baseAddress {
                    _ = AudioConverterGetProperty(
                        created, kAudioConverterCompressionMagicCookie, &cookieSz, base)
                }
            }
        }
        self.magicCookie = cookie
        self.converter = created
    }

    deinit {
        if let audioConverter = converter {
            AudioConverterDispose(audioConverter)
        }
    }

    public func encodeFrame(interleavedF32: [Float]) -> Data? {
        let neededFloats = framesPerPacket * Int(channels)
        guard interleavedF32.count >= neededFloats else { return nil }

        lock.lock()
        defer { lock.unlock() }
        guard let conv = converter else { return nil }

        var outData = Data(count: maxPacketSize)
        var ioPackets: UInt32 = 1
        var pktDesc = AudioStreamPacketDescription()

        let status: OSStatus = interleavedF32.withUnsafeBytes { inBuf in
            guard let inBase = inBuf.baseAddress else { return -50 }
            var feed = AacEncoderInputBufferContext(
                pcmBase: inBase,
                pcmByteLen: UInt32(neededFloats * MemoryLayout<Float>.size),
                consumed: false
            )
            return outData.withUnsafeMutableBytes { outBuf in
                guard let outBase = outBuf.baseAddress else { return -50 }
                var abl = AudioBufferList(
                    mNumberBuffers: 1,
                    mBuffers: AudioBuffer(
                        mNumberChannels: 2,
                        mDataByteSize: UInt32(outBuf.count),
                        mData: outBase
                    )
                )
                return withUnsafeMutablePointer(to: &feed) { feedPtr in
                    AudioConverterFillComplexBuffer(
                        conv,
                        aacEldEncodeInputProc,
                        UnsafeMutableRawPointer(feedPtr),
                        &ioPackets,
                        &abl,
                        &pktDesc
                    )
                }
            }
        }

        guard (status == noErr || status == kAacFeedDoneErr), ioPackets > 0 else {
            return nil
        }
        let byteLen = Int(pktDesc.mDataByteSize)
        guard byteLen > 0 && byteLen <= outData.count else { return nil }
        return outData.prefix(byteLen)
    }
}

/// Captures macOS system audio via `ScreenCaptureKit` (48kHz stereo, excluding self)
/// and encodes into patent-clean `AudioToolbox` `AAC-ELD-SBR` (with PCM Int16 fallback).
public final class SystemAudioCaptureStreamer: NSObject, SCStreamOutput, @unchecked Sendable {
    private let preferAacEld: Bool
    private let onSample: @Sendable (RawAudioSample) -> Void
    private let audioQueue = DispatchQueue(label: "com.sillicon.sc-audio")
    private let lock = NSLock()
    private var stream: SCStream?
    private var aacEncoder: AacEldAudioEncoder?
    private var pendingFloats: [Float] = []
    private var frameSeq: UInt64 = 0
    private var stopped = false

    public init(preferAacEld: Bool = true, onSample: @escaping @Sendable (RawAudioSample) -> Void) {
        self.preferAacEld = preferAacEld
        self.onSample = onSample
        super.init()
        if preferAacEld {
            self.aacEncoder = try? AacEldAudioEncoder()
        }
    }

    deinit {
        stop()
    }

    public func start() {
        SCShareableContent.getExcludingDesktopWindows(false, onScreenWindowsOnly: false) {
            [weak self] content, error in
            guard let self else { return }
            if let error {
                fputs("[SilliconAgent] audio SCShareableContent error: \(error)\n", stderr)
                return
            }
            guard let content, let primaryDisplay = content.displays.first else {
                return
            }
            let myPid = ProcessInfo.processInfo.processIdentifier
            let excludedApps = content.applications.filter { $0.processID == myPid }
            let filter = SCContentFilter(
                display: primaryDisplay,
                excludingApplications: excludedApps,
                exceptingWindows: []
            )
            let streamConfig = SCStreamConfiguration()
            streamConfig.width = 64
            streamConfig.height = 64
            streamConfig.minimumFrameInterval = CMTime(value: 1, timescale: 2)
            streamConfig.capturesAudio = true
            streamConfig.excludesCurrentProcessAudio = true
            streamConfig.sampleRate = 48_000
            streamConfig.channelCount = 2

            let scStream = SCStream(filter: filter, configuration: streamConfig, delegate: nil)
            do {
                try scStream.addStreamOutput(
                    self, type: .audio, sampleHandlerQueue: self.audioQueue)
            } catch {
                fputs("[SilliconAgent] audio addStreamOutput error: \(error)\n", stderr)
                return
            }

            self.lock.lock()
            let alreadyStopped = self.stopped
            if !alreadyStopped {
                self.stream = scStream
            }
            self.lock.unlock()
            if alreadyStopped { return }

            scStream.startCapture { err in
                if let err {
                    fputs("[SilliconAgent] audio startCapture error: \(err)\n", stderr)
                }
            }
        }
    }

    public func stop() {
        lock.lock()
        if stopped {
            lock.unlock()
            return
        }
        stopped = true
        let activeStream = stream
        stream = nil
        pendingFloats.removeAll()
        lock.unlock()
        activeStream?.stopCapture { _ in }
    }

    public func stream(
        _ stream: SCStream, didOutputSampleBuffer sampleBuffer: CMSampleBuffer,
        of type: SCStreamOutputType
    ) {
        guard type == .audio else { return }
        guard let fmt = CMSampleBufferGetFormatDescription(sampleBuffer),
            let asbdPtr = CMAudioFormatDescriptionGetStreamBasicDescription(fmt)
        else { return }
        let asbd = asbdPtr.pointee
        let channels = max(1, Int(asbd.mChannelsPerFrame))
        let isNonInterleaved = (asbd.mFormatFlags & kAudioFormatFlagIsNonInterleaved) != 0

        var bufferListSizeNeeded: Int = 0
        CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(
            sampleBuffer,
            bufferListSizeNeededOut: &bufferListSizeNeeded,
            bufferListOut: nil,
            bufferListSize: 0,
            blockBufferAllocator: nil,
            blockBufferMemoryAllocator: nil,
            flags: 0,
            blockBufferOut: nil
        )
        guard bufferListSizeNeeded >= MemoryLayout<AudioBufferList>.size else { return }

        let ablRaw = UnsafeMutableRawPointer.allocate(
            byteCount: bufferListSizeNeeded,
            alignment: MemoryLayout<AudioBufferList>.alignment
        )
        defer { ablRaw.deallocate() }
        let ablPtr = ablRaw.assumingMemoryBound(to: AudioBufferList.self)
        var blockBuf: CMBlockBuffer?
        let st = CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(
            sampleBuffer,
            bufferListSizeNeededOut: nil,
            bufferListOut: ablPtr,
            bufferListSize: bufferListSizeNeeded,
            blockBufferAllocator: kCFAllocatorDefault,
            blockBufferMemoryAllocator: kCFAllocatorDefault,
            flags: kCMSampleBufferFlag_AudioBufferList_Assure16ByteAlignment,
            blockBufferOut: &blockBuf
        )
        guard st == noErr else { return }

        let buffers = UnsafeMutableAudioBufferListPointer(ablPtr)
        guard let firstBuf = buffers.first, let firstData = firstBuf.mData else { return }

        var stereoChunk: [Float] = []
        if isNonInterleaved && buffers.count >= 2,
            let leftData = buffers[0].mData, let rightData = buffers[1].mData
        {
            let frameCount = min(
                Int(buffers[0].mDataByteSize) / MemoryLayout<Float>.size,
                Int(buffers[1].mDataByteSize) / MemoryLayout<Float>.size
            )
            let lPtr = leftData.assumingMemoryBound(to: Float.self)
            let rPtr = rightData.assumingMemoryBound(to: Float.self)
            stereoChunk.reserveCapacity(frameCount * 2)
            for i in 0..<frameCount {
                stereoChunk.append(lPtr[i])
                stereoChunk.append(rPtr[i])
            }
        } else {
            let totalFloats = Int(firstBuf.mDataByteSize) / MemoryLayout<Float>.size
            let fPtr = firstData.assumingMemoryBound(to: Float.self)
            if channels == 1 {
                stereoChunk.reserveCapacity(totalFloats * 2)
                for i in 0..<totalFloats {
                    stereoChunk.append(fPtr[i])
                    stereoChunk.append(fPtr[i])
                }
            } else if channels >= 2 {
                let frames = totalFloats / channels
                stereoChunk.reserveCapacity(frames * 2)
                for i in 0..<frames {
                    stereoChunk.append(fPtr[i * channels])
                    stereoChunk.append(fPtr[i * channels + 1])
                }
            }
        }
        guard !stereoChunk.isEmpty else { return }

        let pts = CMSampleBufferGetPresentationTimeStamp(sampleBuffer)
        let ptsUs = UInt64(max(0.0, CMTimeGetSeconds(pts) * 1_000_000.0))

        let packetSamples = 960 * 2
        lock.lock()
        if stopped {
            lock.unlock()
            return
        }
        pendingFloats.append(contentsOf: stereoChunk)
        var framesToEmit: [[Float]] = []
        while pendingFloats.count >= packetSamples {
            framesToEmit.append(Array(pendingFloats.prefix(packetSamples)))
            pendingFloats.removeFirst(packetSamples)
        }
        let audioEncoder = aacEncoder
        let startSeq = frameSeq
        frameSeq += UInt64(framesToEmit.count)
        lock.unlock()

        for (idx, chunk) in framesToEmit.enumerated() {
            let curSeq = startSeq + UInt64(idx)
            let samplePts = ptsUs + UInt64(idx) * 20_000
            if let audioEncoder, let aacBytes = audioEncoder.encodeFrame(interleavedF32: chunk) {
                let cookie = (curSeq % 50 == 0) ? audioEncoder.magicCookie : Data()
                onSample(
                    RawAudioSample(
                        ptsUs: samplePts,
                        codec: 1,
                        channels: 2,
                        sampleRateHz: 48_000,
                        magicCookie: cookie,
                        payload: aacBytes
                    )
                )
            } else {
                var pcmData = Data(capacity: chunk.count * 2)
                for s in chunk {
                    let clamped = max(-1.0, min(1.0, s))
                    var val = Int16((clamped * 32767.0).rounded()).littleEndian
                    withUnsafeBytes(of: &val) { pcmData.append(contentsOf: $0) }
                }
                onSample(
                    RawAudioSample(
                        ptsUs: samplePts,
                        codec: 0,
                        channels: 2,
                        sampleRateHz: 48_000,
                        magicCookie: Data(),
                        payload: pcmData
                    )
                )
            }
        }
    }
}
