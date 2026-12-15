import Foundation

struct TranscriptLine: Codable, Identifiable {
    let id: UUID
    let session: UUID
    let sessionStart: Date
    let time: Date
    let speaker: String
    let source: AudioSource
    var text: String
    var durationMs: Int? = nil
    var actor: String? = nil
    var originalText: String? = nil

    mutating func apply(_ correction: TranscriptCorrection) {
        switch correction {
        case .actor(let value): actor = value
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
        try makeDirectory(folder)
    }

    func load(inBin: Bool = false) throws -> [TranscriptLine] {
        let contents = try items(inBin: inBin)
        let documents = contents.compactMap { item -> URL? in
            switch item.pathExtension {
            case "jsonl": return item
            case "session": return existing(item.appendingPathComponent("transcript.jsonl"))
            default: return nil
            }
        }
        let decoder = JSONDecoder()
        let saved: [TranscriptLine] = try documents.flatMap { file in
            try Data(contentsOf: file).split(separator: 0x0a).compactMap {
                // A forced quit can leave an incomplete final line. Keep all intact entries.
                try? decoder.decode(TranscriptLine.self, from: Data($0))
            }
        }
        var lines = Dictionary(saved.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
        for item in contents where item.pathExtension == "session" {
            let journal = item.appendingPathComponent("feed-journal.jsonl")
            for entry in try TranscriptFeed.read(journal) {
                if let original = entry.line {
                    lines[entry.lineID] = original
                } else if let correction = entry.record.correction {
                    lines[entry.lineID]?.apply(correction)
                }
            }
        }
        return lines.values.sorted { $0.time < $1.time }
    }

    func feedSessions() throws -> [UUID] {
        try items(inBin: false).compactMap { item in
            guard item.pathExtension == "session", existing(item.appendingPathComponent("feed-journal.jsonl")) != nil else { return nil }
            return UUID(uuidString: item.deletingPathExtension().lastPathComponent)
        }
    }

    func journal(for session: UUID) throws -> URL {
        try preparePackage(for: session).appendingPathComponent("feed-journal.jsonl")
    }

    func loadActors() throws -> [String] {
        guard let file = existing(actorsFile) else { return [] }
        return try JSONDecoder().decode([String].self, from: Data(contentsOf: file))
    }

    func writeActors(_ actors: [String]) throws {
        try JSONEncoder().encode(actors).write(to: actorsFile, options: .atomic)
    }

    func loadRecordings(inBin: Bool = false) throws -> [UUID: TranscriptRecording] {
        var recordings: [UUID: TranscriptRecording] = [:]
        for item in try items(inBin: inBin) where item.pathExtension == "session" {
            guard let id = UUID(uuidString: item.deletingPathExtension().lastPathComponent),
                  let recording = try recording(for: id, inBin: inBin) else { continue }
            recordings[id] = recording
        }
        return recordings
    }

    func prepareRecording(for session: UUID, start: Date) throws -> URL {
        let package = try preparePackage(for: session)
        try JSONEncoder().encode(start).write(to: package.appendingPathComponent("recording-start.json"), options: .atomic)
        return package.appendingPathComponent("recording.wav")
    }

    func recording(for session: UUID, inBin: Bool = false) throws -> TranscriptRecording? {
        let package = package(for: session, inBin: inBin)
        guard let url = existing(package.appendingPathComponent("recording.wav")) else { return nil }
        let data = try Data(contentsOf: package.appendingPathComponent("recording-start.json"))
        return TranscriptRecording(start: try JSONDecoder().decode(Date.self, from: data), url: url)
    }

    func loadBinnedEntries(for session: UUID) throws -> Set<UUID> {
        let url = package(for: session, inBin: false).appendingPathComponent("binned-entries.json")
        guard let file = existing(url) else { return [] }
        return try JSONDecoder().decode(Set<UUID>.self, from: Data(contentsOf: file))
    }

    func writeBinnedEntries(_ ids: Set<UUID>, for session: UUID) throws {
        let url = try preparePackage(for: session).appendingPathComponent("binned-entries.json")
        try JSONEncoder().encode(ids).write(to: url, options: .atomic)
    }

    func loadHighlights(for session: UUID) throws -> [TranscriptHighlight] {
        let url = package(for: session, inBin: false).appendingPathComponent("highlights.json")
        guard let file = existing(url) else { return [] }
        return try JSONDecoder().decode([TranscriptHighlight].self, from: Data(contentsOf: file))
    }

    func writeHighlights(_ highlights: [TranscriptHighlight], for session: UUID) throws {
        let package = try preparePackage(for: session)
        let url = package.appendingPathComponent("highlights.json")
        try JSONEncoder().encode(highlights).write(to: url, options: .atomic)
    }

    func move(_ session: UUID, toBin: Bool) throws {
        if toBin { try makeDirectory(bin) }
        let destinationPackage = package(for: session, inBin: toBin)
        let destinationLegacy = legacy(for: session, inBin: toBin)
        guard existing(destinationPackage) == nil, existing(destinationLegacy) == nil else {
            throw CocoaError(.fileWriteFileExists)
        }
        if existing(package(for: session, inBin: !toBin)) != nil {
            let sourcePackage = try preparePackage(for: session, inBin: !toBin)
            try FileManager.default.moveItem(at: sourcePackage, to: destinationPackage)
        } else {
            try FileManager.default.moveItem(at: legacy(for: session, inBin: !toBin), to: destinationLegacy)
        }
    }

    func append(_ line: TranscriptLine) throws {
        let sessionPackage = package(for: line.session, inBin: false)
        let legacyFile = legacy(for: line.session, inBin: false)
        let path = existing(sessionPackage) != nil && existing(legacyFile) == nil
            ? sessionPackage.appendingPathComponent("transcript.jsonl") : legacyFile
        var data = try JSONEncoder().encode(line)
        data.append(0x0a)
        if existing(path) == nil {
            try data.write(to: path, options: .atomic)
            return
        }
        let file = try FileHandle(forWritingTo: path)
        defer { try? file.close() }
        try file.seekToEnd()
        try file.write(contentsOf: data)
    }

    private func items(inBin: Bool) throws -> [URL] {
        do {
            return try FileManager.default.contentsOfDirectory(at: inBin ? bin : folder, includingPropertiesForKeys: nil)
        } catch let error as CocoaError where inBin && error.code == .fileReadNoSuchFile {
            return []
        }
    }

    private func package(for session: UUID, inBin: Bool) -> URL {
        (inBin ? bin : folder).appendingPathComponent(session.uuidString + ".session", isDirectory: true)
    }

    private func legacy(for session: UUID, inBin: Bool) -> URL {
        (inBin ? bin : folder).appendingPathComponent(session.uuidString + ".jsonl")
    }

    private func preparePackage(for session: UUID, inBin: Bool = false) throws -> URL {
        let destination = package(for: session, inBin: inBin)
        try makeDirectory(destination)
        if let original = existing(legacy(for: session, inBin: inBin)) {
            try FileManager.default.moveItem(at: original, to: destination.appendingPathComponent("transcript.jsonl"))
        }
        return destination
    }

    private func existing(_ url: URL) -> URL? {
        FileManager.default.fileExists(atPath: url.path) ? url : nil
    }

    private func makeDirectory(_ url: URL) throws {
        try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
    }
}
