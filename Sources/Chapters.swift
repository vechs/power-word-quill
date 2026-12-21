import SwiftUI

// Every item points to the original journal row. Playback and navigation
// therefore share the same pause and merge mapping as transcript search.
struct ChapterBook: Decodable, Sendable {
    struct Marker: Decodable, Identifiable, Sendable {
        let id: UUID
        var lineID: UUID
        var kind: String
        var title: String
    }

    struct Finding: Decodable, Sendable {
        let lineID: UUID
        let text: String
    }

    struct Report: Decodable, Sendable {
        let summary, npcs, lore, quests: [Finding]
    }

    let markers: [Marker]
    let report: Report
    let stale: Bool
    let model: String?
    let exported: String?
    let publicationWarning: String?

    struct Destination: Sendable {
        let vault, campaign: String
        let position: (number: Int, date: String, start: Date)
    }

    enum Action: Sendable {
        case load
        case save(Marker, new: Bool)
        case remove(UUID)
        case generate(model: String?)
        case export, live
    }

    static func request(_ action: Action, folder: URL, session: UUID, destination: Destination? = nil) throws -> ChapterBook {
        var fields: [String: Any] = ["folder": folder.path, "session": session.uuidString]
        switch action {
        case .load: fields["action"] = "load"
        case .save(let marker, let new):
            fields["action"] = "save"
            fields["lineID"] = marker.lineID.uuidString
            fields["kind"] = marker.kind
            fields["title"] = marker.title
            if !new { fields["id"] = marker.id.uuidString }
        case .remove(let id):
            fields["action"] = "remove"
            fields["id"] = id.uuidString
        case .generate(let model):
            fields["action"] = "generate"
            fields["model"] = model
        case .export: fields["action"] = "export"
        case .live: fields["action"] = "live"
        }
        if let destination {
            fields["number"] = destination.position.number
            fields["date"] = destination.position.date
            fields["start"] = destination.position.start.timeIntervalSinceReferenceDate
            fields["vault"] = destination.vault
            fields["campaign"] = destination.campaign
        }
        return try RustTranscriptStorage.value("chapters", ["input": fields])
    }
}

struct ChaptersPanel: View {
    @ObservedObject var call: CallSession
    let session: UUID?
    @Binding var newAnchor: TranscriptLine?
    let showLine: (TranscriptLine) -> Void

    var body: some View {
        if let session {
            SessionChapters(call: call, session: session, newAnchor: $newAnchor, showLine: showLine)
                .id(session)
        } else {
            Text("Chapters").font(.system(size: 25, design: .serif))
            Text("Choose a session to see its chapters, scenes and summary. You can also right-click any transcript entry to start a chapter or scene.")
                .foregroundStyle(.secondary)
        }
    }
}

private struct SessionChapters: View {
    @EnvironmentObject private var assistant: Assistant
    @ObservedObject var call: CallSession
    let session: UUID
    @Binding var newAnchor: TranscriptLine?
    let showLine: (TranscriptLine) -> Void

    @ViewState private var book: ChapterBook?
    @ViewState private var error: String?
    @ViewState private var editing: ChapterBook.Marker?
    @ViewState private var removing: ChapterBook.Marker?
    @ViewState private var confirmModel = false
    @ViewState private var editingCampaign: Campaign?
    @ViewState private var ticket = UUID()

    private var live: Bool { session == call.sessionID }
    private var busy: Bool { call.updatingChapters != nil || call.state == .stopping }
    private var entries: [TranscriptLine] {
        call.transcriptRows(session: session).filter { !call.isEntryBinned($0) }
    }

