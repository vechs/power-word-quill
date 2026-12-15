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

struct TranscriptEditSheet: View {
    let line: TranscriptLine
    let save: (String) -> Bool
    @ViewState private var draft: String
    @ViewState private var failed = false
    @FocusState private var editing: Bool
    @Environment(\.dismiss) private var dismiss

    init(line: TranscriptLine, save: @escaping (String) -> Bool) {
        self.line = line
        self.save = save
        _draft = ViewState(wrappedValue: line.text)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Edit transcription").font(.system(size: 25, design: .serif))
            Text(line.speaker).font(.callout).foregroundStyle(.secondary)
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
                Button("Done", action: commit)
                .keyboardShortcut(.defaultAction)
                .disabled(draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
        }
        .padding(20)
        .frame(width: 510)
        .background(TranscriptEditShortcut(submit: commit))
        .onAppear { editing = true }
    }

    private func commit() {
        guard !draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return }
        if save(draft) { dismiss() }
        else { failed = true }
    }
}

private struct TranscriptEditShortcut: NSViewRepresentable {
    let submit: () -> Void

    func makeNSView(context: Context) -> ShortcutView { ShortcutView() }

    func updateNSView(_ view: ShortcutView, context: Context) {
        view.submit = submit
    }

    static func dismantleNSView(_ view: ShortcutView, coordinator: ()) {
        view.removeKeyboardMonitor()
    }

    final class ShortcutView: NSView {
        var submit: (() -> Void)?
        private var monitor: Any?

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            removeKeyboardMonitor()
            guard window != nil else { return }
            monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
                guard let self, let window, event.window === window,
                      event.modifierFlags.intersection([.shift, .command, .option, .control]) == .shift,
                      event.keyCode == 36 || event.keyCode == 76 else { return event }
                if (window.firstResponder as? NSTextView)?.hasMarkedText() == true { return event }
                if !event.isARepeat { submit?() }
                return nil
            }
        }

        func removeKeyboardMonitor() {
            if let monitor { NSEvent.removeMonitor(monitor) }
            monitor = nil
        }
    }
}
