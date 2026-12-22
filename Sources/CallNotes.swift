import AppKit
import ScreenCaptureKit
import SwiftUI
import UniformTypeIdentifiers

@main
struct PowerWordQuillApp: App {
    @NSApplicationDelegateAdaptor(PowerWordQuillDelegate.self) private var delegate

    var body: some Scene {
        Window("Power Word Quill", id: "transcript") {
            WorkspaceView(call: delegate.call)
                .environmentObject(delegate.assistant)
                .frame(minWidth: 940, minHeight: 580)
        }
        .defaultSize(width: 1200, height: 760)
        .windowResizability(.contentMinSize)
        Settings {
            SpeakerPreferences(call: delegate.call).environmentObject(delegate.assistant)
        }
    }
}

@MainActor
final class PowerWordQuillDelegate: NSObject, NSApplicationDelegate {
    let call: CallSession
    let assistant: Assistant
    private var quitting = false

    override init() {
        // Classic has a new defaults domain. Import the original preferences
        // only on first run, before the session and assistant read them.
        let defaults = UserDefaults.standard
        if let id = Bundle.main.bundleIdentifier, id == "local.powerwordquill.classic",
           !defaults.bool(forKey: "importedClassicPreferences") {
            let old = defaults.persistentDomain(forName: "local.callnotes.discord") ?? [:]
            let current = defaults.persistentDomain(forName: id) ?? [:]
            for (key, value) in old where current[key] == nil {
                defaults.set(value, forKey: key)
            }
            defaults.set(true, forKey: "importedClassicPreferences")
        }
        call = CallSession()
        assistant = Assistant()
        super.init()
    }

    func applicationWillFinishLaunching(_ notification: Notification) {
        if let dark = UserDefaults.standard.object(forKey: "darkAppearance") as? Bool {
            NSApp.appearance = NSAppearance(named: dark ? .darkAqua : .aqua)
        }
    }

    func applicationDidFinishLaunching(_ notification: Notification) { call.recoverFeeds() }

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        if call.state == .idle && !call.hasPendingFeedWrites && !call.mergingSessions && !call.emptyingBin && !call.importingZIP && call.updatingChapters == nil { return .terminateNow }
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

private struct AppearanceToggle: View {
    @Environment(\.colorScheme) private var scheme
    @AppStorage("darkAppearance") private var preference: Bool?
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        let dark = preference ?? (scheme == .dark)
        Button {
            // Set the application appearance so Settings, sheets and AppKit text
            // views follow the same selection as the SwiftUI workspace.
            NSApp.appearance = NSAppearance(named: dark ? .aqua : .darkAqua)
            preference = !dark
        } label: {
            Image(systemName: dark ? "moon.fill" : "sun.max.fill")
                .font(.system(size: 12, weight: .medium))
                .foregroundStyle(accent)
                .frame(width: 20, height: 20)
                .background(paper, in: Circle())
                .frame(width: 38, alignment: dark ? .trailing : .leading)
                .padding(2)
                .background(accent.opacity(0.32), in: Capsule())
                .animation(reduceMotion ? nil : .easeInOut(duration: 0.15), value: dark)
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Dark mode")
        .accessibilityValue(dark ? "On" : "Off")
        .help(dark ? "Switch to light mode" : "Switch to dark mode")
    }
}

private enum SidePanel: String, CaseIterable {
    case reference = "References"
    case highlights = "Highlights"
    case actors = "Actors"
    case chapters = "Chapters"
}

struct WorkspaceView: View {
    @EnvironmentObject private var assistant: Assistant
    @ViewState private var showAssistant = false
    @ObservedObject var call: CallSession
    @StateObject private var playback = RecordingPlayback()
    @ViewState private var passageToShow: UUID?
    @ViewState private var navigationRequest = UUID()
    @ViewState private var selection = TranscriptSelection()
    @ViewState private var query = ""
    @ViewState private var filterSession: UUID?
    @ViewState private var side: SidePanel = .reference
    @ViewState private var reference: ReferenceCitation?
    @ViewState private var follow = true
    @ViewState private var importing = false
    @ViewState private var exporting = false
    @ViewState private var export: ObsidianExport?
    @ViewState private var showingBin = false
    @ViewState private var showingNewCampaign = false
    @ViewState private var showingMerge = false
    @ViewState private var renamingSession = false
    @ViewState private var sessionName = ""
    @ViewState private var showingReviewQueue = false
    @ViewState private var showingHealth = false
    @ViewState private var healthSession: UUID?
    @ViewState private var reviewScope: UUID?
    @ViewState private var playbackReference: PlaybackReference?
    private struct PlaybackReference {
        let owner: UUID?
        let recording: TranscriptRecording
    }

    @ViewState private var editingCampaign: Campaign?
    @ViewState private var editingLine: TranscriptLine?
    @ViewState private var historyLine: TranscriptLine?
    @ViewState private var reviewingSpeech: CallSession.RecoveredSpeech?
    @ViewState private var addActorForLine: UUID?
    @ViewState private var collapsedActorSections: Set<ActorSection> = []
    @ViewState private var showingSpeakerPreview = false
    @ViewState private var chapterAnchor: TranscriptLine?
    @FocusState private var searching: Bool

