import Foundation

struct ObsidianExport {
    let filename: String
    let markdown: String

    init?(lines: [TranscriptLine], codex: Codex, highlights: [UUID: [TranscriptHighlight]] = [:]) {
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
        filename = multipleSessions ? "Call Notes - Transcript history"
            : "Call Notes - \(filenameDate.string(from: first.sessionStart))"

        var parts = [multipleSessions ? "# Call Notes transcript history\n" : "# Call Notes transcript\n"]
        var headings: [Int: Set<Int>] = [:]
        for session in sessions {
            guard let firstLine = session.first else { continue }
            let start = localDate.string(from: firstLine.sessionStart)
            parts.append(multipleSessions ? "## \(start)\n" : "**Session started** \(start)\n")
            for line in session.sorted(by: { $0.time < $1.time }) {
                let speaker = Self.text(line.speaker) + (line.actor.map { " as " + Self.text($0) } ?? "")
                let time = Calendar.current.isDate(line.time, inSameDayAs: firstLine.sessionStart)
                    ? localTime.string(from: line.time) : localDate.string(from: line.time)
                let references = codex.references(in: line.text).compactMap { reference -> String? in
                    guard let article = codex.articles[reference.number] else { return nil }
                    if let section = reference.subsection, article.subsection(section) != nil {
                        headings[article.id, default: []].insert(section)
                        return "[[#\(reference.label)]]"
                    }
                    let articleHeading = ArticleReference(number: article.id).label
                    if headings[article.id] == nil { headings[article.id] = [] }
                    return reference.subsection == nil ? "[[#\(articleHeading)]]" : "[[#\(articleHeading)|\(reference.label)]]"
                }
                let citations = references.isEmpty ? "" : " · " + references.joined(separator: " · ")
                parts.append("- **\(time) · \(speaker)** (\(line.source.rawValue)) — \(Self.text(line.text))\(citations)")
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
        if !headings.isEmpty {
            parts.append("## Cited articles\n")
            parts.append(Self.text(codex.sourceName) + "\n")
            for number in headings.keys.sorted() {
                guard let article = codex.articles[number] else { continue }
                parts.append("### Article \(number)\n")
                parts.append("**\(Self.text(article.title))** · PDF page \(article.page)\n")
                parts.append("> \(Self.text(article.preview(nil)))\n")
                for section in headings[number, default: []].sorted() {
                    guard let text = article.subsection(section) else { continue }
                    parts.append("#### Article \(number).\(section)\n")
                    parts.append("> \(Self.text(text))\n")
                }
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
