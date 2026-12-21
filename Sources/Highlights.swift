import SwiftUI

struct SelectablePassage: NSViewRepresentable {
    let text: String
    let ranges: [NSRange]
    var edit: (() -> Void)? = nil
    var selectEntry: (() -> Void)? = nil
    var markChapter: (() -> Void)? = nil
    let highlight: (NSRange) -> Void

    func makeNSView(context: Context) -> PassageTextView {
        let storage = NSTextStorage()
        let layout = NSLayoutManager()
        let container = NSTextContainer()
        storage.addLayoutManager(layout)
        layout.addTextContainer(container)
        container.lineFragmentPadding = 0
        let view = PassageTextView(frame: .zero, textContainer: container)
        view.isEditable = false
        view.isSelectable = true
        view.drawsBackground = false
        view.textContainerInset = .zero
        return view
    }

    func updateNSView(_ view: PassageTextView, context: Context) {
        view.highlight = highlight
        view.edit = edit
        view.selectEntry = selectEntry
        view.markChapter = markChapter
        guard view.string != text || view.highlightRanges != ranges else { return }
        let selection = view.selectedRange()
        let sameText = view.string == text
        let paragraph = NSMutableParagraphStyle()
        paragraph.lineSpacing = 4
        let contents = NSMutableAttributedString(string: text, attributes: [
            .font: NSFont.systemFont(ofSize: 15),
            .foregroundColor: NSColor.labelColor,
            .paragraphStyle: paragraph,
        ])
        for range in ranges where Range(range, in: text) != nil {
            contents.addAttribute(.backgroundColor, value: NSColor.systemYellow.withAlphaComponent(0.32), range: range)
        }
        view.textStorage?.setAttributedString(contents)
        view.highlightRanges = ranges
        if sameText { view.setSelectedRange(selection) }
    }

    func sizeThatFits(_ proposal: ProposedViewSize, nsView view: PassageTextView, context: Context) -> CGSize? {
        guard let width = proposal.width, width > 0, let container = view.textContainer,
              let layout = view.layoutManager else { return nil }
        container.containerSize = NSSize(width: width, height: .greatestFiniteMagnitude)
        layout.ensureLayout(for: container)
        return CGSize(width: width, height: ceil(layout.usedRect(for: container).height))
    }
}

final class PassageTextView: NSTextView {
    var highlight: ((NSRange) -> Void)?
    var edit: (() -> Void)?
    var selectEntry: (() -> Void)?
    var markChapter: (() -> Void)?
    @objc private func addMarker() { markChapter?() }
    private var pressOrigin = NSPoint.zero

    override func mouseDown(with event: NSEvent) {
        if event.clickCount == 2, let edit { edit(); return }
        // NSTextView enters its own event tracking loop while selecting text,
        // so a SwiftUI gesture alone can miss a stationary press on the words.
        pressOrigin = event.locationInWindow
        let press = Timer(timeInterval: 0.5, target: self, selector: #selector(beginSelection), userInfo: nil, repeats: false)
        RunLoop.main.add(press, forMode: .common)
        defer { press.invalidate() }
        super.mouseDown(with: event)
    }

    @objc private func beginSelection() {
        guard let window, NSEvent.pressedMouseButtons & 1 == 1 else { return }
        let position = window.mouseLocationOutsideOfEventStream
        guard hypot(position.x - pressOrigin.x, position.y - pressOrigin.y) < 5 else { return }
        selectEntry?()
    }
    var highlightRanges: [NSRange] = []

    override func menu(for event: NSEvent) -> NSMenu? {
        let range = selectedRange()
        let menu = super.menu(for: event) ?? NSMenu()
        if markChapter != nil {
            let marker = NSMenuItem(title: "Start Chapter or Scene…", action: #selector(addMarker), keyEquivalent: "")
            marker.target = self
            menu.insertItem(marker, at: 0)
            menu.insertItem(.separator(), at: 1)
        }
        if range.length > 0, let selection = Range(range, in: string),
           !string[selection].trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            let item = NSMenuItem(title: "Highlight Selection", action: #selector(saveHighlight(_:)), keyEquivalent: "")
            item.target = self
            item.representedObject = NSValue(range: range)
            menu.insertItem(item, at: 0)
            menu.insertItem(.separator(), at: 1)
        }
        return menu
    }

    @objc private func saveHighlight(_ item: NSMenuItem) {
        guard let range = (item.representedObject as? NSValue)?.rangeValue else { return }
        setSelectedRange(NSRange(location: range.location, length: 0))
        highlight?(range)
    }
}

struct HighlightsPanel: View {
    @ObservedObject var call: CallSession
    let session: UUID?
    let showLine: (TranscriptLine) -> Void

    private var entries: [(TranscriptHighlight, TranscriptLine, String)] {
        call.visibleLines.filter { session == nil || $0.session == session }.flatMap { line in
            call.highlights[line.session, default: []].filter { $0.lineID == line.id }
                .sorted { $0.location < $1.location }.compactMap { saved in
                    saved.excerpt(in: line).map { (saved, line, $0) }
                }
        }
    }

    var body: some View {
        let saved = entries
        VStack(alignment: .leading, spacing: 12) {
            Text("Highlights").font(.system(size: 25, design: .serif))
            if saved.isEmpty {
                Text("Select text in a transcript entry, then right-click and choose Highlight Selection.")
                    .font(.callout).foregroundStyle(.secondary)
            } else {
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 0) {
                        ForEach(saved, id: \.0.id) { highlight, line, excerpt in
                            HStack(alignment: .top, spacing: 10) {
                                Button {
                                    showLine(line)
                                } label: {
                                    VStack(alignment: .leading, spacing: 5) {
                                        Text(excerpt).font(.callout)
                                        Text(line.speaker + " · " + line.time.formatted(date: .abbreviated, time: .shortened))
                                            .font(.caption).foregroundStyle(.secondary)
                                    }
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                    .contentShape(Rectangle())
                                }.buttonStyle(.plain).help("Show in transcript")
                                Button("Remove highlight", systemImage: "minus.circle") {
                                    call.removeHighlight(highlight.id, from: line.session)
                                }
                                .labelStyle(.iconOnly).buttonStyle(.borderless)
                            }
                            .padding(.vertical, 10)
                            Divider()
                        }
                    }
                }
            }
        }
    }
}