    private var sessions: [TranscriptSession] { call.transcriptSessions }

    private var actorSession: UUID? {
        if let addActorForLine, let item = call.lines.first(where: { $0.id == addActorForLine }) {
            return item.session
        }
        return filterSession ?? call.sessionID ?? sessions.first { !$0.isMerged }?.id
    }

    private var actorSessionName: String? {
        guard let id = actorSession else { return nil }
        return id == call.sessionID ? "Live session" : sessions.first { $0.id == id }?.displayName
    }

    private var selectedRecording: TranscriptRecording? {
        if let reference = playbackReference, reference.owner == filterSession {
            return reference.recording
        }
        guard let filterSession, filterSession != call.sessionID else { return nil }
        return call.recordings[filterSession]
    }

    private var filtered: [TranscriptPanelRow] { call.transcriptPanels(session: filterSession, query: query) }

    var body: some View {
        VStack(spacing: 0) {
            header
            AudioDevicePrompt(call: call)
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
                if showAssistant {
                    AssistantPanel(call: call, session: filterSession, showLine: showPassage)
                        .id(call.selectedCampaignID).background(panel)
                    Divider()
                }
                transcript
                if !showAssistant {
                    Divider()
                    VStack(alignment: .leading, spacing: 16) {
                        Picker("Inspector", selection: $side) {
                            ForEach(SidePanel.allCases, id: \.self) { Text($0.rawValue).tag($0) }
                        }.pickerStyle(.segmented).labelsHidden()
                        VStack(alignment: .leading, spacing: 16) {
                            switch side {
                            case .reference:
                                ReferencePanel(library: call.references, selection: $reference,
                                               importFiles: { importing = true }, rename: call.renameReference,
                                               toggleActive: call.toggleReference)
                            case .chapters:
                                ChaptersPanel(call: call, session: filterSession ?? call.sessionID,
                                              newAnchor: $chapterAnchor, showLine: showPassage)
                                    .id(call.campaignDirectory)
                            case .highlights:
                                HighlightsPanel(call: call, session: filterSession, showLine: showPassage)
                            case .actors:
                                ActorsPanel(call: call, collapsed: $collapsedActorSections,
                                            session: actorSession, sessionName: actorSessionName) { name in
                                    if let id = addActorForLine {
                                        call.correctActorInTurn(id, actor: name, session: filterSession)
                                        addActorForLine = nil
                                    }
                                }.id(call.selectedCampaignID)
                            }
                        }
                        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                    }
                    .padding(20)
                    .frame(width: 400)
                    .frame(maxHeight: .infinity, alignment: .top)
                    .background(panel)
                }
            }
        }
        .onChange(of: call.campaignDirectory, initial: true) { _, directory in
            assistant.changeCampaign(directory)
        }
        .background(paper)
        .tint(accent)
        .background(PlaybackShortcuts(playback: playback, forward: call.playbackForward,
                                      backward: call.playbackBackward, adjacent: stepEntry,
                                      allowNavigationWithoutAudio: selection.active))
        .onChange(of: filterSession) { _, _ in
            selection = TranscriptSelection()
            addActorForLine = nil
            if playbackReference?.owner != filterSession { playbackReference = nil }
        }
        .onChange(of: query) { _, _ in selection = TranscriptSelection() }
        .onChange(of: call.emptyingBin) { _, emptying in
            guard !emptying else { return }
            playbackReference = nil
            if let filterSession, !sessions.contains(where: { $0.id == filterSession }) {
                self.filterSession = nil
            }
            call.updateActors(.load, session: actorSession)
        }
        .onChange(of: actorSession) { _, session in
            call.updateActors(.load, session: session)
        }
        .onChange(of: call.selectedCampaignID) { _, _ in
            collapsedActorSections.removeAll()
            selection = TranscriptSelection()
            reference = nil
            filterSession = nil
            query = ""
            passageToShow = nil
            editingLine = nil
            chapterAnchor = nil
            reviewingSpeech = nil
            addActorForLine = nil
            playbackReference = nil
        }
        .onChange(of: selectedRecording, initial: true) { _, recording in playback.load(recording) }
        .onChange(of: call.lastRecordedSession) { _, id in
            if filterSession == nil && query.isEmpty && !showingReviewQueue && !selection.active &&
                playbackReference == nil && follow { filterSession = id }
        }
        .onChange(of: showingSpeakerPreview, initial: true) { _, visible in
            call.setPreview(visible)
        }
        .onChange(of: side) { _, side in
            if side != .actors { addActorForLine = nil }
        }
        .sheet(item: $editingLine) { line in
            TranscriptEditSheet(line: line, submitKey: call.transcriptSubmitKey,
                                speakers: call.speakerChoices, actors: call.actorChoices) { speaker, actor, text in
                call.correctEntry(line.id, speaker: speaker, actor: actor, text: text)
            }
        }
        .sheet(isPresented: $showingHealth) {
            if let id = healthSession {
                RecordingHealthSheet(call: call, session: id) { recording, time in
                    playbackReference = PlaybackReference(owner: id, recording: recording)
                    playback.load(recording)
                    playback.play(from: time)
                }
            }
        }
        .sheet(isPresented: $showingReviewQueue) {
            ReviewQueueSheet(call: call, session: reviewScope, playback: playback, focus: { id, recording in
                if let recording { playbackReference = PlaybackReference(owner: reviewScope, recording: recording) }
                jumpToEntry(id)
            }, jump: jumpToPlayback, showAssistant: { showAssistant = true })
        }
        .sheet(item: $historyLine) { line in
            RevisionSheet(call: call, line: line)
        }
        .sheet(item: $reviewingSpeech) { draft in
            TranscriptEditSheet(line: draft.preview, submitKey: call.transcriptSubmitKey,
                                speakers: call.speakerChoices, actors: call.actorChoices, reviewing: true) { speaker, actor, text in
                guard let added = call.addManualEntry(after: draft.anchor, speaker: speaker, actor: actor,
                                                      text: text, offset: draft.offset) else { return false }
                call.recoveredSpeech = nil
                showPassage(added)
                return true
            }
        }
        .alert("Rename session", isPresented: $renamingSession) {
            TextField("Session name", text: $sessionName)
            Button("Cancel", role: .cancel) {}
            Button("Save") {
                if let filterSession { call.renameSession(filterSession, to: sessionName) }
            }
        } message: {
            Text("Leave the name empty to restore the original label.")
        }
        .sheet(isPresented: $showingMerge) {
            SessionMergeSheet(call: call, sessions: sessions) { id in
                filterSession = id
                query = ""
            }
        }
        .sheet(isPresented: $showingNewCampaign) { NewCampaignSheet(call: call) }
        .sheet(item: $editingCampaign) { NewCampaignSheet(call: call, campaign: $0) }
        .sheet(isPresented: $showingSpeakerPreview) {
            VStack(alignment: .leading, spacing: 14) {
                HStack {
                    Spacer()
                    Button("Done") { showingSpeakerPreview = false }.keyboardShortcut(.cancelAction)
                }
                ScrollView {
                    SpeakerPanel(call: call, preview: call.preview, previewWidth: 800)
                }
            }
            .padding(20).frame(width: 840, height: 580).background(panel)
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
        .fileImporter(isPresented: $importing,
                      allowedContentTypes: [.pdf] + ["docx", "md", "markdown"].compactMap { UTType(filenameExtension: $0) },
                      allowsMultipleSelection: true) { result in
            switch result {
            case .success(let urls):
                let accessed = urls.filter { $0.startAccessingSecurityScopedResource() }
                defer { accessed.forEach { $0.stopAccessingSecurityScopedResource() } }
                call.importReferences(urls)
                reference = nil
            case .failure(let error):
                call.warning = error.localizedDescription
            }
        }
    }

