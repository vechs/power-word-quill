import AVFoundation
import Foundation

enum AudioSource: String, Codable {
    case discord = "Discord"
    case microphone = "Microphone"
}

struct Speech {
    let source: AudioSource
    let samples: [Float]
    let time: Date
    let speaker: String
    let speakerNames: Set<String>
}

struct IgnoredSpeakers: Equatable, Sendable {
    private(set) var names: [String] = []
    let skipUnidentifiedWhenFiltering: Bool

    var skipsUnidentified: Bool { skipUnidentifiedWhenFiltering && !names.isEmpty }

    init(_ names: [String] = [], skipUnidentifiedWhenFiltering: Bool = true) {
        self.skipUnidentifiedWhenFiltering = skipUnidentifiedWhenFiltering
        for rawName in names {
            let name = rawName.trimmingCharacters(in: .whitespacesAndNewlines)
            if !name.isEmpty && !contains(name) { self.names.append(name) }
        }
        self.names.sort { $0.localizedStandardCompare($1) == .orderedAscending }
    }

    func contains(_ name: String) -> Bool {
        let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        return names.contains { $0.caseInsensitiveCompare(trimmed) == .orderedSame }
    }

    func includedNames(from active: Set<String>) -> Set<String> {
        active.filter { !contains($0) }
    }

    func filtered(_ item: Speech) -> Speech? {
        guard item.source == .discord else { return item }
        guard !item.speakerNames.isEmpty else { return skipsUnidentified ? nil : item }
        let included = includedNames(from: item.speakerNames)
        guard !included.isEmpty else { return nil }
        guard included != item.speakerNames else { return item }
        return Speech(source: item.source, samples: item.samples, time: item.time,
                      speaker: included.sorted().joined(separator: " / "), speakerNames: included)
    }
}

enum MicrophoneStatus: String {
    case waiting = "Waiting for input"
    case noBuffers = "No input received"
    case quiet = "Input is quiet"
    case voice = "Voice detected"
    case unreadable = "Microphone error"
}

struct AudioNormalizer {
    private static let output = AVAudioFormat(commonFormat: .pcmFormatFloat32,
                                              sampleRate: Double(SpeechGate.rate), channels: 1, interleaved: false)!
    private var converter: AVAudioConverter?

    mutating func samples(from sample: CMSampleBuffer) throws -> [Float] {
        guard sample.numSamples > 0 else { return [] }
        guard var description = sample.formatDescription?.audioStreamBasicDescription,
              description.mFormatID == kAudioFormatLinearPCM,
              let format = AVAudioFormat(streamDescription: &description),
              format.sampleRate > 0 else {
            throw AppError.message("The input did not provide PCM audio.")
        }
        if converter?.inputFormat != format {
            converter = AVAudioConverter(from: format, to: Self.output)
            converter?.primeMethod = .none
        }
        guard let converter else { throw AppError.message("Could not configure the audio converter.") }
        return try sample.withAudioBufferList { buffers, _ in
            let frameCount = sample.numSamples
            let bytesPerFrame = Int(description.mBytesPerFrame)
            let expectedBuffers = format.isInterleaved ? 1 : Int(format.channelCount)
            guard bytesPerFrame > 0, buffers.count == expectedBuffers,
                  buffers.allSatisfy({ $0.mData != nil && Int($0.mDataByteSize) >= frameCount * bytesPerFrame }) else {
                throw AppError.message("The input provided an invalid audio buffer.")
            }
            let capacity = AVAudioFrameCount(ceil(Double(frameCount) * Self.output.sampleRate / format.sampleRate)) + 64
            guard let output = AVAudioPCMBuffer(pcmFormat: Self.output, frameCapacity: capacity) else {
                throw AppError.message("Could not allocate converted audio.")
            }

            var consumed = 0
            var conversionError: NSError?
            let result = converter.convert(to: output, error: &conversionError) { requested, status in
                let frames = min(Int(requested), frameCount - consumed)
                guard frames > 0,
                      let input = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(frames)) else {
                    status.pointee = .noDataNow
                    return nil
                }
                input.frameLength = AVAudioFrameCount(frames)
                let destination = UnsafeMutableAudioBufferListPointer(input.mutableAudioBufferList)
                for index in buffers.indices {
                    guard let source = buffers[index].mData, let target = destination[index].mData else {
                        status.pointee = .noDataNow
                        return nil
                    }
                    target.copyMemory(from: source.advanced(by: consumed * bytesPerFrame), byteCount: frames * bytesPerFrame)
                }
                // The converter can request fewer frames than the capture callback supplied.
                consumed += frames
                status.pointee = .haveData
                return input
            }
            guard result != .error, consumed == frameCount, let pointer = output.floatChannelData?.pointee else {
                converter.reset()
                throw conversionError ?? AppError.message("Could not convert audio for Whisper.")
            }
            return Array(UnsafeBufferPointer(start: pointer, count: Int(output.frameLength)))
        }
    }
}

