// ScreenCaptureKit must receive the picker-supplied filter in the same
// application that presented it. No screen selection is stored or recreated.
import AppKit
import ScreenCaptureKit

enum AppError: LocalizedError {
    case message(String)
    var errorDescription: String? {
        switch self { case let .message(text): return text }
    }
}

// The Rust callback copies borrowed bytes before returning. IDs, never raw
// owner pointers, distinguish late callbacks from subsequent shares/recordings.
typealias CaptureCallback = @convention(c) (UInt64, UInt64, Int32, UnsafeRawPointer?, Int) -> Void
private enum Event: Int32 {
    case window = 1, application, frame, pcm, audioReady, ended, error
}

private struct Output {
    let id: UInt64
    let callback: CaptureCallback
    func send(_ event: Event, _ subscription: UInt64 = 0) {
        callback(id, subscription, event.rawValue, nil, 0)
    }
    func fail(_ message: String, _ subscription: UInt64 = 0) {
        Array(message.utf8).withUnsafeBytes {
            callback(id, subscription, Event.error.rawValue, $0.baseAddress, $0.count)
        }
    }
}

private final class AudioSink: NSObject, SCStreamOutput {
    let output: Output
    let subscription: UInt64
    private var converter = AudioNormalizer()

    init(_ output: Output, _ subscription: UInt64) {
        self.output = output
        self.subscription = subscription
    }

    func stream(_ stream: SCStream, didOutputSampleBuffer sample: CMSampleBuffer, of type: SCStreamOutputType) {
        guard type == .audio else { return }
        do {
            try converter.samples(from: sample).withUnsafeBytes {
                output.callback(output.id, subscription, Event.pcm.rawValue, $0.baseAddress, $0.count)
            }
        } catch {
            output.fail(error.localizedDescription, subscription)
        }
    }
}

private final class VideoSink: NSObject, SCStreamOutput, SCStreamDelegate {
    let output: Output
    let width: Int
    let height: Int
    private var rgb: Data

    init(_ output: Output, _ width: Int, _ height: Int) {
        self.output = output
        self.width = width
        self.height = height
        self.rgb = Data(count: width * height * 3)
    }

    func stream(_ stream: SCStream, didStopWithError error: Error) {
        let id = output.id
        let reason = error.localizedDescription
        Task { @MainActor in
            guard let session = CaptureSession.active, session.output.id == id else { return }
            session.finish(reason)
        }
    }

    func stream(_ stream: SCStream, didOutputSampleBuffer sample: CMSampleBuffer, of type: SCStreamOutputType) {
        guard type == .screen, let frame = sample.imageBuffer,
              CVPixelBufferGetWidth(frame) == width, CVPixelBufferGetHeight(frame) == height,
              CVPixelBufferGetPixelFormatType(frame) == kCVPixelFormatType_32BGRA,
              CVPixelBufferLockBaseAddress(frame, .readOnly) == kCVReturnSuccess else { return }
        defer { CVPixelBufferUnlockBaseAddress(frame, .readOnly) }
        guard let data = CVPixelBufferGetBaseAddress(frame) else { return }
        let stride = CVPixelBufferGetBytesPerRow(frame)
        rgb.withUnsafeMutableBytes { (raw: UnsafeMutableRawBufferPointer) in
            let dst = raw.bindMemory(to: UInt8.self)
            let src = data.assumingMemoryBound(to: UInt8.self)
            for y in 0..<height {
                for x in 0..<width {
                    let i = y * stride + 4 * x, j = 3 * (y * width + x)
                    dst[j] = src[i+2]
                    dst[j+1] = src[i+1]
                    dst[j+2] = src[i]
                }
            }
            output.callback(output.id, 0, Event.frame.rawValue, raw.baseAddress, raw.count)
        }
    }
}

@MainActor
private final class CaptureSession {
    static var active: CaptureSession?
    let output: Output
    let picker = DiscordSourcePicker()
    let video: VideoSink
    let audioQueue = DispatchQueue(label: "PowerWordQuill.discord.audio")
    private var stream: SCStream?
    private var audio: AudioSink?
    private var audioChange: Task<Void, Never>?

    init(_ output: Output, _ width: Int, _ height: Int) {
        self.output = output
        video = VideoSink(output, width, height)
    }

