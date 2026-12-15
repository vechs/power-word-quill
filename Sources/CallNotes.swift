import AppKit
import ScreenCaptureKit
import SwiftUI
import UniformTypeIdentifiers

@main
struct CallNotesApp: App {
    @NSApplicationDelegateAdaptor(CallNotesDelegate.self) private var delegate

    var body: some Scene {
        Window("Call Notes", id: "transcript") {
            WorkspaceView(call: delegate.call)
                .frame(minWidth: 940, minHeight: 580)
        }
        .defaultSize(width: 1200, height: 760)
        .windowResizability(.contentMinSize)
        Settings {
            SpeakerPreferences(call: delegate.call)
        }
    }
}

@MainActor
final class CallNotesDelegate: NSObject, NSApplicationDelegate {
    let call = CallSession()
    private var quitting = false

    func applicationDidFinishLaunching(_ notification: Notification) { call.recoverFeeds() }

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        if call.state == .idle && !call.hasPendingFeedWrites && !call.mergingSessions { return .terminateNow }
        guard !quitting else { return .terminateLater }
        quitting = true
        Task {
            await call.finishForQuit()
            sender.reply(toApplicationShouldTerminate: true)
        }
        return .terminateLater
    }
}

// The standard State property wrapper is available in Command Line Tools without a macro plug-in.
typealias ViewState<Value> = SwiftUI.State<Value>

private let ink = Color.primary
private let accent = Color(light: 0x176448, dark: 0x91DFBA)
private let paper = Color(light: 0xF9F8F4, dark: 0x232522)
private let panel = Color(light: 0xF0F1E9, dark: 0x2C302A)

private extension Color {
    init(light: UInt32, dark: UInt32) {
        self.init(nsColor: NSColor(name: nil) { appearance in
            let rgb = appearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua ? dark : light
            return NSColor(srgbRed: Double((rgb >> 16) & 255) / 255, green: Double((rgb >> 8) & 255) / 255,
                           blue: Double(rgb & 255) / 255, alpha: 1)
        })
    }
}

private enum SidePanel: String, CaseIterable {
    case articles = "Articles"
    case speakers = "Speakers"
    case highlights = "Highlights"
    case actors = "Actors"
}

struct WorkspaceView: View {
    @ObservedObject var call: CallSession
    @StateObject private var playback = RecordingPlayback()
    @ViewState private var passageToShow: UUID?
    @ViewState private var navigationRequest = UUID()
    @ViewState private var query = ""
    @ViewState private var filterSession: UUID?
    @ViewState private var side: SidePanel = .articles
    @ViewState private var reference: ArticleReference?
    @ViewState private var follow = true
    @ViewState private var importing = false
    @ViewState private var exporting = false
    @ViewState private var export: ObsidianExport?
    @ViewState private var showingBin = false
    @ViewState private var showingNewCampaign = false
    @ViewState private var showingMerge = false
    @ViewState private var playbackReference: PlaybackReference?
    private struct PlaybackReference {
        let owner: UUID
        let recording: TranscriptRecording
    }

    @ViewState private var editingCampaign: Campaign?
    @ViewState private var editingLine: TranscriptLine?
    @ViewState private var addActorForLine: UUID?
    @ViewState private var enlargingPreview = false
    @FocusState private var searching: Bool

    private var sessions: [TranscriptSession] {
        TranscriptSession.list(lines: call.lines, recordings: call.recordings, merged: call.mergedSessions)
    }

    private var selectedRecording: TranscriptRecording? {
        guard call.state == .idle, let filterSession else { return nil }
        if playbackReference?.owner == filterSession { return playbackReference?.recording }
        return call.recordings[filterSession]
    }

    private var filtered: [TranscriptPanelRow] {
        let words = query.split(whereSeparator: \.isWhitespace)
        return TranscriptPanelRow.layout(call.lines) { line in
            guard (filterSession == nil || filterSession == line.session), !call.isEntryBinned(line) else { return false }
            if words.isEmpty { return true }
            let articleText = call.codex.references(in: line.text).map {
                $0.label + " " + (call.codex.articles[$0.number]?.title ?? "")
            }.joined(separator: " ")
            let searchable = "\(line.speaker) \(line.actor ?? "") \(line.source.rawValue) \(line.text) \(articleText)"
            return words.allSatisfy { searchable.localizedStandardContains(String($0)) }
        }
    }

