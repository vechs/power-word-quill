import Foundation
import PDFKit

struct Article: Identifiable {
    let id: Int
    let title: String
    let page: Int
    let body: String
    let source: URL

    func subsection(_ number: Int) -> String? {
        let marker = "(?m)^\\s*\(id)\\.\(number)\\b"
        guard let start = body.range(of: marker, options: .regularExpression) else { return nil }
        let remainder = body[start.upperBound...]
        let end = remainder.range(of: "(?m)^\\s*\(id)\\.\\d+\\b", options: .regularExpression)?.lowerBound ?? body.endIndex
        return String(body[start.lowerBound..<end]).trimmingCharacters(in: .whitespacesAndNewlines)
    }

    func preview(_ section: Int?) -> String {
        let text = (section.flatMap(subsection) ?? body)
            .replacingOccurrences(of: "(?m)^\\s*\(id)\\.\\d+\\s*", with: "", options: .regularExpression)
            .split(whereSeparator: \.isWhitespace).joined(separator: " ")
        if let end = text.range(of: #"(?<=[.!?])\s"#, options: .regularExpression), text.distance(from: text.startIndex, to: end.lowerBound) < 215 {
            return String(text[..<end.lowerBound])
        }
        return text.count <= 215 ? text : text.prefix(215).split(separator: " ").dropLast().joined(separator: " ") + "…"
    }
}

struct ArticleReference: Hashable {
    let number: Int
    var subsection: Int?
    var label: String { "Article \(number)" + (subsection.map { ".\($0)" } ?? "") }
}

struct Codex {
    private(set) var articles: [Int: Article] = [:]
    var sourceName = "No article library"
    private var titlePattern: NSRegularExpression?
    private var titles: [String: Int] = [:]

    init() {}

