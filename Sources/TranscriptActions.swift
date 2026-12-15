import SwiftUI
import UniformTypeIdentifiers

struct MarkdownDocument: FileDocument {
    static let contentType = UTType(filenameExtension: "md", conformingTo: .plainText) ?? .plainText
    static var readableContentTypes: [UTType] { [contentType] }
    let markdown: String

    init(markdown: String) { self.markdown = markdown }

    init(configuration: ReadConfiguration) throws {
        guard let data = configuration.file.regularFileContents, let markdown = String(data: data, encoding: .utf8) else {
            throw CocoaError(.fileReadCorruptFile)
        }
        self.markdown = markdown
    }

    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper {
        FileWrapper(regularFileWithContents: Data(markdown.utf8))
    }
}

struct TranscriptBinView: View {
    @ObservedObject var call: CallSession
    let restored: (UUID) -> Void
    @Environment(\.dismiss) private var dismiss
    @ViewState private var restoreError: String?

    private var sessions: [TranscriptSession] {
        TranscriptSession.list(lines: call.binnedLines, recordings: call.binnedRecordings)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("Transcript Bin").font(.system(size: 26, design: .serif))
                Spacer()
                Button("Done") { dismiss() }.keyboardShortcut(.cancelAction)
            }
            if let restoreError {
                Label(restoreError, systemImage: "exclamationmark.circle").foregroundStyle(.secondary)
            }
            if sessions.isEmpty && call.binnedEntries.isEmpty {
                ContentUnavailableView("Bin is empty", systemImage: "trash",
                                       description: Text("Sessions and entries moved to the Bin can be restored here."))
            } else {
                List {
                    if !sessions.isEmpty {
                        Section("Sessions") {
                            ForEach(sessions) { session in
                                HStack {
                                    Text(session.start.formatted(date: .abbreviated, time: .standard))
                                    Spacer()
                                    Button("Restore") {
                                        restore(session.id, succeeded: call.restoreFromBin(session.id))
                                    }.buttonStyle(.bordered)
                                }
                            }
                        }
                    }
                    if !call.binnedEntries.isEmpty {
                        Section("Transcript entries") {
                            ForEach(call.binnedEntries) { line in
                                HStack(spacing: 12) {
                                    VStack(alignment: .leading, spacing: 4) {
                                        Text(line.speaker).font(.callout.weight(.semibold))
                                        Text(line.text).lineLimit(2)
                                        Text(line.time.formatted(date: .abbreviated, time: .standard))
                                            .font(.caption).foregroundStyle(.secondary)
                                    }
                                    Spacer()
                                    Button("Restore") {
                                        restore(line.session, succeeded: call.setEntryBinned(line, false))
                                    }.buttonStyle(.bordered)
                                }
                            }
                        }
                    }
                }
            }
        }
        .padding(20)
        .frame(width: 510, height: 330)
    }

    private func restore(_ session: UUID, succeeded: Bool) {
        if succeeded {
            restoreError = nil
            restored(session)
        } else {
            restoreError = call.warning
        }
    }
}