    var body: some View {
        VStack(spacing: 0) {
            header
            if let warning = call.warning {
                HStack(spacing: 9) {
                    Image(systemName: "exclamationmark.circle")
                    Text(warning).textSelection(.enabled)
                    Spacer()
                    Button("Dismiss", systemImage: "xmark") { call.warning = nil }
                        .labelStyle(.iconOnly).buttonStyle(.plain)
                }
                .foregroundStyle(ink)
                .padding(.horizontal, 26).padding(.vertical, 9)
                .background(Color.orange.opacity(0.16))
            }
            Divider()
            HStack(spacing: 0) {
                transcript
                Divider()
                VStack(alignment: .leading, spacing: 16) {
                    Picker("Inspector", selection: $side) {
                        ForEach(SidePanel.allCases, id: \.self) { Text($0.rawValue).tag($0) }
                    }.pickerStyle(.segmented).labelsHidden()
                    switch side {
                    case .articles:
                        ArticlePanel(codex: call.codex, selection: $reference) { importing = true }
                    case .speakers:
                        SpeakerPanel(call: call, onEnlarge: { enlargingPreview = true })
                    case .highlights:
                        HighlightsPanel(call: call, session: filterSession, showLine: showPassage)
                    case .actors:
                        ActorsPanel(call: call) { name in
                            if let id = addActorForLine {
                                call.correctActorInTurn(id, actor: name)
                                addActorForLine = nil
                            }
                        }
                    }
                }
                .padding(20)
                .frame(width: 400)
                .frame(maxHeight: .infinity, alignment: .top)
                .background(panel)
            }
        }
        .background(paper)
        .tint(accent)
        .onChange(of: call.selectedCampaignID) { _, _ in
            filterSession = nil
            query = ""
            passageToShow = nil
            editingLine = nil
            addActorForLine = nil
            playbackReference = nil
        }
        .onChange(of: selectedRecording, initial: true) { _, recording in playback.load(recording) }
        .onChange(of: call.lastRecordedSession) { _, id in
            if filterSession == nil && query.isEmpty { filterSession = id }
        }
        .onChange(of: side, initial: true) { _, side in
            call.setPreview(side == .speakers)
            if side != .actors { addActorForLine = nil }
        }
        .sheet(item: $editingLine) { line in
            TranscriptEditSheet(line: line, submitKey: call.transcriptSubmitKey,
                                speakers: call.speakerChoices, actors: call.actors) { speaker, actor, text in
                call.correctEntry(line.id, speaker: speaker, actor: actor, text: text)
            }
        }
        .sheet(isPresented: $showingMerge) {
            SessionMergeSheet(call: call, sessions: sessions) { id in
                filterSession = id
                query = ""
            }
        }
        .sheet(isPresented: $showingNewCampaign) { NewCampaignSheet(call: call) }
        .sheet(item: $editingCampaign) { NewCampaignSheet(call: call, campaign: $0) }
        .sheet(isPresented: $enlargingPreview) {
            VStack(alignment: .leading, spacing: 14) {
                HStack {
                    Spacer()
                    Button("Done") { enlargingPreview = false }.keyboardShortcut(.cancelAction)
                }
                SpeakerPanel(call: call, previewWidth: 900)
            }
            .padding(20).frame(width: 940).background(panel)
        }
        .sheet(isPresented: $showingBin) {
            TranscriptBinView(call: call) { session in
                filterSession = session
                query = ""
            }
        }
        .fileExporter(isPresented: $exporting,
                      document: export.map { MarkdownDocument(markdown: $0.markdown) },
                      contentType: MarkdownDocument.contentType,
                      defaultFilename: export?.filename) { result in
            if case .failure(let error) = result {
                call.warning = "Could not export the transcript. \(error.localizedDescription)"
            }
            export = nil
        }
        .fileImporter(isPresented: $importing, allowedContentTypes: [.pdf]) { result in
            switch result {
            case .success(let url):
                let accessed = url.startAccessingSecurityScopedResource()
                defer { if accessed { url.stopAccessingSecurityScopedResource() } }
                call.importPDF(url)
                reference = nil
            case .failure(let error):
                call.warning = error.localizedDescription
            }
        }
    }