struct SpeechGate {
    static let rate = 16_000
    static func threshold(for source: AudioSource) -> Float {
        switch source {
        case .microphone: 0.004
        case .discord: 0.006
        }
    }

    private var lead: [Float] = []
    private var utterance: [Float] = []
    private var start = Date()
    private var voicedSamples = 0
    private var micWithoutDiscord = 0
    private var silence = 0
    private var speakers = Set<String>()
    private var overlap = false

    mutating func ingest(_ samples: [Float], time: Date, source: AudioSource, remote: Set<String>, rms: Float, remoteSpeechPresent: Bool = false) -> Speech? {
        let voiced = rms >= Self.threshold(for: source)
        var previous: Speech?
        if voiced, source == .discord, voicedSamples >= 3_200, speakers.count == 1,
           remote.count == 1, speakers.isDisjoint(with: remote) {
            previous = finish(source)
        }
        if voiced {
            if utterance.isEmpty {
                start = time.addingTimeInterval(-Double(lead.count) / Double(Self.rate))
                utterance = lead
                lead.removeAll(keepingCapacity: true)
            }
            voicedSamples += samples.count
            if source == .microphone, !remoteSpeechPresent { micWithoutDiscord += samples.count }
            silence = 0
            speakers.formUnion(remote)
            overlap = overlap || remote.count > 1
        } else if utterance.isEmpty {
            lead.append(contentsOf: samples)
            if lead.count > 3_200 { lead.removeFirst(lead.count - 3_200) }
            return nil
        } else {
            silence += samples.count
        }
        utterance.append(contentsOf: samples)
        if silence >= 8_000 || utterance.count >= 6 * Self.rate {
            return finish(source)
        }
        return previous
    }

    mutating func finish(_ source: AudioSource) -> Speech? {
        defer {
            utterance.removeAll(keepingCapacity: true)
            voicedSamples = 0
            micWithoutDiscord = 0
            silence = 0
            speakers.removeAll(keepingCapacity: true)
            overlap = false
        }
        guard voicedSamples >= 3_200 else { return nil }
        let speaker: String
        if source == .microphone {
            speaker = micWithoutDiscord >= 3_200 ? "Nettle" : "Microphone"
        } else if overlap || speakers.count > 1 {
            speaker = speakers.sorted().joined(separator: " / ")
        } else {
            speaker = speakers.first ?? "Discord speaker"
        }
        let trim = max(0, silence - 2_400)
        return Speech(source: source, samples: Array(utterance.dropLast(trim)), time: start,
                      speaker: speaker, speakerNames: speakers)
    }
}

final class WhisperEngine {
    private let context: OpaquePointer

    init(useGPU: Bool = true, model: URL? = Bundle.main.url(forResource: "ggml-small.en-q5_1", withExtension: "bin")) throws {
        guard let model,
              let context = call_whisper_open(model.path, useGPU) else {
            throw AppError.message("Whisper could not load the bundled model. Rebuild Call Notes and try again.")
        }
        self.context = context
    }

    deinit { call_whisper_close(context) }

    func decode(_ samples: [Float]) throws -> String {
        let prompt = "Raduemia. The Raduemian Codex. Article, subsection, Warden, Magistrate, the Sundering."
        guard let result = samples.withUnsafeBufferPointer({
            call_whisper_decode(context, $0.baseAddress, Int32($0.count), prompt)
        }) else { throw AppError.message("Whisper could not decode a speech segment.") }
        defer { call_whisper_free_text(result) }
        return String(cString: result).trimmingCharacters(in: .whitespacesAndNewlines)
    }
}

enum AppError: LocalizedError {
    case message(String)
    var errorDescription: String? {
        switch self { case .message(let explanation): explanation }
    }
}
