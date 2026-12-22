import AVFoundation
import Combine
import SwiftUI

@MainActor
final class RecordingPlayback: ObservableObject {
    @Published private(set) var player: AVAudioPlayer?
    @Published private(set) var error: String?
    // The microphone is the lead player when both clock-aligned tracks exist.
    // A legacy recording uses the original, single mixed player.
    private var discord: AVAudioPlayer?
    var separated: Bool { discord != nil }
    @Published var microphoneGain: Float = 0.7 { didSet { applyLevels() } }
    @Published var discordGain: Float = 0.7 { didSet { applyLevels() } }
    @Published var microphoneMuted = false { didSet { applyLevels() } }
    @Published var discordMuted = false { didSet { applyLevels() } }

    private func applyLevels() {
        guard let discord else { return }
        player?.volume = microphoneMuted ? 0 : microphoneGain
        discord.volume = discordMuted ? 0 : discordGain
    }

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
            let resume = player.isPlaying
            pause()
            player.currentDevice = uid
            discord?.currentDevice = uid
            error = nil
            if resume { play(on: uid) }
        }
    }

    func load(_ recording: TranscriptRecording?) {
        guard source != recording?.url else { return }
        source = recording?.url
        let generation = UUID()
        self.generation = generation
        player?.stop()
        discord?.stop()
        discord = nil
        player = nil
        error = nil
        loading = false
        requestedPlay = nil
        requestedSeek = nil
        if let temporary { try? FileManager.default.removeItem(at: temporary) }
        temporary = nil
        guard let recording else { return }
        let base = recording.url.deletingPathExtension()
        if let mic = try? AVAudioPlayer(contentsOf: base.appendingPathExtension("microphone.wav")),
           let remote = try? AVAudioPlayer(contentsOf: base.appendingPathExtension("discord.wav")),
           mic.duration > 0, mic.duration == remote.duration {
            discord = remote
            player = mic
            applyLevels()
            return
        }
        if let playable = try? AVAudioPlayer(contentsOf: recording.url) {
            player = playable
            return
        }
        loading = true
        let converted = FileManager.default.temporaryDirectory
            .appendingPathComponent("PowerWordQuill-" + UUID().uuidString + ".wav")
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

    func play(from seconds: TimeInterval? = nil, on output: String? = nil) {
        guard let player else {
            if loading { requestedPlay = seconds ?? requestedSeek ?? 0 }
            return
        }
        requestedPlay = nil
        if separated { player.pause(); discord?.pause() }
        if let seconds { player.currentTime = min(max(seconds, 0), player.duration) }
        else if abs(player.currentTime - player.duration) < 0.05 { player.currentTime = 0 }
        guard let uid = output ?? AudioDevices.shared.currentOutput else {
            error = "Reconnect the playback device or choose another output in Settings."
            return
        }
        if player.currentDevice != uid { player.currentDevice = uid }
        error = nil
        if let discord {
            if discord.currentDevice != uid { discord.currentDevice = uid }
            discord.currentTime = player.currentTime
            player.prepareToPlay()
            discord.prepareToPlay()
            let start = player.deviceCurrentTime + 0.05
            if !player.play(atTime: start) || !discord.play(atTime: start) {
                pause()
                error = "Could not start both audio tracks."
            }
        } else if !player.play() { error = "Could not start audio playback." }
        objectWillChange.send()
    }

    func pause() {
        requestedPlay = nil
        player?.pause()
        discord?.pause()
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
        let resume = separated && player.isPlaying
        if resume { pause() }
        player.currentTime = min(max(seconds, 0), player.duration)
        discord?.currentTime = player.currentTime
        if resume { play() }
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
            if playback.separated {
                HStack(spacing: 18) {
                    level("Mic", gain: $playback.microphoneGain, muted: $playback.microphoneMuted)
                    level("Discord", gain: $playback.discordGain, muted: $playback.discordMuted)
                }
                .controlSize(.small)
            }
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

    private func level(_ name: String, gain: Binding<Float>, muted: Binding<Bool>) -> some View {
        HStack(spacing: 6) {
            Button(name, systemImage: muted.wrappedValue ? "speaker.slash.fill" : "speaker.wave.2") {
                muted.wrappedValue.toggle()
            }
            .buttonStyle(.borderless)
            .help((muted.wrappedValue ? "Unmute " : "Mute ") + name)
            Slider(value: gain, in: 0...1).accessibilityLabel(name + " playback volume")
            Text(muted.wrappedValue ? "Muted" : gain.wrappedValue.formatted(.percent.precision(.fractionLength(0))))
                .font(.caption.monospacedDigit()).frame(width: 42)
        }
    }

    private func clock(_ time: TimeInterval) -> String {
        let seconds = max(0, Int(time))
        return seconds >= 3600
            ? String(format: "%d:%02d:%02d", seconds / 3600, seconds / 60 % 60, seconds % 60)
            : String(format: "%d:%02d", seconds / 60, seconds % 60)
    }
}
