import AppKit
import Foundation
import UniformTypeIdentifiers

enum TranscriptZIP {
    @MainActor
    static func chooseDestination(defaultFilename: String) async -> URL? {
        let panel = NSSavePanel()
        panel.title = "Export transcripts to ZIP"
        panel.nameFieldStringValue = defaultFilename
        panel.allowedContentTypes = [.zip]
        panel.canCreateDirectories = true
        return await withCheckedContinuation { continuation in
            let finished: (NSApplication.ModalResponse) -> Void = { response in
                continuation.resume(returning: response == .OK ? panel.url : nil)
            }
            if let window = NSApp.keyWindow {
                panel.beginSheetModal(for: window, completionHandler: finished)
            } else {
                panel.begin(completionHandler: finished)
            }
        }
    }

    @MainActor
    static func export(to destination: URL, lines: [TranscriptLine], recordings: [UUID: TranscriptRecording],
                       feeds: [UUID: URL], references: ReferenceLibrary, highlights: [UUID: [TranscriptHighlight]],
                       sourceRecordings: [UUID: TranscriptRecording] = [:]) async throws {
        let sessions = TranscriptSession.list(lines: lines, recordings: recordings)
        let grouped = Dictionary(grouping: lines, by: \.session)
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        var entries: [Entry] = []

        for session in sessions {
            let prefix = session.id.uuidString
            let speech = (grouped[session.id] ?? []).sorted { ($0.time, $0.id) < ($1.time, $1.id) }
            let note = ObsidianExport(lines: speech, references: references, highlights: highlights)
            let date = session.start.formatted(date: .abbreviated, time: .standard)
            let markdown = note?.markdown ?? "# Call Notes transcript\n\n**Session started** \(date)\n"
            entries.append(Entry(kind: .text, name: "\(prefix)/transcript.md", text: markdown))

            var fallback = ""
            for (index, line) in speech.enumerated() {
                let record = TranscriptFeedRecord(seq: index + 1, line: line)
                fallback += String(decoding: try encoder.encode(record), as: UTF8.self)
                fallback += "\n"
            }
            entries.append(Entry(kind: .feed, name: "\(prefix)/\(prefix).jsonl",
                                 path: feeds[session.id]?.path, fallback: fallback))
            if let recording = recordings[session.id] {
                entries.append(Entry(kind: .file, name: "\(prefix)/recording.\(recording.codec.rawValue)", path: recording.url.path))
            } else {
                for id in Set(speech.compactMap(\.audioSessionID)).sorted() {
                    if let recording = sourceRecordings[id] {
                        entries.append(Entry(kind: .file, name: "\(prefix)/\(id.uuidString).\(recording.codec.rawValue)",
                                             path: recording.url.path))
                    }
                }
            }
        }

        let manifest = Manifest(destination: destination.path, entries: entries)
        let request = String(decoding: try encoder.encode(manifest), as: UTF8.self)
        let accessed = destination.startAccessingSecurityScopedResource()
        defer { if accessed { destination.stopAccessingSecurityScopedResource() } }
        try await Task.detached(priority: .userInitiated) {
            if let error = request.withCString(cn_zip_export) {
                defer { call_notes_storage_free(error) }
                throw AppError.message(String(cString: error))
            }
        }.value
    }

    private struct Manifest: Encodable {
        let destination: String
        let entries: [Entry]
    }

    private struct Entry: Encodable {
        enum Kind: String, Encodable { case text, file, feed }

        let kind: Kind
        let name: String
        var text: String?
        var path: String?
        var fallback: String?
    }
}