    init(pdf url: URL) throws {
        guard let pdf = PDFDocument(url: url), !pdf.isLocked else { throw CodexError.unreadable }
        let heading = try NSRegularExpression(pattern: #"^Article (\d+)(?:\s+\[[A-Z]+\])?\s*:\s*(.+)$"#)
        var current: (number: Int, title: String, page: Int, lines: [String])?
        func saveArticle() {
            guard let article = current else { return }
            articles[article.number] = Article(id: article.number, title: article.title, page: article.page,
                body: article.lines.joined(separator: "\n").trimmingCharacters(in: .whitespacesAndNewlines), source: url)
        }
        for index in 0..<pdf.pageCount {
            for rawLine in (pdf.page(at: index)?.string ?? "").components(separatedBy: .newlines) {
                let line = rawLine.trimmingCharacters(in: .whitespaces)
                if let match = heading.firstMatch(in: line, range: NSRange(line.startIndex..., in: line)),
                   let numberRange = Range(match.range(at: 1), in: line),
                   let number = Int(line[numberRange]),
                   let titleRange = Range(match.range(at: 2), in: line) {
                    saveArticle()
                    current = (number, String(line[titleRange]), index + 1, [])
                } else if line.range(of: #"^Parts? [IVXLCDM]+(?:\s+to\s+[IVXLCDM]+)?[: (]"#, options: .regularExpression) != nil {
                    saveArticle()
                    current = nil
                } else {
                    current?.lines.append(line)
                }
            }
        }
        saveArticle()
        guard !articles.isEmpty else { throw CodexError.noHeadings }
        let firstPage = pdf.page(at: 0)?.string?.split(whereSeparator: \.isNewline).first
        sourceName = firstPage.map(String.init) ?? url.deletingPathExtension().lastPathComponent

        let titleGroups = Dictionary(grouping: articles.values.filter { $0.title.split(separator: " ").count >= 3 },
                                     by: { $0.title.lowercased() })
        for (title, matches) in titleGroups where matches.count == 1 {
            titles[title] = matches[0].id
        }
        let patterns = titles.keys.sorted { $0.count > $1.count }.map(NSRegularExpression.escapedPattern)
        if !patterns.isEmpty {
            titlePattern = try NSRegularExpression(pattern: "\\b(?:" + patterns.joined(separator: "|") + ")\\b", options: .caseInsensitive)
        }
    }

    func references(in text: String) -> [ArticleReference] {
        var found: [(Int, ArticleReference)] = []
        var covered: [NSRange] = []
        let full = NSRange(text.startIndex..., in: text)
        for keyword in Self.keyword.matches(in: text, range: full) {
            var offset = NSMaxRange(keyword.range)
            while offset < full.length,
                  let match = Self.number.firstMatch(in: text, options: .anchored, range: NSRange(offset..<full.length)),
                  let main = Range(match.range(at: 1), in: text),
                  let number = Self.parseNumber(String(text[main])) {
                if articles[number] != nil {
                    let sub = Range(match.range(at: 2), in: text).flatMap { Self.parseNumber(String(text[$0])) }
                    found.append((keyword.range.location, ArticleReference(number: number, subsection: sub)))
                }
                offset = NSMaxRange(match.range)
                guard let separator = Self.joiner.firstMatch(in: text, options: .anchored, range: NSRange(offset..<full.length)) else { break }
                offset = NSMaxRange(separator.range)
            }
            covered.append(NSRange(keyword.range.location..<offset))
        }
        for match in titlePattern?.matches(in: text, range: full) ?? [] {
            guard !covered.contains(where: { NSIntersectionRange($0, match.range).length > 0 }),
                  let range = Range(match.range, in: text),
                  let number = titles[text[range].lowercased()] else { continue }
            found.append((match.range.location, ArticleReference(number: number)))
        }
        // If a speaker cites both an article and one of its clauses, keep the specific clause.
        var seen = Set<ArticleReference>()
        let specific = Set(found.compactMap { $0.1.subsection == nil ? nil : $0.1.number })
        return found.sorted { $0.0 < $1.0 }.map(\.1).filter {
            ($0.subsection != nil || !specific.contains($0.number)) && seen.insert($0).inserted
        }
    }

    private static let units = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine",
                                "ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen"]
    private static let tens = ["twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"]
    private static let values = Dictionary(uniqueKeysWithValues: Array(units.enumerated().map { ($0.element, $0.offset) }) +
                                           tens.enumerated().map { ($0.element, ($0.offset + 2) * 10) })
    private static let singleWord = "(?:" + units.prefix(10).joined(separator: "|") + ")"
    private static let tensWord = "(?:" + tens.joined(separator: "|") + ")(?:[-– ]" + singleWord + ")?"
    private static let small = "(?:" + tensWord + "|" + units.reversed().joined(separator: "|") + ")"
    private static let hundreds = singleWord + "\\s+(?:hundred(?:\\s+(?:and\\s+)?" + small + ")?|"
        + tensWord + "|" + units.suffix(10).joined(separator: "|") + ")"
    private static let phrase = "(?:[0-9]+|" + hundreds + "|" + small + ")\\b"
    private static let keyword = try! NSRegularExpression(pattern: #"\barticles?\b"#, options: .caseInsensitive)
    private static let number = try! NSRegularExpression(pattern: "^\\s*(" + phrase + ")(?:(?:\\.(?=\\d)|\\s+(?:point|dot|subsection|section)\\s+)(" + phrase + "))?", options: .caseInsensitive)
    private static let joiner = try! NSRegularExpression(pattern: #"^\s*(?:,\s*(?:and\s+|or\s+)?|(?:and|or|through|to)\s+)"#, options: .caseInsensitive)

    private static func parseNumber(_ text: String) -> Int? {
        if let number = Int(text) { return number }
        let tokens = text.lowercased().split { $0.isWhitespace || $0 == "-" || $0 == "–" }.filter { $0 != "and" }
        var total = 0
        for (index, token) in tokens.enumerated() {
            if token == "hundred" {
                total = max(1, total) * 100
            } else if let value = values[String(token)] {
                if index > 0, total < 10 { total *= value >= 10 ? 100 : 10 }
                total += value
            } else {
                return nil
            }
        }
        return tokens.isEmpty ? nil : total
    }
}

enum CodexError: LocalizedError {
    case unreadable, noHeadings
    var errorDescription: String? {
        switch self {
        case .unreadable: "The PDF could not be opened."
        case .noHeadings: "The PDF needs selectable headings in the format “Article 23: Title”."
        }
    }
}
