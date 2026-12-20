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
    @EnvironmentObject private var assistant: Assistant
    @ObservedObject var call: CallSession
    let restored: (UUID) -> Void
    @Environment(\.dismiss) private var dismiss
    @ViewState private var restoreError: String?
    @ViewState private var confirmingCampaign: Campaign?

    private var sessions: [TranscriptSession] {
        TranscriptSession.list(lines: call.binnedLines, recordings: call.binnedRecordings, merged: call.binnedMergedSessions, names: call.sessionNames)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("Transcript Bin").font(.system(size: 26, design: .serif))
                Spacer()
                if call.emptyingBin { ProgressView().controlSize(.small) }
                Button("Empty", role: .destructive) { confirmingCampaign = call.selectedCampaign }
                    .disabled(assistant.busy || !call.canEditCampaign || (sessions.isEmpty && call.binnedEntries.isEmpty))
                    .help(call.canEditCampaign && !assistant.busy ? "Permanently delete all binned items in this campaign" :
                            "Finish recording and pending transcript operations first")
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
                                    Text(session.displayName)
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
        .disabled(call.emptyingBin)
        .interactiveDismissDisabled(call.emptyingBin)
        .alert("Permanently empty the Bin?", isPresented: Binding(
            get: { confirmingCampaign != nil }, set: { if !$0 { confirmingCampaign = nil } }
        ), presenting: confirmingCampaign) { campaign in
            Button("Cancel", role: .cancel) {}
            Button("Empty Bin", role: .destructive) {
                restoreError = nil
                Task {
                    do { try await call.emptyBin(campaignID: campaign.id) }
                    catch { restoreError = error.localizedDescription }
                }
            }
        } message: { campaign in
            Text("All binned entries and sessions in \(campaign.name) will be permanently removed. This is irreversible. Binned sessions’ JSONL files and unneeded recordings will be deleted. Retained sessions keep their JSONL history and audio, including audio needed by merges.")
        }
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
