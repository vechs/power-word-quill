import Foundation

struct TranscriptLine: Codable, Identifiable {
    let id: UUID
    let session: UUID
    let sessionStart: Date
    let time: Date
    var speaker: String
    let source: AudioSource
    var text: String
    var durationMs: Int? = nil
    var actor: String? = nil
    var originalText: String? = nil
    var speakerDurationsMs: [String: Int]? = nil

    mutating func apply(_ correction: TranscriptCorrection) {
        switch correction {
        case .actor(let value): actor = value
        case .speaker(let value): speaker = value
        case .text(let value):
            if originalText == nil { originalText = text }
            text = value
        }
    }
}

struct TranscriptPanelRow: Identifiable {
    let line: TranscriptLine
    let startsPanel: Bool
    let endsPanel: Bool

    var id: UUID { line.id }

    // Filter each original turn separately so hidden entries from another speaker
    // do not join two panels that were distinct in the conversation.
    static func layout(_ lines: [TranscriptLine], including: (TranscriptLine) -> Bool) -> [Self] {
        var rows: [Self] = []
        var visible: [TranscriptLine] = []
        var last: TranscriptLine?

        func finishPanel() {
            for (index, line) in visible.enumerated() {
                rows.append(Self(line: line, startsPanel: index == 0, endsPanel: index == visible.count - 1))
            }
            visible.removeAll(keepingCapacity: true)
        }

        for line in lines {
            if let last, last.session != line.session || last.speaker != line.speaker { finishPanel() }
            if including(line) { visible.append(line) }
            last = line
        }
        finishPanel()
        return rows
    }
}

struct TranscriptSession: Identifiable {
    let id: UUID
    let start: Date

    static func list(lines: [TranscriptLine], recordings: [UUID: TranscriptRecording]) -> [Self] {
        var starts = recordings.mapValues(\.start)
        for line in lines { starts[line.session] = line.sessionStart }
        return starts.map { Self(id: $0.key, start: $0.value) }.sorted {
            ($0.start, $0.id.uuidString) > ($1.start, $1.id.uuidString)
        }
    }
}

struct TranscriptHighlight: Codable, Identifiable, Equatable {
    let id: UUID
    let lineID: UUID
    let location: Int
    let length: Int
    var quote: String? = nil

    init(lineID: UUID, range: NSRange, quote: String? = nil) {
        id = UUID()
        self.lineID = lineID
        location = range.location
        length = range.length
        self.quote = quote
    }

    var range: NSRange { NSRange(location: location, length: length) }

    func excerpt(in line: TranscriptLine) -> String? {
        quote?.trimmingCharacters(in: .whitespacesAndNewlines) ?? excerpt(in: line.originalText ?? line.text)
    }

    func range(in line: TranscriptLine) -> NSRange? {
        if quote == nil && line.originalText == nil { return excerpt(in: line.text) == nil ? nil : range }
        guard let anchor = excerpt(in: line), !anchor.isEmpty else { return nil }
        if excerpt(in: line.text) == anchor { return range }
        guard let match = line.text.range(of: anchor, options: .literal),
              line.text.range(of: anchor, options: .literal, range: match.upperBound..<line.text.endIndex) == nil else { return nil }
        return NSRange(match, in: line.text)
    }

    func excerpt(in text: String) -> String? {
        guard location >= 0, length > 0, location <= text.utf16.count,
              length <= text.utf16.count - location, let selected = Range(range, in: text) else { return nil }
        let excerpt = text[selected].trimmingCharacters(in: .whitespacesAndNewlines)
        return excerpt.isEmpty ? nil : excerpt
    }
}

struct TranscriptRecording: Equatable {
    let start: Date
    let url: URL
}

struct TranscriptArchive {
    let folder: URL
    private var bin: URL { folder.appendingPathComponent("Bin", isDirectory: true) }
    private var actorsFile: URL { folder.appendingPathComponent("actors.json") }
    var importedPDF: URL { folder.appendingPathComponent("Codex.pdf") }

    init(folder: URL) throws {
        self.folder = folder
        try RustTranscriptStorage.execute("directory", ["path": folder.path])
    }

    func load(inBin: Bool = false) throws -> [TranscriptLine] {
        try RustTranscriptStorage.value("archive_load", ["folder": directory(inBin: inBin).path])
    }