    var body: some View {
        let lines = entries
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("Chapters").font(.system(size: 25, design: .serif))
                Spacer()
                Button("Add", systemImage: "plus") {
                    if let line = live ? lines.last : lines.first { start(line) }
                }.disabled(lines.isEmpty || busy)
            }
            if let error { Text(error).foregroundStyle(.red).textSelection(.enabled) }
            if call.updatingChapters == session {
                ProgressView("Updating session notes…").controlSize(.small)
            }
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    if let book {
                        if book.markers.isEmpty {
                            Text("Right-click an entry to start a chapter or scene, or use Add to choose its starting line.")
                                .font(.callout).foregroundStyle(.secondary)
                        }
                        ForEach(book.markers) { marker in
                            markerRow(marker, line: lines.first { $0.id == marker.lineID })
                        }
                        Divider()
                        if live {
                            Text(call.whisperVault == nil ? "An offline summary will appear after recording." : "Open Player Notes/Sessions in Obsidian. Offline excerpts refresh every minute during recording.").foregroundStyle(.secondary)
                        } else {
                            sessionNotes(book, lines: lines)
                        }
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .onChange(of: newAnchor?.id, initial: true) { _, _ in
            guard let line = newAnchor, line.session == session else { return }
            newAnchor = nil
            start(line)
        }
        .task(id: RefreshKey(active: live, revision: live ? 0 : call.transcriptRevision)) {
            await update(.load)
        }
        .sheet(item: $editingCampaign) { NewCampaignSheet(call: call, campaign: $0) }
        .sheet(item: $editing) { marker in
            let adding = marker.title.isEmpty
            MarkerEditor(marker: marker, lines: lines) { saved in
                try await updateMarker(saved, new: adding)
                editing = nil
            }
        }
        .alert("Remove this marker?", isPresented: Binding(
            get: { removing != nil }, set: { if !$0 { removing = nil } }
        ), presenting: removing) { marker in
            Button("Remove", role: .destructive) { Task { await update(.remove(marker.id)) } }
            Button("Cancel", role: .cancel) {}
        } message: { marker in Text("The transcript and recording will stay intact. Only “\(marker.title)” will be removed.") }
        .alert("Generate with \(assistant.localModel)?", isPresented: $confirmModel) {
            Button("Generate") { Task { await update(.generate(model: assistant.localModel)) } }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Ollama will use selected excerpts on this Mac to replace the current session notes. It may use significant memory. Check the result against the linked entries.")
        }
    }

    private struct RefreshKey: Equatable {
        let active: Bool
        let revision: UInt
    }

    private func start(_ line: TranscriptLine) {
        editing = .init(id: UUID(), lineID: line.id, kind: "chapter", title: "")
    }

    private func markerRow(_ marker: ChapterBook.Marker, line: TranscriptLine?) -> some View {
        let scene = marker.kind == "scene"
        return HStack(spacing: 8) {
            Button {
                if let line { showLine(line) }
            } label: {
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    Image(systemName: scene ? "film" : "bookmark.fill")
                    VStack(alignment: .leading, spacing: 2) {
                        Text(marker.title).font(scene ? .body : .headline).multilineTextAlignment(.leading)
                        Text(line?.time.formatted(date: .omitted, time: .standard) ?? "Entry unavailable")
                            .font(.caption.monospacedDigit()).foregroundStyle(.secondary)
                    }
                }
            }.buttonStyle(.plain).disabled(line == nil).help("Jump to \(marker.kind)")
            Spacer()
            Button("Edit \(marker.kind)", systemImage: "pencil") { editing = marker }.disabled(busy)
            Button("Remove \(marker.kind)", systemImage: "minus.circle") { removing = marker }.disabled(busy)
        }
        .padding(.leading, scene ? 18 : 0)
        .labelStyle(.iconOnly).buttonStyle(.borderless)
    }

    @ViewBuilder
    private func sessionNotes(_ book: ChapterBook, lines: [TranscriptLine]) -> some View {
        HStack {
            Text("Session notes").font(.headline)
            Spacer()
            Menu("Generate") {
                Button("Offline excerpts") { Task { await update(.generate(model: nil)) } }
                Button("Ollama · \(assistant.localModel)…") { confirmModel = true }
                    .disabled(call.state != .idle || assistant.busy || assistant.localModel.isEmpty)
            }.fixedSize().disabled(busy || lines.isEmpty)
        }
        if book.stale {
            Text("Generate notes to reflect the current transcript.").foregroundStyle(.secondary)
        } else {
            Text(book.model.map { "Ollama · \($0)" } ?? "Offline excerpts")
                .font(.caption).foregroundStyle(.secondary)
        }
        if let vault = call.whisperVault {
            Button("Export to Obsidian", systemImage: "square.and.arrow.up") {
                Task { await update(.export) }
            }
            .disabled(busy || lines.isEmpty || book.stale).help(book.stale ? "Generate current notes before exporting." : vault)
            if let path = book.exported {
                Button("Show exported note in Finder") {
                    NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: path)])
                }.buttonStyle(.link)
            }
        } else {
            Button("Choose Vault in Campaign Settings…") { editingCampaign = call.selectedCampaign }
                .disabled(!call.canEditCampaign)
        }
        findings("Summary", book.report.summary, lines: lines, expanded: true)
        findings("NPCs", book.report.npcs, lines: lines)
        findings("Lore", book.report.lore, lines: lines)
        findings("Quests", book.report.quests, lines: lines)
    }

    private func findings(_ heading: String, _ items: [ChapterBook.Finding], lines: [TranscriptLine],
                          expanded: Bool = false) -> some View {
        FindingsSection(title: heading, items: items, lines: lines, expanded: expanded, showLine: showLine)
    }

    private func update(_ action: ChapterBook.Action) async {
        let id = UUID()
        ticket = id
        do {
            let value = try await call.chapterBook(action, session: session)
            guard id == ticket, !Task.isCancelled else { return }
            book = value
            error = nil
        } catch {
            if id == ticket && !Task.isCancelled { self.error = error.localizedDescription }
        }
    }

    private func updateMarker(_ marker: ChapterBook.Marker, new: Bool) async throws {
        ticket = UUID()
        book = try await call.chapterBook(.save(marker, new: new), session: session)
        error = nil
    }
}

