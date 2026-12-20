import AVFoundation
import Accelerate
import Foundation

func check(_ condition: @autoclosure () -> Bool, _ description: String) {
    guard condition() else {
        FileHandle.standardError.write(Data(("FAIL: " + description + "\n").utf8))
        exit(1)
    }
}

func sampleBuffer(format: AVAudioFormat, frames: Int, signal: (Int) -> Float) -> CMSampleBuffer {
    let pcm = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(frames))!
    pcm.frameLength = pcm.frameCapacity
    if let integer = pcm.int16ChannelData {
        for frame in 0..<frames {
            for channel in 0..<Int(format.channelCount) {
                integer[0][frame * Int(format.channelCount) + channel] = Int16(signal(frame) * 32_767)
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
var timeline = CaptureTimeline()
check(timeline.recordingTime(for: 45) == 45 && timeline.waypoint(for: 5) == nil, "Ordinary time before pausing")
timeline.setPaused(true, at: 50)
timeline.setPaused(true, at: 60)
check(timeline.recordingTime(for: 65) == nil, "Suppress paused packets")
timeline.setPaused(false, at: 100)
check(timeline.recordingTime(for: 99.9) == nil, "Reject paused audio arriving after resume")
check(timeline.recordingTime(for: 101) == 51 && timeline.waypoint(for: 61) == 11,
      "Playback waypoint and recorder skip the same break")
timeline.setPaused(true, at: 120)
timeline.setPaused(false, at: 160)
check(timeline.recordingTime(for: 161) == 71 && timeline.waypoint(for: 121) == 31,
      "Repeated pauses preserve elapsed transcript timestamps")
let overlap = Speech(source: .discord, samples: [], time: Date(), speaker: "A / B / Bot",
                     speakerNames: ["A", "B", "Bot"], speakerCounts: ["A": 20, "B": 20, "Bot": 120],
                     recordingOffset: 31)
let filtered = IgnoredSpeakers(["Bot"]).filtered(overlap)
check(filtered?.recordingOffset == 31 && filtered?.dominantSpeaker == "A",
      "Overlap filtering preserves waypoints and deterministic tie-breaking")
print("PASS: pause timing, delayed buffers and speaker filtering preserve playback waypoints")
let playback = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: 48_000, channels: 2, interleaved: false)!
var converter = AudioNormalizer()

for config in [hardware, playback] {
    let samples = try converter.samples(from: sampleBuffer(format: config, frames: Int(config.sampleRate) / 10) {
        Float(sin(2 * .pi * 440 * Double($0) / config.sampleRate)) * 0.009
    })
    check((1_550...1_650).contains(samples.count), "Resampled 100ms to ~1,600 frames, got \(samples.count)")
    let rms = vDSP.rootMeanSquare(samples)
    check(rms >= SpeechGate.threshold(for: .microphone) && rms < 0.012, "Quiet signal survives conversion and gate: \(rms)")
    let gate = SpeechGate()
    let time = Date()
    for _ in 0..<4 {
        _ = gate.ingest(samples, time: time, source: .microphone, remote: [], rms: rms)
    }
    check(gate.finish(.microphone)?.speaker == "You", "Quiet mic-only audio is attributed to the local speaker")
}
print("PASS: both interleaved 44.1 kHz Int16 and planar 48 kHz Float32 preserve quiet speech-level audio")

let root = URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
let wav = try AVAudioFile(forReading: root.appendingPathComponent(".build/whisper-1.9.6/samples/jfk.wav"))
let pcm = AVAudioPCMBuffer(pcmFormat: wav.processingFormat, frameCapacity: AVAudioFrameCount(wav.length))!
try wav.read(into: pcm)
let clip = pcm.floatChannelData!.pointee
let seconds = Double(pcm.frameLength) / pcm.format.sampleRate
var micConverter = AudioNormalizer()
let gate = SpeechGate()
var utterances: [Speech] = []
let chunk = 2_205
let totalFrames = Int((seconds + 0.7) * hardware.sampleRate)
let start = Date()
for offset in stride(from: 0, to: totalFrames, by: chunk) {
    let sample = sampleBuffer(format: hardware, frames: min(chunk, totalFrames - offset)) { frame in
        let index = Int(Double(offset + frame) * pcm.format.sampleRate / hardware.sampleRate)
        return index < pcm.frameLength ? clip[index] * 0.25 : 0
    }
    let converted = try micConverter.samples(from: sample)
    if let speech = gate.ingest(converted, time: start.addingTimeInterval(Double(offset) / hardware.sampleRate),
                                source: .microphone, remote: [], rms: vDSP.rootMeanSquare(converted)) {
        utterances.append(speech)
    }
}
if let tail = gate.finish(.microphone) { utterances.append(tail) }
check(!utterances.isEmpty && utterances.allSatisfy { $0.speaker == "You" }, "Detected mic-only phrases from recorded speech")
func transcribe(_ speech: [Speech]) throws -> String {
    let whisper = try WhisperEngine(useGPU: CommandLine.arguments.contains("--metal"),
                                    model: root.appendingPathComponent(".build/ggml-small.en-q5_1.bin"))
    return try speech.map { try whisper.decode($0.samples) }.joined(separator: " ")
}
let transcript = try transcribe(utterances)
check(transcript.localizedCaseInsensitiveContains("my fellow Americans"), "Whisper gets words from the microphone pipeline: \(transcript)")
check(transcript.localizedCaseInsensitiveContains("what your country can do for you"), "Whisper transcribed recorded speech: \(transcript)")
print("PASS: recorded speech produced \(utterances.count) microphone lines through normalization, gating and Whisper")
print(transcript)
