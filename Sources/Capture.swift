import AVFoundation
import Accelerate
import CoreImage
import ScreenCaptureKit

struct SpeakerRegion: Identifiable {
    let id = UUID()
    let name: String
    let rect: CGRect
}

// The capture surface stays retained while the indicator worker reads it under a read-only lock.
private struct IndicatorFrame: @unchecked Sendable {
    let buffer: CVPixelBuffer
}

private struct BufferedDiscordAudio {
    let samples: [Float]
    let time: Date
    let hostTime: TimeInterval
    let receivedAt: TimeInterval
    let rms: Float
}

final class CallAudioCapture: NSObject, SCStreamOutput, SCStreamDelegate, AVCaptureAudioDataOutputSampleBufferDelegate, @unchecked Sendable {
    // Sample and timer state lives on queue. AVCaptureSession controls live on micControl.
    private let queue = DispatchQueue(label: "local.powerwordquill.classic.capture", qos: .userInitiated)
    private let micControl = DispatchQueue(label: "local.powerwordquill.classic.microphone", qos: .userInitiated)
    private let indicatorQueue = DispatchQueue(label: "local.powerwordquill.classic.speaker-indicators", qos: .userInitiated)
    private let labelQueue = DispatchQueue(label: "local.powerwordquill.classic.speaker-labels", qos: .utility)
    private let imageContext = CIContext()
    private let sessionStart: Date
    private let hostStart: TimeInterval
    private var recorder: SessionAudioRecorder?
    private var micSession: AVCaptureSession?
    private var micRuntimeError: (any NSObjectProtocol)?
    private var currentMicOutput: ObjectIdentifier?
    private var timeline = CaptureTimeline()
    private var micLastBufferOrStart: TimeInterval?
    private var micZeroSince: TimeInterval?
    private var micLastVoice = -Double.infinity
    private var micError: String?
    @MainActor private var stream: SCStream?
    private var idleTimer: DispatchSourceTimer?
    private var rings = SpeakingRings()
    private var manualRegions: [SpeakerRegion] = []
    private var manualNames: Set<String> = []
    private var indicators: [DiscordSpeakingIndicator] = []
    private var labels: [DiscordSpeakerLabel] = []
    private var speakerTimeline = DiscordSpeakerTimeline()
    private var pendingDiscordAudio: [BufferedDiscordAudio] = []
    private var skippingIgnoredDiscord = false
    private var frameSize = CGSize.zero
    private var frameGeneration = 0
    private var scanningIndicators = false
    private var readingLabels = false
    private var lastIndicatorScan = -Double.infinity
    private var lastLabelRead = -Double.infinity
    private var active: Set<String> = []
    private var lastFrame = 0.0
    private var lastImageBuffer: CVPixelBuffer?
    private var lastDiscordVoice = -Double.infinity
    private var lastPreview = 0.0
    private var lastLevels = 0.0
    private var previewVisible = false
    private var level: [AudioSource: Float] = [:]
    private var lastAudio: [AudioSource: TimeInterval] = [:]
    private var normalizers: [AudioSource: AudioNormalizer] = [:]
    private var mic = SpeechGate()
    private var discord = SpeechGate()
    private var accepting = true
    private var ignoredSpeakers = IgnoredSpeakers()
    private var roster = DiscordMemberRoster(members: [])
    private let speech: @Sendable (Speech) -> Void
    private let preview: @Sendable (CGImage) -> Void
    private let status: @Sendable (Set<String>, Int, Float, Float, MicrophoneStatus, String?) -> Void
    private var health = call_notes_health_new()
    private let microphoneOnly: Bool
    private let incident: @Sendable (RecordingIncident) -> Void
    private let recordingFailed: @Sendable (Error) -> Void
    private let failed: @Sendable (Error) -> Void

    deinit { call_notes_health_free(health) }

    init(sessionStart: Date, hostStart: TimeInterval, microphoneOnly: Bool, speech: @escaping @Sendable (Speech) -> Void, preview: @escaping @Sendable (CGImage) -> Void,
         status: @escaping @Sendable (Set<String>, Int, Float, Float, MicrophoneStatus, String?) -> Void,
         incident: @escaping @Sendable (RecordingIncident) -> Void,
         recordingFailed: @escaping @Sendable (Error) -> Void, failed: @escaping @Sendable (Error) -> Void) {
        self.sessionStart = sessionStart
        self.hostStart = hostStart
        self.microphoneOnly = microphoneOnly
        self.incident = incident
        self.recordingFailed = recordingFailed
        self.speech = speech
        self.preview = preview
        self.status = status
        self.failed = failed
    }

