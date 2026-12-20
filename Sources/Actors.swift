import AppKit
import SwiftUI

struct ActorRoster: Decodable {
    var actors: [String] = []
    var groups: [String: [String]] = [:]
    var current: [String] = []

    var ungrouped: [String] {
        let grouped = Set(groups.values.joined())
        return actors.filter { !grouped.contains($0) }
    }

    enum Action: String {
        case load = "", add, remove, group, assign, `import`, dismiss
    }

    static func update(folder: URL, session: UUID?, inherit: UUID?, action: Action, name: String, group: String) throws -> Self {
        var request: [String: Any] = ["folder": folder.path, "action": action.rawValue, "name": name, "group": group]
        request["session"] = session?.uuidString
        request["inherit"] = inherit?.uuidString
        return try RustTranscriptStorage.value("actor_state", request)
    }
}

struct ActorsPanel: View {
    @ObservedObject var call: CallSession
    let session: UUID?
    let sessionName: String?
    let added: (String) -> Void
    @ViewState private var name = ""
    @ViewState private var newGroup = ""
    @ViewState private var creatingGroup = false
    @ViewState private var addingTo = ""
    @ViewState private var removing: String?

    private var groupNames: [String] {
        call.roster.groups.keys.sorted { $0.localizedStandardCompare($1) == .orderedAscending }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                TextField("Actor name", text: $name)
                    .textFieldStyle(.roundedBorder)
                    .onSubmit(add)
                if !groupNames.isEmpty {
                    Picker("Group", selection: $addingTo) {
                        Text("Ungrouped").tag("")
                        ForEach(groupNames, id: \.self) { Text($0).tag($0) }
                    }.labelsHidden().frame(maxWidth: 114)
                }
                Button("Add", action: add)
                    .disabled(name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 10) {
                    Text("Current Actors").font(.system(size: 23, design: .serif))
                    if let sessionName {
                        Text(sessionName).font(.caption).foregroundStyle(.secondary)
                    }
                    if call.roster.current.isEmpty {
                        Text(session == nil ? "Start a session to import actors." : "Add an actor or import one from All Actors.")
                            .font(.callout).foregroundStyle(.secondary)
                    }
                    ForEach(call.roster.current, id: \.self) { actor in
                        HStack {
                            Text(actor)
                            Spacer()
                            Button("Remove from current session", systemImage: "minus.circle") {
                                call.updateActors(.dismiss, session: session, name: actor)
                            }
                            .buttonStyle(.borderless).labelStyle(.iconOnly)
                            .help("Remove from this session and keep in All Actors")
                        }
                    }
                    Divider().padding(.vertical, 4)
                    HStack {
                        Text("All Actors").font(.system(size: 23, design: .serif))
                        Spacer()
                        Button("New Group", systemImage: "folder.badge.plus") { creatingGroup = true }
                            .controlSize(.small)
                    }
                    if creatingGroup {
                        HStack {
                            TextField("Group name", text: $newGroup).onSubmit(createGroup)
                            Button("Create", action: createGroup)
                                .disabled(newGroup.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                            Button("Cancel") { creatingGroup = false; newGroup = "" }
                        }
                    }
                    ForEach(groupNames, id: \.self) { group in
                        Text(group).font(.headline).padding(.top, 4)
                        if let names = call.roster.groups[group], !names.isEmpty {
                            ForEach(names, id: \.self) { actorRow($0, group: group) }
                        } else {
                            Text("Choose this group when adding or moving an actor.")
                                .font(.caption).foregroundStyle(.secondary)
                        }
                    }
                    let ungrouped = call.roster.ungrouped
                    if !ungrouped.isEmpty && !groupNames.isEmpty {
                        Text("Ungrouped").font(.headline).padding(.top, 4)
                    }
                    ForEach(ungrouped, id: \.self) { actorRow($0, group: "") }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .disabled(call.selectedCampaign == nil || call.movingTranscriptRoot)
        .alert("Remove actor?", isPresented: Binding(get: { removing != nil }, set: { if !$0 { removing = nil } }),
               presenting: removing) { actor in
            Button("Cancel", role: .cancel) {}
            Button("Remove", role: .destructive) {
                call.updateActors(.remove, session: session, name: actor)
            }
        } message: { actor in
            Text("Remove \(actor) from this campaign’s actor list and every session’s Current Actors? Existing transcript entries and speaker defaults will be kept.")
        }
    }

    private func actorRow(_ actor: String, group: String) -> some View {
        let onStage = call.roster.current.contains(actor)
        return HStack {
            Text(actor)
            Spacer()
            Button(onStage ? "Imported" : "Import") {
                call.updateActors(.import, session: session, name: actor)
            }.disabled(onStage || session == nil).controlSize(.small)
            Menu {
                if !groupNames.isEmpty {
                    Menu("Move to group") {
                        ForEach(([""] + groupNames).filter { $0 != group }, id: \.self) { target in
                            Button(target.isEmpty ? "Ungrouped" : target) {
                                call.updateActors(.assign, session: session, name: actor, group: target)
                            }
                        }
                    }
                }
                Button("Remove actor…", role: .destructive) { removing = actor }
            } label: {
                Label("Manage \(actor)", systemImage: "ellipsis.circle")
            }.menuStyle(.borderlessButton).menuIndicator(.hidden).labelStyle(.iconOnly).fixedSize()
        }
    }

    private func createGroup() {
        let title = newGroup.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !title.isEmpty, call.updateActors(.group, session: session, group: title) else { return }
        addingTo = title
        newGroup = ""
        creatingGroup = false
    }

    private func add() {
        let entered = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !entered.isEmpty, call.updateActors(.add, session: session, name: entered, group: addingTo),
              let actor = call.actors.first(where: { $0.localizedCaseInsensitiveCompare(entered) == .orderedSame }) else { return }
        name = ""
        added(actor)
    }
}

enum TranscriptSubmitKey: String, CaseIterable, Identifiable {
    case enter = "Enter"
    case shiftEnter = "Shift+Enter"

    var id: Self { self }
}

struct TranscriptEditSheet: View {
    let line: TranscriptLine
    let submitKey: TranscriptSubmitKey
    let speakers: [String]
    let actors: [String]
    let save: (String, String?, String) -> Bool
    let reviewing: Bool
    @ViewState private var speaker: String
    @ViewState private var actor: String?
    @ViewState private var draft: String
    @ViewState private var failed = false
    @FocusState private var editing: Bool
    @Environment(\.dismiss) private var dismiss

    init(line: TranscriptLine, submitKey: TranscriptSubmitKey = .enter, speakers: [String], actors: [String],
         reviewing: Bool = false,
         save: @escaping (String, String?, String) -> Bool) {
        self.line = line
        self.submitKey = submitKey
        self.save = save
        self.reviewing = reviewing
        self.speakers = speakers
        self.actors = actors
        _speaker = ViewState(wrappedValue: line.speaker)
        _actor = ViewState(wrappedValue: line.actor)
        _draft = ViewState(wrappedValue: line.text)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(reviewing ? "Review recovered speech" : "Edit transcription").font(.system(size: 25, design: .serif))
            HStack {
                Picker("Speaker", selection: $speaker) {
                    if !speakers.contains(line.speaker) { Text(line.speaker).tag(line.speaker).disabled(true) }
                    ForEach(speakers, id: \.self) { Text($0).tag($0) }
                }
                .disabled(speakers.isEmpty)
                Picker("Actor", selection: $actor) {
                    Text("No actor").tag(String?.none)
                    if let original = line.actor, !actors.contains(original) {
                        Text(original).tag(Optional(original)).disabled(true)
                    }
                    ForEach(actors, id: \.self) { Text($0).tag(Optional($0)) }
                }
            }
            TextEditor(text: $draft)
                .font(.body)
                .accessibilityLabel("Transcript text")
                .focused($editing)
                .padding(5)
                .frame(minHeight: 115)
                .background(.primary.opacity(0.06), in: RoundedRectangle(cornerRadius: 7))
            if failed {
                Text("The correction could not be saved.").font(.callout).foregroundStyle(.secondary)
            }
            HStack {
                Spacer()
                Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
                Button(reviewing ? "Add Entry" : "Done", action: commit)
                .disabled(draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
        }
        .padding(20)
        .frame(width: 510)
        .background(TranscriptEditShortcut(submitKey: submitKey, submit: commit))
        .onAppear { editing = true }
    }

    private func commit() {
        guard !draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return }
        if save(speaker, actor, draft) { dismiss() }
        else { failed = true }
    }
}

private struct TranscriptEditShortcut: NSViewRepresentable {
    let submitKey: TranscriptSubmitKey
    let submit: () -> Void

    func makeNSView(context: Context) -> ShortcutView { ShortcutView() }

    func updateNSView(_ view: ShortcutView, context: Context) {
        view.submit = submit
        view.submitKey = submitKey
    }

    static func dismantleNSView(_ view: ShortcutView, coordinator: ()) {
        view.removeKeyboardMonitor()
    }

    final class ShortcutView: NSView {
        var submit: (() -> Void)?
        var submitKey: TranscriptSubmitKey = .enter
        private var monitor: Any?

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            removeKeyboardMonitor()
            guard window != nil else { return }
            monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
                guard let self, let window, event.window === window,
                      event.keyCode == 36 || event.keyCode == 76 else { return event }
                let modifiers = event.modifierFlags.intersection([.shift, .command, .option, .control])
                guard modifiers.isEmpty || modifiers == .shift else { return event }
                let editor = window.firstResponder as? NSTextView
                if editor?.hasMarkedText() == true { return event }
                let submits = (modifiers == .shift) == (submitKey == .shiftEnter)
                if submits {
                    if !event.isARepeat { submit?() }
                    return nil
                }
                guard let editor, editor.isEditable else { return event }
                editor.insertNewline(nil)
                return nil
            }
        }

        func removeKeyboardMonitor() {
            if let monitor { NSEvent.removeMonitor(monitor) }
            monitor = nil
        }
    }
}