    private func configuration(audio: Bool) -> SCStreamConfiguration {
        let config = SCStreamConfiguration()
        config.width = video.width
        config.height = video.height
        config.queueDepth = 3
        config.showsCursor = false
        config.ignoreShadowsSingleWindow = true
        config.preservesAspectRatio = true
        config.pixelFormat = kCVPixelFormatType_32BGRA
        config.minimumFrameInterval = CMTime(value: 1, timescale: 5)
        config.capturesAudio = audio
        config.excludesCurrentProcessAudio = true
        config.sampleRate = 48_000
        config.channelCount = 1
        return config
    }

    private func selection() async throws -> SCContentFilter? {
        if #available(macOS 15.2, *) {
            guard let filter = try await picker.choose(allowDisplay: false) else { return nil }
            return try await DiscordCaptureSource.resolve(filter, pickerOnly: true).filter
        }
        // 15.0–15.1 cannot inspect the picker selection to verify Discord.
        // Only the explicitly labelled Find Discord action reaches this code.
        guard CGPreflightScreenCaptureAccess() || CGRequestScreenCaptureAccess() else {
            throw AppError.message("Find Discord needs Screen & System Audio Recording access on macOS 15.0–15.1.")
        }
        let content = try await SCShareableContent.excludingDesktopWindows(true, onScreenWindowsOnly: true)
        guard let window = content.windows.filter(DiscordCaptureSource.isCallWindow).max(by: {
            $0.frame.width * $0.frame.height < $1.frame.width * $1.frame.height
        }) else { throw AppError.message("Open or restore the Discord desktop window.") }
        return SCContentFilter(desktopIndependentWindow: window)
    }

    func begin() async {
        do {
            guard CGMainDisplayID() != 0 else { throw AppError.message("Connect a display to share Discord.") }
            guard let filter = try await selection() else { finish(); return }
            guard Self.active === self else { return }
            let capture = SCStream(filter: filter, configuration: configuration(audio: false), delegate: video)
            try capture.addStreamOutput(video, type: .screen,
                                        sampleHandlerQueue: DispatchQueue(label: "PowerWordQuill.discord.video"))
            stream = capture
            try await capture.startCapture()
            guard Self.active === self else { try? await capture.stopCapture(); return }
            output.send(filter.style == .application ? .application : .window)
        } catch { finish(error.localizedDescription) }
    }

    // Serialize configuration changes across fast pause/resume and stop/start.
    // Each recording subscription has a fresh converter and generation.
    func setAudio(_ subscription: UInt64) {
        let previous = audioChange
        audioChange = Task { @MainActor [weak self] in
            await previous?.value
            guard let self, Self.active === self, let stream = self.stream else { return }
            do {
                if let audio = self.audio {
                    try stream.removeStreamOutput(audio, type: .audio)
                    self.audio = nil
                }
                if subscription != 0 {
                    let sink = AudioSink(self.output, subscription)
                    try stream.addStreamOutput(sink, type: .audio, sampleHandlerQueue: audioQueue)
                    self.audio = sink
                }
                try await stream.updateConfiguration(self.configuration(audio: subscription != 0))
                if subscription != 0 { self.output.send(.audioReady, subscription) }
            } catch { self.finish("Discord audio configuration failed. " + error.localizedDescription) }
        }
    }

    func finish(_ error: String? = nil) {
        guard Self.active === self else { return }
        Self.active = nil
        picker.cancel()
        SCContentSharingPicker.shared.isActive = false
        if let stream {
            self.stream = nil
            Task { try? await stream.stopCapture() }
        }
        if let error { output.fail(error) } else { output.send(.ended) }
    }
}

@_cdecl("pwq_has_picker")
func hasPicker() -> Bool {
    if #available(macOS 15.2, *) { return true }
    return false
}

@_cdecl("pwq_choose_discord")
func chooseDiscord(_ id: UInt64, _ width: Int, _ height: Int, _ callback: @escaping CaptureCallback) {
    DispatchQueue.main.async {
        let output = Output(id: id, callback: callback)
        guard CaptureSession.active == nil else { output.fail("Already sharing Discord."); return }
        let session = CaptureSession(output, width, height)
        CaptureSession.active = session
        Task { @MainActor in await session.begin() }
    }
}

@_cdecl("pwq_stop_discord")
func stopDiscord(_ id: UInt64) {
    DispatchQueue.main.async {
        guard let session = CaptureSession.active, session.output.id == id else { return }
        session.finish()
    }
}

@_cdecl("pwq_discord_audio")
func discordAudio(_ id: UInt64, _ subscription: UInt64) {
    DispatchQueue.main.async {
        guard let session = CaptureSession.active, session.output.id == id else { return }
        session.setAudio(subscription)
    }
}
