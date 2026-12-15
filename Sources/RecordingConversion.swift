import Foundation

enum RecordingCodec: String, Codable, CaseIterable, Sendable, Identifiable {
    case mp3, aiff, m4a, wav, ogg, flac, aac

    var id: Self { self }
    var label: String { rawValue.uppercased() }
    var recordsNatively: Bool { self == .aiff || self == .wav }
    static var platformDefault: Self {
        #if os(macOS)
        .aiff
        #else
        .mp3
        #endif
    }

    var encoder: String {
        switch self {
        case .mp3: "libmp3lame"
        case .aiff: "pcm_s16be"
        case .m4a, .aac: "aac"
        case .wav: "pcm_s16le"
        case .ogg: "libvorbis"
        case .flac: "flac"
        }
    }
}

enum RecordingConversion {
    static func transcode(_ input: URL, to output: URL, codec: RecordingCodec, inputIsRaw: Bool = false) throws {
        var arguments = inputIsRaw ? ["-f", "s16le", "-ar", "16000", "-ac", "1"] : []
        arguments += ["-i", input.path, "-map", "0:a:0", "-vn", "-c:a", codec.encoder]
        let temporary = output.deletingLastPathComponent()
            .appendingPathComponent(".encoding-" + UUID().uuidString + "." + codec.rawValue)
        defer { try? FileManager.default.removeItem(at: temporary) }
        try run(arguments + [temporary.path])
        try FileManager.default.moveItem(at: temporary, to: output)
    }

    static func decodePCM(_ input: URL, to output: URL) throws {
        try run(["-i", input.path, "-map", "0:a:0", "-vn", "-ar", "16000", "-ac", "1", "-f", "s16le", output.path])
    }

    private static func run(_ arguments: [String]) throws {
        let bundled = Bundle.main.url(forAuxiliaryExecutable: "ffmpeg")
        let testHelper = Bundle.main.bundleURL.pathExtension == "app" ? nil
            : ProcessInfo.processInfo.environment["FFMPEG_PATH"].map { URL(fileURLWithPath: $0) }
        guard let binary = bundled ?? testHelper, FileManager.default.isExecutableFile(atPath: binary.path) else {
            throw AppError.message("The FFmpeg helper is missing from the app bundle.")
        }
        let process = Process()
        let errors = Pipe()
        process.executableURL = binary
        process.arguments = ["-nostdin", "-hide_banner", "-loglevel", "error", "-n"] + arguments
        process.standardOutput = FileHandle.nullDevice
        process.standardError = errors
        try process.run()
        let detail = String(decoding: errors.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
            .trimmingCharacters(in: .whitespacesAndNewlines)
        process.waitUntilExit()
        guard process.terminationStatus == 0 else {
            throw AppError.message(detail.isEmpty ? "FFmpeg could not process the recording." : detail)
        }
    }
}
