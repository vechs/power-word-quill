import SwiftUI

struct TranscriptVersion: Decodable, Identifiable {
    let seq: Int
    let time: Date
    let text: String
    let speaker: String
    let actor: String?
    let merged_refs: [Int]
    let merged_duration_ms: Int?
    let source: String
    let batch: UUID?
    var id: Int { seq }

    func matches(_ other: TranscriptVersion) -> Bool {
        speaker == other.speaker && actor == other.actor && text == other.text && merged_refs == other.merged_refs
    }
}

struct RevisionSheet: View {
    @ObservedObject var call: CallSession
    let line: TranscriptLine
    @Environment(\.dismiss) private var dismiss
    @ViewState private var versions: [TranscriptVersion] = []
    @ViewState private var error: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("Revision History").font(.title2)
                Spacer()
                if versions.count > 1, let current = versions.last {
                    if let batch = current.batch {
                        Button(current.source == "Undo group" ? "Redo group" : "Undo group") {
                            do {
                                try call.undoGroup(batch, session: line.session, redo: current.source == "Undo group")
                                error = nil
                                load()
                            } catch { self.error = error.localizedDescription }
                        }.help("Reverse this speaker or actor change for all affected entries in this session")
                    }
                    let action = current.source.hasPrefix("Undo #") ? "Redo" : "Undo"
                    Button(action) {
                        restore(versions[versions.count - 2], current, action: action)
                    }
                }
                Button("Close") { dismiss() }.keyboardShortcut(.cancelAction)
            }
            Text("Restoring appends a correction. Earlier versions and recording positions are preserved.")
                .font(.caption).foregroundStyle(.secondary)
            if let error { Text(error).foregroundStyle(.red) }
            if let current = versions.last {
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 10) {
                        ForEach(versions.reversed()) { version in
                            HStack {
                                Text("#\(version.seq) · \(version.source)").font(.headline)
                                Text(version.time.formatted()).font(.caption).foregroundStyle(.secondary)
                                Spacer()
                                if version.seq == current.seq { Text("Current").foregroundStyle(.secondary) }
                                else if !version.matches(current) {
                                    Button("Restore") { restore(version, current) }
                                }
                            }
                            Text([version.speaker, version.actor].compactMap { $0 }.joined(separator: " · ")).bold()
                            Text(version.text).textSelection(.enabled)
                            Divider()
                        }
                    }
                }
            } else {
                Text("No recorded revisions for this entry.")
                Spacer()
            }
        }
        .padding(20).frame(width: 570, height: 420)
        .onAppear { load() }
    }

    private func load() {
        do { versions = try call.revisionHistory(line) }
        catch { self.error = error.localizedDescription }
    }

    private func restore(_ target: TranscriptVersion, _ current: TranscriptVersion, action: String = "Restore") {
        do {
            try call.restoreVersion(target, for: line, current: current, action: action)
            error = nil
            load()
        } catch { self.error = error.localizedDescription }
    }
}
