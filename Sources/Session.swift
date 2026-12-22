import AVFoundation
import Combine
import ScreenCaptureKit
import SwiftUI

final class TranscriptionQueue: @unchecked Sendable {
    // The Whisper context is opened, used, and freed on this queue.
    private let queue = DispatchQueue(label: "local.powerwordquill.classic.whisper", qos: .userInitiated)
    private let slots = DispatchSemaphore(value: 20)
    private var engine: WhisperEngine?

    func prepare(useGPU: Bool, vault: String?) async throws -> Int? {
        try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<Int?, Error>) in
            queue.async {
                do {
                    let engine = try WhisperEngine(useGPU: useGPU)
                    self.engine = engine
                    continuation.resume(returning: vault.map { engine.indexVault($0) })
                } catch {
                    continuation.resume(throwing: error)
                }
            }
        }
    }

    func enqueue(_ speech: Speech, completed: @escaping @Sendable (Result<String, Error>) -> Void) -> Bool {
        guard slots.wait(timeout: .now()) == .success else { return false }
        queue.async {
            defer { self.slots.signal() }
            completed(Result {
                guard let engine = self.engine else { throw AppError.message("Whisper is unavailable.") }
                return try engine.decode(speech.samples)
            })
        }
        return true
    }

    func finish(_ complete: @escaping @Sendable () -> Void) {
        queue.async {
            self.engine = nil
            complete()
        }
    }
}

enum SpeakerNameReader {
    static func suggestions(in image: CGImage, beside ring: CGRect) -> [String] {
        let belowReach = max(ring.height * 1.5, 0.06)
        let right = min(1, ring.maxX + max(ring.width * 5, 0.20))
        let bottom = min(1, ring.maxY + belowReach)
        let width = CGFloat(image.width)
        let height = CGFloat(image.height)
        let options: [(String, Double)] = DiscordSpeakerLabel.read(in: image).compactMap { label in
            let box = CGRect(x: label.bounds.minX / width, y: label.bounds.minY / height,
                             width: label.bounds.width / width, height: label.bounds.height / height)
            let y = box.midY
            let nextToRing = box.minX >= ring.midX && box.minX <= right && abs(y - ring.midY) <= max(0.017, ring.height * 0.6)
            let belowRing = y >= ring.midY && y < bottom && box.minX <= ring.maxX && box.maxX >= ring.minX
            guard nextToRing || belowRing else { return nil }
            let score = nextToRing
                ? abs(y - ring.midY) * 4 + abs(box.minX - ring.maxX)
                : 0.12 + abs(y - ring.maxY) + abs(box.midX - ring.midX)
            return (label.name, score)
        }
        var seen = Set<String>()
        return options.sorted { $0.1 < $1.1 }.map(\.0).filter { seen.insert($0).inserted }
    }
}

// Meter and preview ticks should redraw their own views rather than rebuilding
// the full transcript, search results and side panel on each capture callback.
@MainActor
final class AudioLevels: ObservableObject {
    @Published var microphone: Float = 0
    @Published var discord: Float = 0

    func update(microphone: Float, discord: Float) {
        if self.microphone != microphone { self.microphone = microphone }
        if self.discord != discord { self.discord = discord }
    }
}

@MainActor
final class DiscordPreview: ObservableObject {
    @Published var image: CGImage?
}

@MainActor
final class CallSession: ObservableObject {
    enum State { case idle, starting, live, stopping }

    @Published private(set) var state: State = .idle {
        didSet {
            if state == .idle {
                let waiter = finishingForQuit
                finishingForQuit = nil
                waiter?.resume()
            }
        }
    }
    @Published var windows: [SCWindow] = []
    @Published private(set) var pickedSource: DiscordCaptureSource?
    @Published var windowID: CGWindowID? {
        didSet {
            if windowID != oldValue { routeDiscordWindow() }
        }
    }
    @Published private(set) var campaigns: [Campaign] = []
    @Published private(set) var selectedCampaignID: UUID?
    @Published private(set) var transcriptRoot = CampaignStorage.defaultRoot
    @Published private(set) var movingTranscriptRoot = false
    @Published private(set) var emptyingBin = false
    private var emptyBinTask: Task<Void, Error>?
    private var archiveBusy: Bool { movingTranscriptRoot || emptyingBin || importingZIP || exportingZIP }
    @Published private(set) var importingZIP = false
    private var importTask: Task<TranscriptZIP.Imported, Error>?
    @Published var exportingZIP = false
    @Published private(set) var mergingSessions = false
    private var mergeTask: Task<Void, Error>?
    @Published private(set) var rewhispering: UUID?
    @Published private(set) var rewhisperStatus: String?
    @Published var recoveredSpeech: RecoveredSpeech?
    private var rewhisperTask: Task<Void, Never>?
    struct RecoveredSpeech: Identifiable {
        let id = UUID()
        let anchor: UUID
        let preview: TranscriptLine
        let offset: TimeInterval
    }
    @Published private(set) var sessionNames: [UUID: String] = [:] {
        didSet { cachedSessions = nil }
    }
    @Published private(set) var mergedSessions: [UUID: MergedSessionMetadata] = [:] {
        didSet { cachedSessions = nil }
    }
    @Published private(set) var binnedMergedSessions: [UUID: MergedSessionMetadata] = [:]
    @Published private(set) var identifyingDiscordServer = false
    var selectedCampaign: Campaign? { campaigns.first { $0.id == selectedCampaignID } }
    var campaignDirectory: URL? { selectedCampaign.map { transcriptRoot.appendingPathComponent($0.name, isDirectory: true) } }
    private(set) var transcriptRevision: UInt = 0
    @Published private(set) var lines: [TranscriptLine] = [] {
        didSet { cachedPanels = nil; cachedSessions = nil; transcriptRevision &+= 1 }
    }
    // Live audio meters and previews publish much more frequently than text.
    // Keep only the active search and session list, never a history of queries.
    private var cachedPanels: (session: UUID?, query: String, calendar: Calendar, rows: [TranscriptPanelRow])?
    private var cachedSessions: (calendar: Calendar, list: [TranscriptSession])?
    @Published var recordingCodec = RecordingCodec(
        rawValue: UserDefaults.standard.string(forKey: "recordingCodec") ?? ""
    ) ?? RecordingCodec.platformDefault {
        didSet { UserDefaults.standard.set(recordingCodec.rawValue, forKey: "recordingCodec") }
    }

    @Published var transcriptSubmitKey = TranscriptSubmitKey(
        rawValue: UserDefaults.standard.string(forKey: "transcriptSubmitKey") ?? ""
    ) ?? .enter {
        didSet { UserDefaults.standard.set(transcriptSubmitKey.rawValue, forKey: "transcriptSubmitKey") }
    }
    @Published var playbackForward = max(1, UserDefaults.standard.object(forKey: "playbackForward") as? Int ?? 30) {
        didSet { UserDefaults.standard.set(playbackForward, forKey: "playbackForward") }
    }
    @Published var playbackBackward = max(1, UserDefaults.standard.object(forKey: "playbackBackward") as? Int ?? 10) {
        didSet { UserDefaults.standard.set(playbackBackward, forKey: "playbackBackward") }
    }

    @Published private(set) var roster = ActorRoster()
    var actors: [String] { roster.actors }
    @Published private(set) var ignoredSpeakers = IgnoredSpeakers(
        UserDefaults.standard.stringArray(forKey: "ignoredDiscordSpeakers") ?? [],
        skipUnidentifiedWhenFiltering: UserDefaults.standard.object(forKey: "skipUnidentifiedDiscordWhenFiltering") as? Bool ?? true
    )
    @Published private var pendingFeeds: Set<UUID> = []
    @Published private(set) var binnedLines: [TranscriptLine] = []
    @Published private var binnedEntriesBySession: [UUID: Set<UUID>] = [:] {
        didSet { cachedPanels = nil; transcriptRevision &+= 1 }
    }

    var visibleLines: [TranscriptLine] { lines.filter { !isEntryBinned($0) } }
    var binnedEntries: [TranscriptLine] { lines.reversed().filter(isEntryBinned) }
    @Published private(set) var highlights: [UUID: [TranscriptHighlight]] = [:]
    @Published private(set) var recordings: [UUID: TranscriptRecording] = [:] {
        didSet { cachedSessions = nil }
    }
    @Published private(set) var binnedRecordings: [UUID: TranscriptRecording] = [:]
    private var sharedRecordings: [UUID: TranscriptRecording] = [:]
    @Published private(set) var healthCount = 0
    @Published private(set) var lastHealthIssue: String?
    @Published private(set) var recordingAudio = false
    @Published private(set) var lastRecordedSession: UUID?
    @Published private(set) var references = ReferenceLibrary() {
        didSet { cachedPanels = nil; transcriptRevision &+= 1 }
    }
    @Published private(set) var regions: [SpeakerRegion] = []
    let preview = DiscordPreview()
    let levels = AudioLevels()
    @Published private(set) var active: Set<String> = []
    @Published private(set) var detectedSpeakingIndicators = 0
    @Published private(set) var micStatus: MicrophoneStatus = .waiting
    @Published private(set) var micError: String?
    @Published private(set) var capturePaused = false
    @Published private(set) var microphoneOnly = false
    @Published var warning: String?
    @Published private(set) var vaultCount: Int?
    @Published private(set) var campaignVaults = CampaignVaults()
    var whisperVault: String? { selectedCampaignID.flatMap { campaignVaults[$0] } }

