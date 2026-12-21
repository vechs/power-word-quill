import Foundation

struct SessionMerge: Sendable {
    let sessions: [TranscriptSession]
    let lines: [TranscriptLine]
    let recordings: [UUID: TranscriptRecording]
    let merged: [UUID: MergedSessionMetadata]
    let highlights: [UUID: [TranscriptHighlight]]

    // An entry without a mapped offset in a merged session had no audio in the sources.
    static func audioLocation(for line: TranscriptLine, recordings: [UUID: TranscriptRecording],
                              merged: [UUID: MergedSessionMetadata]) -> (UUID, TimeInterval)? {
        let session = line.audioSessionID ?? line.session
        guard let recording = recordings[session] else { return nil }
        if let offset = line.recordingOffset { return (session, offset) }
        guard merged[line.session] == nil else { return nil }
        return (session, max(0, line.time.timeIntervalSince(recording.start)))
    }

    func save(name: String, mergeAudio: Bool, codec: RecordingCodec,
              id: UUID, destination: TranscriptArchive, output: URL) throws {
        guard sessions.count >= 2, let start = sessions.map(\.start).min(),
              let last = sessions.map(\.lastTranscribed).max() else {
            throw AppError.message("Choose at least two sessions to merge.")
        }

        let manager = FileManager.default
        let directory = destination.folder.appendingPathComponent(".merge-" + id.uuidString, isDirectory: true)
        try manager.createDirectory(at: directory, withIntermediateDirectories: false)
        defer { try? manager.removeItem(at: directory) }

        let staged = try TranscriptArchive(folder: directory)
        let journal = try staged.journal(for: id)
        let audioLocations = Dictionary(uniqueKeysWithValues: lines.compactMap { line in
            Self.audioLocation(for: line, recordings: recordings, merged: merged).map { (line.id, $0) }
        })
        var audioBases: [UUID: TimeInterval] = [:]
        if mergeAudio {
            let inputIDs = Set(sessions.map(\.id)).union(audioLocations.values.map(\.0))
            audioBases = try combineAudio(inputIDs, to: staged.prepareRecording(for: id, start: start, codec: codec),
                                          codec: codec, staging: directory)
        }

        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        var journalData = Data()
        var feedData = Data()
        var remapped: [String: String] = [:]
        var copiedHighlights: [TranscriptHighlight] = []
        let sorted = lines.sorted { ($0.time, $0.id) < ($1.time, $1.id) }
        let marksByLine = Dictionary(grouping: highlights.values.flatMap { $0 }, by: \.lineID)
        for (index, line) in sorted.enumerated() {
            var copy = TranscriptLine(id: UUID(), session: id, sessionStart: start, time: line.time,
                                      speaker: line.speaker, source: line.source, text: line.text,
                                      durationMs: line.durationMs, actor: line.actor, originalText: line.originalText,
                                      speakerDurationsMs: line.speakerDurationsMs,
                                      originLineID: line.originLineID ?? line.id, foundry: line.foundry)
            remapped[line.id.uuidString] = copy.id.uuidString
            if let (source, position) = audioLocations[line.id] {
                if mergeAudio, let offset = audioBases[source] {
                    copy.recordingOffset = offset + position
                } else if !mergeAudio {
                    copy.audioSessionID = source
                    copy.recordingOffset = position
                }
            }
            for mark in marksByLine[line.id] ?? [] {
                copiedHighlights.append(TranscriptHighlight(lineID: copy.id, range: mark.range, quote: mark.quote))
            }
            let record = TranscriptFeedRecord(seq: index + 1, line: copy)
            let entry = TranscriptFeedEntry(lineID: copy.id, line: copy, record: record, publishAt: Date())
            journalData.append(try encoder.encode(entry))
            journalData.append(0x0a)
            feedData.append(try encoder.encode(record))
            feedData.append(0x0a)
        }
        try staged.writeMergedSession(MergedSessionMetadata(name: name, start: start, lastTranscribed: last), for: id)
        if !copiedHighlights.isEmpty { try staged.writeHighlights(copiedHighlights, for: id) }
        if !journalData.isEmpty { try RustTranscriptStorage.append(journalData, to: journal, journal: true) }
        try RustTranscriptStorage.execute("inherit_chapters", [
            "folder": destination.folder.path, "sources": sessions.map { $0.id.uuidString },
            "staged": directory.path, "session": id.uuidString, "remapped": remapped
        ])
        let stagedFeed = directory.appendingPathComponent("feed.jsonl")
        try feedData.write(to: stagedFeed)
        let package = journal.deletingLastPathComponent()
        let target = destination.folder.appendingPathComponent(package.lastPathComponent, isDirectory: true)
        try manager.moveItem(at: stagedFeed, to: output)
        do { try manager.moveItem(at: package, to: target) }
        catch {
            try? manager.removeItem(at: output)
            throw error
        }
    }

    private func combineAudio(_ ids: Set<UUID>, to output: URL, codec: RecordingCodec,
                              staging: URL) throws -> [UUID: TimeInterval] {
        let sources = ids.compactMap { id in recordings[id].map { (id, $0) } }.sorted {
            ($0.1.start, $0.0) < ($1.1.start, $1.0)
        }
        guard !sources.isEmpty else { throw AppError.message("The selected sessions have no audio to merge.") }
        let combined = staging.appendingPathComponent("combined.pcm")
        try Data().write(to: combined)
        let writer = try FileHandle(forWritingTo: combined)
        var bases: [UUID: TimeInterval] = [:]
        var bytes = 0
        var trackParts: [[Any]] = []
        defer { try? writer.close() }
        for (id, recording) in sources {
            let raw = staging.appendingPathComponent(id.uuidString + ".pcm")
            defer { try? FileManager.default.removeItem(at: raw) }
            try RecordingConversion.decodePCM(recording.url, to: raw)
            let input = try FileHandle(forReadingFrom: raw)
            defer { try? input.close() }
            let start = bytes
            bases[id] = Double(bytes) / 32_000
            while let chunk = try input.read(upToCount: 256 * 1024), !chunk.isEmpty {
                try writer.write(contentsOf: chunk)
                bytes += chunk.count
            }
            trackParts.append([recording.url.path, bytes - start])
        }
        try writer.synchronize()
        try RecordingConversion.transcode(combined, to: output, codec: codec, inputIsRaw: true)
        try RustTranscriptStorage.execute("merge_tracks", ["output": output.path, "parts": trackParts])
        return bases
    }
}
