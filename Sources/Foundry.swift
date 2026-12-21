import AppKit
import SwiftUI

/// The relay returns only public display data. "token" here is the name on
/// the tabletop, unrelated to the bearer credential in FoundryRegistration.
struct FoundryEvent: Codable, Sendable, Equatable {
    let id: String
    let kind: String
    let user: String
    let token: String?
    let text: String
    let total: Int32?

    var isMarker: Bool { ["encounter_start", "encounter_end", "round", "turn"].contains(kind) }

    var label: String {
        switch kind {
        case "hero_point": "Hero Point reroll"
        case "encounter_start", "encounter_end": "Encounter"
        default: kind.capitalized
        }
    }

    func line(session: UUID, start: Date, received: Date, timeline: CaptureTimeline) -> TranscriptLine? {
        guard received >= start, let time = timeline.recordingTime(for: received.timeIntervalSinceReferenceDate) else {
            return nil
        }
        return TranscriptLine(id: UUID(), session: session, sessionStart: start, time: received,
                              speaker: user, source: .foundry, text: text, actor: token,
                              recordingOffset: max(0, time - start.timeIntervalSinceReferenceDate), foundry: self)
    }
}

struct FoundryRegistration: Codable, Sendable, Equatable {
    let url: String
    let secret: String
    var excluded: [String]? = nil

    static func generate() throws -> String {
        try RustTranscriptStorage.value("foundry", ["input": ["action": "generate"]])
    }

    func validate() throws {
        let _: Bool? = try RustTranscriptStorage.optionalValue("foundry", ["input": [
            "action": "validate", "config": try RustTranscriptStorage.encoded(self)
        ]])
    }

    static func load(from folder: URL) throws -> Self? {
        try RustTranscriptStorage.optionalValue("foundry", ["input": ["action": "load", "folder": folder.path]])
    }

    static func save(_ config: Self?, to folder: URL) throws {
        let _: Bool? = try RustTranscriptStorage.optionalValue("foundry", ["input": [
            "action": "save", "folder": folder.path, "config": try RustTranscriptStorage.encoded(config)
        ]])
    }
}

struct FoundryStream {
    let folder: URL
    let session: UUID

    enum State: String, Decodable { case connecting, reconnecting, connected, disconnected, error }

    struct Receipt: Decodable {
        let event: FoundryEvent
        let received: Date?
        private enum CodingKeys: String, CodingKey { case received }

        init(from decoder: Decoder) throws {
            event = try FoundryEvent(from: decoder)
            received = try decoder.container(keyedBy: CodingKeys.self).decodeIfPresent(Date.self, forKey: .received)
        }
    }

    struct Batch: Decodable {
        let state: State
        let error: String?
        let events: [Receipt]
    }

    private func fields(_ action: String) -> [String: Any] {
        ["input": ["action": action, "folder": folder.path, "session": session.uuidString]]
    }

    func connect() throws {
        let _: Bool? = try RustTranscriptStorage.optionalValue("foundry", fields("connect"))
    }

    func disconnect() throws {
        let _: Bool? = try RustTranscriptStorage.optionalValue("foundry", fields("disconnect"))
    }

    func drain() throws -> Batch {
        try RustTranscriptStorage.value("foundry", fields("drain"))
    }
}

struct FoundryRegistrationSheet: View {
    @Environment(\.dismiss) private var dismiss
    @Binding var registration: FoundryRegistration?
    @ViewState private var url = ""
    @ViewState private var secret = ""
    @ViewState private var copied = false
    @ViewState private var failure: String?
    @ViewState private var excluded = Set<String>()

