import Foundation

struct ObsidianExport {
    let filename: String
    let markdown: String

    init?(lines: [TranscriptLine], references: ReferenceLibrary, highlights: [UUID: [TranscriptHighlight]] = [:]) {
        let sessions = Dictionary(grouping: lines, by: \.session).values.sorted {
            ($0.first?.sessionStart ?? .distantPast) < ($1.first?.sessionStart ?? .distantPast)
        }
        guard let first = sessions.first?.first else { return nil }

        let filenameDate = DateFormatter()
        filenameDate.locale = Locale(identifier: "en_US_POSIX")
        filenameDate.dateFormat = "yyyy-MM-dd HH.mm.ss"
        let localDate = DateFormatter()
        localDate.dateStyle = .medium
        localDate.timeStyle = .medium
        let localTime = DateFormatter()
        localTime.timeStyle = .medium
        let multipleSessions = sessions.count > 1
        filename = multipleSessions ? "Power Word Quill - Transcript history"
            : "Power Word Quill - \(filenameDate.string(from: first.sessionStart))"

        var parts = [multipleSessions ? "# Power Word Quill transcript history\n" : "# Power Word Quill transcript\n"]
        var citations: [String: ReferenceSection] = [:]
        for session in sessions {
            guard let firstLine = session.first else { continue }
            let start = localDate.string(from: firstLine.sessionStart)
            parts.append(multipleSessions ? "## \(start)\n" : "**Session started** \(start)\n")
            for line in session.sorted(by: { $0.time < $1.time }) {
                let speaker = Self.text(line.speaker) + (line.actor.map { " as " + Self.text($0) } ?? "")
                let time = Calendar.current.isDate(line.time, inSameDayAs: firstLine.sessionStart)
                    ? localTime.string(from: line.time) : localDate.string(from: line.time)
                let links = references.references(in: line.text).compactMap { citation -> String? in
                    guard let section = references.section(for: citation),
                          let heading = references.exportHeading(for: citation) else { return nil }
                    let label = Self.text(heading)
                    citations[label] = section
                    return "[[#\(label)|\(Self.text(section.label))]]"
                }
                let referencesText = links.isEmpty ? "" : " · " + links.joined(separator: " · ")
                let source = line.foundry.map { "Foundry · " + Self.text($0.label) } ?? line.source.rawValue
                parts.append("- **\(time) · \(speaker)** (\(source)) — \(Self.text(line.text))\(referencesText)")
            }
            parts.append("")
        }
        let highlighted = lines.sorted { $0.time < $1.time }.flatMap { line in
            highlights[line.session, default: []].filter { $0.lineID == line.id }
                .sorted { $0.location < $1.location }.compactMap { highlight in
                    highlight.excerpt(in: line).map { excerpt in
                        "- **\(localDate.string(from: line.time)) · \(Self.text(line.speaker))** — \(Self.text(excerpt))"
                    }
                }
        }
        if !highlighted.isEmpty {
            parts.append("## Highlights\n")
            parts.append(contentsOf: highlighted)
            parts.append("")
        }
        if !citations.isEmpty {
            parts.append("## References\n")
            for heading in citations.keys.sorted() {
                guard let section = citations[heading] else { continue }
                parts.append("### \(heading)\n")
                if let page = section.page { parts.append("PDF page \(page)\n") }
                parts.append("> \(Self.text(section.preview))\n")
            }
        }
        markdown = parts.joined(separator: "\n")
    }

    private static func text(_ value: String) -> String {
        let escaped = Set<Character>("\\`*_{}[]~%|#$=")
        return value.split(whereSeparator: \.isWhitespace).joined(separator: " ").reduce(into: "") { result, character in
            switch character {
            case "&": result += "&amp;"
            case "<": result += "&lt;"
            case ">": result += "&gt;"
            default:
                if escaped.contains(character) { result.append("\\") }
                result.append(character)
            }
        }
    }
}
