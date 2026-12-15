import AVFoundation
import ScreenCaptureKit
import SwiftUI

final class TranscriptionQueue: @unchecked Sendable {
    // The Whisper context is opened, used, and freed on this queue.
    private let queue = DispatchQueue(label: "local.callnotes.whisper", qos: .userInitiated)
    private let slots = DispatchSemaphore(value: 20)
    private var engine: WhisperEngine?

    func prepare(useGPU: Bool) async throws {
        try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<Void, Error>) in
            queue.async {
                do {
                    self.engine = try WhisperEngine(useGPU: useGPU)
                    continuation.resume()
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
    @Published var windowID: CGWindowID? {
        didSet {
            if windowID != oldValue { routeDiscordWindow() }
        }
    }
    @Published private(set) var campaigns: [Campaign] = []
    @Published private(set) var selectedCampaignID: UUID?
    @Published private(set) var transcriptRoot = CampaignStorage.defaultRoot
    @Published private(set) var movingTranscriptRoot = false
    @Published var exportingZIP = false
    @Published private(set) var mergingSessions = false
    private var mergeTask: Task<Void, Error>?
    @Published private(set) var mergedSessions: [UUID: MergedSessionMetadata] = [:]
    @Published private(set) var binnedMergedSessions: [UUID: MergedSessionMetadata] = [:]
    @Published private(set) var identifyingDiscordServer = false
    var selectedCampaign: Campaign? { campaigns.first { $0.id == selectedCampaignID } }
    var campaignDirectory: URL? { selectedCampaign.map { transcriptRoot.appendingPathComponent($0.name, isDirectory: true) } }
    @Published private(set) var lines: [TranscriptLine] = []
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

    @Published private(set) var actors: [String] = []
    @Published private(set) var ignoredSpeakers = IgnoredSpeakers(
        UserDefaults.standard.stringArray(forKey: "ignoredDiscordSpeakers") ?? [],
        skipUnidentifiedWhenFiltering: UserDefaults.standard.object(forKey: "skipUnidentifiedDiscordWhenFiltering") as? Bool ?? true
    )
    @Published private var pendingFeeds: Set<UUID> = []
    @Published private(set) var binnedLines: [TranscriptLine] = []
    @Published private var binnedEntriesBySession: [UUID: Set<UUID>] = [:]

    var visibleLines: [TranscriptLine] { lines.filter { !isEntryBinned($0) } }
    var binnedEntries: [TranscriptLine] { lines.reversed().filter(isEntryBinned) }
    @Published private(set) var highlights: [UUID: [TranscriptHighlight]] = [:]
    @Published private(set) var recordings: [UUID: TranscriptRecording] = [:]
    @Published private(set) var binnedRecordings: [UUID: TranscriptRecording] = [:]
    @Published private(set) var recordingAudio = false
    @Published private(set) var lastRecordedSession: UUID?
    @Published private(set) var codex = Codex()
    @Published private(set) var regions: [SpeakerRegion] = []
    @Published private(set) var preview: CGImage?
    @Published private(set) var active: Set<String> = []
    @Published private(set) var detectedSpeakingIndicators = 0
    @Published private(set) var discordLevel: Float = 0
    @Published private(set) var micLevel: Float = 0
    @Published private(set) var micStatus: MicrophoneStatus = .waiting
    @Published private(set) var micError: String?
    @Published private(set) var microphoneOnly = false
    @Published var warning: String?
    @Published var useGPU = true
    @Published private(set) var refreshing = false

    private let transcriber = TranscriptionQueue()
    private var capture: CallAudioCapture?
    private var archive: TranscriptArchive?
    private var campaignStorage: CampaignStorage?
    private var routingTask: Task<Void, Never>?
    private var routingGeneration = UUID()
    private var automaticWindowID: CGWindowID?
    private let legacyArchive = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        .appendingPathComponent("Call Notes", isDirectory: true)
    private var importedPDF: URL { legacyArchive.appendingPathComponent("Codex.pdf") }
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
        if let url = importedPDF.existingFile ?? Bundle.main.url(forResource: "Codex", withExtension: "pdf") {
            do { codex = try Codex(pdf: url) }
            catch { warning = error.localizedDescription }
        }
    }

    func selectCampaign(_ campaign: Campaign) {
        guard state == .idle, !movingTranscriptRoot, !mergingSessions else { return }
        cancelRouting()
        automaticWindowID = nil
        do { try openCampaign(campaign) }
        catch { warning = "Could not open the campaign. \(error.localizedDescription)" }
    }

    func createCampaign(name: String, serverName: String) throws {
        guard state == .idle, !movingTranscriptRoot, !mergingSessions, let campaignStorage else {
            throw AppError.message("Campaign storage is unavailable while recording or moving transcripts.")
        }
        let campaign = try campaignStorage.createCampaign(name: name, serverName: serverName)
        campaigns = try campaignStorage.loadCampaigns()
        cancelRouting()
        automaticWindowID = nil
        try openCampaign(campaign)
    }

    var canEditCampaign: Bool {
        state == .idle && !movingTranscriptRoot && !hasPendingFeedWrites && !exportingZIP && !mergingSessions
    }

    func updateCampaign(_ campaign: Campaign, name: String, serverName: String, members: [String]) throws {
        guard canEditCampaign, let campaignStorage else {
            throw AppError.message("Finish recording or exporting before editing campaign settings.")
        }
        cancelRouting()
        let updated = try campaignStorage.updateCampaign(campaign, name: name, serverName: serverName, members: members)
        campaigns = try campaignStorage.loadCampaigns()
        if selectedCampaignID == updated.id {
            selectedCampaignID = nil
            automaticWindowID = nil
            feeds = [:]
            try openCampaign(updated)
        }
    }

    func changeTranscriptRoot(to root: URL) async throws {
        guard state == .idle, !movingTranscriptRoot, !hasPendingFeedWrites, !exportingZIP, !mergingSessions else {
            throw AppError.message("Finish the current recording or export before moving transcripts.")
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
        selectedCampaignID = campaign.id
        UserDefaults.standard.set(campaign.id.uuidString, forKey: "selectedCampaignID")
        do { lines = try selectedArchive.load() }
        catch { warning = "Could not read transcript history. \(error.localizedDescription)" }
        do { binnedLines = try selectedArchive.load(inBin: true) }
        catch { warning = "Could not read the transcript Bin. \(error.localizedDescription)" }
        do { recordings = try selectedArchive.loadRecordings() }
        catch { warning = "Could not read saved recordings. \(error.localizedDescription)" }
        do { binnedRecordings = try selectedArchive.loadRecordings(inBin: true) }
        catch { warning = "Could not read binned recordings. \(error.localizedDescription)" }
        do {
            mergedSessions = try selectedArchive.loadMergedSessions()
            binnedMergedSessions = try selectedArchive.loadMergedSessions(inBin: true)
        } catch { warning = "Could not read session names. \(error.localizedDescription)" }
        do { actors = try selectedArchive.loadActors() }
        catch { warning = "Could not read the actors roster. \(error.localizedDescription)" }
        for id in Set(lines.map(\.session)) {
            readHighlights(for: id)
            readBinnedEntries(for: id)
        }
    }

    private func clearCampaign() {
        archive = nil
        lines = []
        binnedLines = []
        recordings = [:]
        binnedRecordings = [:]
        highlights = [:]
        binnedEntriesBySession = [:]
        actors = []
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
        guard state == .idle, !movingTranscriptRoot, !mergingSessions, !campaigns.isEmpty, let window = selectedWindow else { return }
        if let former = automaticWindowID, former != window.windowID {
            automaticWindowID = nil
            selectedCampaignID = nil
            clearCampaign()
        }
        let titleMatch = DiscordCampaignMatch.fromTitle(window.title, campaigns: campaigns)
        if !preferVisibleServer, let titleMatch {
            applyDetectedCampaign(titleMatch, windowID: window.windowID)
            return
        }
        identifyingDiscordServer = true
        let generation = routingGeneration
        let available = campaigns
        routingTask = Task { [weak self] in
            let inspectedWindow: SCWindow
            let currentTitleMatch: Campaign?
            if preferVisibleServer {
                let content = try? await SCShareableContent.excludingDesktopWindows(true, onScreenWindowsOnly: true)
                let fresh = content?.windows.first { $0.windowID == window.windowID }
                inspectedWindow = fresh ?? window
                currentTitleMatch = fresh.flatMap { DiscordCampaignMatch.fromTitle($0.title, campaigns: available) }
            } else {
                inspectedWindow = window
                currentTitleMatch = titleMatch
            }
            let match = await DiscordCampaignMatch.fromWindow(inspectedWindow, campaigns: available)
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
        guard state == .idle, selectedWindow?.windowID == windowID else { return }
        do {
            try openCampaign(campaign)
            automaticWindowID = windowID
        } catch { warning = "Could not open the campaign for this Discord server. \(error.localizedDescription)" }
    }

    var selectedWindow: SCWindow? { windows.first { $0.windowID == windowID } }

    func findWindows() async {
        guard !refreshing, state == .idle else { return }
        warning = nil
        refreshing = true
        defer { refreshing = false }
        if !CGPreflightScreenCaptureAccess() && !CGRequestScreenCaptureAccess() {
            warning = "Allow Call Notes in Privacy & Security → Screen & System Audio Recording, then quit and reopen it."
            return
        }
        do {
            let content = try await SCShareableContent.excludingDesktopWindows(true, onScreenWindowsOnly: true)
            let mainDisplay = CGDisplayBounds(CGMainDisplayID())
            windows = content.windows.filter {
                ($0.owningApplication?.bundleIdentifier.lowercased().hasPrefix("com.hnc.discord") ?? false)
                    && $0.windowLayer == 0 && $0.frame.width >= 200 && $0.frame.height >= 120
            }.sorted {
                let firstOnMain = mainDisplay.contains(CGPoint(x: $0.frame.midX, y: $0.frame.midY))
                let secondOnMain = mainDisplay.contains(CGPoint(x: $1.frame.midX, y: $1.frame.midY))
                if firstOnMain != secondOnMain { return firstOnMain }
                return $0.frame.width * $0.frame.height > $1.frame.width * $1.frame.height
            }
            if selectedWindow == nil { windowID = windows.first?.windowID }
            if windows.isEmpty { warning = "Open the Discord desktop app and restore its call window, then find Discord again." }
        } catch { warning = "Could not list Discord windows. \(error.localizedDescription)" }
    }

    func start(microphoneOnly: Bool = false) async {
        if !microphoneOnly, state == .idle {
            routeDiscordWindow(preferVisibleServer: true)
            await routingTask?.value
        }
        let window = microphoneOnly ? nil : selectedWindow
        guard state == .idle, !movingTranscriptRoot, !mergingSessions, microphoneOnly || window != nil else { return }
        guard archive != nil, selectedCampaign != nil else {
            warning = "Select or create a campaign before starting a transcript."
            return
        }
        self.microphoneOnly = microphoneOnly
        warning = nil
        state = .starting
        guard await AVCaptureDevice.requestAccess(for: .audio) else {
            warning = "Allow Call Notes in Privacy & Security → Microphone, then try starting again."
            state = .idle
            return
        }
        do { try await transcriber.prepare(useGPU: useGPU) }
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
        sessionID = id
        do { try feed(for: id).openOutput() }
        catch { reportFeedError(error) }
        dropped = 0
        regions = []
        let capture = CallAudioCapture(sessionStart: start, hostStart: hostStart) { [weak self, transcriber] item in
            let accepted = transcriber.enqueue(item) { result in
                DispatchQueue.main.async { self?.receive(result, speech: item, session: id, start: start) }
            }
            if !accepted {
                DispatchQueue.main.async { self?.reportBacklog(for: id) }
            }
        } preview: { [weak self] frame in
            DispatchQueue.main.async { if self?.sessionID == id { self?.preview = frame } }
        } status: { [weak self] names, indicators, discord, mic, micStatus, micError in
            DispatchQueue.main.async {
                guard let self, self.sessionID == id else { return }
                self.active = self.ignoredSpeakers.includedNames(from: names)
                if self.detectedSpeakingIndicators != indicators { self.detectedSpeakingIndicators = indicators }
                self.discordLevel = discord
                self.micLevel = mic
                self.micStatus = micStatus
                self.micError = micError
            }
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
            try await capture.start(window: window, recordingURL: recordingURL)
            state = .live
            if captureFailedWhileStarting || finishingForQuit != nil { await stop() }
        } catch {
            warning = "Could not start capture. \(error.localizedDescription)"
            await stop()
        }
    }

    func stop() async {
        guard state == .live || state == .starting else { return }
        state = .stopping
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
        let finishedSession = sessionID
        sessionID = nil
        if let finishedSession { publishFeed(finishedSession) }
        preview = nil
        active = []
        detectedSpeakingIndicators = 0
        micLevel = 0
        micStatus = .waiting
        micError = nil
        microphoneOnly = false
        discordLevel = 0
        state = .idle
    }

    func finishForQuit() async {
        _ = try? await mergeTask?.value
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
    }

    func audio(for line: TranscriptLine) -> (recording: TranscriptRecording, time: TimeInterval)? {
        let recordings = allRecordings
        guard let (id, position) = SessionMerge.audioLocation(for: line, recordings: recordings,
                                                             merged: mergedSessions),
              let recording = recordings[id] else { return nil }
        return (recording, position)
    }

    func mergeSessions(_ ids: Set<UUID>, name: String, mergeAudio: Bool) async throws -> UUID {
        guard canEditCampaign, let archive, let campaign = selectedCampaign else {
            throw AppError.message("Finish capture or file operations before merging sessions.")
        }
        let name = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !name.isEmpty else { throw AppError.message("Enter a name for the merged session.") }
        let sessions = TranscriptSession.list(lines: lines, recordings: recordings, merged: mergedSessions)
            .filter { ids.contains($0.id) }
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
        guard let session, archive != nil, !movingTranscriptRoot, !exportingZIP, !mergingSessions else { return false }
        return session != sessionID && !pendingFeeds.contains(session) &&
            (recordings[session] != nil || mergedSessions[session] != nil || lines.contains { $0.session == session })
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
        guard let archive, !movingTranscriptRoot else { return false }
        do {
            try archive.move(session, toBin: false)
            mergedSessions[session] = binnedMergedSessions.removeValue(forKey: session)
            lines.append(contentsOf: binnedLines.filter { $0.session == session })
            lines.sort { $0.time < $1.time }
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
        guard let archive, !movingTranscriptRoot, lines.contains(where: { $0.id == line.id }) else {
            warning = "This transcript entry could not be found in the archive."
            return false
        }
        var ids = binnedEntriesBySession[line.session] ?? []
        if isBinned { ids.insert(line.id) }
        else { ids.remove(line.id) }
        do {
            try archive.writeBinnedEntries(ids, for: line.session)
            binnedEntriesBySession[line.session] = ids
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
        guard let archive, !movingTranscriptRoot else { return }
        do {
            try archive.writeHighlights(saved, for: session)
            highlights[session] = saved
        } catch { warning = "Could not save the highlight. \(error.localizedDescription)" }
    }

    private func readHighlights(for session: UUID) {
        guard let archive else { return }
        do {
            let saved = try archive.loadHighlights(for: session)
            if !saved.isEmpty { highlights[session] = saved }
        } catch { warning = "Could not read saved highlights. \(error.localizedDescription)" }
    }

    private func readRecording(for session: UUID, inBin: Bool) {
        do {
            let saved = try archive?.recording(for: session, inBin: inBin)
            if inBin { binnedRecordings[session] = saved }
            else { recordings[session] = saved }
        } catch { warning = "Could not read the saved audio recording. \(error.localizedDescription)" }
    }

    @discardableResult
    func addActor(_ input: String) -> Bool {
        let name = input.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !name.isEmpty, !movingTranscriptRoot, let archive else { return false }
        if actors.contains(where: { $0.localizedCaseInsensitiveCompare(name) == .orderedSame }) { return true }
        let updated = (actors + [name]).sorted { $0.localizedStandardCompare($1) == .orderedAscending }
        do {
            try archive.writeActors(updated)
            actors = updated
            return true
        } catch {
            warning = "Could not save the actor. \(error.localizedDescription)"
            return false
        }
    }

    var speakerChoices: [String] { selectedCampaign?.channelMembers ?? [] }

    func correctEntry(_ id: UUID, speaker: String, actor: String?, text: String) -> Bool {
        guard let original = lines.first(where: { $0.id == id }) else { return false }
        let content = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !content.isEmpty, speaker == original.speaker || speakerChoices.contains(speaker) else { return false }
        return correctLine(id, with: .entry(speaker: speaker == original.speaker ? nil : speaker,
                                            actor: actor == original.actor ? nil : .some(actor),
                                            text: content == original.text ? nil : content))
    }

    func correctActorInTurn(_ id: UUID, actor: String?) {
        correctLines(turn(containing: id, subsequentOnly: true), with: .actor(actor))
    }

    func correctSpeakerInTurn(_ id: UUID, speaker: String) {
        correctLines(turn(containing: id, subsequentOnly: false), with: .speaker(speaker))
    }

    private func turn(containing id: UUID, subsequentOnly: Bool) -> [UUID] {
        guard let index = lines.firstIndex(where: { $0.id == id }) else { return [] }
        let line = lines[index]
        func sameTurn(_ candidate: TranscriptLine) -> Bool {
            candidate.session == line.session && candidate.speaker == line.speaker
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
    func correctLine(_ id: UUID, with correction: TranscriptCorrection) -> Bool {
        correctLines([id], with: correction)
    }

    @discardableResult
    private func correctLines(_ ids: [UUID], with correction: TranscriptCorrection) -> Bool {
        let requested = Set(ids)
        let indices = lines.indices.filter { requested.contains(lines[$0].id) }
        guard let first = indices.first else { return false }
        let session = lines[first].session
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
            let writer = try feed(for: session)
            let now = Date()
            defer { publishFeed(session) }
            for index in indices {
                let line = lines[index]
                var updated = line
                updated.apply(edit)
                guard updated.actor != line.actor || updated.text != line.text || updated.speaker != line.speaker else { continue }
                if !writer.contains(line.id) {
                    for original in lines where original.session == session {
                        try writer.addSpeech(original, publishAt: now)
                    }
                }
                try writer.correct(line, with: edit, now: now)
                lines[index] = updated
            }
            return true
        } catch {
            reportFeedError(error)
            return false
        }
    }

    private func feed(for session: UUID) throws -> TranscriptFeed {
        if let feed = feeds[session] { return feed }
        guard !movingTranscriptRoot, let archive, let output = feedOutput(for: session) else {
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

    func importPDF(_ url: URL) {
        do {
            _ = try Codex(pdf: url)
            if url.standardizedFileURL != importedPDF.standardizedFileURL {
                try FileManager.default.createDirectory(at: legacyArchive, withIntermediateDirectories: true)
                try Data(contentsOf: url).write(to: importedPDF, options: .atomic)
            }
            codex = try Codex(pdf: importedPDF)
        } catch { warning = error.localizedDescription }
    }

    private func receive(_ result: Result<String, Error>, speech: Speech, session: UUID, start: Date) {
        guard sessionID == session, let speech = ignoredSpeakers.filtered(speech) else { return }
        do {
            let text = try result.get()
            guard text.rangeOfCharacter(from: .alphanumerics) != nil,
                  text.range(of: #"^(?:\[[^\]]+\]|\([^()]+\))[.!]?$"#, options: .regularExpression) == nil else { return }
            let index = (lines.lastIndex { $0.time <= speech.time }).map { $0 + 1 } ?? 0
            let speaker = speech.dominantSpeaker ?? speech.speaker
            let previous = index > 0 ? lines[index - 1] : nil
            let actor = previous?.session == session && previous?.speaker == speaker ? previous?.actor : nil
            let milliseconds: (Int) -> Int = { Int((Double($0) * 1_000 / Double(SpeechGate.rate)).rounded()) }
            var line = TranscriptLine(id: UUID(), session: session, sessionStart: start,
                                      time: speech.time, speaker: speech.speaker, source: speech.source, text: text,
                                      durationMs: milliseconds(speech.samples.count), actor: actor,
                                      speakerDurationsMs: speech.speakerCounts.isEmpty ? nil : speech.speakerCounts.mapValues(milliseconds))
            do {
                let writer = try feed(for: session)
                let now = Date()
                try writer.addSpeech(line, publishAt: now.addingTimeInterval(3))
                if speaker != line.speaker {
                    do {
                        try writer.correct(line, with: .speaker(speaker), now: now)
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
