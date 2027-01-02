import AVFoundation
import Accelerate
import Foundation

func check(_ condition: @autoclosure () -> Bool, _ description: String) {
    guard condition() else {
        FileHandle.standardError.write(Data(("FAIL: " + description + "\n").utf8))
        exit(1)
    }
}

func sampleBuffer(format: AVAudioFormat, frames: Int, distinctChannels: Bool = false, signal: (Int) -> Float) -> CMSampleBuffer {
    let pcm = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(frames))!
    pcm.frameLength = pcm.frameCapacity
    if let integer = pcm.int16ChannelData {
        for frame in 0..<frames {
            for channel in 0..<Int(format.channelCount) {
                integer[0][frame * Int(format.channelCount) + channel] = Int16((signal(frame) + (distinctChannels ? Float(channel) / 10 : 0)) * 32_767)
            }
        }
    } else if let float = pcm.floatChannelData {
        for channel in 0..<Int(format.channelCount) {
            for frame in 0..<frames {
                float[channel][frame] = signal(frame)
            }
        }
    }
    var description: CMAudioFormatDescription?
    check(CMAudioFormatDescriptionCreate(allocator: nil, asbd: format.streamDescription, layoutSize: 0,
                                         layout: nil, magicCookieSize: 0, magicCookie: nil, extensions: nil,
                                         formatDescriptionOut: &description) == noErr, "Construct audio format")
    var timing = CMSampleTimingInfo(duration: CMTime(value: 1, timescale: CMTimeScale(format.sampleRate)),
                                    presentationTimeStamp: .zero, decodeTimeStamp: .invalid)
    var sample: CMSampleBuffer?
    check(CMSampleBufferCreate(allocator: nil, dataBuffer: nil, dataReady: false, makeDataReadyCallback: nil,
                               refcon: nil, formatDescription: description, sampleCount: frames,
                               sampleTimingEntryCount: 1, sampleTimingArray: &timing, sampleSizeEntryCount: 0,
                               sampleSizeArray: nil, sampleBufferOut: &sample) == noErr, "Create PCM sample")
    let sampleBuffer = sample!
    check(CMSampleBufferSetDataBufferFromAudioBufferList(sampleBuffer, blockBufferAllocator: nil,
          blockBufferMemoryAllocator: nil, flags: UInt32(kCMSampleBufferFlag_AudioBufferList_Assure16ByteAlignment),
          bufferList: pcm.audioBufferList) == noErr, "Copy fixture PCM into CMSampleBuffer")
    check(CMSampleBufferSetDataReady(sampleBuffer) == noErr, "Set data ready")
    return sampleBuffer
}

let hardware = AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: 44_100, channels: 2, interleaved: true)!
let playback = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: 48_000, channels: 2, interleaved: false)!
var converter = AudioNormalizer()

for config in [hardware, playback] {
    let samples = try converter.samples(from: sampleBuffer(format: config, frames: Int(config.sampleRate) / 10) {
        Float(sin(2 * .pi * 440 * Double($0) / config.sampleRate)) * 0.009
    })
    check((1_550...1_650).contains(samples.count), "Resampled 100ms to ~1,600 frames, got \(samples.count)")
    let rms = vDSP.rootMeanSquare(samples)
    check(rms >= 0.004 && rms < 0.012, "Quiet signal survives conversion: \(rms)")
}
print("PASS: both interleaved 44.1 kHz Int16 and planar 48 kHz Float32 preserve quiet speech-level audio")

var arrayConverter = AudioNormalizer()
arrayConverter.array = true
let arrayFormat = AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: 16_000, interleaved: true,
    channelLayout: AVAudioChannelLayout(layoutTag: kAudioChannelLayoutTag_DiscreteInOrder | 6)!)
let channels = try arrayConverter.samples(from: sampleBuffer(format: arrayFormat, frames: 320, distinctChannels: true) { _ in 0 })
check(channels.count == 320 * 6, "Preserve six channels")
for (i, value) in channels.enumerated() {
    check(abs(value - Float(i % 6) / 10) < 0.001, "Preserve raw channel order")
}
do {
    _ = try arrayConverter.samples(from: sampleBuffer(format: hardware, frames: 320) { _ in 0 })
    check(false, "Reject stereo array input")
} catch AppError.message { }
print("PASS: six-channel input remains interleaved and stereo is rejected in array mode")

let root = URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
let wav = try AVAudioFile(forReading: root.appendingPathComponent(".build/whisper-1.9.6/samples/jfk.wav"))
let pcm = AVAudioPCMBuffer(pcmFormat: wav.processingFormat, frameCapacity: AVAudioFrameCount(wav.length))!
try wav.read(into: pcm)
let clip = pcm.floatChannelData!.pointee
let seconds = Double(pcm.frameLength) / pcm.format.sampleRate
var micConverter = AudioNormalizer()
var audio = [Float]()
let chunk = 2_205
let totalFrames = Int((seconds + 0.7) * hardware.sampleRate)
for offset in stride(from: 0, to: totalFrames, by: chunk) {
    let sample = sampleBuffer(format: hardware, frames: min(chunk, totalFrames - offset)) { frame in
        let index = Int(Double(offset + frame) * pcm.format.sampleRate / hardware.sampleRate)
        return index < pcm.frameLength ? clip[index] * 0.25 : 0
    }
    let converted = try micConverter.samples(from: sample)
    audio.append(contentsOf: converted)
}
// The Rust desktop test consumes these normalized samples through its own gate.
try audio.withUnsafeBytes { bytes in
    try Data(bytes).write(to: URL(fileURLWithPath: CommandLine.arguments[1]))
}

// Exercise the same scheduling loop as the helper without opening a device.
// Simulate three 40 ms slots and an extra 160 ms of output latency. Waiting
// for device presentation to release every slot would repeatedly starve it.
for count in [0, 1, 2, 120] {
    var remaining = count
    var scheduled = 0
    var starts = [Int]()
    var freeAt = [0, 0, 0]
    var rendered = 0
    streamPlayback(read: {
        guard remaining > 0 else { return nil }
        remaining -= 1
        return pcm
    }, start: {
        starts.append(scheduled)
    }, schedule: { _, type, done in
        let slot = scheduled % freeAt.count
        check(freeAt[slot] <= rendered, "No underrun on delayed output")
        rendered += 40
        freeAt[slot] = rendered + (type == .dataPlayedBack ? 160 : 0)
        scheduled += 1
        check(type == (scheduled == count ? .dataPlayedBack : .dataRendered), "Drain only the last buffer")
        done(type)
    })
    check(scheduled == count, "Play every buffer")
    check(starts == (count == 0 ? [] : [min(count, 2)]), "Prime once, including short clips")
}
print("PASS: playback primes and drains without waiting for device latency between buffers")

// Stop while the next buffer is being prepared. The caller must see an error
// instead of treating a failed decoder or allocator as ordinary end of input.
do {
    var attempt = 0
    try streamPlayback(read: {
        attempt += 1
        guard attempt < 3 else { throw AppError.message("Synthetic decoder failure") }
        return pcm
    }, start: { check(false, "Cancelled before priming") }, schedule: { _, type, done in done(type) })
    check(false, "Expected playback failure")
} catch AppError.message { }
print("PASS: decoder failure propagates during playback priming")
