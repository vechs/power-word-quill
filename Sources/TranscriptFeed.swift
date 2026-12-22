import Foundation

enum TranscriptCorrection {
    case actor(String?)
    case text(String)
    case speaker(String)
    case entry(speaker: String?, actor: String??, text: String?)
}

struct TranscriptFeedRecord: Codable {
    enum Kind: String, Codable { case speech, correction, foundry }

    let foundry: FoundryEvent?
    let seq: Int
    let type: Kind
    let start_ms: Int?
    let end_ms: Int?
    let speaker: String?
    let speaker_durations_ms: [String: Int]?
    let recording_offset_ms: Int?
    let audio_session_id: UUID?
    let actor: String?
    let text: String?
    let ref: Int?
    let after: Int?
    let after_type: String?
    let manual: Int?
    var merged_refs: [Int]?
    var merged_duration_ms: Int?
    var edit_source: String?
    private let includesActor: Bool

    private enum CodingKeys: String, CodingKey {
        case seq, type, foundry, start_ms, end_ms, speaker, speaker_durations_ms, recording_offset_ms, audio_session_id, actor, text, ref
        case after, after_type, manual, merged_refs, merged_duration_ms, edit_source
    }

    init(seq: Int, line: TranscriptLine, insertion: (after: Int, type: String, manual: Int)? = nil) {
        self.seq = seq
        foundry = line.foundry
        type = foundry != nil ? .foundry : insertion == nil ? .speech : .correction
        let offset = line.time.timeIntervalSince(line.sessionStart) * 1_000
        let start = max(0, Int(offset.rounded()))
        start_ms = insertion == nil ? start : nil
        end_ms = type == .speech ? max(start, Int((offset + Double(line.durationMs ?? 0)).rounded())) : nil
        speaker = foundry == nil ? line.speaker : nil
        speaker_durations_ms = line.speakerDurationsMs.flatMap { $0.count > 1 ? $0 : nil }
        recording_offset_ms = line.recordingOffset.map { Int(($0 * 1000).rounded()) }
        audio_session_id = line.audioSessionID
        actor = foundry == nil ? line.actor : nil
        text = foundry == nil ? line.text : nil
        ref = nil
        after = insertion?.after
        after_type = insertion?.type
        manual = insertion?.manual
        includesActor = foundry == nil
    }

    init(seq: Int, ref: Int, correction: TranscriptCorrection) {
        self.seq = seq
        self.ref = ref
        type = .correction
        foundry = nil
        after = nil
        after_type = nil
        manual = nil
        start_ms = nil
        end_ms = nil
        speaker_durations_ms = nil
        recording_offset_ms = nil
        audio_session_id = nil
        switch correction {
        case .actor(let value):
            includesActor = true
            actor = value
            text = nil
            speaker = nil
        case .text(let value):
            includesActor = false
            actor = nil
            text = value
            speaker = nil
        case .speaker(let value):
            includesActor = false
            actor = nil
            text = nil
            speaker = value
        case .entry(let speaker, let actor, let text):
            self.speaker = speaker
            self.actor = actor ?? nil
            self.text = text
            includesActor = actor != nil
        }
    }

    init(from decoder: Decoder) throws {
        let data = try decoder.container(keyedBy: CodingKeys.self)
        seq = try data.decode(Int.self, forKey: .seq)
        foundry = try data.decodeIfPresent(FoundryEvent.self, forKey: .foundry)
        type = try data.decode(Kind.self, forKey: .type)
        start_ms = try data.decodeIfPresent(Int.self, forKey: .start_ms)
        end_ms = try data.decodeIfPresent(Int.self, forKey: .end_ms)
        speaker = try data.decodeIfPresent(String.self, forKey: .speaker)
        speaker_durations_ms = try data.decodeIfPresent([String: Int].self, forKey: .speaker_durations_ms)
        recording_offset_ms = try data.decodeIfPresent(Int.self, forKey: .recording_offset_ms)
        audio_session_id = try data.decodeIfPresent(UUID.self, forKey: .audio_session_id)
        actor = try data.decodeIfPresent(String.self, forKey: .actor)
        text = try data.decodeIfPresent(String.self, forKey: .text)
        ref = try data.decodeIfPresent(Int.self, forKey: .ref)
        after = try data.decodeIfPresent(Int.self, forKey: .after)
        after_type = try data.decodeIfPresent(String.self, forKey: .after_type)
        manual = try data.decodeIfPresent(Int.self, forKey: .manual)
        includesActor = data.contains(.actor)
        merged_refs = try data.decodeIfPresent([Int].self, forKey: .merged_refs)
        merged_duration_ms = try data.decodeIfPresent(Int.self, forKey: .merged_duration_ms)
        edit_source = try data.decodeIfPresent(String.self, forKey: .edit_source)
    }