private struct FindingsSection: View {
    let title: String
    let items: [ChapterBook.Finding]
    let lines: [TranscriptLine]
    @ViewState var expanded: Bool
    let showLine: (TranscriptLine) -> Void

    var body: some View {
        DisclosureGroup(isExpanded: $expanded) {
            VStack(alignment: .leading, spacing: 10) {
                if items.isEmpty { Text("No matches").font(.callout).foregroundStyle(.secondary) }
                ForEach(items.indices, id: \.self) { index in
                    let item = items[index]
                    if let line = lines.first(where: { $0.id == item.lineID }) {
                        VStack(alignment: .leading, spacing: 4) {
                            Button("\(line.time.formatted(date: .omitted, time: .standard)) · \(line.speaker)") { showLine(line) }
                                .buttonStyle(.link).font(.caption.monospacedDigit())
                            Text(item.text).textSelection(.enabled).fixedSize(horizontal: false, vertical: true)
                        }
                    }
                }
            }.frame(maxWidth: .infinity, alignment: .leading).padding(.vertical, 8)
        } label: {
            Text("\(title) · \(items.count)").font(.headline)
        }
    }
}

private struct MarkerEditor: View {
    @Environment(\.dismiss) private var dismiss
    let lines: [TranscriptLine]
    let save: (ChapterBook.Marker) async throws -> Void
    @ViewState private var marker: ChapterBook.Marker
    @ViewState private var search = ""
    @ViewState private var saving = false
    @ViewState private var error: String?

    init(marker: ChapterBook.Marker, lines: [TranscriptLine], save: @escaping (ChapterBook.Marker) async throws -> Void) {
        self.lines = lines
        self.save = save
        _marker = ViewState(initialValue: marker)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Picker("Marker", selection: $marker.kind) {
                Text("Chapter").tag("chapter")
                Text("Scene").tag("scene")
            }.pickerStyle(.segmented).labelsHidden()
            TextField("Title", text: $marker.title)
            Text("Starting entry").font(.headline)
            TextField("Search by speaker or dialogue", text: $search)
            ScrollViewReader { proxy in
                List(selection: $marker.lineID) {
                    ForEach(lines.filter { search.isEmpty || $0.speaker.localizedCaseInsensitiveContains(search) || $0.text.localizedCaseInsensitiveContains(search) }) { line in
                        HStack {
                            Text(line.time.formatted(date: .omitted, time: .standard)).font(.caption.monospacedDigit())
                            Text(line.speaker).fontWeight(.medium)
                            Text(line.text).lineLimit(1)
                        }.tag(line.id)
                    }
                }.onAppear { proxy.scrollTo(marker.lineID, anchor: .center) }
            }
            if let error { Text(error).foregroundStyle(.red) }
            HStack {
                Spacer()
                Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
                Button("Save") {
                    saving = true
                    Task {
                        do { try await save(marker) }
                        catch { self.error = error.localizedDescription }
                        saving = false
                    }
                }
                .keyboardShortcut(.defaultAction)
                .disabled(marker.title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ||
                          !lines.contains { $0.id == marker.lineID })
            }
        }.padding(20).frame(width: 520, height: 390).disabled(saving)
    }
}
