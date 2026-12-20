import AppKit
import SwiftUI

struct ActorsPanel: View {
    @ObservedObject var call: CallSession
    let added: (String) -> Void
    @ViewState private var name = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Actors").font(.system(size: 25, design: .serif))
            HStack {
                TextField("Actor name", text: $name)
                    .textFieldStyle(.roundedBorder)
                    .onSubmit(add)
                Button("Add", action: add)
                    .disabled(name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
            if call.actors.isEmpty {
                Text("Add a character, then use the actor menu on a transcript entry to assign their dialogue.")
                    .font(.callout).foregroundStyle(.secondary)
            } else {
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 0) {
                        ForEach(call.actors, id: \.self) { actor in
                            Text(actor).font(.callout).padding(.vertical, 9)
                            Divider()
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
        }
    }

    private func add() {
        let entered = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard call.addActor(entered),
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