    func encode(to encoder: Encoder) throws {
        var data = encoder.container(keyedBy: CodingKeys.self)
        try data.encode(seq, forKey: .seq)
        try data.encodeIfPresent(foundry, forKey: .foundry)
        try data.encode(type, forKey: .type)
        try data.encodeIfPresent(start_ms, forKey: .start_ms)
        try data.encodeIfPresent(end_ms, forKey: .end_ms)
        try data.encodeIfPresent(speaker, forKey: .speaker)
        try data.encodeIfPresent(speaker_durations_ms, forKey: .speaker_durations_ms)
        try data.encodeIfPresent(ref, forKey: .ref)
        try data.encodeIfPresent(after, forKey: .after)
        try data.encodeIfPresent(after_type, forKey: .after_type)
        try data.encodeIfPresent(manual, forKey: .manual)
        try data.encodeIfPresent(recording_offset_ms, forKey: .recording_offset_ms)
        try data.encodeIfPresent(audio_session_id, forKey: .audio_session_id)
        try data.encodeIfPresent(text, forKey: .text)
        try data.encodeIfPresent(merged_refs, forKey: .merged_refs)
        try data.encodeIfPresent(merged_duration_ms, forKey: .merged_duration_ms)
        try data.encodeIfPresent(edit_source, forKey: .edit_source)
        if includesActor { try data.encode(actor, forKey: .actor) }
    }

    var correction: TranscriptCorrection? {
        guard type == .correction, manual == nil else { return nil }
        return .entry(speaker: speaker, actor: includesActor ? .some(actor) : nil, text: text)
    }
}

struct TranscriptFeedEntry: Codable {
    let lineID: UUID
    let line: TranscriptLine?
    let record: TranscriptFeedRecord
    let publishAt: Date
    var editGroup: UUID? = nil
}

@MainActor
final class TranscriptFeed {
    static let folder = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Transcript", isDirectory: true)

    private let journal: URL
    let output: URL
    private var entries: [TranscriptFeedEntry]
    private var sequences: [UUID: Int] = [:]
    private var manualIDs: [UUID: Int] = [:]
    private var nextManual = 1
    private var published: Int?
    private var partial = Data()

    init(journal: URL, output: URL) throws {
        self.journal = journal
        self.output = output
        entries = try Self.read(journal)
        for entry in entries {
            if entry.record.type != .correction || entry.record.manual != nil {
                sequences[entry.lineID] = entry.record.seq
            }
            if let manual = entry.record.manual {
                manualIDs[entry.lineID] = manual
                nextManual = max(nextManual, manual + 1)
            }
        }
    }

    func insert(_ line: TranscriptLine, after anchor: UUID, now: Date) throws {
        guard let anchorSeq = sequences[anchor] else { throw AppError.message("The preceding entry is missing from the feed.") }
        let seq = entries.count + 1
        let manual = manualIDs[anchor]
        let record = TranscriptFeedRecord(seq: seq, line: line, insertion: (manual ?? anchorSeq,
                                                                           manual == nil ? "seq" : "manual",
                                                                           nextManual))
        try add(TranscriptFeedEntry(lineID: line.id, line: line, record: record, publishAt: now))
        sequences[line.id] = seq
        manualIDs[line.id] = nextManual
        nextManual += 1
    }

    static func output(for session: UUID, folder: URL = folder) -> URL {
        folder.appendingPathComponent(session.uuidString + ".jsonl")
    }

    nonisolated static func read(_ journal: URL) throws -> [TranscriptFeedEntry] {
        let decoder = JSONDecoder()
        return try RustTranscriptStorage.readCompleteLines(of: journal).map {
            try decoder.decode(TranscriptFeedEntry.self, from: $0)
        }
    }

    func contains(_ lineID: UUID) -> Bool { sequences[lineID] != nil }

    func addSpeech(_ line: TranscriptLine, publishAt: Date) throws {
        guard sequences[line.id] == nil else { return }
        let seq = entries.count + 1
        let entry = TranscriptFeedEntry(lineID: line.id, line: line, record: TranscriptFeedRecord(seq: seq, line: line), publishAt: publishAt)
        try add(entry)
        sequences[line.id] = seq
    }

    func correct(_ line: TranscriptLine, with correction: TranscriptCorrection, now: Date,
                 source: String? = nil, group: UUID? = nil, merged: [Int]? = nil, duration: Int? = nil) throws {
        guard line.source != .foundry else { throw AppError.message("Foundry events are read-only.") }
        guard let ref = sequences[line.id] else { throw AppError.message("The original speech entry is missing.") }
        var record = TranscriptFeedRecord(seq: entries.count + 1, ref: ref, correction: correction)
        record.edit_source = source
        record.merged_refs = merged
        record.merged_duration_ms = duration
        try add(TranscriptFeedEntry(lineID: line.id, line: nil, record: record, publishAt: now, editGroup: group))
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
            // Rust and Foundation can encode UUID case, escaping and key order differently.
            if line.elementsEqual(expected.dropLast()) { continue }
            guard try Self.matches(Data(line), expected: expected) else {
                throw AppError.message("The JSONL feed differs from Power Word Quill history.")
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
        try RustTranscriptStorage.append(bytes, to: journal, journal: true)
        entries.append(entry)
    }

    private static func matches(_ bytes: Data, expected: Data) throws -> Bool {
        // Compare all fields, including explicit nulls and unknown keys. The feed
        // itself stays byte-for-byte intact for readers holding an open cursor.
        guard var actual = try JSONSerialization.jsonObject(with: bytes) as? [String: Any],
              let fields = try JSONSerialization.jsonObject(with: expected) as? NSDictionary else { return false }
        if let source = actual["audio_session_id"] as? String {
            actual["audio_session_id"] = source.uppercased()
        }
        return fields.isEqual(to: actual)
    }

    private static func append(_ bytes: Data, to url: URL) throws {
        try RustTranscriptStorage.append(bytes, to: url)
    }

    private static func encode(_ value: some Encodable) throws -> Data {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        var bytes = try encoder.encode(value)
        bytes.append(0x0a)
        return bytes
    }
}