    @MainActor
    func start(filter: SCContentFilter?, recordingURL: URL?, microphoneUID: String) async throws {
        if let recordingURL {
            await withCheckedContinuation { continuation in
                queue.async {
                    do { self.recorder = try SessionAudioRecorder(destination: recordingURL, hostStart: self.hostStart) }
                    catch { self.recordingFailed(error) }
                    continuation.resume()
                }
            }
        }
        if let filter { try await startDiscord(filter) }
        try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<Void, Error>) in
            micControl.async {
                do {
                    try self.startMicrophone(uid: microphoneUID)
                    self.queue.async {
                        self.micLastBufferOrStart = ProcessInfo.processInfo.systemUptime
                        self.startIdleTimer()
                        continuation.resume()
                    }
                } catch {
                    continuation.resume(throwing: error)
                }
            }
        }
    }

    @MainActor
    private func startDiscord(_ filter: SCContentFilter) async throws {
        let config = SCStreamConfiguration()
        let size = filter.contentRect.size
        guard size.width.isFinite, size.height.isFinite, size.width > 0, size.height > 0 else {
            throw AppError.message("The Discord capture source is no longer available. Restore the call window and choose it again.")
        }
        let scale = filter.style == .window
            ? min(1.5, 1600 / size.width)
            : min(1.5, 2560 / max(size.width, size.height))
        config.width = max(2, Int(size.width * scale) / 2 * 2)
        config.height = max(2, Int(size.height * scale) / 2 * 2)
        config.pixelFormat = kCVPixelFormatType_32BGRA
        config.minimumFrameInterval = CMTime(value: 1, timescale: 12)
        config.queueDepth = 3
        config.showsCursor = false
        config.ignoreShadowsSingleWindow = true
        config.capturesAudio = true
        config.excludesCurrentProcessAudio = true
        config.sampleRate = 48_000
        config.channelCount = 1

        let stream = SCStream(filter: filter, configuration: config, delegate: self)
        for type: SCStreamOutputType in [.screen, .audio] {
            try stream.addStreamOutput(self, type: type, sampleHandlerQueue: queue)
        }
        self.stream = stream
        try await stream.startCapture()
    }

    private func startMicrophone(uid: String) throws {
        guard AVCaptureDevice.authorizationStatus(for: .audio) == .authorized else {
            throw AppError.message("Allow Power Word Quill in Privacy & Security → Microphone.")
        }
        guard let device = AVCaptureDevice(uniqueID: uid), device.isConnected, device.hasMediaType(.audio) else {
            throw AppError.message("Reconnect the microphone or choose another input in Settings.")
        }
        let session = AVCaptureSession()
        let input = try AVCaptureDeviceInput(device: device)
        let output = AVCaptureAudioDataOutput()
        guard session.canAddInput(input) else { throw AppError.message("Could not connect to \(device.localizedName).") }
        session.addInput(input)
        guard session.canAddOutput(output) else { throw AppError.message("Could not open the microphone audio output.") }
        session.addOutput(output)
        let outputID = ObjectIdentifier(output)
        queue.async { self.currentMicOutput = outputID }
        output.setSampleBufferDelegate(self, queue: queue)
        session.startRunning()
        guard session.isRunning else { throw AppError.message("Could not start \(device.localizedName).") }
        micSession = session
        micRuntimeError = NotificationCenter.default.addObserver(forName: AVCaptureSession.runtimeErrorNotification,
                                                                 object: session, queue: nil) { [weak self] notification in
            let reason = (notification.userInfo?[AVCaptureSessionErrorKey] as? Error)?.localizedDescription
                ?? "Check System Settings → Sound → Input."
            self?.queue.async { [weak self] in
                guard let self, self.accepting, self.currentMicOutput == outputID else { return }
                self.micError = reason
            }
        }
    }

    private func stopMicrophone() {
        if let observer = micRuntimeError { NotificationCenter.default.removeObserver(observer) }
        micRuntimeError = nil
        micSession?.stopRunning()
        micSession = nil
    }

    // Replace only the mic pipeline. ScreenCaptureKit, Whisper and the mixed
    // recorder must continue uninterrupted even if the device is still missing.
    @MainActor
    func replaceMicrophone(uid: String?) {
        micControl.async {
            self.stopMicrophone()
            self.queue.async {
                self.currentMicOutput = nil
                self.emit(self.mic.finish(.microphone))
                self.mic = SpeechGate()
                self.normalizers[.microphone] = nil
                self.level[.microphone] = nil
                self.lastAudio[.microphone] = nil
                self.micLastVoice = -.infinity
                self.micError = nil
                self.micLastBufferOrStart = nil
                self.micZeroSince = nil
            }
            guard let uid else { return }
            do {
                try self.startMicrophone(uid: uid)
                self.queue.async { self.micLastBufferOrStart = ProcessInfo.processInfo.systemUptime }
            } catch {
                self.queue.async { self.micError = error.localizedDescription }
            }
        }
    }

    func setPaused(_ paused: Bool) {
        let now = CMClockGetTime(CMClockGetHostTimeClock()).seconds
        queue.async {
            guard self.accepting, self.timeline.paused != paused else { return }
            if paused {
                self.emit(self.mic.finish(.microphone))
                self.processDiscordAudio(now: .infinity)
                self.emit(self.discord.finish(.discord))
                self.mic = SpeechGate()
                self.discord = SpeechGate()
                self.normalizers = [:]
                self.level = [:]
                self.lastAudio = [:]
                self.lastDiscordVoice = -.infinity
                call_notes_health_free(self.health)
                self.health = call_notes_health_new()
                self.micLastVoice = -.infinity
                self.micZeroSince = nil
                self.skippingIgnoredDiscord = false
                self.speakerTimeline = DiscordSpeakerTimeline()
                self.resetAutomaticAttribution()
                self.active = []
                self.lastFrame = 0
                self.lastImageBuffer = nil
            } else {
                self.micLastBufferOrStart = ProcessInfo.processInfo.systemUptime
            }
            self.timeline.setPaused(paused, at: now)
        }
    }

    @MainActor
    func stop() async -> Bool {
        try? await stream?.stopCapture()
        stream = nil
        return await withCheckedContinuation { continuation in
            micControl.async {
                self.stopMicrophone()
                self.queue.async {
                    self.accepting = false
                    self.idleTimer?.cancel()
                    self.idleTimer = nil
                    self.emit(self.mic.finish(.microphone))
                    self.processDiscordAudio(now: .infinity)
                    self.emit(self.discord.finish(.discord))
                    var recorded = false
                    do { recorded = try self.recorder?.finish() ?? false }
                    catch { self.reportRecordingError(error) }
                    self.recorder = nil
                    continuation.resume(returning: recorded)
                }
            }
        }
    }

    func setCampaignMembers(_ members: [String]) {
        queue.async { self.roster = DiscordMemberRoster(members: members) }
    }

    private func resolveNames(_ names: Set<String>) -> Set<String> {
        Set(names.compactMap { roster.resolve($0, ignored: ignoredSpeakers.names) })
    }

    func setIgnoredSpeakers(_ ignored: IgnoredSpeakers) {
        queue.async { self.ignoredSpeakers = ignored }
    }

    private func emit(_ item: Speech?) {
        guard let item, var included = ignoredSpeakers.filtered(item) else { return }
        included.recordingOffset = timeline.waypoint(for: item.time.timeIntervalSince(sessionStart))
        speech(included)
    }

    func setRegions(_ regions: [SpeakerRegion]) {
        queue.async {
            self.manualRegions = regions
            self.rings.setRegions(regions)
            self.manualNames = self.lastImageBuffer.map { self.rings.activeNames(in: $0) } ?? []
            self.updateActiveSpeakers()
        }
    }

    func setPreview(_ visible: Bool) {
        queue.async {
            self.previewVisible = visible
            if visible, let imageBuffer = self.lastImageBuffer {
                self.publishPreview(imageBuffer)
            }
        }
    }

    func stream(_ stream: SCStream, didStopWithError error: Error) {
        failed(error)
    }

    func stream(_ stream: SCStream, didOutputSampleBuffer sample: CMSampleBuffer, of type: SCStreamOutputType) {
        guard accepting, !timeline.paused, sample.isValid else { return }
        if type == .screen {
            handleFrame(sample)
        } else if type == .audio {
            handleAudio(sample, source: .discord)
        }
    }

    func captureOutput(_ output: AVCaptureOutput, didOutput sample: CMSampleBuffer, from connection: AVCaptureConnection) {
        guard accepting, !timeline.paused, currentMicOutput == ObjectIdentifier(output), sample.isValid else { return }
        handleAudio(sample, source: .microphone)
    }

    private func handleAudio(_ sample: CMSampleBuffer, source: AudioSource) {
        let hostTime = CMClockGetTime(CMClockGetHostTimeClock()).seconds
        let stamp = sample.presentationTimeStamp.seconds
        let age = hostTime - stamp
        // Some devices restart their local sample clock when reconnected.
        let hostStamped = age.isFinite && age >= -0.1 && age < SessionAudioRecorder.maximumSourceAge
        if hostStamped && timeline.recordingTime(for: stamp) == nil { return }
        let samples: [Float]
        do {
            samples = try normalizers[source, default: AudioNormalizer()].samples(from: sample)
        } catch {
            if source == .microphone { micError = error.localizedDescription }
            return
        }
        guard !samples.isEmpty else { return }
        let duration = Double(samples.count) / Double(SpeechGate.rate)
        let audioTime = hostStamped ? stamp : hostTime - duration
        guard let recordingTime = timeline.recordingTime(for: audioTime) else { return }
        let now = ProcessInfo.processInfo.systemUptime
        lastAudio[source] = now
        let time = sessionStart.addingTimeInterval(audioTime - hostStart)
        recorder?.ingest(samples, source: source, hostTime: recordingTime)
        let amplitude = vDSP.rootMeanSquare(samples)
        if source == .discord {
            if amplitude >= SpeechGate.threshold(for: .discord) { lastDiscordVoice = now }
            pendingDiscordAudio.append(BufferedDiscordAudio(samples: samples, time: time,
                                                           hostTime: audioTime + duration / 2, receivedAt: now, rms: amplitude))
            processDiscordAudio(now: now)
        } else {
            micError = nil
            micLastBufferOrStart = now
            micZeroSince = amplitude == 0 ? (micZeroSince ?? now) : nil
            if amplitude >= SpeechGate.threshold(for: .microphone) { micLastVoice = now }
            emit(mic.ingest(samples, time: time, source: source, remote: [], rms: amplitude,
                            remoteSpeechPresent: now - lastDiscordVoice < 0.25))
        }
        level[source] = max(amplitude, (level[source] ?? 0) * 0.82)
        publishStatus(now: now)
    }

    private func processDiscordAudio(now: TimeInterval) {
        // Buffer only the transcription path. The mixed recording already has these samples.
        let cutoff = now - 0.65
        var consumed = 0
        for packet in pendingDiscordAudio {
            guard packet.receivedAt <= cutoff else { break }
            consumed += 1
            let visible = resolveNames(speakerTimeline.names(forAudioAt: packet.hostTime, using: labels))
            let included = ignoredSpeakers.includedNames(from: visible)
            if !visible.isEmpty && included.isEmpty {
                if !skippingIgnoredDiscord {
                    emit(discord.finish(.discord))
                    discord = SpeechGate()
                }
                skippingIgnoredDiscord = true
                continue
            }
            skippingIgnoredDiscord = false
            emit(discord.ingest(packet.samples, time: packet.time, source: .discord, remote: included, rms: packet.rms))
        }
        pendingDiscordAudio.removeFirst(consumed)
    }

    private func handleFrame(_ sample: CMSampleBuffer) {
        guard let attachment = (CMSampleBufferGetSampleAttachmentsArray(sample, createIfNecessary: false) as? [[SCStreamFrameInfo: Any]])?.first,
              let code = attachment[.status] as? Int else { return }
        let now = ProcessInfo.processInfo.systemUptime
        let hostTime = CMClockGetTime(CMClockGetHostTimeClock()).seconds
        let stamp = sample.presentationTimeStamp.seconds
        let frameTime = stamp.isFinite && abs(hostTime - stamp) < 2.25 ? stamp : hostTime
        if code == SCFrameStatus.idle.rawValue {
            if lastFrame > 0 {
                lastFrame = now
                if !scanningIndicators {
                    speakerTimeline.observe(.init(time: frameTime, indicators: indicators, manualNames: manualNames))
                }
                readLabelsIfNeeded(now: now)
            }
            return
        }
        guard (code == SCFrameStatus.complete.rawValue || code == SCFrameStatus.started.rawValue),
              let pixelBuffer = sample.imageBuffer else {
            lastFrame = 0
            lastImageBuffer = nil
            resetAutomaticAttribution()
            manualNames = []
            active = []
            speakerTimeline.observe(.init(time: frameTime, indicators: [], manualNames: []))
            return
        }
        let size = CGSize(width: CVPixelBufferGetWidth(pixelBuffer), height: CVPixelBufferGetHeight(pixelBuffer))
        if size != frameSize {
            resetAutomaticAttribution()
            frameSize = size
        }
        lastFrame = now
        lastImageBuffer = pixelBuffer
        manualNames = rings.activeNames(in: pixelBuffer)
        updateActiveSpeakers()
        scanIndicators(in: pixelBuffer, at: frameTime, now: now)

        if previewVisible, now - lastPreview >= 0.3 {
            lastPreview = now
            publishPreview(pixelBuffer)
        }
    }

    private func resetAutomaticAttribution() {
        frameGeneration += 1
        indicators = []
        labels = []
        lastIndicatorScan = -Double.infinity
        lastLabelRead = -Double.infinity
    }

    private func scanIndicators(in frame: CVPixelBuffer, at time: TimeInterval, now: TimeInterval) {
        guard !scanningIndicators, now - lastIndicatorScan >= 0.08 else { return }
        scanningIndicators = true
        lastIndicatorScan = now
        let generation = frameGeneration
        let retainedFrame = IndicatorFrame(buffer: frame)
        let manual = manualNames
        indicatorQueue.async {
            let found = DiscordSpeakingIndicator.find(in: retainedFrame.buffer)
            self.queue.async {
                self.scanningIndicators = false
                guard self.accepting, self.frameGeneration == generation else { return }
                self.indicators = found.filter { indicator in
                    let center = CGPoint(x: indicator.bounds.midX / self.frameSize.width,
                                         y: indicator.bounds.midY / self.frameSize.height)
                    return !self.manualRegions.contains { $0.rect.contains(center) }
                }
                self.speakerTimeline.observe(.init(time: time, indicators: self.indicators, manualNames: manual))
                self.updateActiveSpeakers()
                self.readLabelsIfNeeded(now: ProcessInfo.processInfo.systemUptime)
            }
        }
    }

    private func readLabelsIfNeeded(now: TimeInterval) {
        guard !readingLabels, !indicators.isEmpty, let buffer = lastImageBuffer else { return }
        let missingLabel = indicators.contains { $0.matchingLabel(in: labels) == nil }
        guard now - lastLabelRead >= (missingLabel ? 0.14 : 1.0) else { return }
        let frame = CIImage(cvPixelBuffer: buffer)
        guard let image = imageContext.createCGImage(frame, from: frame.extent) else { return }
        readingLabels = true
        lastLabelRead = now
        let generation = frameGeneration
        let visible = indicators
        labelQueue.async {
            let found = DiscordSpeakingIndicator.readNames(in: image, beside: visible)
            self.queue.async {
                self.readingLabels = false
                guard self.accepting, self.frameGeneration == generation else { return }
                // A fresh empty read must retire text from a previous layout.
                self.labels = found
                self.updateActiveSpeakers()
            }
        }
    }

    private func updateActiveSpeakers() {
        active = resolveNames(manualNames.union(indicators.compactMap { $0.matchingLabel(in: labels)?.name }))
    }

    private func publishPreview(_ buffer: CVPixelBuffer) {
        let frame = CIImage(cvPixelBuffer: buffer)
        if let image = imageContext.createCGImage(frame, from: frame.extent) { preview(image) }
    }

    private func startIdleTimer() {
        guard accepting else { return }
        let timer = DispatchSource.makeTimerSource(queue: queue)
        timer.schedule(deadline: .now() + 0.2, repeating: 0.2)
        timer.setEventHandler { [weak self] in self?.flushInactiveSources() }
        idleTimer = timer
        timer.resume()
    }

    private func flushInactiveSources() {
        guard let recordingTime = timeline.recordingTime(for: CMClockGetTime(CMClockGetHostTimeClock()).seconds) else { return }
        let now = ProcessInfo.processInfo.systemUptime
        processDiscordAudio(now: now)
        // Discord also lights our own ring when speaking into the microphone.
        let remoteSpeaking = now - micLastVoice >= 0.6 && now - lastFrame < 1.5 &&
            !ignoredSpeakers.includedNames(from: active).isEmpty
        if let data = call_notes_health_tick(health, recordingTime - hostStart,
                                             lastAudio[.microphone] != nil, microphoneOnly || now - lastFrame < 1.5,
                                             !microphoneOnly && remoteSpeaking, now - lastDiscordVoice < 0.8) {
            defer { call_notes_audio_text_free(data) }
            if let event = try? JSONDecoder().decode(RecordingIncident.self, from: Data(String(cString: data).utf8)) {
                incident(event)
            }
        }
        do { try recorder?.flush(hostTime: recordingTime) }
        catch { reportRecordingError(error) }
        if pendingDiscordAudio.isEmpty && now - (lastAudio[.discord] ?? now) > 0.65 {
            emit(discord.finish(.discord))
            level[.discord] = 0
            lastAudio[.discord] = nil
        }
        if now - (lastAudio[.microphone] ?? now) > 0.65 {
            emit(mic.finish(.microphone))
            level[.microphone] = 0
            lastAudio[.microphone] = nil
        }
        publishStatus(now: now)
    }

    private func reportRecordingError(_ error: Error) {
        if let time = timeline.recordingTime(for: CMClockGetTime(CMClockGetHostTimeClock()).seconds) {
            incident(RecordingIncident(offset: max(0, time - hostStart), reason: "Recording could not be saved"))
        }
        recorder?.discardIncomplete()
        recorder = nil
        recordingFailed(error)
    }

    private func publishStatus(now: TimeInterval) {
        guard now - lastLevels >= 0.15 else { return }
        lastLevels = now
        let micStatus: MicrophoneStatus
        if micError != nil {
            micStatus = .unreadable
        } else if lastAudio[.microphone] == nil {
            micStatus = now - (micLastBufferOrStart ?? now) > 2 ? .noBuffers : .waiting
        } else if let micZeroSince, now - micZeroSince > 5 {
            // A muted device can send valid all-zero PCM. Let the user retry
            // explicitly instead of repeatedly tearing down a healthy stream.
            micStatus = .silent
        } else {
            micStatus = now - micLastVoice < 0.6 ? .voice : .quiet
        }
        status(now - lastFrame < 1.5 ? active : [], now - lastFrame < 1.5 ? indicators.count : 0, level[.discord] ?? 0, level[.microphone] ?? 0, micStatus, micError)
    }
}