    @Published var useGPU = true
    @Published private(set) var refreshing = false

    private let transcriber = TranscriptionQueue()
    private let sourcePicker = DiscordSourcePicker()
    private var capture: CallAudioCapture?
    private var microphoneRoute: AnyCancellable?
    private var microphoneRetryAfter = -Double.infinity
    private var archive: TranscriptArchive?
    private var campaignStorage: CampaignStorage?
    @Published private(set) var foundryRegistered = false
    @Published private(set) var foundryState: FoundryStream.State = .disconnected
    @Published private(set) var foundryDiagnostic: String?
    private var foundryTask: Task<Void, Never>?
    private var foundryStream: FoundryStream?
    private var foundryStart: Date?
    private var foundryTimeline = CaptureTimeline()
    private var seenFoundryEvents = Set<String>()
    private var vaultMonitor: Task<Void, Never>?
    private var routingTask: Task<Void, Never>?
    private var routingGeneration = UUID()
    private var automaticWindowID: CGWindowID?
    private let legacyArchive = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        .appendingPathComponent("Call Notes", isDirectory: true)
    private var legacyReference: URL { legacyArchive.appendingPathComponent("Codex.pdf") }
    private(set) var sessionID: UUID?
    private var sessionCodec: RecordingCodec = .wav
    private var feeds: [UUID: TranscriptFeed] = [:]
    private var feedTasks: [UUID: Task<Void, Never>] = [:]
    var hasPendingFeedWrites: Bool { !feedTasks.isEmpty }
    private var captureFailedWhileStarting = false
    private var dropped = 0
    private var showPreview = false
    private var finishingForQuit: CheckedContinuation<Void, Never>?

    init() {
        let defaults = UserDefaults.standard
        let root = defaults.string(forKey: "transcriptRoot").map {
            URL(fileURLWithPath: $0, isDirectory: true)
        } ?? CampaignStorage.defaultRoot
        transcriptRoot = root
        do {
            let storage = try CampaignStorage(root: root)
            campaignStorage = storage
            try storage.migrateLegacy(archive: legacyArchive, feeds: TranscriptFeed.folder)
            campaigns = try storage.loadCampaigns()
            let savedID = defaults.string(forKey: "selectedCampaignID").flatMap(UUID.init(uuidString:))
            if let campaign = campaigns.first(where: { $0.id == savedID }) ?? campaigns.first {
                try openCampaign(campaign)
            }
        } catch {
            warning = "Could not open campaign storage. \(error.localizedDescription)"
        }
    }

    func selectCampaign(_ campaign: Campaign) {
        guard state == .idle, !archiveBusy, !mergingSessions else { return }
        cancelRouting()
        automaticWindowID = nil
        do { try openCampaign(campaign) }
        catch { warning = "Could not open the campaign. \(error.localizedDescription)" }
    }

    func importZIP(_ url: URL) async {
        guard canEditCampaign, let campaignStorage else {
            warning = "Finish recording and saving before importing a ZIP."
            return
        }
        cancelRouting()
        importingZIP = true
        let task = Task.detached(priority: .userInitiated) {
            try TranscriptZIP.restore(url, root: campaignStorage.root)
        }
        importTask = task
        defer {
            importingZIP = false
            importTask = nil
        }
        do {
            let result = try await task.value
            campaigns = try campaignStorage.loadCampaigns()
            automaticWindowID = nil
            try openCampaign(result.campaign)
            if result.legacy {
                warning = "Older ZIP restored from JSONL. Dates use the ZIP modification time. Highlights, hidden-entry status and campaign settings were unavailable."
            }
        } catch {
            warning = "Could not import the ZIP. \(error.localizedDescription)"
        }
    }

    func foundryRegistration(for campaign: Campaign) throws -> FoundryRegistration? {
        guard let campaignStorage else { throw AppError.message("Campaign storage unavailable.") }
        return try FoundryRegistration.load(from: campaignStorage.archive(for: campaign).folder)
    }

    private func saveFoundry(_ registration: FoundryRegistration?, for campaign: Campaign) {
        guard let campaignStorage else { return }
        do {
            let folder = try campaignStorage.archive(for: campaign).folder
            try FoundryRegistration.save(registration, to: folder)
        } catch {
            warning = "Campaign saved, but Foundry registration could not be changed. " + error.localizedDescription
        }
    }

    func createCampaign(name: String, serverName: String, vault: String?, foundry: FoundryRegistration? = nil) throws {
        guard state == .idle, !archiveBusy, !mergingSessions, let campaignStorage else {
            throw AppError.message("Campaign storage is unavailable while recording or moving transcripts.")
        }
        if let vault { try RustTranscriptStorage.execute("vault_initialize", ["vault": vault]) }
        let campaign = try campaignStorage.createCampaign(name: name, serverName: serverName)
        campaignVaults[campaign.id] = vault
        if let foundry { saveFoundry(foundry, for: campaign) }
        campaigns = try campaignStorage.loadCampaigns()
        cancelRouting()
        automaticWindowID = nil
        try openCampaign(campaign)
    }

    var canEditCampaign: Bool {
        state == .idle && updatingChapters == nil && !archiveBusy && !hasPendingFeedWrites && !mergingSessions && rewhispering == nil
    }

    func updateCampaign(_ campaign: Campaign, name: String, serverName: String, members: [String], defaultActors: [String: String], vault: String?, foundryChange: FoundryRegistration?? = nil) throws {
        guard canEditCampaign, let campaignStorage else {
            throw AppError.message("Finish recording or exporting before editing campaign settings.")
        }
        cancelRouting()
        if let vault, campaignVaults[campaign.id] != vault || FileManager.default.fileExists(atPath: vault) {
            try RustTranscriptStorage.execute("vault_initialize", ["vault": vault])
        }
        let updated = try campaignStorage.updateCampaign(campaign, name: name, serverName: serverName, members: members, defaultActors: defaultActors)
        campaignVaults[updated.id] = vault
        if let foundryChange { saveFoundry(foundryChange, for: updated) }
        campaigns = try campaignStorage.loadCampaigns()
        if selectedCampaignID == updated.id {
            selectedCampaignID = nil
            automaticWindowID = nil
            feeds = [:]
            try openCampaign(updated)
        }
    }

    func changeTranscriptRoot(to root: URL) async throws {
        guard state == .idle, updatingChapters == nil, !archiveBusy, !hasPendingFeedWrites, !mergingSessions, rewhispering == nil else {
            throw AppError.message("Finish the current recording or transcript operation before moving transcripts.")
        }
        guard root.standardizedFileURL != transcriptRoot.standardizedFileURL else { return }
        movingTranscriptRoot = true
        defer { movingTranscriptRoot = false }
        cancelRouting()
        let previous = campaignStorage
        let legacy = legacyArchive
        let feeds = TranscriptFeed.folder
        let choice = selectedCampaignID
        let (storage, available) = try await Task.detached(priority: .userInitiated) {
            let storage = try previous?.relocate(to: root) ?? CampaignStorage(root: root)
            if previous == nil { try storage.migrateLegacy(archive: legacy, feeds: feeds) }
            return (storage, try storage.loadCampaigns())
        }.value
        campaignStorage = storage
        transcriptRoot = storage.root
        UserDefaults.standard.set(storage.root.path, forKey: "transcriptRoot")
        campaigns = available
        selectedCampaignID = nil
        if let campaign = campaigns.first(where: { $0.id == choice }) ?? campaigns.first {
            try openCampaign(campaign)
        } else { clearCampaign() }
    }

