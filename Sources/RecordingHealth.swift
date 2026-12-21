import SwiftUI

struct RecordingIncident: Codable, Sendable {
    let offset: TimeInterval
    let reason: String

    private static func file(_ folder: URL, _ id: UUID) -> URL {
        folder.appendingPathComponent(id.uuidString + ".session", isDirectory: true)
            .appendingPathComponent("capture-health.jsonl")
    }

    func save(_ folder: URL, _ id: UUID) throws {
        var data = try JSONEncoder().encode(self)
        data.append(10)
        try RustTranscriptStorage.append(data, to: Self.file(folder, id), journal: true)
    }

    static func read(_ folder: URL, _ id: UUID) throws -> [Self] {
        try RustTranscriptStorage.readCompleteLines(of: file(folder, id))
            .map { try JSONDecoder().decode(Self.self, from: $0) }
            .sorted { $0.offset < $1.offset }
    }
}

struct RecordingHealthSheet: View {
    @ObservedObject var call: CallSession
    let session: UUID
    let play: (TranscriptRecording, TimeInterval) -> Void
    @Environment(\.dismiss) private var dismiss
    @ViewState private var events: [RecordingIncident] = []
    @ViewState private var error: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("Recording health").font(.title2)
                Spacer()
                Button("Close") { dismiss() }.keyboardShortcut(.cancelAction)
            }
            if session == call.sessionID {
                Text(call.capturePaused ? "Recording paused" : "Monitoring capture · " + call.micStatus.rawValue)
            }
            Text("Possible gaps include noise mistaken for speech. Play a saved recording from just before a marker to check it.")
                .font(.callout).foregroundStyle(.secondary)
            if let error { Text(error).foregroundStyle(.red) }
            if events.isEmpty && error == nil {
                Text("No incidents recorded for this session.").foregroundStyle(.secondary)
            }
            List(Array(events.enumerated()), id: \.offset) { _, event in
                HStack {
                    Button(String(format: "%02d:%02d", Int(event.offset) / 60, Int(event.offset) % 60), systemImage: "play.circle") {
                        if let recording = call.recordings[session] {
                            dismiss()
                            play(recording, max(0, event.offset - 1))
                        }
                    }
                    .buttonStyle(.borderless).monospacedDigit().disabled(call.recordings[session] == nil)
                    Text(event.reason)
                }
            }
        }
        .padding(20).frame(width: 570, height: 390)
        .task(id: call.healthCount) {
            guard let folder = call.campaignDirectory?.appendingPathComponent(".callnotes") else { return }
            let session = session
            do {
                let loaded = try await Task.detached(priority: .utility) {
                    try RecordingIncident.read(folder, session)
                }.value
                if !Task.isCancelled { events = loaded }
            } catch { self.error = error.localizedDescription }
        }
    }
}