    private var header: some View {
        HStack(spacing: 16) {
            Button("AI assistant", systemImage: "sidebar.left") { showAssistant.toggle() }
                .labelStyle(.iconOnly).help("Toggle AI assistant")
            Image(systemName: "waveform")
                .font(.system(size: 22, weight: .semibold)).foregroundStyle(accent)
                .frame(width: 46, height: 46)
                .background(accent.opacity(0.12), in: RoundedRectangle(cornerRadius: 12))
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 3) {
                Text("Power Word Quill").font(.system(size: 26, weight: .semibold))
                Text(stateLabel).font(.subheadline).foregroundStyle(.secondary)
            }
            Spacer(minLength: 16)
            if call.state == .live && !call.capturePaused {
                CaptureMeters(levels: call.levels, microphoneOnly: call.microphoneOnly,
                              status: call.micStatus.rawValue, microphoneHelp: microphoneHelp)
            }
            if call.pickedSource == nil && !call.windows.isEmpty {
                Picker("Discord channel", selection: $call.windowID) {
                    ForEach(call.windows, id: \.windowID) { window in
                        Text(window.title?.isEmpty == false ? window.title! : "Discord").tag(Optional(window.windowID))
                    }
                }
                .labelsHidden()
                .frame(maxWidth: 200)
                .disabled(call.state != .idle || call.movingTranscriptRoot)
            }
            HStack(spacing: 5) {
                campaignMenu
                if let campaign = call.selectedCampaign {
                    Button("Edit active campaign", systemImage: "square.and.pencil") { editingCampaign = campaign }
                        .labelStyle(.iconOnly).buttonStyle(.borderless)
                        .help("Edit \(campaign.name)")
                        .disabled(!call.canEditCampaign)
                }
            }
            AppearanceToggle()
            if call.state == .live {
                Button(call.capturePaused ? "Resume" : "Pause",
                       systemImage: call.capturePaused ? "play.fill" : "pause.fill",
                       action: call.toggleCapturePause)
                    .controlSize(.large)
                    .help("Pause or resume transcription and recording in this session")
            }
            HStack(spacing: 2) {
                Button(actionTitle, systemImage: call.state == .live ? "stop.fill" : "record.circle") {
                    Task {
                        if call.state == .live { await call.stop(); return }
                        if !call.hasDiscordSource { await call.chooseDiscordSource() }
                        guard call.hasDiscordSource else { return }
                        if call.campaigns.isEmpty { showingNewCampaign = true; return }
                        filterSession = nil
                        query = ""
                        follow = true
                        await call.start()
                    }
                }
                .buttonStyle(.borderedProminent)
                .controlSize(.large)
                .help(call.pickedSource?.label ?? "Capture Discord")
                .disabled(call.refreshing || call.identifyingDiscordServer || call.movingTranscriptRoot ||
                          call.state == .starting || call.state == .stopping || call.rewhispering != nil)
                Menu {
                    if call.state == .live {
                        Button("Discord speaker preview…", systemImage: "person.2") { showingSpeakerPreview = true }
                            .disabled(call.microphoneOnly || call.capturePaused)
                    } else {
                        if call.canUseSystemCapturePicker {
                            Button("Choose Discord Source…", systemImage: "macwindow") { Task { await call.chooseDiscordSource() } }
                        }
                        Button("Find Discord windows", systemImage: "arrow.clockwise") { Task { await call.findWindows() } }
                        Button("Test microphone", systemImage: "mic") {
                            if call.campaigns.isEmpty {
                                showingNewCampaign = true
                                return
                            }
                            side = .reference
                            filterSession = nil
                            query = ""
                            follow = true
                            Task { await call.start(microphoneOnly: true) }
                        }
                        .disabled(call.rewhispering != nil)
                        Toggle("Use Metal GPU", isOn: $call.useGPU)
                        Button("Privacy & Security settings", systemImage: "lock.shield") {
                            if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security") {
                                NSWorkspace.shared.open(url)
                            }
                        }
                    }
                } label: {
                    Image(systemName: "chevron.down")
                }
                .menuStyle(.borderlessButton)
                .menuIndicator(.hidden)
                .fixedSize()
                .accessibilityLabel("Capture options")
                .disabled((call.state != .idle && call.state != .live) || call.refreshing)
            }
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
        case .idle: return call.refreshing ? "Choosing Discord source…" : "Local Discord transcription"
        case .starting: return "Starting capture and loading Whisper…"
        case .live:
            if call.capturePaused { return "Transcription and recording paused" }
            let activity = call.microphoneOnly ? "Microphone test" : "Transcribing on \(call.useGPU ? "Metal" : "CPU")"
            return activity + (call.recordingAudio ? " · Recording audio" : "")
        case .stopping: return "Saving the last segment…"
        }
    }

    private var microphoneHelp: String {
        if let error = call.micError { return error }
        switch call.micStatus {
        case .noBuffers: return "Retrying your microphone. You can change the input in Power Word Quill → Settings → Audio."
        case .voice: return "Speech is reaching Power Word Quill. Pause for Whisper to finish the phrase."
        case .quiet: return "Power Word Quill is receiving audio. Speak normally and check the input level in System Settings → Sound → Input."
        default: return call.micStatus.rawValue
        }
    }

    private var actionTitle: String {
        switch call.state {
        case .idle:
            "Capture"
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
                    if call.importingZIP || call.exportingZIP {
                        ProgressView(call.importingZIP ? "Importing…" : "Exporting…").controlSize(.small)
                    }
                    Button("Review Queue", systemImage: "checklist") {
                        selection = TranscriptSelection()
                        playback.pause()
                        reviewScope = filterSession
                        showingReviewQueue = true
                    }
                    .buttonStyle(.borderless)
                    .disabled(results.isEmpty && call.lines.isEmpty)
                    Toggle("Follow live", isOn: $follow).toggleStyle(.switch).controlSize(.small)
                    Menu {
                        Button("Multi-Select", systemImage: "checklist") {
                            if let first = results.first { startSelection(first.id) }
                        }.disabled(results.isEmpty || selection.active)
                        Button("Export to Obsidian…", systemImage: "square.and.arrow.up") { exportToObsidian() }
                            .disabled(!call.visibleLines.contains { filterSession == nil || $0.session == filterSession })
                        Button("Export to ZIP…", systemImage: "archivebox") { exportToZIP() }
                            .disabled(!hasZIPContent)
                        Button("Import from ZIP…", systemImage: "square.and.arrow.down") {
                            Task {
                                if let url = await TranscriptZIP.chooseArchive() {
                                    playback.pause()
                                    await call.importZIP(url)
                                }
                            }
                        }.disabled(!call.canEditCampaign)
                        Button("Recording health…", systemImage: "waveform.path.ecg") {
                            healthSession = filterSession ?? call.sessionID
                            showingHealth = true
                        }.disabled(filterSession == nil && call.sessionID == nil)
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
                    .help("Import, export or move a transcript to the Bin")
                    Button("Open transcript Bin", systemImage: "trash") {
                        playback.pause()
                        selection = TranscriptSelection()
                        showingBin = true
                    }
                        .labelStyle(.iconOnly).buttonStyle(.borderless)
                        .help("Open transcript Bin")
                }
                HStack(spacing: 12) {
                    HStack(spacing: 8) {
                        Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
                        TextField("Search dialogue, speakers or references", text: $query)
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
                    }.labelsHidden().frame(maxWidth: 235)
                    if let selected = sessions.first(where: { $0.id == filterSession }) {
                        Button("Rename session", systemImage: "pencil") {
                            sessionName = selected.name ?? ""
                            renamingSession = true
                        }
                        .labelStyle(.iconOnly).buttonStyle(.borderless)
                        .help("Rename session").disabled(!call.canEditCampaign)
                    }
                    Button("Merge sessions", systemImage: "arrow.triangle.merge") { showingMerge = true }
                        .labelStyle(.iconOnly).buttonStyle(.borderless)
                        .help("Merge sessions")
                        .disabled(!call.canEditCampaign || sessions.count < 2)
                }
            }
            .padding(.horizontal, 26).padding(.vertical, 18)
            if selectedRecording != nil {
                RecordingControls(playback: playback, jump: jumpToPlayback)
                    .padding(.horizontal, 26).padding(.bottom, 12)
            }
            if selection.active {
                selectionBar(results)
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
                            ForEach(results) { row in
                                if row.startsDay {
                                    HStack {
                                        Text(row.line.time.formatted(.dateTime.weekday(.wide).day().month(.wide).year()))
                                            .font(.caption.weight(.semibold)).foregroundStyle(.secondary)
                                        Rectangle().fill(.secondary.opacity(0.2)).frame(height: 1)
                                    }
                                    .padding(.top, 18).padding(.bottom, 4)
                                }
                                panelRow(row).id(row.id)
                                    .overlay(alignment: .bottom) {
                                        if !selection.active && row.id != results.last?.id {
                                            ManualEntryBoundary {
                                                if let line = call.addManualEntry(after: row.id) {
                                                    jumpToEntry(line.id)
                                                }
                                            }
                                        }
                                    }
                            }
                            Color.clear.frame(height: 1).id("latest")
                        }.padding(.horizontal, 26).padding(.vertical, 6)
                    }
                    .onChange(of: navigationRequest, initial: true) { _, _ in
                        if let passageToShow { proxy.scrollTo(passageToShow, anchor: .center) }
                    }
                    .onChange(of: call.lines.count) { _, _ in
                        if follow && !selection.active && filterSession == nil && query.isEmpty { proxy.scrollTo("latest", anchor: .bottom) }
                    }
                    .onChange(of: follow) { _, value in
                        if value && query.isEmpty { proxy.scrollTo("latest", anchor: .bottom) }
                    }
                }
            }
            if call.state == .live, let diagnostic = call.foundryDiagnostic {
                Label(diagnostic, systemImage: call.foundryState == .reconnecting ? "arrow.clockwise" : "exclamationmark.triangle")
                    .font(.callout)
                    .foregroundStyle(call.foundryState == .reconnecting ? Color.orange : .red)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 26).padding(.vertical, 6)
            }
            HStack {
                Text("\(results.count) \(results.count == 1 ? "entry" : "entries")")
                Spacer()
                if call.state == .live && call.foundryRegistered {
                    FoundryConnectionButton(call: call)
                }
                if call.state == .live, call.healthCount > 0 {
                    Button("Capture alerts · \(call.healthCount)", systemImage: "exclamationmark.triangle") {
                        healthSession = call.sessionID
                        showingHealth = true
                    }.help(call.lastHealthIssue ?? "Recording health").foregroundStyle(.orange).buttonStyle(.borderless)
                }
                if let status = call.rewhisperStatus { Text(status) }
                if let draft = call.recoveredSpeech {
                    Button("Review recovered speech") { reviewingSpeech = draft }
                        .buttonStyle(.borderless)
                }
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
        if let note = ObsidianExport(lines: included, references: call.references, highlights: call.highlights) {
            export = note
            exporting = true
        }
    }

    private var hasZIPContent: Bool {
        guard call.canEditCampaign else {
            return false
        }
        return call.visibleLines.contains { filterSession == nil || $0.session == filterSession } ||
            call.recordings.keys.contains { filterSession == nil || $0 == filterSession }
    }

    private func exportToZIP() {
        guard hasZIPContent, let campaign = call.selectedCampaign, let directory = call.campaignDirectory else { return }
        call.exportingZIP = true
        let lines = call.visibleLines.filter { filterSession == nil || $0.session == filterSession }
        let recordings = call.recordings.filter { filterSession == nil || $0.key == filterSession }
        let references = call.references
        let highlights = call.highlights
        Task {
            defer { call.exportingZIP = false }
            guard let destination = await TranscriptZIP.chooseDestination(defaultFilename: campaign.name) else { return }
            do {
                try await TranscriptZIP.export(to: destination, campaign: campaign,
                                               folder: directory.appendingPathComponent(".callnotes"),
                                               lines: lines, recordings: recordings,
                                               references: references, highlights: highlights)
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
                call.correctActorInTurn(line.id, actor: nil, session: filterSession)
            } label: {
                if line.actor == nil { Label("No actor", systemImage: "checkmark") }
                else { Text("No actor") }
            }
            ForEach(call.actorChoices, id: \.self) { actor in
                Button {
                    call.correctActorInTurn(line.id, actor: actor, session: filterSession)
                } label: {
                    if line.actor == actor { Label(actor, systemImage: "checkmark") }
                    else { Text(actor) }
                }
            }
            Divider()
            Button("Add actor…", systemImage: "plus") {
                showAssistant = false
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
        filterSession = line.session
        jumpToEntry(line.id)
    }

    private func jumpToEntry(_ id: UUID) {
        query = ""
        follow = false
        passageToShow = id
        navigationRequest = UUID()
    }

    private func jumpToPlayback(_ position: TimeInterval) {
        guard let recording = selectedRecording else { return }
        let positions = call.transcriptRows(session: filterSession).compactMap { line -> (UUID, TimeInterval)? in
            guard !call.isEntryBinned(line), let audio = call.audio(for: line),
                  audio.recording.url == recording.url else { return nil }
            return (line.id, audio.time)
        }
        let target = positions.filter { $0.1 <= position }.max(by: { $0.1 < $1.1 })
            ?? positions.min(by: { $0.1 < $1.1 })
        if let target { jumpToEntry(target.0) }
    }

    private func playFromLine(_ line: TranscriptLine, recording: TranscriptRecording, time: TimeInterval) {
        showPassage(line)
        playbackReference = PlaybackReference(owner: line.session, recording: recording)
        playback.load(recording)
        playback.play(from: time)
    }

    private func startSelection(_ id: UUID) {
        guard !selection.active else { return }
        searching = false
        follow = false
        NSApp.keyWindow?.makeFirstResponder(nil)
        selection.begin(at: id)
    }

    private func selectEntry(_ id: UUID, modifiers: NSEvent.ModifierFlags) {
        let extending = modifiers.contains(.shift)
        selection.select(id, extending: extending,
                         toggling: !modifiers.isDisjoint(with: [.control, .command]),
                         in: extending ? filtered.map(\.id) : [])
    }

    private func selectionBar(_ rows: [TranscriptPanelRow]) -> some View {
        let ids = selection.ids.intersection(rows.lazy.map(\.id))
        return TranscriptSelectionBar(
            count: ids.count, containsEvents: rows.contains { ids.contains($0.id) && $0.line.source == .foundry },
            speakers: call.speakerChoices, actors: call.actorChoices,
            correct: { call.correctSelection(ids, with: $0) },
            merge: {
                if call.mergeEntries(ids) { selection = TranscriptSelection() }
            },
            bin: {
                if call.setEntriesBinned(ids, true) { selection = TranscriptSelection() }
            },
            done: { selection = TranscriptSelection() }
        )
    }

    private func stepEntry(_ direction: Int) {
        guard selection.active else { adjacentRecordingEntry(direction); return }
        let order = filtered.map(\.id)
        if let id = selection.step(direction, in: order) {
            passageToShow = id
            navigationRequest = UUID()
        }
    }

    private func adjacentRecordingEntry(_ direction: Int) {
        guard let recording = selectedRecording, let position = playback.position else { return }
        let entries = call.transcriptRows(session: filterSession).filter { !call.isEntryBinned($0) }
            .compactMap { line -> (TranscriptLine, TranscriptRecording, TimeInterval)? in
                call.audio(for: line).map { (line, $0.recording, $0.time) }
            }
        let before = entries.indices.filter { entries[$0].1.url == recording.url && entries[$0].2 <= position + 0.01 }
        let matching = entries.indices.filter { entries[$0].1.url == recording.url }
        let current = before.last ?? (matching.first.map { $0 - 1 } ?? -1)
        let target = current + direction
        guard entries.indices.contains(target) else { return }
        let (line, source, offset) = entries[target]
        let playing = playback.isPlaying
        showPassage(line)
        playbackReference = PlaybackReference(owner: line.session, recording: source)
        playback.load(source)
        if playing { playback.play(from: offset) }
        else { playback.pause(); playback.seek(to: offset) }
    }

    private func panelRow(_ row: TranscriptPanelRow) -> some View {
        let eventColor = row.line.foundry?.isMarker == true ? Color.blue : .orange
        return VStack(alignment: .leading, spacing: 0) {
            if let event = row.line.foundry {
                FoundryEventBadge(event: event).padding(.top, 11)
            } else if row.startsPanel {
                Menu {
                    ForEach(call.speakerChoices, id: \.self) { name in
                        Button(name) { call.correctSpeakerInTurn(row.line.id, speaker: name, session: filterSession) }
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
        }
        .padding(.horizontal, 12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(row.line.source == .foundry ? eventColor.opacity(0.10) : Color.primary.opacity(0.045),
                    in: UnevenRoundedRectangle(
            topLeadingRadius: row.startsPanel ? 9 : 0,
            bottomLeadingRadius: row.endsPanel ? 9 : 0,
            bottomTrailingRadius: row.endsPanel ? 9 : 0,
            topTrailingRadius: row.startsPanel ? 9 : 0
        ))
        .allowsHitTesting(!selection.active)
        .overlay {
            if selection.active {
                let selected = selection.ids.contains(row.id)
                RoundedRectangle(cornerRadius: 8)
                    .fill(accent.opacity(selected ? 0.14 : 0))
                    .strokeBorder(accent, lineWidth: selected ? 2 : 0)
                    .overlay {
                        TranscriptSelectionTarget { selectEntry(row.id, modifiers: $0) }
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                    }
                    .accessibilityLabel("Select transcript entry")
                    .accessibilityAddTraits(selected ? .isSelected : [])
            }
        }
        .padding(.top, row.startsPanel ? 10 : 0)
    }

    private func lineRow(_ line: TranscriptLine) -> some View {
        VStack(alignment: .leading, spacing: 7) {
            HStack {
                if line.source != .foundry {
                    Image(systemName: line.source == .microphone ? "mic" : "headphones")
                        .font(.caption).foregroundStyle(.secondary).help(line.source.rawValue)
                }
                let time = line.time.formatted(date: .omitted, time: .standard)
                let audio = call.audio(for: line)
                if let audio, line.session != call.sessionID {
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
                if line.source != .foundry {
                    actorMenu(for: line)
                    Button("Edit transcription", systemImage: "square.and.pencil") {
                        editingLine = line
                    }
                    .labelStyle(.iconOnly)
                    .buttonStyle(.borderless)
                    .help("Edit transcription")
                    if call.rewhispering == line.id {
                        ProgressView().controlSize(.mini).accessibilityLabel("Rewhispering")
                    } else {
                        Button("Rewhisper", systemImage: "ear") {
                            call.rewhisper(line.id)
                        }
                        .labelStyle(.iconOnly)
                        .buttonStyle(.borderless)
                        .disabled(audio == nil || call.state != .idle || call.rewhispering != nil ||
                                  call.movingTranscriptRoot || call.mergingSessions)
                        .help(audio == nil ? "No recording for this entry" : "Rewhisper this entry from its recording")
                    }
                    Button("Revision history", systemImage: "clock.arrow.circlepath") { historyLine = line }
                        .labelStyle(.iconOnly).buttonStyle(.borderless).help("Revision history and undo")
                }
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
            SelectablePassage(text: line.text, ranges: ranges, edit: line.source == .foundry ? nil : { editingLine = line },
                              selectEntry: { startSelection(line.id) }, markChapter: {
                                  filterSession = line.session
                                  chapterAnchor = line
                                  showAssistant = false
                                  side = .chapters
                              }) { range in
                call.highlightSelection(in: line, range: range)
            }
            // Menu tracking can outlast a long press. Only the passage owns this
            // gesture, including its blank space for a new manual entry.
            .frame(maxWidth: .infinity, minHeight: 20, alignment: .leading)
            .contentShape(Rectangle())
            .simultaneousGesture(LongPressGesture(minimumDuration: 0.5, maximumDistance: 5)
                .onEnded { _ in startSelection(line.id) })
            let citations = call.references.references(in: line.text)
            if !citations.isEmpty {
                ScrollView(.horizontal) {
                    HStack(spacing: 6) {
                        ForEach(citations, id: \.self) { citation in
                            if let section = call.references.section(for: citation) {
                                Button {
                                    showAssistant = false
                                    reference = citation
                                    side = .reference
                                } label: {
                                    Label(section.label, systemImage: "book")
                                        .font(.caption.weight(.semibold)).foregroundStyle(accent)
                                        .padding(.horizontal, 8).padding(.vertical, 5)
                                        .background(accent.opacity(0.12), in: Capsule())
                                }
                                .buttonStyle(.plain)
                                .help("\(call.references.exportHeading(for: citation) ?? section.heading)\n\(section.preview)")
                            }
                        }
                    }
                }.scrollIndicators(.hidden)
            }
        }
    }
}

private struct ManualEntryBoundary: View {
    let add: () -> Void

    var body: some View {
        Divider().overlay {
            HStack {
                ManualEntryButton(add: add)
                Spacer()
                ManualEntryButton(add: add)
            }
        }
    }
}

private struct ManualEntryButton: View {
    let add: () -> Void
    @ViewState private var hovered = false

    var body: some View {
        Button(action: add) {
            Image(systemName: "plus")
                .font(.system(size: 10, weight: .bold))
                .foregroundStyle(.white)
                .frame(width: 21, height: 17)
                .background(.ultraThinMaterial, in: Capsule())
                .background(Color.green.opacity(0.65), in: Capsule())
                .overlay { Capsule().strokeBorder(.white.opacity(0.35)) }
                .opacity(hovered ? 1 : 0)
                .frame(width: 26, height: 10)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hovered = $0 }
        .accessibilityLabel("Add Manual Entry")
        .help("Add Manual Entry")
    }
}

private struct CaptureMeters: View {
    @ObservedObject var levels: AudioLevels
    let microphoneOnly: Bool
    let status: String
    let microphoneHelp: String

    var body: some View {
        if !microphoneOnly { LevelMeter(label: "Discord", value: levels.discord) }
        LevelMeter(label: "Microphone", value: levels.microphone, status: status).help(microphoneHelp)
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

private struct ReferencePanel: View {
    let library: ReferenceLibrary
    @Binding var selection: ReferenceCitation?
    let importFiles: () -> Void
    let rename: (UUID, String) throws -> Void
    let toggleActive: (UUID) -> Void
    @ViewState private var query = ""
    @ViewState private var expanded: Set<UUID> = []
    @ViewState private var renaming: ReferenceDocument?
    @ViewState private var draftTitle = ""
    @ViewState private var renameError: String?

    private func beginRename(_ document: ReferenceDocument) {
        draftTitle = document.title
        renameError = nil
        renaming = document
    }

    private func toggle(_ id: UUID) {
        if expanded.remove(id) == nil { expanded.insert(id) }
    }

    private func activityButton(_ document: ReferenceDocument) -> some View {
        Button(document.active ? "ACTIVE" : "INACTIVE") { toggleActive(document.id) }
            .font(.caption2.weight(.semibold))
            .controlSize(.small)
            .buttonStyle(.bordered)
            .tint(document.active ? accent : Color.secondary)
            .help(document.active ? "Hide transcript suggestions from this document" : "Show transcript suggestions from this document")
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            HStack {
                Text("References").font(.system(size: 25, design: .serif))
                Spacer()
                if selection != nil {
                    Button("Back to references", systemImage: "arrow.left") { selection = nil }
                        .labelStyle(.iconOnly).buttonStyle(.borderless)
                }
                Button("Import documents", systemImage: "square.and.arrow.down", action: importFiles)
                    .labelStyle(.iconOnly).buttonStyle(.borderless)
            }
            if let selection, let section = library.section(for: selection),
               let document = library.documents.first(where: { $0.id == selection.document }) {
                ScrollView {
                    VStack(alignment: .leading, spacing: 13) {
                        HStack {
                            Text(document.title).font(.caption).foregroundStyle(.secondary)
                            Spacer()
                            activityButton(document)
                        }
                        Text(section.heading).font(.system(size: 24, design: .serif))
                        if !section.body.isEmpty {
                            Text(section.body).font(.callout).lineSpacing(3).textSelection(.enabled)
                        }
                        if let page = section.page {
                            Text("PDF page \(page)").font(.caption).foregroundStyle(.secondary)
                        }
                    }.frame(maxWidth: .infinity, alignment: .leading).padding(16)
                }.background(paper, in: RoundedRectangle(cornerRadius: 12))
            } else if library.documents.isEmpty {
                Text("Import a PDF, DOCX or Markdown document.").font(.callout).foregroundStyle(.secondary)
                Button("Import documents", action: importFiles)
            } else {
                TextField("Find a reference", text: $query).textFieldStyle(.roundedBorder)
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 9) {
                        ForEach(library.documents) { document in
                            let entries = document.sections.indices.filter { index in
                                let section = document.sections[index]
                                return query.isEmpty || document.title.localizedStandardContains(query)
                                    || section.heading.localizedStandardContains(query)
                                    || section.body.localizedStandardContains(query)
                            }
                            if !entries.isEmpty {
                                VStack(alignment: .leading, spacing: 0) {
                                    HStack(spacing: 8) {
                                        Button(expanded.contains(document.id) ? "Collapse" : "Expand",
                                               systemImage: expanded.contains(document.id) ? "chevron.down" : "chevron.right") {
                                            toggle(document.id)
                                        }
                                        .buttonStyle(.borderless)
                                        .labelStyle(.iconOnly)
                                        Text(document.title).font(.headline)
                                            .frame(maxWidth: .infinity, alignment: .leading)
                                            .contentShape(Rectangle())
                                            .gesture(
                                                TapGesture(count: 2).onEnded { beginRename(document) }
                                                    .exclusively(before: TapGesture().onEnded { toggle(document.id) })
                                            )
                                            .contextMenu {
                                                Button("Rename Document…") { beginRename(document) }
                                            }
                                        activityButton(document)
                                    }
                                    if expanded.contains(document.id) {
                                        VStack(alignment: .leading, spacing: 0) {
                                            ForEach(entries, id: \.self) { index in
                                                let section = document.sections[index]
                                                Button {
                                                    expanded.insert(document.id)
                                                    selection = ReferenceCitation(document: document.id, section: index)
                                                } label: {
                                                    Text(section.heading).font(.callout)
                                                        .frame(maxWidth: .infinity, alignment: .leading)
                                                        .padding(.vertical, 8)
                                                        .padding(.leading, CGFloat(min(section.depth, 4)) * 10)
                                                        .contentShape(Rectangle())
                                                }.buttonStyle(.plain).help(section.preview)
                                                Divider()
                                            }
                                        }.padding(.top, 5)
                                    }
                                }
                                .padding(10)
                                .background(paper, in: RoundedRectangle(cornerRadius: 9))
                            }
                        }
                    }
                }
            }
        }
        .sheet(item: $renaming) { document in
            VStack(alignment: .leading, spacing: 14) {
                Text("Rename reference").font(.headline)
                TextField("Document name", text: $draftTitle)
                    .textFieldStyle(.roundedBorder)
                if let renameError {
                    Text(renameError).font(.caption).foregroundStyle(.red)
                }
                HStack {
                    Spacer()
                    Button("Cancel") { renaming = nil }.keyboardShortcut(.cancelAction)
                    Button("Save") {
                        do {
                            try rename(document.id, draftTitle)
                            renaming = nil
                        } catch { renameError = error.localizedDescription }
                    }
                    .keyboardShortcut(.defaultAction)
                    .disabled(draftTitle.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
            }
            .padding(20)
            .frame(width: 380)
        }
    }
}