    private func openCampaign(_ campaign: Campaign) throws {
        guard campaign.id != selectedCampaignID || archive == nil else { return }
        guard let campaignStorage else { throw AppError.message("Campaign storage is unavailable.") }
        let selectedArchive = try campaignStorage.archive(for: campaign)
        clearCampaign()
        archive = selectedArchive
        do { foundryRegistered = try FoundryRegistration.load(from: selectedArchive.folder) != nil }
        catch { warning = "Check Foundry registration. " + error.localizedDescription }
        selectedCampaignID = campaign.id
        vaultCount = nil
        UserDefaults.standard.set(campaign.id.uuidString, forKey: "selectedCampaignID")
        do {
            references = try ReferenceLibrary.load(from: selectedArchive.folder)
            if references.documents.isEmpty && !FileManager.default.fileExists(atPath: selectedArchive.folder.appendingPathComponent("References.json").path) {
                if let previous = selectedArchive.importedPDF.existingFile {
                    references = try ReferenceLibrary.importing([previous], into: selectedArchive.folder)
                } else if !UserDefaults.standard.bool(forKey: "migratedLegacyReference"),
                          let previous = legacyReference.existingFile {
                    references = try ReferenceLibrary.importing([previous], into: selectedArchive.folder)
                    UserDefaults.standard.set(true, forKey: "migratedLegacyReference")
                }
            }
        } catch { warning = "Could not load references. \(error.localizedDescription)" }
        monitorVault(whisperVault, folder: selectedArchive.folder)
        do { lines = try selectedArchive.load() }
        catch { warning = "Could not read transcript history. \(error.localizedDescription)" }
        do { binnedLines = try selectedArchive.load(inBin: true) }
        catch { warning = "Could not read the transcript Bin. \(error.localizedDescription)" }
        do { recordings = try selectedArchive.loadRecordings() }
        catch { warning = "Could not read saved recordings. \(error.localizedDescription)" }
        do { binnedRecordings = try selectedArchive.loadRecordings(inBin: true) }
        catch { warning = "Could not read binned recordings. \(error.localizedDescription)" }
        do { sharedRecordings = try selectedArchive.loadSharedRecordings() }
        catch { warning = "Could not read shared recordings. \(error.localizedDescription)" }
        do {
            sessionNames = try selectedArchive.loadSessionNames()
            mergedSessions = try selectedArchive.loadMergedSessions()
            binnedMergedSessions = try selectedArchive.loadMergedSessions(inBin: true)
        } catch { warning = "Could not read session names. \(error.localizedDescription)" }
        updateActors(.load, session: latestOriginalSession)
        for id in Set(lines.map(\.session)) {
            readHighlights(for: id)
            readBinnedEntries(for: id)
        }
    }

    // Only the open campaign is watched. A disconnect gets one final pass
    // to remove linked documents without touching ordinary manual imports.
    private func monitorVault(_ vault: String?, folder: URL) {
        vaultMonitor?.cancel()
        vaultMonitor = Task { [weak self] in
            var previous: String?
            var lastError: String?
            repeat {
                do {
                    let token = previous
                    let worker = Task.detached(priority: .utility) {
                        try ReferenceLibrary.syncVault(vault, folder: folder, previous: token)
                    }
                    let result = try await withTaskCancellationHandler {
                        try await worker.value
                    } onCancel: { worker.cancel() }
                    guard !Task.isCancelled, self?.archive?.folder == folder, self?.whisperVault == vault else { return }
                    if let (next, warnings) = result {
                        self?.references = try ReferenceLibrary.load(from: folder)
                        previous = next
                        if let issue = warnings.first { self?.warning = "Vault reference · " + issue }
                    }
                    lastError = nil
                } catch {
                    guard !Task.isCancelled, self?.archive?.folder == folder else { return }
                    if lastError != error.localizedDescription {
                        self?.warning = "Vault references · " + error.localizedDescription
                        lastError = error.localizedDescription
                    }
                }
                if vault == nil || self == nil { break }
                try? await Task.sleep(for: .seconds(5))
            } while !Task.isCancelled
        }
    }

    private func clearCampaign() {
        disconnectFoundry()
        foundryRegistered = false
        vaultMonitor?.cancel()
        vaultMonitor = nil
        rewhisperStatus = nil
        recoveredSpeech = nil
        references = ReferenceLibrary()
        archive = nil
        lines = []
        binnedLines = []
        recordings = [:]
        binnedRecordings = [:]
        highlights = [:]
        binnedEntriesBySession = [:]
        sharedRecordings = [:]
        roster = ActorRoster()
        sessionNames = [:]
        mergedSessions = [:]
        binnedMergedSessions = [:]
        lastRecordedSession = nil
    }

    func feedOutput(for session: UUID) -> URL? {
        guard let campaignStorage, let selectedCampaign else { return nil }
        return campaignStorage.output(for: session, campaign: selectedCampaign)
    }

    func recoverFeeds() {
        guard let campaignStorage else { return }
        for campaign in campaigns {
            do {
                let campaignArchive = try campaignStorage.archive(for: campaign)
                for session in try campaignArchive.feedSessions() where feeds[session] == nil {
                    do {
                        let url = campaignStorage.output(for: session, campaign: campaign)
                        feeds[session] = try TranscriptFeed(journal: campaignArchive.journal(for: session), output: url)
                        publishFeed(session)
                    } catch { reportFeedError(error) }
                }
            } catch { reportFeedError(error) }
        }
    }

    private func cancelRouting() {
        routingTask?.cancel()
        routingTask = nil
        identifyingDiscordServer = false
        routingGeneration = UUID()
    }

    func routeDiscordWindow(preferVisibleServer: Bool = false) {
        cancelRouting()
        guard state == .idle, !archiveBusy, !mergingSessions, !campaigns.isEmpty else { return }
        let window = routingWindow
        if let former = automaticWindowID, former != window?.windowID {
            automaticWindowID = nil
            selectedCampaignID = nil
            clearCampaign()
        }
        guard let window else { return }
        let titleMatch = DiscordCampaignMatch.fromTitle(window.title, campaigns: campaigns)
        if !preferVisibleServer, let titleMatch {
            applyDetectedCampaign(titleMatch, windowID: window.windowID)
            return
        }
        identifyingDiscordServer = true
        let generation = routingGeneration
        let available = campaigns
        let source = pickedSource
        routingTask = Task { [weak self] in
            let inspectedWindow: SCWindow
            let currentTitleMatch: Campaign?
            if preferVisibleServer, source == nil {
                let content = try? await SCShareableContent.excludingDesktopWindows(true, onScreenWindowsOnly: true)
                let fresh = content?.windows.first { $0.windowID == window.windowID }
                inspectedWindow = fresh ?? window
                currentTitleMatch = fresh.flatMap { DiscordCampaignMatch.fromTitle($0.title, campaigns: available) }
            } else {
                inspectedWindow = window
                currentTitleMatch = titleMatch
            }
            let grantedFilter = source?.filter.style == .window ? source?.filter : nil
            let match = if source == nil || grantedFilter != nil || CGPreflightScreenCaptureAccess() {
                await DiscordCampaignMatch.fromWindow(inspectedWindow, using: grantedFilter, campaigns: available)
            } else {
                nil as Campaign?
            }
            guard let self, !Task.isCancelled, self.routingGeneration == generation else { return }
            self.identifyingDiscordServer = false
            self.routingTask = nil
            if let match = match ?? currentTitleMatch {
                self.applyDetectedCampaign(match, windowID: window.windowID)
            } else if self.automaticWindowID == window.windowID {
                self.automaticWindowID = nil
                self.selectedCampaignID = nil
                self.clearCampaign()
            }
        }
    }

    private func applyDetectedCampaign(_ campaign: Campaign, windowID: CGWindowID) {
        guard state == .idle, routingWindow?.windowID == windowID else { return }
        do {
            try openCampaign(campaign)
            automaticWindowID = windowID
        } catch { warning = "Could not open the campaign for this Discord server. \(error.localizedDescription)" }
    }

    var selectedWindow: SCWindow? { windows.first { $0.windowID == windowID } }
    private var routingWindow: SCWindow? {
        if let pickedSource { return pickedSource.routingWindow }
        return selectedWindow
    }
    var hasDiscordSource: Bool { pickedSource != nil || selectedWindow != nil }
    var canUseSystemCapturePicker: Bool {
        if #available(macOS 15.2, *) { return true }
        return false
    }

