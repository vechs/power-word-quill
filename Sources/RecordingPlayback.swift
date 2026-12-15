import AVFoundation
import SwiftUI

@MainActor
final class RecordingPlayback: ObservableObject {
    @Published private(set) var player: AVAudioPlayer?
    @Published private(set) var error: String?

    func load(_ recording: TranscriptRecording?) {
        guard let recording else {
            player?.stop()
            player = nil
            error = nil
            return
        }
        guard player?.url != recording.url else { return }
        player?.stop()
        do {
            player = try AVAudioPlayer(contentsOf: recording.url)
            error = nil
        } catch {
            player = nil
            self.error = "Could not play this recording. \(error.localizedDescription)"
        }
    }

    func play(from seconds: TimeInterval? = nil) {
        guard let player else { return }
        if let seconds { seek(to: seconds) }
        if abs(player.currentTime - player.duration) < 0.05 { player.currentTime = 0 }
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
        if let error = playback.error {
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
