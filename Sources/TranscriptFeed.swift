import Foundation

enum TranscriptCorrection {
    case actor(String?)
    case text(String)
}

struct TranscriptFeedRecord: Codable {
    enum Kind: String, Codable { case speech, correction }

    let seq: Int
    let type: Kind
    let start_ms: Int?
    let end_ms: Int?
    let speaker: String?
    let actor: String?
    let text: String?
    let ref: Int?

    init(seq: Int, line: TranscriptLine) {
        self.seq = seq
        type = .speech
        let offset = line.time.timeIntervalSince(line.sessionStart) * 1_000
        let start = max(0, Int(offset.rounded()))
        start_ms = start
        end_ms = max(start, Int((offset + Double(line.durationMs ?? 0)).rounded()))
        speaker = line.speaker
        actor = line.actor
        text = line.text
        ref = nil
    }

    init(seq: Int, ref: Int, correction: TranscriptCorrection) {
        self.seq = seq
        self.ref = ref
        type = .correction
        start_ms = nil
        end_ms = nil
        speaker = nil
        switch correction {
        case .actor(let value):
            actor = value
            text = nil
        case .text(let value):
            actor = nil
            text = value
        }
    }

    func encode(to encoder: Encoder) throws {
        var data = encoder.container(keyedBy: CodingKeys.self)
        try data.encode(seq, forKey: .seq)
        try data.encode(type, forKey: .type)
        try data.encodeIfPresent(start_ms, forKey: .start_ms)
        try data.encodeIfPresent(end_ms, forKey: .end_ms)
        try data.encodeIfPresent(speaker, forKey: .speaker)
        try data.encodeIfPresent(ref, forKey: .ref)
        try data.encodeIfPresent(text, forKey: .text)
        if type == .speech || text == nil { try data.encode(actor, forKey: .actor) }
    }

    var correction: TranscriptCorrection? {
        guard type == .correction else { return nil }
        if let text { return .text(text) }
        return .actor(actor)
    }
}

struct TranscriptFeedEntry: Codable {
    let lineID: UUID
    let line: TranscriptLine?
    let record: TranscriptFeedRecord
    let publishAt: Date
}

@MainActor
final class TranscriptFeed {
    static let folder = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Transcript", isDirectory: true)

    private let journal: URL
    let output: URL
    private var entries: [TranscriptFeedEntry]
    private var sequences: [UUID: Int] = [:]
    private var published: Int?
    private var partial = Data()

    init(journal: URL, output: URL) throws {
        self.journal = journal
        self.output = output
        entries = try Self.read(journal)
        for entry in entries where entry.record.type == .speech {
            sequences[entry.lineID] = entry.record.seq
        }
    }

    static func output(for session: UUID, folder: URL = folder) -> URL {
        folder.appendingPathComponent(session.uuidString + ".jsonl")
    }

    nonisolated static func read(_ journal: URL) throws -> [TranscriptFeedEntry] {
        let contents: Data
        do { contents = try Data(contentsOf: journal) }
        catch let error as CocoaError where error.code == .fileReadNoSuchFile { return [] }
        guard let lastLine = contents.lastIndex(of: 0x0a) else { return [] }
        let decoder = JSONDecoder()
        return try contents[..<lastLine].split(separator: 0x0a).map { try decoder.decode(TranscriptFeedEntry.self, from: Data($0)) }
    }

    func contains(_ lineID: UUID) -> Bool { sequences[lineID] != nil }

    func addSpeech(_ line: TranscriptLine, publishAt: Date) throws {
        guard sequences[line.id] == nil else { return }
        let seq = entries.count + 1
        let entry = TranscriptFeedEntry(lineID: line.id, line: line, record: TranscriptFeedRecord(seq: seq, line: line), publishAt: publishAt)
        try add(entry)
        sequences[line.id] = seq
    }

    func correct(_ line: TranscriptLine, with correction: TranscriptCorrection, now: Date) throws {
        guard let ref = sequences[line.id] else { throw AppError.message("The original speech entry is missing.") }
        try add(TranscriptFeedEntry(lineID: line.id, line: nil,
                                    record: TranscriptFeedRecord(seq: entries.count + 1, ref: ref, correction: correction),
                                    publishAt: now))
    }

    func openOutput() throws {
        guard published == nil else { return }
        try FileManager.default.createDirectory(at: output.deletingLastPathComponent(), withIntermediateDirectories: true,
                                                attributes: [.posixPermissions: 0o700])
        if !FileManager.default.fileExists(atPath: output.path) {
            try Data().write(to: output, options: .withoutOverwriting)
        }
        let existing = try Data(contentsOf: output)
        let end = existing.lastIndex(of: 0x0a).map { $0 + 1 } ?? 0
        let lines = existing.prefix(end).split(separator: 0x0a)
        guard lines.count <= entries.count else { throw AppError.message("The JSONL feed has unexpected entries.") }
        for (index, line) in lines.enumerated() {
            let expected = try Self.encode(entries[index].record)
            guard line.elementsEqual(expected.dropLast()) else {
                throw AppError.message("The JSONL feed differs from Call Notes history.")
            }
        }
        let suffix = Data(existing.dropFirst(end))
        if !suffix.isEmpty {
            guard lines.count < entries.count, try Self.encode(entries[lines.count].record).starts(with: suffix) else {
                throw AppError.message("The JSONL feed has an incomplete record that could not be recovered.")
            }
        }
        partial = suffix
        published = lines.count
    }

    // A single writer appends only newline-terminated records. A recoverable partial
    // write is completed with its missing bytes so readers retain their offsets.
    func publishDue(now: Date = Date()) throws -> Date? {
        try openOutput()
        guard let first = published else { return nil }
        var count = first
        var bytes = Data()
        while count < entries.count, entries[count].publishAt <= now {
            let encoded = try Self.encode(entries[count].record)
            bytes.append(contentsOf: count == first ? encoded.dropFirst(partial.count) : encoded[...])
            count += 1
        }
        if !bytes.isEmpty {
            do { try Self.append(bytes, to: output) }
            catch {
                published = nil
                throw error
            }
            published = count
            partial = Data()
        }
        return count < entries.count ? entries[count].publishAt : nil
    }

    private func add(_ entry: TranscriptFeedEntry) throws {
        let bytes = try Self.encode(entry)
        if FileManager.default.fileExists(atPath: journal.path) {
            // If a failed write interrupted the last line, discard that internal fragment
            // before writing another record. The public feed is recovered separately.
            let file = try FileHandle(forUpdating: journal)
            defer { try? file.close() }
            let end = try file.seekToEnd()
            if end > 0 {
                try file.seek(toOffset: end - 1)
                if try file.read(upToCount: 1)?.first != 0x0a {
                    let data = try Data(contentsOf: journal, options: .mappedIfSafe)
                    let lastComplete = data.lastIndex(of: 0x0a).map { $0 + 1 } ?? 0
                    try file.truncate(atOffset: UInt64(lastComplete))
                }
            }
            try file.seekToEnd()
            try file.write(contentsOf: bytes)
        } else {
            try bytes.write(to: journal, options: .atomic)
        }
        entries.append(entry)
    }

    private static func append(_ bytes: Data, to url: URL) throws {
        let file = try FileHandle(forWritingTo: url)
        defer { try? file.close() }
        try file.seekToEnd()
        try file.write(contentsOf: bytes)
    }

    private static func encode(_ value: some Encodable) throws -> Data {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        var bytes = try encoder.encode(value)
        bytes.append(0x0a)
        return bytes
    }
}
