import SwiftUI

struct SessionMergeSheet: View {
    @ObservedObject var call: CallSession
    let sessions: [TranscriptSession]
    let completed: (UUID) -> Void
    @Environment(\.dismiss) private var dismiss
    @ViewState private var name = ""
    @ViewState private var selected: Set<UUID> = []
    @ViewState private var mergeAudio = false
    @ViewState private var failure: String?
    @FocusState private var editingName: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Merge Sessions").font(.system(size: 25, design: .serif))
            VStack(alignment: .leading, spacing: 5) {
                Text("Merged session name (required)").font(.callout.weight(.medium))
                TextField("Enter a name", text: $name)
                    .textFieldStyle(.roundedBorder)
                    .accessibilityLabel("Merged session name")
                    .focused($editingName)
            }
            Text("\(selected.count) selected · Choose at least 2 sessions")
                .font(.caption).foregroundStyle(.secondary)
            List(sessions) { session in
                let included = selected.contains(session.id)
                Button {
                    if included { selected.remove(session.id) }
                    else { selected.insert(session.id) }
                } label: {
                    HStack {
                        Image(systemName: included ? "checkmark.square.fill" : "square")
                            .foregroundStyle(included ? Color.accentColor : .secondary)
                        VStack(alignment: .leading) {
                            Text(session.displayName)
                            if session.name != nil {
                                Text(session.lastTranscribed.formatted(date: .abbreviated, time: .shortened))
                                    .font(.caption).foregroundStyle(.secondary)
                            }
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityValue(included ? "Included" : "Excluded")
            }
            Toggle("Merge audio into one \(call.recordingCodec.label) file", isOn: $mergeAudio)
            if let failure {
                Label(failure, systemImage: "exclamationmark.circle")
                    .font(.callout).foregroundStyle(.secondary).textSelection(.enabled)
            }
            HStack {
                if call.mergingSessions { ProgressView("Merging sessions…").controlSize(.small) }
                Spacer()
                Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction).disabled(call.mergingSessions)
                Button("Merge", action: merge)
                    .keyboardShortcut(.defaultAction)
                    .disabled(call.mergingSessions)
            }
        }
        .padding(22)
        .frame(width: 480, height: 450)
        .onAppear { editingName = true }
        .onChange(of: name) { _, _ in failure = nil }
        .onChange(of: selected) { _, _ in failure = nil }
        .interactiveDismissDisabled(call.mergingSessions)
    }

    private func merge() {
        let name = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !name.isEmpty else {
            failure = "Enter a name for the merged session."
            editingName = true
            return
        }
        guard selected.count >= 2 else {
            failure = "Choose at least two sessions to merge."
            return
        }
        failure = nil
        Task {
            do {
                let id = try await call.mergeSessions(selected, name: name, mergeAudio: mergeAudio)
                completed(id)
                dismiss()
            } catch { failure = error.localizedDescription }
        }
    }
}
