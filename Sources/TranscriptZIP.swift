import AppKit
import Foundation
import UniformTypeIdentifiers

enum TranscriptZIP {
    @MainActor
    static func chooseDestination(defaultFilename: String) async -> URL? {
        let panel = NSSavePanel()
        panel.title = "Export transcripts to ZIP"
        panel.message = "Includes campaign members, actors, full reference text, recordings and complete JSONL history, including hidden entries."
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

    struct Imported: Decodable, Sendable {
        let campaign: Campaign
        let sessions: Int
        let legacy: Bool
    }

    @MainActor
    static func chooseArchive() async -> URL? {
        let panel = NSOpenPanel()
        panel.title = "Import from ZIP"
        panel.message = "Open the sessions in a new campaign. Existing campaigns will be kept."
        panel.allowedContentTypes = [.zip]
        panel.allowsMultipleSelection = false
        panel.canChooseDirectories = false
        panel.prompt = "Import"
        return await panel.begin() == .OK ? panel.url : nil
    }

    static func restore(_ url: URL, root: URL) throws -> Imported {
        let accessed = url.startAccessingSecurityScopedResource()
        defer { if accessed { url.stopAccessingSecurityScopedResource() } }
        return try RustTranscriptStorage.value("zip_import", ["path": url.path, "root": root.path])
    }

    private struct Note: Encodable {
        let id: UUID
        let markdown: String
    }

    private struct Export: Encodable {
        let destination: String
        let folder: String
        let campaign: Campaign
        let notes: [Note]
    }

    @MainActor
    static func export(to destination: URL, campaign: Campaign, folder: URL,
                       lines: [TranscriptLine], recordings: [UUID: TranscriptRecording],
                       references: ReferenceLibrary, highlights: [UUID: [TranscriptHighlight]]) async throws {
        let grouped = Dictionary(grouping: lines, by: \.session)
        let notes = TranscriptSession.list(lines: lines, recordings: recordings).map { session in
            let note = ObsidianExport(lines: grouped[session.id] ?? [], references: references, highlights: highlights)
            let date = session.start.formatted(date: .abbreviated, time: .standard)
            return Note(id: session.id, markdown: note?.markdown ?? "# Power Word Quill transcript\n\n**Session started** \(date)\n")
        }
        let request = Export(destination: destination.path, folder: folder.path, campaign: campaign, notes: notes)
        let accessed = destination.startAccessingSecurityScopedResource()
        defer { if accessed { destination.stopAccessingSecurityScopedResource() } }
        try await Task.detached(priority: .userInitiated) {
            let payload = String(decoding: try JSONEncoder().encode(request), as: UTF8.self)
            if let error = payload.withCString(cn_zip_export) {
                defer { call_notes_storage_free(error) }
                throw AppError.message(String(cString: error))
            }
        }.value
    }
}
