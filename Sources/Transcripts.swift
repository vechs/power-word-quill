import Foundation

struct TranscriptLine: Codable, Identifiable, Sendable {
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
    var audioSessionID: UUID? = nil
    var recordingOffset: TimeInterval? = nil
    var originLineID: UUID? = nil
    var absorbedIDs: [UUID]? = nil

    var foundry: FoundryEvent? = nil

    func sharesPanel(with other: Self) -> Bool {
        source != .foundry && other.source != .foundry && session == other.session && speaker == other.speaker && actor == other.actor
    }

    static func hidingMergedCopies(_ lines: [Self], isBinned: (Self) -> Bool) -> [Self] {
        var shown = Set(lines.filter { $0.originLineID == nil && !isBinned($0) }.map(\.id))
        for line in lines where line.originLineID == nil && !isBinned(line) {
            if let ids = line.absorbedIDs { shown.formUnion(ids) }
        }
        // An available original wins. If it is in the Bin, retain one visible copy.
        return lines.filter { line in
            guard let origin = line.originLineID else { return true }
            return !isBinned(line) && shown.insert(origin).inserted
        }
    }

    mutating func apply(_ correction: TranscriptCorrection) {
        switch correction {
        case .entry(let speaker, let actor, let text):
            if let speaker { apply(.speaker(speaker)) }
            if let actor { apply(.actor(actor)) }
            if let text { apply(.text(text)) }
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
    let startsDay: Bool

    var id: UUID { line.id }

    // Filter each original turn separately so hidden entries from another speaker
    // do not join two panels that were distinct in the conversation.
    static func layout(_ lines: [TranscriptLine], separateDays: Bool = false,
                       including: (TranscriptLine) -> Bool) -> [Self] {
        var rows: [Self] = []
        var visible: [TranscriptLine] = []
        var last: TranscriptLine?
        let calendar = Calendar.current

        func finishPanel() {
            for (index, line) in visible.enumerated() {
                let startsDay = separateDays && index == 0 &&
                    (rows.last.map { !calendar.isDate($0.line.time, inSameDayAs: line.time) } ?? true)
                rows.append(Self(line: line, startsPanel: index == 0, endsPanel: index == visible.count - 1,
                                 startsDay: startsDay))
            }
            visible.removeAll(keepingCapacity: true)
        }

        for line in lines {
            if let last, !last.sharesPanel(with: line) ||
                (separateDays && !calendar.isDate(last.time, inSameDayAs: line.time)) { finishPanel() }
            if including(line) { visible.append(line) }
            last = line
        }
        finishPanel()
        return rows
    }
}

/// Selection follows the displayed order, including manual inserts and search
/// filtering. Anchor and cursor remain distinct when a range changes direction.
struct TranscriptSelection {
    private(set) var ids = Set<UUID>()
    private(set) var cursor: UUID?
    private var anchor: UUID?
    private var retained = Set<UUID>()
    var active: Bool { cursor != nil }

    mutating func begin(at id: UUID) {
        guard !active else { return }
        cursor = id
        anchor = id
        ids = [id]
    }

    mutating func select(_ id: UUID, extending: Bool = false, toggling: Bool = false,
                         in order: [UUID] = []) {
        guard active else { return }
        cursor = id
        if extending, let anchor, let start = order.firstIndex(of: anchor),
           let end = order.firstIndex(of: id) {
            ids = retained.union(order[min(start, end)...max(start, end)])
        } else {
            if toggling {
                if !ids.insert(id).inserted { ids.remove(id) }
            } else {
                ids = [id]
            }
            anchor = id
            retained = ids.subtracting([id])
        }
    }

    mutating func step(_ direction: Int, in order: [UUID]) -> UUID? {
        guard let cursor, let index = order.firstIndex(of: cursor),
              order.indices.contains(index + direction) else { return nil }
        let id = order[index + direction]
        select(id, extending: true, in: order)
        return id
    }
}

struct MergedSessionMetadata: Codable, Sendable {
    let name: String
    let start: Date
    let lastTranscribed: Date
}

struct TranscriptSession: Identifiable, Sendable {
    let id: UUID
    let start: Date
    let lastTranscribed: Date
    let name: String?
    let isMerged: Bool

    static func list(lines: [TranscriptLine], recordings: [UUID: TranscriptRecording],
                     merged: [UUID: MergedSessionMetadata] = [:], names: [UUID: String] = [:]) -> [Self] {
        var starts = recordings.mapValues(\.start)
        var latest = starts
        for line in lines {
            starts[line.session] = line.sessionStart
            latest[line.session] = max(latest[line.session] ?? line.time, line.time)
        }
        for (id, item) in merged {
            starts[id] = item.start
            latest[id] = item.lastTranscribed
        }
        let calendar = Calendar.current
        return starts.map { id, start in
            Self(id: id, start: start, lastTranscribed: latest[id] ?? start, name: names[id] ?? merged[id]?.name, isMerged: merged[id] != nil)
        }.sorted {
            let firstDay = calendar.startOfDay(for: $0.lastTranscribed)
            let secondDay = calendar.startOfDay(for: $1.lastTranscribed)
            if firstDay != secondDay { return firstDay > secondDay }
            if $0.isMerged != $1.isMerged { return $0.isMerged }
            return ($0.lastTranscribed, $0.id.uuidString) > ($1.lastTranscribed, $1.id.uuidString)
        }
    }

    // The session picker is newest first and includes same-day merge priority.
    static func vaultPosition(_ id: UUID, in sessions: [Self], starting: Date? = nil) -> (number: Int, date: String, start: Date)? {
        var list = sessions
        if let starting, !list.contains(where: { $0.id == id }) {
            // Before the first line or finalized recording, project the new session into the picker.
            let first = list.firstIndex { item in
                item.lastTranscribed < starting && !(item.isMerged && Calendar.current.isDate(item.lastTranscribed, inSameDayAs: starting))
            } ?? list.endIndex
            list.insert(Self(id: id, start: starting, lastTranscribed: starting, name: nil, isMerged: false), at: first)
        }
        guard let index = list.firstIndex(where: { $0.id == id }) else { return nil }
        let day = Date.ISO8601FormatStyle(timeZone: .current).year().month().day()
        return (list.count - index, day.format(list[index].start), list[index].start)
    }

    var displayName: String {
        name ?? start.formatted(date: .abbreviated, time: .standard)
    }
}

struct TranscriptHighlight: Codable, Identifiable, Equatable, Sendable {
    let id: UUID
    var lineID: UUID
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

struct TranscriptRecording: Equatable, Sendable {
    let start: Date
    let url: URL
    var codec: RecordingCodec = .wav
}

struct TranscriptArchive: Sendable {
    let folder: URL
    private var bin: URL { folder.appendingPathComponent("Bin", isDirectory: true) }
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

    func loadRecordings(inBin: Bool = false) throws -> [UUID: TranscriptRecording] {
        var recordings: [UUID: TranscriptRecording] = [:]
        for item in try packages(inBin: inBin) {
            guard let id = UUID(uuidString: item.deletingPathExtension().lastPathComponent),
                  let recording = try recording(for: id, inBin: inBin) else { continue }
            recordings[id] = recording
        }
        return recordings
    }

    func loadSharedRecordings() throws -> [UUID: TranscriptRecording] {
        let shared = folder.appendingPathComponent("SharedAudio", isDirectory: true)
        guard FileManager.default.fileExists(atPath: shared.path) else { return [:] }
        return try TranscriptArchive(folder: shared).loadRecordings()
    }

    func prepareRecording(for session: UUID, start: Date, codec: RecordingCodec = .wav) throws -> URL {
        let package = try preparePackage(for: session)
        try write(start, to: package.appendingPathComponent("recording-start.json"))
        try write(codec, to: package.appendingPathComponent("recording-format.json"))
        return package.appendingPathComponent("recording." + codec.rawValue)
    }

    func finalizeRecording(for session: UUID, codec: RecordingCodec) throws {
        let location = package(for: session, inBin: false)
        let original = location.appendingPathComponent("recording.wav")
        let output = location.appendingPathComponent("recording." + codec.rawValue)
        try RecordingConversion.transcode(original, to: output, codec: codec)
        try write(codec, to: location.appendingPathComponent("recording-format.json"))
        try? FileManager.default.removeItem(at: original)
    }

    func recording(for session: UUID, inBin: Bool = false) throws -> TranscriptRecording? {
        let package = package(for: session, inBin: inBin)
        let codec: RecordingCodec = try RustTranscriptStorage.optionalValue("read_json", [
            "path": package.appendingPathComponent("recording-format.json").path,
        ]) ?? .wav
        let url = package.appendingPathComponent("recording." + codec.rawValue)
        guard FileManager.default.fileExists(atPath: url.path) else { return nil }
        let start: Date = try RustTranscriptStorage.value("read_json", [
            "path": package.appendingPathComponent("recording-start.json").path,
        ])
        return TranscriptRecording(start: start, url: url, codec: codec)
    }

    func loadSessionNames() throws -> [UUID: String] {
        var names: [UUID: String] = [:]
        for item in try packages(inBin: false) + packages(inBin: true) {
            guard let id = UUID(uuidString: item.deletingPathExtension().lastPathComponent) else { continue }
            names[id] = try RustTranscriptStorage.optionalValue("read_json", [
                "path": item.appendingPathComponent("session-name.json").path,
            ])
        }
        return names
    }

    func loadMergedSessions(inBin: Bool = false) throws -> [UUID: MergedSessionMetadata] {
        var sessions: [UUID: MergedSessionMetadata] = [:]
        for item in try packages(inBin: inBin) {
            guard let id = UUID(uuidString: item.deletingPathExtension().lastPathComponent) else { continue }
            sessions[id] = try RustTranscriptStorage.optionalValue("read_json", [
                "path": item.appendingPathComponent("merged-session.json").path,
            ])
        }
        return sessions
    }

    func writeMergedSession(_ metadata: MergedSessionMetadata, for id: UUID) throws {
        try write(metadata, to: preparePackage(for: id).appendingPathComponent("merged-session.json"))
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