    private var header: some View {
        HStack(spacing: 16) {
            Image(systemName: "waveform")
                .font(.system(size: 22, weight: .semibold)).foregroundStyle(accent)
                .frame(width: 46, height: 46)
                .background(accent.opacity(0.12), in: RoundedRectangle(cornerRadius: 12))
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 3) {
                Text("Call Notes").font(.system(size: 26, weight: .semibold))
                Text(stateLabel).font(.subheadline).foregroundStyle(.secondary)
            }
            Spacer(minLength: 16)
            if call.state == .live {
                if !call.microphoneOnly { LevelMeter(label: "Discord", value: call.discordLevel) }
                LevelMeter(label: "Microphone", value: call.micLevel, status: call.micStatus.rawValue)
                    .help(microphoneHelp)
            }
            if !call.windows.isEmpty {
                Picker("Discord channel", selection: $call.windowID) {
                    ForEach(call.windows, id: \.windowID) { window in
                        Text(window.title?.isEmpty == false ? window.title! : "Discord").tag(Optional(window.windowID))
                    }
                }
                .labelsHidden()
                .frame(maxWidth: 200)
                .disabled(call.state != .idle || call.movingTranscriptRoot)
            }
            campaignMenu
            if let campaign = call.selectedCampaign {
                Button("Edit active campaign", systemImage: "square.and.pencil") { editingCampaign = campaign }
                    .labelStyle(.iconOnly).buttonStyle(.borderless)
                    .help("Edit \(campaign.name)")
                    .disabled(!call.canEditCampaign)
            }
            if call.state == .idle {
                Menu {
                    Button("Find Discord windows", systemImage: "arrow.clockwise") { Task { await call.findWindows() } }
                    Button("Test microphone", systemImage: "mic") {
                        if call.campaigns.isEmpty {
                            showingNewCampaign = true
                            return
                        }
                        side = .articles
                        filterSession = nil
                        query = ""
                        follow = true
                        Task { await call.start(microphoneOnly: true) }
                    }
                    Toggle("Use Metal GPU", isOn: $call.useGPU)
                    Button("Privacy & Security settings", systemImage: "lock.shield") {
                        if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security") {
                            NSWorkspace.shared.open(url)
                        }
                    }
                } label: {
                    Label("Capture options", systemImage: "ellipsis.circle")
                }
                .menuStyle(.borderlessButton)
                .menuIndicator(.hidden)
                .fixedSize()
            }
            Button(actionTitle, systemImage: call.state == .live ? "stop.fill" : "record.circle") {
                Task {
                    if call.state == .live { await call.stop() }
                    else if call.selectedWindow == nil { await call.findWindows() }
                    else if call.campaigns.isEmpty { showingNewCampaign = true }
                    else {
                        side = .speakers
                        filterSession = nil
                        query = ""
                        follow = true
                        await call.start()
                    }
                }
            }
            .buttonStyle(.borderedProminent)
            .controlSize(.large)
            .disabled(call.refreshing || call.identifyingDiscordServer || call.movingTranscriptRoot ||
                      call.state == .starting || call.state == .stopping)
        }
        .padding(.horizontal, 24).padding(.vertical, 18)
    }

    private var campaignMenu: some View {
        Menu {
            ForEach(call.campaigns) { campaign in
                Button {
                    call.selectCampaign(campaign)
                } label: {
                    if campaign.id == call.selectedCampaignID { Label(campaign.name, systemImage: "checkmark") }
                    else { Text(campaign.name) }
                }
            }
            Divider()
            Button("New Campaign") { showingNewCampaign = true }
        } label: {
            Label(call.selectedCampaign?.name ?? "Campaigns", systemImage: "folder")
                .lineLimit(1)
        }
        .frame(maxWidth: 150)
        .help("Campaigns")
        .accessibilityLabel("Campaigns")
        .accessibilityValue(call.selectedCampaign?.name ?? "None selected")
        .disabled(call.state != .idle || call.movingTranscriptRoot)
    }

    private var stateLabel: String {
        if call.movingTranscriptRoot { return "Moving campaign transcripts…" }
        if call.identifyingDiscordServer { return "Checking the Discord server…" }
        if call.refreshing { return "Finding Discord windows…" }
        switch call.state {
        case .idle: return "Local Discord transcription"
        case .starting: return "Starting capture and loading Whisper…"
        case .live:
            let activity = call.microphoneOnly ? "Microphone test" : "Transcribing on \(call.useGPU ? "Metal" : "CPU")"
            return activity + (call.recordingAudio ? " · Recording audio" : "")
        case .stopping: return "Saving the last segment…"
        }
    }

    private var microphoneHelp: String {
        if let error = call.micError { return error }
        switch call.micStatus {
        case .noBuffers: return "Check the selected device in System Settings → Sound → Input. Restart the transcript after changing devices."
        case .voice: return "Speech is reaching Call Notes. Pause for Whisper to finish the phrase."
        case .quiet: return "Call Notes is receiving audio. Speak normally and check the input level in System Settings → Sound → Input."
        default: return call.micStatus.rawValue
        }
    }

    private var actionTitle: String {
        switch call.state {
        case .idle:
            if call.selectedWindow == nil { "Find Discord" }
            else if call.campaigns.isEmpty { "New Campaign" }
            else { "Start transcript" }
        case .starting: "Starting…"
        case .live: "Stop"
        case .stopping: "Finishing…"
        }
    }

    private var transcript: some View {
        let results = filtered
        return VStack(alignment: .leading, spacing: 0) {
            VStack(alignment: .leading, spacing: 12) {
                HStack {
                    Text("Transcript").font(.system(size: 30, weight: .regular, design: .serif))
                    Spacer()
                    Toggle("Follow live", isOn: $follow).toggleStyle(.switch).controlSize(.small)
                    Menu {
                        Button("Export to Obsidian…", systemImage: "square.and.arrow.up") { exportToObsidian() }
                            .disabled(!call.visibleLines.contains { filterSession == nil || $0.session == filterSession })
                        Button("Export to ZIP…", systemImage: "archivebox") { exportToZIP() }
                            .disabled(!hasZIPContent)
                        Button("Show JSONL in Finder", systemImage: "folder") { revealFeed() }
                        SettingsLink { Label("Preferences…", systemImage: "gear") }
                        Button("Move selected session to Bin", systemImage: "trash", role: .destructive) {
                            if let session = filterSession, call.moveToBin(session) { filterSession = nil }
                        }
                        .disabled(!call.canBin(filterSession))
                    } label: {
                        Label("Transcript actions", systemImage: "ellipsis.circle")
                    }
                    .labelStyle(.iconOnly).menuStyle(.borderlessButton).menuIndicator(.hidden).fixedSize()
                    .help("Export or move a transcript to the Bin")
                    Button("Open transcript Bin", systemImage: "trash") { showingBin = true }
                        .labelStyle(.iconOnly).buttonStyle(.borderless)
                        .help("Open transcript Bin")
                }
                HStack(spacing: 12) {
                    HStack(spacing: 8) {
                        Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
                        TextField("Search dialogue, speakers or articles", text: $query)
                            .textFieldStyle(.plain).focused($searching)
                        if !query.isEmpty {
                            Button("Clear search", systemImage: "xmark.circle.fill") { query = "" }
                                .labelStyle(.iconOnly).buttonStyle(.plain)
                        }
                    }
                    .padding(8).background(Color.primary.opacity(0.065), in: RoundedRectangle(cornerRadius: 7))
                    Picker("Session", selection: $filterSession) {
                        Text("All sessions").tag(UUID?.none)
                        ForEach(sessions) { session in
                            Text(session.displayName).tag(Optional(session.id))
                        }
                    }.labelsHidden().fixedSize()
                    Button("Merge sessions", systemImage: "arrow.triangle.merge") { showingMerge = true }
                        .labelStyle(.iconOnly).buttonStyle(.borderless)
                        .help("Merge sessions")
                        .disabled(!call.canEditCampaign || sessions.count < 2)
                }
            }
            .padding(.horizontal, 26).padding(.vertical, 18)
            if selectedRecording != nil {
                RecordingControls(playback: playback)
                    .padding(.horizontal, 26).padding(.bottom, 12)
            }
            Divider().padding(.horizontal, 26)
            if results.isEmpty {
                ContentUnavailableView(
                    query.isEmpty ? "No transcript entries yet" : "No matching entries",
                    systemImage: query.isEmpty ? "text.bubble" : "magnifyingglass",
                    description: Text(query.isEmpty
                        ? (call.state == .live ? "Speak, then pause for the transcript to appear."
                            : (selectedRecording != nil ? "This session has a recording." :
                               (call.selectedCampaign == nil ? "Choose or create a campaign to view its transcripts." :
                                "Join a call in Discord, then start a transcript.")))
                        : "Try different words or choose another session."))
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ScrollViewReader { proxy in
                    ScrollView {
                        LazyVStack(alignment: .leading, spacing: 0) {
                            ForEach(results) { row in panelRow(row) }
                            Color.clear.frame(height: 1).id("latest")
                        }.padding(.horizontal, 26).padding(.vertical, 6)
                    }
                    .onChange(of: navigationRequest, initial: true) { _, _ in
                        if let passageToShow { proxy.scrollTo(passageToShow, anchor: .center) }
                    }
                    .onChange(of: call.lines.count) { _, _ in
                        if follow && filterSession == nil && query.isEmpty { proxy.scrollTo("latest", anchor: .bottom) }
                    }
                    .onChange(of: follow) { _, value in
                        if value && query.isEmpty { proxy.scrollTo("latest", anchor: .bottom) }
                    }
                }
            }
            HStack {
                Text("\(results.count) \(results.count == 1 ? "entry" : "entries")")
                Spacer()
                if call.state == .live && !call.active.isEmpty {
                    Label(call.active.sorted().joined(separator: ", "), systemImage: "waveform")
                        .foregroundStyle(accent)
                        .lineLimit(1)
                }
            }
            .font(.caption).foregroundStyle(.secondary)
            .padding(.horizontal, 26).padding(.vertical, 10)
            .background(.primary.opacity(0.035))
        }
    }

    private func exportToObsidian() {
        let included = call.visibleLines.filter { filterSession == nil || $0.session == filterSession }
        if let note = ObsidianExport(lines: included, codex: call.codex, highlights: call.highlights) {
            export = note
            exporting = true
        }
    }

    private var hasZIPContent: Bool {
        guard call.state == .idle, !call.hasPendingFeedWrites, !call.movingTranscriptRoot, !call.exportingZIP, !call.mergingSessions else {
            return false
        }
        return call.visibleLines.contains { filterSession == nil || $0.session == filterSession } ||
            call.recordings.keys.contains { filterSession == nil || $0 == filterSession }
    }

    private func exportToZIP() {
        guard hasZIPContent else { return }
        call.exportingZIP = true
        let lines = call.visibleLines.filter { filterSession == nil || $0.session == filterSession }
        let recordings = call.recordings.filter { filterSession == nil || $0.key == filterSession }
        let sessionIDs = Set(lines.map(\.session)).union(recordings.keys)
        let feeds = Dictionary(uniqueKeysWithValues: sessionIDs.compactMap { id in
            call.feedOutput(for: id).map { (id, $0) }
        })
        let codex = call.codex
        let highlights = call.highlights
        let filename = call.selectedCampaign?.name ?? "Call Notes"
        Task {
            defer { call.exportingZIP = false }
            guard let destination = await TranscriptZIP.chooseDestination(defaultFilename: filename) else { return }
            do {
                try await TranscriptZIP.export(to: destination, lines: lines, recordings: recordings,
                                               feeds: feeds, codex: codex, highlights: highlights, sourceRecordings: call.allRecordings)
            } catch { call.warning = "Could not export the ZIP. \(error.localizedDescription)" }
        }
    }

    private func revealFeed() {
        if let id = filterSession ?? call.sessionID ?? sessions.first?.id,
           let url = call.feedOutput(for: id), FileManager.default.fileExists(atPath: url.path) {
            NSWorkspace.shared.activateFileViewerSelecting([url])
        } else if let folder = call.campaignDirectory, FileManager.default.fileExists(atPath: folder.path) {
            NSWorkspace.shared.open(folder)
        } else {
            call.warning = "Select a campaign to find its transcript files."
        }
    }

    private func actorMenu(for line: TranscriptLine) -> some View {
        Menu {
            Button {
                call.correctActorInTurn(line.id, actor: nil)
            } label: {
                if line.actor == nil { Label("No actor", systemImage: "checkmark") }
                else { Text("No actor") }
            }
            ForEach(call.actors, id: \.self) { actor in
                Button {
                    call.correctActorInTurn(line.id, actor: actor)
                } label: {
                    if line.actor == actor { Label(actor, systemImage: "checkmark") }
                    else { Text(actor) }
                }
            }
            Divider()
            Button("Add actor…", systemImage: "plus") {
                addActorForLine = line.id
                side = .actors
            }
        } label: {
            Text(line.actor ?? "Actor")
                .lineLimit(1)
        }
        .menuStyle(.borderlessButton)
        .controlSize(.small)
        .frame(width: 132, alignment: .trailing)
        .accessibilityLabel("Actor for \(line.speaker)")
        .accessibilityValue(line.actor ?? "No actor")
        .help("Assign a character to this entry")
    }

    private func showPassage(_ line: TranscriptLine) {
        query = ""
        filterSession = line.session
        follow = false
        passageToShow = line.id
        navigationRequest = UUID()
    }

    private func playFromLine(_ line: TranscriptLine, recording: TranscriptRecording, time: TimeInterval) {
        showPassage(line)
        playbackReference = PlaybackReference(owner: line.session, recording: recording)
        playback.load(recording)
        playback.play(from: time)
    }

    private func panelRow(_ row: TranscriptPanelRow) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            if row.startsPanel {
                Menu {
                    ForEach(call.speakerChoices, id: \.self) { name in
                        Button(name) { call.correctSpeakerInTurn(row.line.id, speaker: name) }
                    }
                } label: {
                    HStack(spacing: 5) {
                        Text(row.line.speaker).font(.system(size: 14, weight: .semibold))
                        Image(systemName: "chevron.down").font(.system(size: 9, weight: .semibold))
                            .foregroundStyle(.secondary)
                    }
                }
                .menuStyle(.borderlessButton)
                .menuIndicator(.hidden)
                .fixedSize()
                .accessibilityLabel("Speaker: \(row.line.speaker)")
                .help("Change speaker for this group")
                .disabled(call.speakerChoices.isEmpty)
                .padding(.top, 11)
            }
            lineRow(row.line).padding(.vertical, 9)
            if !row.endsPanel { Divider() }
        }
        .padding(.horizontal, 12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(.primary.opacity(0.045), in: UnevenRoundedRectangle(
            topLeadingRadius: row.startsPanel ? 9 : 0,
            bottomLeadingRadius: row.endsPanel ? 9 : 0,
            bottomTrailingRadius: row.endsPanel ? 9 : 0,
            topTrailingRadius: row.startsPanel ? 9 : 0
        ))
        .padding(.top, row.startsPanel ? 10 : 0)
    }

    private func lineRow(_ line: TranscriptLine) -> some View {
        VStack(alignment: .leading, spacing: 7) {
            HStack {
                Image(systemName: line.source == .microphone ? "mic" : "headphones")
                    .font(.caption).foregroundStyle(.secondary).help(line.source.rawValue)
                let time = line.time.formatted(date: .omitted, time: .standard)
                if let audio = call.audio(for: line), call.state == .idle {
                    Button(time, systemImage: "play.circle") {
                        playFromLine(line, recording: audio.recording, time: audio.time)
                    }
                        .buttonStyle(.borderless)
                        .font(.system(.caption, design: .monospaced))
                        .help("Play recording from \(time)")
                } else {
                    Text(time).font(.system(.caption, design: .monospaced)).foregroundStyle(.secondary)
                        .help(line.time.formatted(date: .abbreviated, time: .standard))
                }
                Spacer()
                actorMenu(for: line)
                Button("Edit transcription", systemImage: "square.and.pencil") {
                    editingLine = line
                }
                .labelStyle(.iconOnly)
                .buttonStyle(.borderless)
                .help("Edit transcription")
                Button("Move entry to Bin", systemImage: "trash") {
                    call.setEntryBinned(line, true)
                }
                .labelStyle(.iconOnly)
                .buttonStyle(.borderless)
                .foregroundStyle(.secondary)
                .help("Move this entry to the Bin")
            }
            let ranges = call.highlights[line.session, default: []]
                .filter { $0.lineID == line.id }.compactMap { $0.range(in: line) }
            SelectablePassage(text: line.text, ranges: ranges, edit: { editingLine = line }) { range in
                call.highlightSelection(in: line, range: range)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            let articles = call.codex.references(in: line.text)
            if !articles.isEmpty {
                ScrollView(.horizontal) {
                    HStack(spacing: 6) {
                        ForEach(articles, id: \.self) { citation in
                            if let article = call.codex.articles[citation.number] {
                                Button {
                                    reference = citation
                                    side = .articles
                                } label: {
                                    Label(citation.label, systemImage: "book")
                                        .font(.caption.weight(.semibold)).foregroundStyle(accent)
                                        .padding(.horizontal, 8).padding(.vertical, 5)
                                        .background(accent.opacity(0.12), in: Capsule())
                                }
                                .buttonStyle(.plain)
                                .help("\(article.title)\n\(article.preview(citation.subsection))")
                            }
                        }
                    }
                }.scrollIndicators(.hidden)
            }
        }
    }
}

