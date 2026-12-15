import AVFoundation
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
            if loading { requestedPlay = seconds ?? 0 }
            return
        }
        requestedPlay = nil
        if let seconds { seek(to: seconds) }
        else if abs(player.currentTime - player.duration) < 0.05 { player.currentTime = 0 }
        if !player.play() { error = "Could not start audio playback." }
        objectWillChange.send()
    }

    func pause() {
        player?.pause()
        objectWillChange.send()
    }

    func seek(to seconds: TimeInterval) {
        guard let player else { return }
        player.currentTime = min(max(seconds, 0), player.duration)
        objectWillChange.send()
    }
}

struct RecordingControls: View {
    @ObservedObject var playback: RecordingPlayback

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