struct SpeakingRings {
    private var regions: [SpeakerRegion] = []
    private var baseline: [UUID: Int] = [:]

    mutating func setRegions(_ regions: [SpeakerRegion]) {
        self.regions = regions
        let ids = Set(regions.map(\.id))
        baseline = baseline.filter { ids.contains($0.key) }
    }

    mutating func activeNames(in buffer: CVPixelBuffer) -> Set<String> {
        guard !regions.isEmpty, CVPixelBufferLockBaseAddress(buffer, .readOnly) == kCVReturnSuccess else { return [] }
        defer { CVPixelBufferUnlockBaseAddress(buffer, .readOnly) }
        guard let pixels = CVPixelBufferGetBaseAddress(buffer)?.assumingMemoryBound(to: UInt8.self) else { return [] }
        let width = CVPixelBufferGetWidth(buffer)
        let height = CVPixelBufferGetHeight(buffer)
        let stride = CVPixelBufferGetBytesPerRow(buffer)
        var names = Set<String>()
        for region in regions {
            let rect = region.rect
            let left = max(0, Int(rect.minX * CGFloat(width)))
            let top = max(0, Int(rect.minY * CGFloat(height)))
            let right = min(width, Int(rect.maxX * CGFloat(width)))
            let bottom = min(height, Int(rect.maxY * CGFloat(height)))
            guard right - left >= 6, bottom - top >= 6 else { continue }
            let center = CGPoint(x: Double(left + right) / 2, y: Double(top + bottom) / 2)
            let radiusX = Double(right - left) / 2
            let radiusY = Double(bottom - top) / 2
            var count = 0
            for y in top..<bottom {
                let dy = (Double(y) - center.y) / radiusY
                for x in left..<right {
                    let dx = (Double(x) - center.x) / radiusX
                    guard dx * dx + dy * dy > 0.47 else { continue }
                    let pixel = pixels.advanced(by: y * stride + x * 4)
                    let (blue, green, red) = (Int(pixel[0]), Int(pixel[1]), Int(pixel[2]))
                    if green > 110, green - red > 40, green - blue > 18 { count += 1 }
                }
            }
            // Register the avatar while the participant is quiet so static green pixels count as background.
            let quiet = min(baseline[region.id] ?? count, count)
            baseline[region.id] = quiet
            let threshold = max(5, (right - left) * (bottom - top) / 40)
            if count - quiet >= threshold { names.insert(region.name) }
        }
        return names
    }
}
