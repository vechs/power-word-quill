import AppKit
import SwiftUI

struct TranscriptSelectionBar: View {
    let count: Int
    let containsEvents: Bool
    let speakers: [String]
    let actors: [String]
    let correct: (TranscriptCorrection) -> Void
    let merge: () -> Void
    let bin: () -> Void
    let done: () -> Void

    var body: some View {
        HStack(spacing: 10) {
            Text("Multi-Select").font(.headline)
            Text(count.formatted()).monospacedDigit().foregroundStyle(.secondary)
            Spacer(minLength: 0)
            Menu("Speaker:") {
                ForEach(speakers, id: \.self) { name in
                    Button(name) { correct(.speaker(name)) }
                }
            }
            .disabled(containsEvents || count == 0 || speakers.isEmpty)
            Menu("Actor:") {
                Button("No actor") { correct(.actor(nil)) }
                ForEach(actors, id: \.self) { actor in
                    Button(actor) { correct(.actor(actor)) }
                }
            }
            .disabled(containsEvents || count == 0)
            Button("Merge", systemImage: "arrow.triangle.merge", action: merge)
                .disabled(containsEvents || count < 2)
                .help("Combine consecutive entries by one speaker and actor. Restore fragments in Revision History.")
            Button("Bin selected entries", systemImage: "trash", role: .destructive, action: bin)
                .labelStyle(.iconOnly).buttonStyle(.borderless)
                .disabled(count == 0).help("Move selected entries to the Bin")
            Button("Done", action: done).keyboardShortcut(.cancelAction)
        }
        .menuStyle(.borderlessButton)
        .controlSize(.small)
        .padding(.horizontal, 12).padding(.vertical, 9)
        .background(Color.accentColor.opacity(0.10), in: RoundedRectangle(cornerRadius: 8))
        .help("Control-click to toggle entries. Shift-click or Shift-arrow to select a range.")
        .padding(.horizontal, 26).padding(.bottom, 12)
    }
}

/// In selection mode, take precedence over the passage's native text selection,
/// context menu and double-click editor. Control-click may arrive as a right click.
struct TranscriptSelectionTarget: NSViewRepresentable {
    let select: (NSEvent.ModifierFlags) -> Void

    func makeNSView(context: Context) -> HitArea { HitArea() }
    func updateNSView(_ view: HitArea, context: Context) { view.select = select }

    final class HitArea: NSView {
        var select: ((NSEvent.ModifierFlags) -> Void)?
        override func mouseDown(with event: NSEvent) {
            window?.makeFirstResponder(nil)
            select?(event.modifierFlags)
        }
        override func rightMouseDown(with event: NSEvent) {
            if event.modifierFlags.contains(.control) { mouseDown(with: event) }
            else { super.rightMouseDown(with: event) }
        }
    }
}
