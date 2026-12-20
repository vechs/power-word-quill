import AVFoundation
import Combine
import SwiftUI

@MainActor
final class RecordingPlayback: ObservableObject {
    @Published private(set) var player: AVAudioPlayer?
    @Published private(set) var error: String?

    @Published private(set) var loading = false
    private var source: URL?
    private var generation = UUID()
    private var temporary: URL?
    private var requestedPlay: TimeInterval?
    private var requestedSeek: TimeInterval?
    private var outputRoute: AnyCancellable?
    var position: TimeInterval? { player?.currentTime ?? requestedSeek ?? requestedPlay }
    var isPlaying: Bool { player?.isPlaying == true || requestedPlay != nil }

    init() {
        outputRoute = AudioDevices.shared.$currentOutput.removeDuplicates().sink { [weak self] uid in
            guard let self, let player else { return }
            guard let uid else { pause(); return }
            player.currentDevice = uid
            error = nil
        }
    }

    func load(_ recording: TranscriptRecording?) {
        guard source != recording?.url else { return }
        source = recording?.url
        let generation = UUID()
        self.generation = generation
        player?.stop()
        player = nil
        error = nil
        loading = false
        requestedPlay = nil
        requestedSeek = nil
        if let temporary { try? FileManager.default.removeItem(at: temporary) }
        temporary = nil
        guard let recording else { return }
        if let playable = try? AVAudioPlayer(contentsOf: recording.url) {
            player = playable
            return
        }
        loading = true
        let converted = FileManager.default.temporaryDirectory
            .appendingPathComponent("CallNotes-" + UUID().uuidString + ".wav")
        Task {
            do {
                try await Task.detached(priority: .utility) {
                    try RecordingConversion.transcode(recording.url, to: converted, codec: .wav)
                }.value
                guard self.generation == generation else {
                    try? FileManager.default.removeItem(at: converted)
                    return
                }
                temporary = converted
                player = try AVAudioPlayer(contentsOf: converted)
                if let requestedSeek { seek(to: requestedSeek) }
                if let requestedPlay { play(from: requestedPlay) }
            } catch {
                try? FileManager.default.removeItem(at: converted)
                guard self.generation == generation else { return }
                self.error = "Could not play this recording. \(error.localizedDescription)"
            }
            loading = false
        }
    }

    func play(from seconds: TimeInterval? = nil) {
        guard let player else {
            if loading { requestedPlay = seconds ?? requestedSeek ?? 0 }
            return
        }
        requestedPlay = nil
        if let seconds { seek(to: seconds) }
        else if abs(player.currentTime - player.duration) < 0.05 { player.currentTime = 0 }
        guard let uid = AudioDevices.shared.currentOutput else {
            error = "Reconnect the playback device or choose another output in Settings."
            return
        }
        if player.currentDevice != uid { player.currentDevice = uid }
        error = nil
        if !player.play() { error = "Could not start audio playback." }
        objectWillChange.send()
    }

    func pause() {
        requestedPlay = nil
        player?.pause()
        objectWillChange.send()
    }

    func seek(to seconds: TimeInterval) {
        guard let player else {
            if loading {
                requestedSeek = seconds
                if requestedPlay != nil { requestedPlay = seconds }
            }
            return
        }
        player.currentTime = min(max(seconds, 0), player.duration)
        requestedSeek = nil
        objectWillChange.send()
    }

    func toggle() {
        if isPlaying { pause() } else { play() }
    }

    func skip(_ seconds: TimeInterval) {
        if let position { seek(to: position + seconds) }
    }
}

struct PlaybackShortcuts: NSViewRepresentable {
    let playback: RecordingPlayback
    let forward: Int
    let backward: Int
    let adjacent: (Int) -> Void
    var allowNavigationWithoutAudio = false
    var audioAvailable = true

    func makeNSView(context: Context) -> MonitorView { MonitorView() }

    func updateNSView(_ view: MonitorView, context: Context) {
        view.handle = { event in
            let modifiers = event.modifierFlags.intersection([.shift, .command, .control, .option])
            guard (audioAvailable && (playback.player != nil || playback.loading)) ||
                    (allowNavigationWithoutAudio && modifiers == .shift) else { return false }
            switch (event.keyCode, modifiers) {
            case (49, []) where !event.isARepeat: playback.toggle()
            case (49, []): break
            case (123, []): playback.skip(-Double(backward))
            case (124, []): playback.skip(Double(forward))
            case (123, .shift), (126, .shift): adjacent(-1)
            case (124, .shift), (125, .shift): adjacent(1)
            default: return false
            }
            return true
        }
    }

    static func dismantleNSView(_ view: MonitorView, coordinator: ()) { view.removeMonitor() }

    final class MonitorView: NSView {
        var handle: ((NSEvent) -> Bool)?
        private var monitor: Any?

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            removeMonitor()
            guard window != nil else { return }
            monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
                guard let self, let window, event.window === window, window.attachedSheet == nil,
                      !(window.firstResponder is NSTextField),
                      (window.firstResponder as? NSTextView)?.isEditable != true else { return event }
                return handle?(event) == true ? nil : event
            }
        }

        func removeMonitor() {
            if let monitor { NSEvent.removeMonitor(monitor) }
            monitor = nil
        }
    }
}

struct RecordingControls: View {
    @ObservedObject var playback: RecordingPlayback
    let jump: (TimeInterval) -> Void

    var body: some View {
        if playback.loading {
            ProgressView("Preparing recording…").controlSize(.small)
        } else if let error = playback.error {
            Label(error, systemImage: "exclamationmark.circle").font(.caption)
        } else if let player = playback.player, player.duration > 0 {
            TimelineView(.periodic(from: .now, by: 0.2)) { _ in
                HStack(spacing: 10) {
                    Button(player.isPlaying ? "Pause recording" : "Play recording",
                           systemImage: player.isPlaying ? "pause.fill" : "play.fill") {
                        if player.isPlaying { playback.pause() }
                        else { playback.play() }
                    }
                    .labelStyle(.iconOnly).buttonStyle(.borderless)
                    Text("Recording").font(.caption)
                    Text(clock(player.currentTime)).font(.system(.caption, design: .monospaced))
                    Slider(value: Binding(get: { player.currentTime }, set: { playback.seek(to: $0) }),
                           in: 0...player.duration)
                    .accessibilityLabel("Recording position")
                    Text(clock(player.duration)).font(.system(.caption, design: .monospaced))
                    Button("Jump to playback position", systemImage: "point.topleft.down.to.point.bottomright.curvepath") {
                        jump(player.currentTime)
                    }
                    .labelStyle(.iconOnly).buttonStyle(.borderless)
                    .help("Go to the transcript at the current recording position")
                }
            }
        }
    }

    private func clock(_ time: TimeInterval) -> String {
        let seconds = max(0, Int(time))
        return seconds >= 3600
            ? String(format: "%d:%02d:%02d", seconds / 3600, seconds / 60 % 60, seconds % 60)
            : String(format: "%d:%02d", seconds / 60, seconds % 60)
    }
}