    func chooseDiscordSource() async {
        guard #available(macOS 15.2, *) else {
            await findWindows()
            return
        }
        guard !refreshing, state == .idle, !archiveBusy, !mergingSessions else { return }
        warning = nil
        refreshing = true
        defer { refreshing = false }
        do {
            guard let selection = try await sourcePicker.choose() else { return }
            pickedSource = try await DiscordCaptureSource.resolve(selection)
            routeDiscordWindow()
        } catch { warning = "Could not select Discord capture. \(error.localizedDescription)" }
    }

    func findWindows() async {
        guard !refreshing, state == .idle else { return }
        warning = nil
        refreshing = true
        defer { refreshing = false }
        if !CGPreflightScreenCaptureAccess() && !CGRequestScreenCaptureAccess() {
            warning = "Allow Power Word Quill in Privacy & Security → Screen & System Audio Recording, then quit and reopen it."
            return
        }
        do {
            let content = try await SCShareableContent.excludingDesktopWindows(true, onScreenWindowsOnly: true)
            let mainDisplay = CGDisplayBounds(CGMainDisplayID())
            let found = content.windows.filter(DiscordCaptureSource.isCallWindow).sorted {
                let firstOnMain = mainDisplay.contains(CGPoint(x: $0.frame.midX, y: $0.frame.midY))
                let secondOnMain = mainDisplay.contains(CGPoint(x: $1.frame.midX, y: $1.frame.midY))
                if firstOnMain != secondOnMain { return firstOnMain }
                return $0.frame.width * $0.frame.height > $1.frame.width * $1.frame.height
            }
            guard !found.isEmpty else {
                warning = "Open the Discord desktop app and restore its call window, then find Discord again."
                return
            }
            pickedSource = nil
            windows = found
            if selectedWindow == nil { windowID = windows.first?.windowID }
            else { routeDiscordWindow() }
        } catch { warning = "Could not list Discord windows. \(error.localizedDescription)" }
    }

    func start(microphoneOnly: Bool = false) async {
        if !microphoneOnly, state == .idle {
            routeDiscordWindow(preferVisibleServer: true)
            await routingTask?.value
        }
        let filter = microphoneOnly ? nil : (pickedSource?.filter ?? selectedWindow.map {
            SCContentFilter(desktopIndependentWindow: $0)
        })
        guard state == .idle, !refreshing, !archiveBusy, !mergingSessions,
              rewhispering == nil, microphoneOnly || filter != nil else { return }
        guard archive != nil, selectedCampaign != nil else {
            warning = "Select or create a campaign before starting a transcript."
            return
        }
        self.microphoneOnly = microphoneOnly
        warning = nil
        state = .starting
        guard await AVCaptureDevice.requestAccess(for: .audio) else {
            warning = "Allow Power Word Quill in Privacy & Security → Microphone, then try starting again."
            state = .idle
            return
        }
        AudioDevices.shared.refresh()
        guard let input = AudioDevices.shared.currentInput else {
            warning = "Reconnect your microphone or choose an available input in Settings → Audio."
            state = .idle
            return
        }
        do {
            vaultCount = try await transcriber.prepare(useGPU: useGPU, vault: whisperVault)
            if vaultCount == -1 { warning = "Obsidian vault unavailable. Continuing without name hints." }
        }
        catch {
            warning = error.localizedDescription
            state = .idle
            return
        }

        let id = UUID()
        let start = Date()
        let hostStart = CMClockGetTime(CMClockGetHostTimeClock()).seconds
        var recordingURL: URL?
        sessionCodec = recordingCodec
        do { recordingURL = try archive?.prepareRecording(for: id, start: start,
                                                           codec: sessionCodec.recordsNatively ? sessionCodec : .wav) }
        catch { warning = "Could not prepare audio recording. \(error.localizedDescription)" }
        recordingAudio = recordingURL != nil
        captureFailedWhileStarting = false
        updateActors(.load, session: id, inherit: latestOriginalSession)
        sessionID = id
        foundryStart = start
        foundryTimeline = CaptureTimeline()
        seenFoundryEvents.removeAll()
        do { try feed(for: id).openOutput() }
        catch { reportFeedError(error) }
        dropped = 0
        healthCount = 0
        lastHealthIssue = nil
        regions = []
        let capture = CallAudioCapture(sessionStart: start, hostStart: hostStart, microphoneOnly: microphoneOnly) { [weak self, transcriber] item in
            let accepted = transcriber.enqueue(item) { result in
                DispatchQueue.main.async { self?.receive(result, speech: item, session: id, start: start) }
            }
            if !accepted {
                DispatchQueue.main.async {
                    self?.reportBacklog(for: id)
                    self?.markSkipped(item, session: id, start: start, reason: "Whisper backlog")
                }
            }
        } preview: { [weak self] frame in
            DispatchQueue.main.async {
                guard let self, self.sessionID == id, !self.capturePaused else { return }
                self.preview.image = frame
            }
        } status: { [weak self] names, indicators, discord, mic, micStatus, micError in
            DispatchQueue.main.async {
                guard let self, self.sessionID == id, !self.capturePaused else { return }
                let active = self.ignoredSpeakers.includedNames(from: names)
                if self.active != active { self.active = active }
                if self.detectedSpeakingIndicators != indicators { self.detectedSpeakingIndicators = indicators }
                self.levels.update(microphone: mic, discord: discord)
                if self.micStatus != micStatus { self.micStatus = micStatus }
                if self.micError != micError { self.micError = micError }
                if micStatus == .noBuffers || micStatus == .unreadable { self.retryStalledMicrophone() }
            }
        } incident: { [weak self] issue in
            DispatchQueue.main.async { self?.recordIncident(issue, session: id) }
        } recordingFailed: { [weak self] error in
            DispatchQueue.main.async {
                guard let self, self.sessionID == id else { return }
                self.recordingAudio = false
                self.warning = "Audio recording could not be saved. \(error.localizedDescription)"
            }
        } failed: { [weak self] error in
            Task { @MainActor in
                guard let self, self.sessionID == id, self.state != .stopping else { return }
                self.captureFailedWhileStarting = true
                self.warning = "Discord capture stopped. \(error.localizedDescription)"
                if self.state == .live { await self.stop() }
            }
        }
        self.capture = capture
        capture.setCampaignMembers(speakerChoices)
        capture.setIgnoredSpeakers(ignoredSpeakers)
        capture.setPreview(showPreview)
        do {
            try await capture.start(filter: filter, recordingURL: recordingURL, microphoneUID: input)
            state = .live
            startVaultNotes(session: id, start: start)
            microphoneRetryAfter = ProcessInfo.processInfo.systemUptime + 3
            microphoneRoute = AudioDevices.shared.$currentInput
                .prepend(input).removeDuplicates().dropFirst()
                .sink { [weak self] uid in self?.replaceMicrophone(uid: uid) }
            if captureFailedWhileStarting || finishingForQuit != nil { await stop() }
        } catch {
            warning = "Could not start capture. \(error.localizedDescription)"
            await stop()
        }
    }

    // A Bluetooth stack can reconnect with the same UID but leave AVCaptureSession
    // running without buffers. Retry only stalled or failed input, never quiet speech.
    private func retryStalledMicrophone() {
        guard state == .live, let uid = AudioDevices.shared.currentInput,
              ProcessInfo.processInfo.systemUptime >= microphoneRetryAfter else { return }
        AudioDevices.shared.refresh()
        guard uid == AudioDevices.shared.currentInput else { return }
        replaceMicrophone(uid: uid)
    }

    func retryMicrophone() {
        replaceMicrophone(uid: AudioDevices.shared.currentInput)
    }

    private func replaceMicrophone(uid: String?) {
        guard state == .live, let capture else { return }
        microphoneRetryAfter = ProcessInfo.processInfo.systemUptime + 5
        if uid != nil && AVCaptureDevice.authorizationStatus(for: .audio) == .notDetermined {
            Task {
                _ = await AVCaptureDevice.requestAccess(for: .audio)
                guard self.capture === capture, state == .live, AudioDevices.shared.currentInput == uid else { return }
                capture.replaceMicrophone(uid: uid)
            }
        } else {
            capture.replaceMicrophone(uid: uid)
        }
    }

    func connectFoundry() {
        guard state == .live, foundryRegistered, !capturePaused, foundryStream == nil,
              let session = sessionID, let folder = archive?.folder else { return }
        let stream = FoundryStream(folder: folder, session: session)
        foundryDiagnostic = nil
        do {
            try stream.connect()
            foundryStream = stream
            foundryState = .connecting
            // The Rust worker owns the WebSocket. Only drain its local queue here.
            foundryTask = Task { [weak self] in
                while !Task.isCancelled, self?.sessionID == session, self?.foundryStream != nil {
                    self?.receiveFoundry()
                    try? await Task.sleep(for: .milliseconds(250))
                }
            }
        } catch {
            foundryState = .error
            foundryDiagnostic = "Could not connect to Foundry. " + error.localizedDescription
        }
    }

    func stopFoundry() {
        receiveFoundry()
        disconnectFoundry()
    }

    private func disconnectFoundry() {
        foundryTask?.cancel()
        foundryTask = nil
        if let stream = foundryStream {
            do { try stream.disconnect() }
            catch { warning = "Foundry disconnect failed. " + error.localizedDescription }
        }
        foundryStream = nil
        foundryState = .disconnected
        foundryDiagnostic = nil
    }

    private func receiveFoundry() {
        guard let stream = foundryStream, sessionID == stream.session, let start = foundryStart,
              archive?.folder == stream.folder else { return }
        do {
            let batch = try stream.drain()
            if foundryState != batch.state { foundryState = batch.state }
            if foundryDiagnostic != batch.error { foundryDiagnostic = batch.error }
            if !batch.events.isEmpty && !capturePaused {
                let writer = try feed(for: stream.session)
                defer { publishFeed(stream.session) }
                for receipt in batch.events {
                    let event = receipt.event
                    guard !seenFoundryEvents.contains(event.id),
                          let line = event.line(session: stream.session, start: start,
                                                received: receipt.received ?? Date(), timeline: foundryTimeline) else { continue }
                    try writer.addSpeech(line, publishAt: Date())
                    seenFoundryEvents.insert(event.id)
                    let index = (lines.lastIndex { $0.time <= line.time }).map { $0 + 1 } ?? 0
                    lines.insert(line, at: index)
                }
            }
            if batch.state == .error || batch.state == .disconnected {
                disconnectFoundry()
                foundryState = .error
                foundryDiagnostic = batch.error ?? "Foundry disconnected. Check the relay and GM connection before reconnecting."
            }
        } catch {
            disconnectFoundry()
            foundryState = .error
            foundryDiagnostic = "Could not receive Foundry events. " + error.localizedDescription
        }
    }

    func toggleCapturePause() {
        guard state == .live, let capture else { return }
        receiveFoundry()
        capturePaused.toggle()
        foundryTimeline.setPaused(capturePaused, at: Date().timeIntervalSinceReferenceDate)
        capture.setPaused(capturePaused)
        clearCaptureDisplay()
    }

    private func clearCaptureDisplay() {
        preview.image = nil
        active = []
        detectedSpeakingIndicators = 0
        levels.update(microphone: 0, discord: 0)
        micStatus = .waiting
        micError = nil
    }

    func stop() async {
        guard state == .live || state == .starting else { return }
        stopFoundry()
        foundryStart = nil
        state = .stopping
        liveVaultTask?.cancel()
        microphoneRoute = nil
        capturePaused = false
        let savedRecording = await capture?.stop() ?? false
        capture = nil
        recordingAudio = false
        if savedRecording, let id = sessionID {
            if !sessionCodec.recordsNatively, let archive {
                let codec = sessionCodec
                do {
                    try await Task.detached(priority: .utility) {
                        try archive.finalizeRecording(for: id, codec: codec)
                    }.value
                } catch {
                    warning = "\(codec.label) encoding failed. Recording saved as WAV. \(error.localizedDescription)"
                }
            }
            do {
                recordings[id] = try archive?.recording(for: id)
                if recordings[id] != nil { lastRecordedSession = id }
            } catch { warning = "Could not open the saved audio recording. \(error.localizedDescription)" }
        }
        await withCheckedContinuation { continuation in
            transcriber.finish {
                // Deliver completed transcripts on the main queue before closing the session.
                DispatchQueue.main.async { continuation.resume() }
            }
        }
        await liveVaultTask?.value
        liveVaultTask = nil
        if let id = sessionID, lines.contains(where: { $0.session == id && (whisperVault != nil || !isEntryBinned($0)) }) {
            // Finish any marker write before generating the automatic offline digest.
            _ = await chapterTask?.result
            do { _ = try await chapterBook(.generate(model: nil), session: id) }
            catch { warning = "Could not generate session notes. " + error.localizedDescription }
        }
        let finishedSession = sessionID
        sessionID = nil
        if let finishedSession { publishFeed(finishedSession) }
        clearCaptureDisplay()
        microphoneOnly = false
        state = .idle
    }

    @Published private(set) var updatingChapters: UUID?
    private var chapterTask: Task<ChapterBook, Error>?
    private var liveVaultTask: Task<Void, Never>?

    private func destination(for session: UUID, starting: Date? = nil) -> ChapterBook.Destination? {
        guard let vault = whisperVault, let campaign = selectedCampaign,
              let position = TranscriptSession.vaultPosition(session, in: transcriptSessions, starting: starting) else { return nil }
        return .init(vault: vault, campaign: campaign.name, position: position)
    }

    private func startVaultNotes(session: UUID, start: Date) {
        guard let folder = archive?.folder, let target = destination(for: session, starting: start) else { return }
        liveVaultTask = Task { [weak self] in
            repeat {
                do {
                    _ = try await Task.detached(priority: .utility) {
                        try ChapterBook.request(.live, folder: folder, session: session, destination: target)
                    }.value
                } catch {
                    if self?.sessionID == session { self?.warning = "Obsidian · " + error.localizedDescription }
                }
                try? await Task.sleep(for: .seconds(60))
            } while !Task.isCancelled && self?.sessionID == session && self?.whisperVault == target.vault
        }
    }

    func chapterBook(_ action: ChapterBook.Action, session: UUID) async throws -> ChapterBook {
        guard let archive, !archiveBusy, !mergingSessions else { throw AppError.message("Archive busy.") }
        if case .load = action {
            if updatingChapters == session { _ = await chapterTask?.result }
            return try await Task.detached(priority: .utility) {
                try ChapterBook.request(action, folder: archive.folder, session: session)
            }.value
        }
        guard updatingChapters == nil, lines.contains(where: { $0.session == session }) else {
            throw AppError.message("Session unavailable. Try again after the current operation finishes.")
        }
        updatingChapters = session
        defer { chapterTask = nil; updatingChapters = nil }
        let target: ChapterBook.Destination?
        switch action {
        case .generate, .export: target = destination(for: session)
        default: target = nil
        }
        let task = Task.detached(priority: .utility) {
            try ChapterBook.request(action, folder: archive.folder, session: session, destination: target)
        }
        chapterTask = task
        let result = try await task.value
        if let message = result.publicationWarning { warning = message }
        return result
    }

    func finishForQuit() async {
        _ = await chapterTask?.result
        _ = try? await importTask?.value
        _ = try? await mergeTask?.value
        _ = try? await emptyBinTask?.value
        await rewhisperTask?.value
        switch state {
        case .idle: break
        case .live: await stop()
        case .starting, .stopping:
            await withCheckedContinuation { finishingForQuit = $0 }
        }
        // The current tasks wait for the normal publication deadline.
        while !feedTasks.isEmpty {
            for task in Array(feedTasks.values) { await task.value }
        }
    }

    var allRecordings: [UUID: TranscriptRecording] {
        recordings.merging(binnedRecordings) { active, _ in active }
            .merging(sharedRecordings) { active, _ in active }
    }

    func audio(for line: TranscriptLine) -> (recording: TranscriptRecording, time: TimeInterval)? {
        // Resolving a waypoint is a hot path for scrolling and review. Avoid
        // merging every session's recording dictionary for each visible line.
        let source = line.audioSessionID ?? line.session
        let sources = recordings[source] != nil ? recordings :
            (binnedRecordings[source] != nil ? binnedRecordings : sharedRecordings)
        guard let (id, position) = SessionMerge.audioLocation(for: line, recordings: sources,
                                                             merged: mergedSessions),
              let recording = sources[id] else { return nil }
        return (recording, position)
    }

    func rewhisper(_ id: UUID) {
        guard state == .idle, rewhispering == nil, !archiveBusy, !mergingSessions,
              let line = lines.first(where: { $0.id == id }), line.source != .foundry, !isEntryBinned(line),
              let audio = audio(for: line), let folder = archive?.folder else { return }
        guard let model = WhisperEngine.bundledModel else {
            warning = "Whisper could not find the bundled model."
            return
        }
        let context = lines.compactMap { other -> RewhisperClip.Neighbor? in
            let delta = other.time.timeIntervalSince(line.time)
            guard other.session == line.session, other.id != id, abs(delta) <= 60, !isEntryBinned(other) else { return nil }
            return .init(relative_seconds: delta, text: other.text)
        }
        let next = lines.first { $0.session == line.session && $0.source != .foundry && $0.time > line.time }
        let nextOffset = next.flatMap { self.audio(for: $0) }
            .flatMap { $0.recording.url == audio.recording.url ? $0.time - audio.time : nil }
        let wallGap = next?.time.timeIntervalSince(line.time)
        let gap = nextOffset.flatMap { offset in
            wallGap.flatMap { abs(offset - $0) < 0.25 ? offset : nil }
        }
        let clip = RewhisperClip(recording: audio.recording.url.path, microphone: line.source == .microphone, offset: audio.time,
                                 duration_ms: line.durationMs.map { max(0, $0) },
                                 seconds_to_next: (line.durationMs ?? 0) > 0 ? gap : wallGap,
                                 context: context)
        let gpu = useGPU
        rewhispering = id
        rewhisperStatus = "Rewhispering…"
        rewhisperTask = Task { [weak self] in
            defer {
                self?.rewhispering = nil
                self?.rewhisperTask = nil
            }
            do {
                let result = try await Task.detached(priority: .userInitiated) {
                    try clip.transcribe(model: model, useGPU: gpu)
                }.value
                guard let self, self.archive?.folder == folder else { return }
                guard let current = self.lines.first(where: { $0.id == id }), !self.isEntryBinned(current),
                      current.text == line.text else {
                    self.rewhisperStatus = "Entry changed while Rewhisper was running."
                    return
                }
                if let draft = result.gap {
                    let preview = TranscriptLine(id: UUID(), session: current.session, sessionStart: current.sessionStart,
                                                 time: current.time.addingTimeInterval(draft.offset_after_entry),
                                                 speaker: "Discord speaker", source: .discord, text: draft.text)
                    self.recoveredSpeech = RecoveredSpeech(anchor: current.id, preview: preview, offset: draft.offset_after_entry)
                }
                if let text = result.text, text != current.text {
                    self.rewhisperStatus = self.correctLine(id, with: .text(text), source: "Rewhisper") ? "Transcription updated." : nil
                } else if result.text != nil {
                    self.rewhisperStatus = "Rewhisper matched this entry."
                } else {
                    self.rewhisperStatus = nil
                }
            } catch {
                guard let self, self.archive?.folder == folder else { return }
                self.rewhisperStatus = nil
                self.warning = "Rewhisper failed. \(error.localizedDescription)"
            }
        }
    }

    func renameSession(_ id: UUID, to name: String) {
        guard let archive, canEditCampaign, transcriptSessions.contains(where: { $0.id == id }) else { return }
        do {
            sessionNames[id] = try RustTranscriptStorage.optionalValue("rename_session", [
                "folder": archive.folder.path, "session": id.uuidString, "name": name,
            ])
        } catch { warning = "Could not rename this session. \(error.localizedDescription)" }
    }

    func mergeSessions(_ ids: Set<UUID>, name: String, mergeAudio: Bool) async throws -> UUID {
        guard canEditCampaign, let archive, let campaign = selectedCampaign else {
            throw AppError.message("Finish capture or file operations before merging sessions.")
        }
        let name = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !name.isEmpty else { throw AppError.message("Enter a name for the merged session.") }
        let sessions = transcriptSessions.filter { ids.contains($0.id) }
        guard sessions.count >= 2 else { throw AppError.message("Choose at least two sessions to merge.") }
        let id = UUID()
        guard let output = feedOutput(for: id) else { throw AppError.message("Campaign storage is unavailable.") }
        let snapshot = SessionMerge(sessions: sessions, lines: visibleLines.filter { ids.contains($0.session) },
                                    recordings: allRecordings, merged: mergedSessions, highlights: highlights)
        let codec = recordingCodec
        cancelRouting()
        mergingSessions = true
        defer {
            mergeTask = nil
            mergingSessions = false
        }
        let task = Task.detached(priority: .userInitiated) {
            try snapshot.save(name: name, mergeAudio: mergeAudio, codec: codec, id: id, destination: archive, output: output)
        }
        mergeTask = task
        try await task.value
        // Reload URLs and metadata from disk after the newly created session is committed.
        selectedCampaignID = nil
        try openCampaign(campaign)
        return id
    }

    func canBin(_ session: UUID?) -> Bool {
        guard let session, archive != nil, !archiveBusy, !mergingSessions else { return false }
        return session != updatingChapters && session != sessionID && !pendingFeeds.contains(session) &&
            (recordings[session] != nil || mergedSessions[session] != nil || lines.contains { $0.session == session })
    }

    func emptyBin(campaignID: UUID) async throws {
        guard canEditCampaign, let archive, let campaign = selectedCampaign,
              campaign.id == campaignID else {
            throw AppError.message("Finish recording and pending transcript operations before emptying this campaign’s Bin.")
        }
        cancelRouting()
        emptyingBin = true
        defer {
            emptyBinTask = nil
            emptyingBin = false
        }
        let task = Task.detached(priority: .userInitiated) {
            try RustTranscriptStorage.execute("empty_bin", ["folder": archive.folder.path])
        }
        emptyBinTask = task
        let result = await task.result
        // Reload even on a partial filesystem failure so the Bin shows only
        // entries that can still be restored. No pending writers are allowed.
        feeds.removeAll()
        selectedCampaignID = nil
        try openCampaign(campaign)
        try result.get()
    }

    @discardableResult
    func moveToBin(_ session: UUID) -> Bool {
        guard canBin(session), let archive else { return false }
        do {
            try archive.move(session, toBin: true)
            binnedMergedSessions[session] = mergedSessions.removeValue(forKey: session)
            feeds[session] = nil
            binnedLines.append(contentsOf: lines.filter { $0.session == session })
            lines.removeAll { $0.session == session }
            highlights[session] = nil
            binnedEntriesBySession[session] = nil
            recordings[session] = nil
            readRecording(for: session, inBin: true)
            return true
        } catch {
            warning = "Could not move the transcript to the Bin. \(error.localizedDescription)"
            return false
        }
    }

    @discardableResult
    func restoreFromBin(_ session: UUID) -> Bool {
        guard let archive, !archiveBusy else { return false }
        do {
            try archive.move(session, toBin: false)
            mergedSessions[session] = binnedMergedSessions.removeValue(forKey: session)
            lines = try archive.load()
            binnedLines.removeAll { $0.session == session }
            binnedRecordings[session] = nil
            readRecording(for: session, inBin: false)
            readHighlights(for: session)
            readBinnedEntries(for: session)
            return true
        } catch {
            warning = "Could not restore the transcript. \(error.localizedDescription)"
            return false
        }
    }

    func isEntryBinned(_ line: TranscriptLine) -> Bool {
        binnedEntriesBySession[line.session]?.contains(line.id) ?? false
    }

    @discardableResult
    func setEntryBinned(_ line: TranscriptLine, _ isBinned: Bool) -> Bool {
        setEntriesBinned([line.id], isBinned)
    }

    @discardableResult
    func setEntriesBinned(_ ids: Set<UUID>, _ isBinned: Bool) -> Bool {
        let entries = lines.filter { ids.contains($0.id) }
        guard let archive, !archiveBusy, !mergingSessions, !ids.isEmpty, entries.count == ids.count else {
            warning = "This transcript entry could not be found in the archive."
            return false
        }
        do {
            for (session, items) in Dictionary(grouping: entries, by: \.session) {
                var binned = binnedEntriesBySession[session] ?? []
                if isBinned { binned.formUnion(items.map(\.id)) }
                else { binned.subtract(items.map(\.id)) }
                try archive.writeBinnedEntries(binned, for: session)
                binnedEntriesBySession[session] = binned
            }
            return true
        } catch {
            warning = "Could not update the entry in the Bin. \(error.localizedDescription)"
            return false
        }
    }

    private func readBinnedEntries(for session: UUID) {
        do {
            binnedEntriesBySession[session] = try archive?.loadBinnedEntries(for: session)
        } catch {
            warning = "Could not read binned entries. \(error.localizedDescription)"
        }
    }

    func highlightSelection(in line: TranscriptLine, range: NSRange) {
        guard let selected = Range(range, in: line.text) else { return }
        let highlight = TranscriptHighlight(lineID: line.id, range: range, quote: String(line.text[selected]))
        guard highlight.excerpt(in: line.text) != nil,
              lines.contains(where: { $0.id == line.id }) else { return }
        var saved = highlights[line.session, default: []]
        guard !saved.contains(where: { $0.lineID == line.id && $0.range(in: line) == range }) else { return }
        saved.append(highlight)
        saveHighlights(saved, for: line.session)
    }

    func removeHighlight(_ id: UUID, from session: UUID) {
        guard let saved = highlights[session] else { return }
        saveHighlights(saved.filter { $0.id != id }, for: session)
    }

    private func saveHighlights(_ saved: [TranscriptHighlight], for session: UUID) {
        guard let archive, !archiveBusy else { return }
        do {
            // The display may temporarily project a fragment onto its merged
            // parent. Keep the original highlight anchor for undo and export.
            let originals = try archive.loadHighlights(for: session)
            let byID = Dictionary(originals.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
            try archive.writeHighlights(saved.map { byID[$0.id] ?? $0 }, for: session)
            highlights[session] = saved
        } catch { warning = "Could not save the highlight. \(error.localizedDescription)" }
    }

    private func readHighlights(for session: UUID) {
        guard let archive else { return }
        do {
            var saved = try archive.loadHighlights(for: session)
            guard !saved.isEmpty else { highlights[session] = nil; return }
            var parents: [UUID: UUID] = [:]
            for line in lines where line.session == session {
                for child in line.absorbedIDs ?? [] { parents[child] = line.id }
            }
            for i in saved.indices {
                if let parent = parents[saved[i].lineID] { saved[i].lineID = parent }
            }
            highlights[session] = saved
        } catch { warning = "Could not read saved highlights. \(error.localizedDescription)" }
    }

    private func readRecording(for session: UUID, inBin: Bool) {
        do {
            let saved = try archive?.recording(for: session, inBin: inBin)
            if inBin { binnedRecordings[session] = saved }
            else { recordings[session] = saved }
        } catch { warning = "Could not read the saved audio recording. \(error.localizedDescription)" }
    }

    private var latestOriginalSession: UUID? {
        transcriptSessions.first { !$0.isMerged }?.id
    }

    @discardableResult
    func updateActors(_ action: ActorRoster.Action, session: UUID?, inherit: UUID? = nil, name: String = "", group: String = "") -> Bool {
        guard !archiveBusy || action == .load, let archive else { return false }
        do {
            roster = try ActorRoster.update(folder: archive.folder, session: session, inherit: inherit,
                                            action: action, name: name, group: group)
            return true
        } catch {
            if action == .load { roster = ActorRoster() }
            warning = "Could not update actors. \(error.localizedDescription)"
            return false
        }
    }

    var speakerChoices: [String] { selectedCampaign?.channelMembers ?? [] }

    var actorChoices: [String] {
        let defaults = selectedCampaign?.defaultActors.map { Array($0.values) } ?? []
        let remaining = Set(actors + defaults).subtracting(roster.current)
        return roster.current + remaining.sorted { $0.localizedStandardCompare($1) == .orderedAscending }
    }

    func correctEntry(_ id: UUID, speaker: String, actor: String?, text: String) -> Bool {
        guard let original = lines.first(where: { $0.id == id }) else { return false }
        let content = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !content.isEmpty, speaker == original.speaker || speakerChoices.contains(speaker) else { return false }
        return correctLine(id, with: .entry(speaker: speaker == original.speaker ? nil : speaker,
                                            actor: actor == original.actor ? nil : .some(actor),
                                            text: content == original.text ? nil : content))
    }

    func transcriptRows(session: UUID?) -> [TranscriptLine] {
        if let session { return lines.filter { $0.session == session } }
        return TranscriptLine.hidingMergedCopies(lines, isBinned: isEntryBinned)
    }

    var transcriptSessions: [TranscriptSession] {
        let calendar = Calendar.current
        if let cachedSessions, cachedSessions.calendar == calendar { return cachedSessions.list }
        let list = TranscriptSession.list(lines: lines, recordings: recordings, merged: mergedSessions, names: sessionNames)
        cachedSessions = (calendar, list)
        return list
    }

    func transcriptPanels(session: UUID?, query: String) -> [TranscriptPanelRow] {
        let calendar = Calendar.current
        if let cachedPanels, cachedPanels.session == session, cachedPanels.query == query,
           cachedPanels.calendar == calendar { return cachedPanels.rows }
        let words = query.split(whereSeparator: \.isWhitespace).map(String.init)
        let rows = TranscriptPanelRow.layout(transcriptRows(session: session), separateDays: session == nil) { line in
            guard !isEntryBinned(line) else { return false }
            if words.isEmpty { return true }
            let dialogue = "\(line.speaker) \(line.actor ?? "") \(line.source.rawValue) \(line.foundry?.label ?? "") \(line.text)"
            let remaining = words.filter { !dialogue.localizedStandardContains($0) }
            if remaining.isEmpty { return true }
            let headings = references.references(in: line.text).compactMap(references.exportHeading).joined(separator: " ")
            return remaining.allSatisfy { headings.localizedStandardContains($0) }
        }
        cachedPanels = (session, query, calendar, rows)
        return rows
    }

    func reviewQueue(session: UUID?) async throws -> [ReviewFinding] {
        guard let folder = archive?.folder else { return [] }
        let entries = transcriptRows(session: session).filter { $0.source != .foundry && !isEntryBinned($0) }
        let speakers = speakerChoices
        let actors = actorChoices
        return try await Task.detached(priority: .userInitiated) {
            try RustTranscriptStorage.value("review_scan", [
                "folder": folder.path, "entries": RustTranscriptStorage.encoded(entries),
                "speakers": speakers, "actors": actors
            ])
        }.value
    }

    func markReviewed(_ id: UUID) -> Bool {
        guard let folder = archive?.folder, let line = lines.first(where: { $0.id == id }) else { return false }
        do {
            try RustTranscriptStorage.execute("review_mark", [
                "folder": folder.path, "entry": RustTranscriptStorage.encoded(line)
            ])
            return true
        } catch {
            warning = "Could not save review progress. \(error.localizedDescription)"
            return false
        }
    }

    func addManualEntry(after id: UUID, speaker: String = "Discord speaker", actor: String? = nil,
                        text: String = "", offset: TimeInterval? = nil) -> TranscriptLine? {
        guard !archiveBusy, !mergingSessions,
              let index = lines.firstIndex(where: { $0.id == id }), !isEntryBinned(lines[index]) else { return nil }
        let anchor = lines[index]
        let after = offset ?? Double(anchor.durationMs ?? 0) / 1000
        let next = lines.dropFirst(index + 1).first { $0.session == anchor.session }
        let gap = next.map { max(0, $0.time.timeIntervalSince(anchor.time)) } ?? after
        let shift = min(after, gap)
        let line = TranscriptLine(id: UUID(), session: anchor.session, sessionStart: anchor.sessionStart,
                                  time: anchor.time.addingTimeInterval(shift),
                                  speaker: speaker, source: .discord, text: text.trimmingCharacters(in: .whitespacesAndNewlines),
                                  audioSessionID: anchor.audioSessionID,
                                  recordingOffset: anchor.recordingOffset.map { $0 + shift })
        do {
            let writer = try feed(for: anchor.session)
            let now = Date()
            if !writer.contains(id) {
                for original in lines where original.session == anchor.session {
                    try writer.addSpeech(original, publishAt: now)
                }
            }
            try writer.insert(line, after: id, now: now)
            lines.insert(line, at: index + 1)
            publishFeed(anchor.session)
            return line
        } catch {
            reportFeedError(error)
            return nil
        }
    }

    func correctActorInTurn(_ id: UUID, actor: String?, session: UUID?) {
        correctLines(turn(containing: id, subsequentOnly: true, session: session), with: .actor(actor))
    }

    func correctSpeakerInTurn(_ id: UUID, speaker: String, session: UUID?) {
        correctLines(turn(containing: id, subsequentOnly: false, session: session), with: .speaker(speaker))
    }

    private func turn(containing id: UUID, subsequentOnly: Bool, session: UUID?) -> [UUID] {
        let lines = transcriptRows(session: session)
        guard let index = lines.firstIndex(where: { $0.id == id }) else { return [] }
        let line = lines[index]
        func sameTurn(_ candidate: TranscriptLine) -> Bool {
            candidate.sharesPanel(with: line) &&
                (session != nil || Calendar.current.isDate(candidate.time, inSameDayAs: line.time))
        }
        var lower = index
        var upper = index + 1
        if !subsequentOnly {
            while lower > 0 && sameTurn(lines[lower - 1]) { lower -= 1 }
        }
        while upper < lines.count && sameTurn(lines[upper]) { upper += 1 }
        return lines[lower..<upper].filter { !isEntryBinned($0) }.map(\.id)
    }

    @discardableResult
    func correctLine(_ id: UUID, with correction: TranscriptCorrection, source: String? = nil) -> Bool {
        correctLines([id], with: correction, source: source)
    }

    @discardableResult
    func correctSelection(_ ids: Set<UUID>, with correction: TranscriptCorrection) -> Bool {
        switch correction {
        case .actor: break
        case .speaker(let name) where speakerChoices.contains(name): break
        default: return false
        }
        return correctLines(Array(ids), with: correction)
    }

    @discardableResult
    private func correctLines(_ ids: [UUID], with correction: TranscriptCorrection, source: String? = nil) -> Bool {
        let requested = Set(ids)
        let indices = lines.indices.filter { requested.contains(lines[$0].id) && lines[$0].source != .foundry && !isEntryBinned(lines[$0]) }
        guard !archiveBusy, !mergingSessions, !indices.isEmpty, indices.count == requested.count else { return false }
        let edit: TranscriptCorrection
        switch correction {
        case .actor, .entry:
            edit = correction
        case .text(let text):
            let content = text.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !content.isEmpty else { return false }
            edit = .text(content)
        case .speaker(let speaker):
            let name = speaker.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !name.isEmpty else { return false }
            edit = .speaker(name)
        }
        do {
            let now = Date()
            var writers: [UUID: TranscriptFeed] = [:]
            let group = indices.count > 1 ? UUID() : nil
            var revised = lines
            defer {
                // Publish the batch once, including any successfully journalled
                // rows before a write error. Each feed retains its own sequence.
                if !writers.isEmpty { lines = revised }
                for id in writers.keys { publishFeed(id) }
            }
            for index in indices {
                let line = lines[index]
                var updated = line
                updated.apply(edit)
                guard updated.actor != line.actor || updated.text != line.text || updated.speaker != line.speaker else { continue }
                let session = line.session
                let writer = try writers[session] ?? feed(for: session)
                writers[session] = writer
                if !writer.contains(line.id) {
                    for original in lines where original.session == session {
                        try writer.addSpeech(original, publishAt: now)
                    }
                }
                try writer.correct(line, with: edit, now: now, source: source, group: group)
                revised[index] = updated
            }
            return true
        } catch {
            reportFeedError(error)
            return false
        }
    }

    func undoGroup(_ group: UUID, session: UUID, redo: Bool) throws {
        struct Inverse: Decodable { let id: UUID; let field: String; let value: String? }
        guard let archive, !archiveBusy, !mergingSessions else { throw AppError.message("Archive busy.") }
        let edits: [Inverse] = try RustTranscriptStorage.value("undo_group", [
            "folder": archive.folder.path, "session": session.uuidString, "group": group.uuidString
        ])
        let writer = try feed(for: session)
        let rows = Dictionary(uniqueKeysWithValues: lines.filter { $0.session == session }.map { ($0.id, $0) })
        let newGroup = UUID()
        defer { publishFeed(session) }
        for edit in edits {
            guard let row = rows[edit.id] else { throw AppError.message("Missing transcript entry.") }
            let change: TranscriptCorrection = edit.field == "actor" ? .actor(edit.value) : .speaker(edit.value ?? row.speaker)
            try writer.correct(row, with: change, now: Date(), source: redo ? "Redo group" : "Undo group", group: newGroup)
        }
        lines = try archive.load()
    }

    func revisionHistory(_ line: TranscriptLine) throws -> [TranscriptVersion] {
        guard let archive else { throw AppError.message("Campaign unavailable.") }
        return try RustTranscriptStorage.value("revision_history", [
            "folder": archive.folder.path, "session": line.session.uuidString, "id": line.id.uuidString
        ])
    }

    func mergeEntries(_ ids: Set<UUID>) -> Bool {
        let rows = lines.filter { ids.contains($0.id) && !isEntryBinned($0) }
        guard let anchor = rows.first, rows.count == ids.count, rows.count >= 2,
              rows.allSatisfy({ $0.sharesPanel(with: anchor) }),
              let archive, !archiveBusy, !mergingSessions else {
            warning = "Choose consecutive entries from one session, speaker and actor."
            return false
        }
        do {
            let writer = try feed(for: anchor.session)
            defer { publishFeed(anchor.session) }
            if rows.contains(where: { !writer.contains($0.id) }) {
                for line in lines where line.session == anchor.session {
                    try writer.addSpeech(line, publishAt: Date())
                }
            }
            let next: TranscriptVersion = try RustTranscriptStorage.value("revision_merge", [
                "folder": archive.folder.path, "session": anchor.session.uuidString,
                "ids": rows.map { $0.id.uuidString }
            ])
            try writer.correct(anchor, with: .text(next.text), now: Date(), source: "Merge",
                               merged: next.merged_refs, duration: next.merged_duration_ms)
            lines = try archive.load()
            readHighlights(for: anchor.session)
            return true
        } catch { warning = error.localizedDescription; return false }
    }

    func restoreVersion(_ target: TranscriptVersion, for line: TranscriptLine, current: TranscriptVersion, action: String) throws {
        guard let archive, !archiveBusy, !mergingSessions,
              lines.contains(where: { $0.id == line.id && !isEntryBinned($0) }) else {
            throw AppError.message("The entry is no longer available.")
        }
        let next: TranscriptVersion = try RustTranscriptStorage.value("revision_restore", [
            "folder": archive.folder.path, "session": line.session.uuidString,
            "id": line.id.uuidString, "seq": target.seq, "expected": current.seq
        ])
        let changedGroup = next.merged_refs != current.merged_refs
        let edit = TranscriptCorrection.entry(speaker: next.speaker == current.speaker ? nil : next.speaker,
                                               actor: next.actor == current.actor ? nil : .some(next.actor),
                                               text: next.text == current.text ? nil : next.text)
        let writer = try feed(for: line.session)
        defer { publishFeed(line.session) }
        try writer.correct(line, with: edit, now: Date(), source: "\(action) #\(target.seq)",
                           merged: changedGroup ? next.merged_refs : nil,
                           duration: changedGroup ? next.merged_duration_ms : nil)
        lines = try archive.load()
        readHighlights(for: line.session)
    }

    private func feed(for session: UUID) throws -> TranscriptFeed {
        if let feed = feeds[session] { return feed }
        guard !archiveBusy, let archive, let output = feedOutput(for: session) else {
            throw AppError.message("Campaign storage is unavailable.")
        }
        let feed = try TranscriptFeed(journal: archive.journal(for: session), output: output)
        feeds[session] = feed
        return feed
    }

    private func publishFeed(_ session: UUID) {
        feedTasks.removeValue(forKey: session)?.cancel()
        guard let feed = feeds[session] else { return }
        do {
            if let deadline = try feed.publishDue() {
                if !pendingFeeds.contains(session) { pendingFeeds.insert(session) }
                feedTasks[session] = Task { [weak self] in
                    let delay = max(0, deadline.timeIntervalSinceNow)
                    do { try await Task.sleep(for: .seconds(delay)) }
                    catch { return }
                    self?.publishFeed(session)
                }
                return
            }
        } catch { reportFeedError(error) }
        if pendingFeeds.contains(session) { pendingFeeds.remove(session) }
        if session != sessionID { feeds[session] = nil }
    }

    private func reportFeedError(_ error: Error) {
        warning = "Could not save the transcript feed. \(error.localizedDescription)"
    }

    func addIgnoredSpeaker(_ name: String) {
        updateIgnoredSpeakers(IgnoredSpeakers(ignoredSpeakers.names + [name],
                                              skipUnidentifiedWhenFiltering: ignoredSpeakers.skipUnidentifiedWhenFiltering))
    }

    func removeIgnoredSpeaker(_ name: String) {
        updateIgnoredSpeakers(IgnoredSpeakers(ignoredSpeakers.names.filter { $0 != name },
                                              skipUnidentifiedWhenFiltering: ignoredSpeakers.skipUnidentifiedWhenFiltering))
    }

    func setSkipUnidentifiedSpeakers(_ enabled: Bool) {
        updateIgnoredSpeakers(IgnoredSpeakers(ignoredSpeakers.names, skipUnidentifiedWhenFiltering: enabled))
    }

    private func updateIgnoredSpeakers(_ updated: IgnoredSpeakers) {
        guard updated != ignoredSpeakers else { return }
        UserDefaults.standard.set(updated.names, forKey: "ignoredDiscordSpeakers")
        UserDefaults.standard.set(updated.skipUnidentifiedWhenFiltering, forKey: "skipUnidentifiedDiscordWhenFiltering")
        ignoredSpeakers = updated
        active = updated.includedNames(from: active)
        capture?.setIgnoredSpeakers(updated)
    }

    func setPreview(_ visible: Bool) {
        showPreview = visible
        capture?.setPreview(visible)
    }

    func addRegion(name: String, rect: CGRect) {
        guard state == .live else { return }
        let name = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !name.isEmpty else { return }
        regions.removeAll { $0.rect.intersection(rect).width * $0.rect.intersection(rect).height >
            min(rect.width * rect.height, $0.rect.width * $0.rect.height) * 0.6 }
        regions.append(SpeakerRegion(name: name, rect: rect))
        capture?.setRegions(regions)
    }

    func removeRegion(_ id: UUID) {
        regions.removeAll { $0.id == id }
        capture?.setRegions(regions)
    }

    func importReferences(_ urls: [URL]) {
        guard !urls.isEmpty else { return }
        guard !archiveBusy, let archive else {
            warning = "Choose a campaign before importing references."
            return
        }
        do { references = try ReferenceLibrary.importing(urls, into: archive.folder) }
        catch { warning = error.localizedDescription }
    }

    func renameReference(_ id: UUID, to title: String) throws {
        guard !archiveBusy, let archive else {
            throw AppError.message("Choose an available campaign before renaming references.")
        }
        references = try ReferenceLibrary.renaming(id, to: title, in: archive.folder)
    }

    func toggleReference(_ id: UUID) {
        guard !archiveBusy, let archive else { return }
        do { references = try ReferenceLibrary.toggling(id, in: archive.folder) }
        catch { warning = "Could not update reference suggestions. \(error.localizedDescription)" }
    }

    private func recordIncident(_ issue: RecordingIncident, session: UUID) {
        guard session == sessionID, let archive else { return }
        do { try issue.save(archive.folder, session) }
        catch { warning = "Could not save recording health. \(error.localizedDescription)" }
        lastHealthIssue = issue.reason
        healthCount += 1
    }

    private func markSkipped(_ speech: Speech, session: UUID, start: Date, reason: String) {
        guard sessionID == session, ignoredSpeakers.filtered(speech) != nil else { return }
        let offset = speech.recordingOffset ?? max(0, speech.time.timeIntervalSince(start))
        recordIncident(RecordingIncident(offset: offset, reason: "\(speech.source.rawValue) · \(reason)"), session: session)
    }

    private func receive(_ result: Result<String, Error>, speech: Speech, session: UUID, start: Date) {
        guard sessionID == session, let speech = ignoredSpeakers.filtered(speech) else { return }
        do {
            if case .failure = result {
                markSkipped(speech, session: session, start: start, reason: "Whisper decode failed")
            }
            let text = try result.get()
            guard text.rangeOfCharacter(from: .alphanumerics) != nil,
                  text.range(of: #"^(?:\[[^\]]+\]|\([^()]+\))[.!]?$"#, options: .regularExpression) == nil else {
                markSkipped(speech, session: session, start: start, reason: "Possible speech without text")
                return
            }
            let index = (lines.lastIndex { $0.time <= speech.time }).map { $0 + 1 } ?? 0
            let speaker = speech.dominantSpeaker ?? speech.speaker
            let actor = speech.source == .discord ? selectedCampaign?.defaultActor(for: speaker) : nil
            let milliseconds: (Int) -> Int = { Int((Double($0) * 1_000 / Double(SpeechGate.rate)).rounded()) }
            var line = TranscriptLine(id: UUID(), session: session, sessionStart: start,
                                      time: speech.time, speaker: speech.speaker, source: speech.source, text: text,
                                      durationMs: milliseconds(speech.samples.count), actor: actor,
                                      speakerDurationsMs: speech.speakerCounts.isEmpty ? nil : speech.speakerCounts.mapValues(milliseconds),
                                      recordingOffset: speech.recordingOffset)
            do {
                let writer = try feed(for: session)
                let now = Date()
                try writer.addSpeech(line, publishAt: now.addingTimeInterval(3))
                if speaker != line.speaker {
                    do {
                        try writer.correct(line, with: .speaker(speaker), now: now, source: "Discord activity")
                        line.apply(.speaker(speaker))
                    } catch { reportFeedError(error) }
                }
                publishFeed(session)
            } catch {
                reportFeedError(error)
                line.apply(.speaker(speaker))
                if let archive { try archive.append(line) }
            }
            lines.insert(line, at: index)
        } catch { warning = "Could not process or save a transcript entry. \(error.localizedDescription)" }
    }

    private func reportBacklog(for id: UUID) {
        guard sessionID == id else { return }
        dropped += 1
        warning = "Whisper fell behind and skipped \(dropped) speech segment\(dropped == 1 ? "" : "s")."
    }
}

private extension URL {
    var existingFile: URL? { FileManager.default.fileExists(atPath: path) ? self : nil }
}