    func feedSessions() throws -> [UUID] {
        try packages(inBin: false).compactMap { item in
            guard FileManager.default.fileExists(atPath: item.appendingPathComponent("feed-journal.jsonl").path) else { return nil }
            return UUID(uuidString: item.deletingPathExtension().lastPathComponent)
        }
    }

    func journal(for session: UUID) throws -> URL {
        try preparePackage(for: session).appendingPathComponent("feed-journal.jsonl")
    }

    func loadActors() throws -> [String] {
        try RustTranscriptStorage.optionalValue("read_json", ["path": actorsFile.path]) ?? []
    }

    func writeActors(_ actors: [String]) throws {
        try write(actors, to: actorsFile)
    }

    func loadRecordings(inBin: Bool = false) throws -> [UUID: TranscriptRecording] {
        var recordings: [UUID: TranscriptRecording] = [:]
        for item in try packages(inBin: inBin) {
            guard let id = UUID(uuidString: item.deletingPathExtension().lastPathComponent),
                  let recording = try recording(for: id, inBin: inBin) else { continue }
            recordings[id] = recording
        }
        return recordings
    }

    func prepareRecording(for session: UUID, start: Date) throws -> URL {
        let package = try preparePackage(for: session)
        try write(start, to: package.appendingPathComponent("recording-start.json"))
        return package.appendingPathComponent("recording.wav")
    }

    func recording(for session: UUID, inBin: Bool = false) throws -> TranscriptRecording? {
        let package = package(for: session, inBin: inBin)
        let url = package.appendingPathComponent("recording.wav")
        guard FileManager.default.fileExists(atPath: url.path) else { return nil }
        let start: Date = try RustTranscriptStorage.value("read_json", [
            "path": package.appendingPathComponent("recording-start.json").path,
        ])
        return TranscriptRecording(start: start, url: url)
    }

    func loadBinnedEntries(for session: UUID) throws -> Set<UUID> {
        let url = package(for: session, inBin: false).appendingPathComponent("binned-entries.json")
        return try RustTranscriptStorage.optionalValue("read_json", ["path": url.path]) ?? []
    }

    func writeBinnedEntries(_ ids: Set<UUID>, for session: UUID) throws {
        try write(ids, to: preparePackage(for: session).appendingPathComponent("binned-entries.json"))
    }

    func loadHighlights(for session: UUID) throws -> [TranscriptHighlight] {
        let url = package(for: session, inBin: false).appendingPathComponent("highlights.json")
        return try RustTranscriptStorage.optionalValue("read_json", ["path": url.path]) ?? []
    }

    func writeHighlights(_ highlights: [TranscriptHighlight], for session: UUID) throws {
        try write(highlights, to: preparePackage(for: session).appendingPathComponent("highlights.json"))
    }

    func move(_ session: UUID, toBin: Bool) throws {
        try RustTranscriptStorage.execute("move_session", ["folder": folder.path, "session": session.uuidString, "to_bin": toBin])
    }

    func append(_ line: TranscriptLine) throws {
        try RustTranscriptStorage.execute("append_line", [
            "folder": folder.path, "session": line.session.uuidString, "line": RustTranscriptStorage.encoded(line),
        ])
    }

    private func write(_ value: some Encodable, to url: URL) throws {
        try RustTranscriptStorage.execute("write_json", ["path": url.path, "value": RustTranscriptStorage.encoded(value)])
    }

    private func packages(inBin: Bool) throws -> [URL] {
        let paths: [String] = try RustTranscriptStorage.value("list_packages", ["folder": directory(inBin: inBin).path])
        return paths.map { URL(fileURLWithPath: $0, isDirectory: true) }
    }

    private func directory(inBin: Bool) -> URL { inBin ? bin : folder }

    private func package(for session: UUID, inBin: Bool) -> URL {
        directory(inBin: inBin).appendingPathComponent(session.uuidString + ".session", isDirectory: true)
    }

    private func preparePackage(for session: UUID) throws -> URL {
        let path: String = try RustTranscriptStorage.value("prepare_package", ["folder": folder.path, "session": session.uuidString])
        return URL(fileURLWithPath: path, isDirectory: true)
    }
}
