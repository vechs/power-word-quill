import SwiftUI

struct ReviewFinding: Codable, Identifiable, Sendable {
    let id: UUID
    let reasons: [String]
}

struct ReviewQueueSheet: View {
    @ObservedObject var call: CallSession
    let session: UUID?
    @ObservedObject var playback: RecordingPlayback
    let focus: (UUID, TranscriptRecording?) -> Void
    let jump: (TimeInterval) -> Void
    let showAssistant: () -> Void
    @EnvironmentObject private var ai: Assistant
    @ViewState private var submitted = false
    @ViewState private var findings: [ReviewFinding] = []
    @ViewState private var selected: UUID?
    @ViewState private var scrollRequest = UUID()
    @ViewState private var editing: TranscriptLine?
    @ViewState private var loading = false
    @ViewState private var error: String?
    @Environment(\.dismiss) private var dismiss

    private func line(_ id: UUID) -> TranscriptLine? { call.lines.first { $0.id == id } }

    var body: some View {
        let entries = Dictionary(uniqueKeysWithValues: call.lines.lazy.filter { !call.isEntryBinned($0) }.map { ($0.id, $0) })
        let items = findings.filter { entries[$0.id] != nil }
        let recording = selected.flatMap { entries[$0] }.flatMap(call.audio)?.recording
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                Text("Review Queue").font(.title2)
                Spacer()
                if loading { ProgressView().controlSize(.small) }
                Button("Refresh", systemImage: "arrow.clockwise") { Task { await refresh() } }
                    .labelStyle(.iconOnly).disabled(loading)
                QueueReviewButton(session: session, ids: items.map(\.id)) {
                    submitted = true
                    showAssistant()
                }
                .disabled(loading || error != nil || call.selectedCampaign == nil || call.emptyingBin)
                Button("Close") { dismiss() }.keyboardShortcut(.cancelAction)
            }
            Text("\(items.count) flagged \(items.count == 1 ? "entry" : "entries")")
                .font(.caption).foregroundStyle(.secondary)
            if ai.busy {
                HStack { AssistantActivity() }
            } else if submitted {
                HStack {
                    Text(ai.answer).font(.callout).textSelection(.enabled)
                    Spacer()
                    Button("View in Assistant") { showAssistant(); dismiss() }
                }
            }
            if let recording {
                RecordingControls(playback: playback) { position in
                    jump(position)
                    let matching = items.compactMap { item -> (UUID, TimeInterval)? in
                        guard let audio = entries[item.id].flatMap(call.audio), audio.recording.url == recording.url else { return nil }
                        return (item.id, audio.time)
                    }
                    let target = matching.filter { $0.1 <= position }.max { $0.1 < $1.1 }
                        ?? matching.min { $0.1 < $1.1 }
                    if let target {
                        selected = target.0
                        scrollRequest = UUID()
                    }
                }
            }
            if selected != nil {
                HStack(spacing: 12) {
                    Button("Previous entry", systemImage: "backward.end") { adjacent(-1) }
                    Button("−\(call.playbackBackward)s", systemImage: "gobackward") {
                        playback.skip(-Double(call.playbackBackward))
                    }.disabled(recording == nil || playback.player == nil)
                    Button("+\(call.playbackForward)s", systemImage: "goforward") {
                        playback.skip(Double(call.playbackForward))
                    }.disabled(recording == nil || playback.player == nil)
                    Button("Next entry", systemImage: "forward.end") { adjacent(1) }
                }
                .buttonStyle(.borderless)
            }
            if let error { Text(error).font(.callout).foregroundStyle(.red) }
            if items.isEmpty && !loading {
                ContentUnavailableView("No entries flagged for review", systemImage: "checkmark.circle")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ScrollViewReader { proxy in
                    ScrollView {
                        LazyVStack(alignment: .leading, spacing: 8) {
                            ForEach(items) { finding in
                                if let entry = entries[finding.id] {
                                    row(entry, finding: finding).id(entry.id)
                                }
                            }
                        }
                    }
                    .onChange(of: scrollRequest, initial: true) { _, _ in
                        if let selected { proxy.scrollTo(selected, anchor: .center) }
                    }
                }
            }
        }
        .padding(20)
        .frame(minWidth: 650, minHeight: 480)
        .background(PlaybackShortcuts(playback: playback, forward: call.playbackForward,
                                      backward: call.playbackBackward, adjacent: adjacent,
                                      allowNavigationWithoutAudio: true, audioAvailable: recording != nil))
        .task { await refresh() }
        .onDisappear { playback.pause() }
        .sheet(item: $editing) { entry in
            TranscriptEditSheet(line: entry, submitKey: call.transcriptSubmitKey,
                                speakers: call.speakerChoices, actors: call.actorChoices) { speaker, actor, text in
                guard call.correctEntry(entry.id, speaker: speaker, actor: actor, text: text),
                      call.markReviewed(entry.id) else { return false }
                let wasTop = items.first?.id == entry.id
                let wasSelected = selected == entry.id
                findings.removeAll { $0.id == entry.id }
                if wasTop || wasSelected {
                    if let next = items.first(where: { $0.id != entry.id }) { select(next.id, autoplay: true) }
                    else { selected = nil; playback.pause() }
                }
                return true
            }
        }
    }

    private func row(_ entry: TranscriptLine, finding: ReviewFinding) -> some View {
        VStack(alignment: .leading, spacing: 7) {
            HStack {
                Button("Play entry", systemImage: "play.circle") { select(entry.id, autoplay: true) }
                    .labelStyle(.iconOnly).buttonStyle(.borderless)
                    .disabled(call.audio(for: entry) == nil)
                Text("\(entry.speaker)\(entry.actor.map { " · " + $0 } ?? "")")
                    .font(.headline)
                Spacer()
                Text(entry.time.formatted(date: .abbreviated, time: .standard))
                    .font(.caption).foregroundStyle(.secondary)
                Button("Edit", systemImage: "square.and.pencil") { edit(entry) }
                    .labelStyle(.iconOnly).buttonStyle(.borderless)
            }
            Text(entry.text).frame(maxWidth: .infinity, alignment: .leading)
            Text(finding.reasons.joined(separator: " · "))
                .font(.caption).foregroundStyle(.secondary)
        }
        .padding(12)
        .background(entry.id == selected ? Color.accentColor.opacity(0.14) : .primary.opacity(0.05),
                    in: RoundedRectangle(cornerRadius: 9))
        .contentShape(Rectangle())
        .gesture(TapGesture(count: 2).onEnded { edit(entry) }
            .exclusively(before: TapGesture().onEnded { select(entry.id, autoplay: false) }))
    }

    private func edit(_ entry: TranscriptLine) {
        if selected != entry.id { select(entry.id, autoplay: false) }
        editing = entry
    }

    private func refresh() async {
        guard !loading else { return }
        loading = true
        defer { loading = false }
        do {
            findings = try await call.reviewQueue(session: session)
            error = nil
            if !findings.contains(where: { $0.id == selected }) {
                if let first = findings.first { select(first.id, autoplay: false) }
                else { selected = nil; playback.pause() }
            }
        } catch { self.error = error.localizedDescription }
    }

    private func select(_ id: UUID, autoplay: Bool) {
        guard let entry = line(id), !call.isEntryBinned(entry) else { return }
        selected = id
        scrollRequest = UUID()
        let location = call.audio(for: entry)
        focus(id, location?.recording)
        guard let audio = location else { playback.pause(); return }
        playback.load(audio.recording)
        if autoplay { playback.play(from: audio.time) }
        else { playback.pause(); playback.seek(to: audio.time) }
    }

    private func adjacent(_ direction: Int) {
        guard let selected, let index = findings.firstIndex(where: { $0.id == selected }),
              findings.indices.contains(index + direction) else { return }
        select(findings[index + direction].id, autoplay: playback.isPlaying)
    }
}