    private static let categories = [
        ("chat", "Chat"), ("roll", "Other rolls"), ("hero_point", "Hero Points"),
        ("attack", "Attacks"), ("damage", "Damage"), ("healing", "Healing"),
        ("spell", "Spells"), ("check", "Checks"), ("save", "Saves"),
        ("action", "Actions"), ("initiative", "Initiative"), ("encounter", "Encounters"),
    ]

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Register FoundryVTT").font(.system(size: 24, design: .serif))
            Text("Relay URL").font(.headline)
            TextField("https://relay.example.org", text: $url)
                .textFieldStyle(.roundedBorder)
            Text("Player token").font(.headline)
            HStack {
                Text(secret.isEmpty ? "No token" : "••••••••••••" + secret.suffix(6))
                    .font(.system(.body, design: .monospaced))
                Spacer()
                Button(copied ? "Copied" : "Copy token", systemImage: "doc.on.doc") {
                    let clipboard = NSPasteboard.general
                    clipboard.clearContents()
                    copied = clipboard.setString(secret, forType: .string)
                }.disabled(secret.isEmpty)
                Button("Regenerate", action: generate)
            }
            Text("Use a trusted relay. Paste this token in your player settings in the Foundry module. Save the campaign, then choose Connect Foundry during a recording.")
            Text("Regenerating or removing a token here does not revoke it in Foundry. Replace or clear the module’s player token too.")
                .font(.callout).foregroundStyle(.secondary)
            Divider()
            Text("Events to record").font(.headline)
            LazyVGrid(columns: Array(repeating: GridItem(.flexible(), alignment: .leading), count: 3), spacing: 8) {
                ForEach(Self.categories, id: \.0) { kind, name in
                    Toggle(name, isOn: Binding(
                        get: { !excluded.contains(kind) },
                        set: { enabled in
                            if enabled { excluded.remove(kind) } else { excluded.insert(kind) }
                        }
                    )).toggleStyle(.checkbox)
                }
            }
            Text("Only events shared by your Foundry module can be recorded. Encounters include start, end, rounds and visible player turns.")
                .font(.callout).foregroundStyle(.secondary)
            if let failure { Text(failure).foregroundStyle(.red) }
            HStack {
                if registration != nil {
                    Button("Remove registration", role: .destructive) { registration = nil; dismiss() }
                }
                Spacer()
                Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
                Button("Done") {
                    do {
                        let draft = FoundryRegistration(url: url.trimmingCharacters(in: .whitespacesAndNewlines),
                                                        secret: secret, excluded: excluded.isEmpty ? nil : excluded.sorted())
                        if let registration, draft.url != registration.url, draft.secret == registration.secret {
                            throw AppError.message("Regenerate the player token before changing the relay URL. This keeps the old token private.")
                        }
                        try draft.validate()
                        registration = draft
                        dismiss()
                    } catch { failure = error.localizedDescription }
                }.keyboardShortcut(.defaultAction).disabled(url.isEmpty || secret.isEmpty)
            }
        }
        .padding(22).frame(width: 465)
        .onAppear {
            if let registration {
                url = registration.url
                secret = registration.secret
                excluded = Set(registration.excluded ?? [])
            } else { generate() }
        }
    }

    private func generate() {
        do {
            secret = try FoundryRegistration.generate()
            copied = false
            failure = nil
        } catch { failure = error.localizedDescription }
    }
}

struct FoundryConnectionButton: View {
    @ObservedObject var call: CallSession

    var body: some View {
        switch call.foundryState {
        case .connecting:
            Button("Connecting…", systemImage: "xmark.circle", action: call.stopFoundry)
                .buttonStyle(.borderless).help("Cancel Foundry connection")
        case .reconnecting:
            Button("Cancel Foundry retry", systemImage: "xmark.circle", action: call.stopFoundry)
                .buttonStyle(.borderless).foregroundStyle(.orange)
                .help("Stop automatic reconnection for this recording")
        case .connected:
            Button(call.capturePaused ? "Foundry paused" : "Disconnect Foundry",
                   systemImage: "checkmark.circle.fill", action: call.stopFoundry)
                .buttonStyle(.borderless).foregroundStyle(.green).help("Disconnect Foundry")
        case .disconnected, .error:
            Button(call.foundryState == .error ? "Retry Foundry" : "Connect Foundry",
                   systemImage: "die.face.5", action: call.connectFoundry)
                .disabled(call.capturePaused)
                .help("Receive public Foundry events for this recording. The GM must be online.")
        }
    }
}

struct FoundryEventBadge: View {
    let event: FoundryEvent

    var body: some View {
        HStack(spacing: 7) {
            Label("Foundry · " + event.label, systemImage: event.isMarker ? "flag.fill" : event.kind == "chat" ? "bubble.left" : "die.face.5.fill")
                .font(.caption.weight(.bold))
                .padding(.horizontal, 7).padding(.vertical, 4)
                .background((event.isMarker ? Color.blue : .orange).opacity(0.18), in: Capsule())
            if !event.isMarker || event.kind == "turn" {
                Text(event.user).font(.system(size: 14, weight: .semibold))
            }
            if let token = event.token {
                Text("· " + token).foregroundStyle(.secondary)
            }
            if event.isMarker { Rectangle().fill(.blue.opacity(0.45)).frame(height: 1) }
        }
    }
}