private struct LevelMeter: View {
    let label: String
    let value: Float
    var status: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 5) {
            Text(label).font(.caption).foregroundStyle(.secondary)
            GeometryReader { box in
                Capsule().fill(accent.opacity(0.16))
                Capsule().fill(accent).frame(width: box.size.width * min(1, sqrt(CGFloat(value) * 10)))
            }.frame(width: 65, height: 4)
            if let status { Text(status).font(.caption2).foregroundStyle(.secondary) }
        }.accessibilityLabel(label + " level")
    }
}

private struct ArticlePanel: View {
    let codex: Codex
    @Binding var selection: ArticleReference?
    let importPDF: () -> Void
    @ViewState private var query = ""

    private var results: [Article] {
        let words = query.split(whereSeparator: \.isWhitespace)
        return codex.articles.values.filter { article in
            let haystack = "Article \(article.id) \(article.title) \(article.body)"
            return words.allSatisfy { haystack.localizedStandardContains(String($0)) }
        }.sorted { $0.id < $1.id }
    }

    var body: some View {
        HStack {
            Text(selection == nil ? "Article library" : "Article detail")
                .font(.system(size: 25, design: .serif))
            Spacer()
            if selection != nil {
                Button("Back to library", systemImage: "arrow.left") { selection = nil }
                    .labelStyle(.iconOnly).buttonStyle(.borderless)
            }
            Button("Import PDF", systemImage: "square.and.arrow.down", action: importPDF)
                .labelStyle(.iconOnly).buttonStyle(.borderless)
        }
        Text(codex.sourceName).font(.subheadline).foregroundStyle(.secondary)
        if let reference = selection, let article = codex.articles[reference.number] {
            ScrollView {
                VStack(alignment: .leading, spacing: 13) {
                    Text(reference.label).font(.system(.caption, design: .monospaced)).foregroundStyle(accent)
                    Text(article.title).font(.system(size: 27, design: .serif))
                    if let subsection = reference.subsection.flatMap(article.subsection) {
                        Text(subsection).font(.callout).textSelection(.enabled)
                            .padding(10).frame(maxWidth: .infinity, alignment: .leading)
                            .background(accent.opacity(0.12), in: RoundedRectangle(cornerRadius: 8))
                        Text("Full article").font(.headline)
                    }
                    Text(article.body).font(.callout).lineSpacing(3).textSelection(.enabled)
                    HStack {
                        Text("PDF page \(article.page)").foregroundStyle(.secondary)
                        Spacer()
                        Button("Open source PDF", systemImage: "arrow.up.right.square") {
                            NSWorkspace.shared.open(article.source)
                        }.buttonStyle(.link)
                    }.font(.caption)
                }.frame(maxWidth: .infinity, alignment: .leading).padding(16)
            }.background(paper, in: RoundedRectangle(cornerRadius: 12))
        } else if codex.articles.isEmpty {
            Text("Import a text-based PDF with numbered article headings.")
                .font(.callout).foregroundStyle(.secondary)
            Button("Import PDF", action: importPDF)
        } else {
            TextField("Find an article", text: $query).textFieldStyle(.roundedBorder)
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    if results.isEmpty { Text("No matching articles").foregroundStyle(.secondary).padding() }
                    ForEach(results) { article in
                        Button {
                            selection = ArticleReference(number: article.id)
                        } label: {
                            HStack(alignment: .firstTextBaseline, spacing: 12) {
                                Text(String(article.id)).font(.system(.caption, design: .monospaced))
                                    .foregroundStyle(accent).frame(width: 27, alignment: .leading)
                                Text(article.title).font(.callout)
                                Spacer(minLength: 0)
                                Image(systemName: "chevron.right").font(.caption2).foregroundStyle(.secondary)
                            }.padding(10).contentShape(Rectangle())
                        }.buttonStyle(.plain).help(article.preview(nil))
                        Divider().padding(.horizontal, 10)
                    }
                }
            }.background(paper, in: RoundedRectangle(cornerRadius: 10))
        }
    }
}
