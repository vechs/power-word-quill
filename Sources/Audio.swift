import AVFoundation
import Foundation

enum AudioSource: String, Codable {
    case foundry = "Foundry"
    case discord = "Discord"
    case microphone = "Microphone"
}

struct Speech {
    let source: AudioSource
    let samples: [Float]
    let time: Date
    let speaker: String
    let speakerNames: Set<String>
    var speakerCounts: [String: Int] = [:]
    var recordingOffset: TimeInterval?

    var dominantSpeaker: String? {
        speakerCounts.max { lhs, rhs in
            lhs.value == rhs.value ? lhs.key > rhs.key : lhs.value < rhs.value
        }?.key
    }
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
                      speaker: included.sorted().joined(separator: " / "), speakerNames: included,
                      speakerCounts: item.speakerCounts.filter { included.contains($0.key) },
                      recordingOffset: item.recordingOffset)
    }
}

// Keep transcript timestamps on the original clock while compressing breaks
// out of the saved audio. Never accept a delayed packet from the paused interval.
struct CaptureTimeline {
    private var pauseStart: TimeInterval?
    private var resumedAt = -Double.infinity
    private(set) var excluded: TimeInterval = 0

    var paused: Bool { pauseStart != nil }
    mutating func setPaused(_ value: Bool, at hostTime: TimeInterval) {
        guard paused != value else { return }
        if let pauseStart {
            excluded += max(0, hostTime - pauseStart)
            resumedAt = hostTime
            self.pauseStart = nil
        } else {
            pauseStart = hostTime
        }
    }

    func recordingTime(for hostTime: TimeInterval) -> TimeInterval? {
        guard !paused, hostTime >= resumedAt else { return nil }
        return hostTime - excluded
    }

    func waypoint(for elapsed: TimeInterval) -> TimeInterval? {
        excluded > 0 ? max(0, elapsed - excluded) : nil
    }
}

enum MicrophoneStatus: String {
    case waiting = "Waiting for input"
    case noBuffers = "No input received"
    case quiet = "Input is quiet"
    case silent = "Check mute"
    case voice = "Voice detected"
    case unreadable = "Microphone error"
}

final class SpeechGate {
    static let rate = 16_000
    private let gate = call_notes_gate_new()!

    deinit { call_notes_gate_free(gate) }

    static func threshold(for source: AudioSource) -> Float {
        call_notes_speech_threshold(source == .microphone)
    }

    func ingest(_ samples: [Float], time: Date, source: AudioSource, remote: Set<String>, rms: Float, remoteSpeechPresent: Bool = false) -> Speech? {
        let names = remote.isEmpty ? "[]" : (try? JSONEncoder().encode(remote)).map {
            String(decoding: $0, as: UTF8.self)
        } ?? "[]"
        return samples.withUnsafeBufferPointer {
            unpack(call_notes_gate_ingest(gate, $0.baseAddress, $0.count, time.timeIntervalSinceReferenceDate,
                                          source == .microphone, names, rms, remoteSpeechPresent), source: source)
        }
    }

    func finish(_ source: AudioSource) -> Speech? {
        unpack(call_notes_gate_finish(gate, source == .microphone), source: source)
    }

    private func unpack(_ packet: OpaquePointer?, source: AudioSource) -> Speech? {
        guard let packet else { return nil }
        defer { call_notes_packet_free(packet) }
        guard let json = call_notes_packet_metadata(packet) else { return nil }
        defer { call_notes_audio_text_free(json) }
        struct Metadata: Decodable {
            let time: Double
            let speaker: String
            let speaker_counts: [String: Int]
        }
        var count = 0
        guard let metadata = try? JSONDecoder().decode(Metadata.self, from: Data(String(cString: json).utf8)),
              let samples = call_notes_packet_samples(packet, &count) else { return nil }
        return Speech(source: source, samples: Array(UnsafeBufferPointer(start: samples, count: count)),
                      time: Date(timeIntervalSinceReferenceDate: metadata.time), speaker: metadata.speaker,
                      speakerNames: Set(metadata.speaker_counts.keys), speakerCounts: metadata.speaker_counts)
    }
}

final class WhisperEngine {
    private let context: OpaquePointer

    static var bundledModel: URL? { Bundle.main.url(forResource: "ggml-small.en-q5_1", withExtension: "bin") }

    init(useGPU: Bool = true, model: URL? = WhisperEngine.bundledModel) throws {
        guard let model,
              let context = call_notes_whisper_open(model.path, useGPU) else {
            throw AppError.message("Whisper could not load the bundled model. Rebuild Power Word Quill and try again.")
        }
        self.context = context
    }

    deinit { call_notes_whisper_close(context) }

    func indexVault(_ path: String) -> Int {
        Int(call_notes_whisper_vault(context, path))
    }

    func decode(_ samples: [Float]) throws -> String {
        guard let result = samples.withUnsafeBufferPointer({
            call_notes_whisper_decode(context, $0.baseAddress, $0.count)
        }) else { throw AppError.message("Whisper could not decode a speech segment.") }
        defer { call_notes_audio_text_free(result) }
        return String(cString: result).trimmingCharacters(in: .whitespacesAndNewlines)
    }
}

enum AppError: LocalizedError {
    case message(String)
    var errorDescription: String? {
        switch self { case .message(let explanation): explanation }
    }
}
