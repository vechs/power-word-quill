import Foundation

struct DiscordMemberRoster {
    let members: [String]

    func resolve(_ detected: String, ignored: [String]) -> String? {
        let detected = detected.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !detected.isEmpty else { return nil }
        let candidates = ignored + members
        if let exact = candidates.first(where: { $0.caseInsensitiveCompare(detected) == .orderedSame }) { return exact }
        let key = normalize(detected)
        if !key.isEmpty, let excluded = ignored.first(where: { normalize($0) == key }) { return excluded }
        guard !members.isEmpty else { return detected }
        let exact = members.filter { !key.isEmpty && normalize($0) == key }
        if exact.count == 1 { return exact.first }
        guard exact.isEmpty else { return nil }

        // Discord may truncate a long name and append a LIVE badge. Require
        // a substantial, unique prefix, including ignored users in the check.
        let label = detected.components(separatedBy: "•").first ?? detected
        let stem = normalize(label)
        let clipped = label.contains("…") || label.contains("...") || label.contains(where: \.isWhitespace)
        if clipped, stem.count >= 8 {
            let prefixes = candidates.filter { normalize($0).hasPrefix(stem) }
            if !prefixes.isEmpty { return prefixes.count == 1 ? prefixes[0] : nil }
        }

        // OCR is evidence for a configured name, never a new roster entry.
        guard key.count >= 6 else { return nil }
        let characters = Array(key)
        let matches = Set(candidates.filter { differsByOne(Array(normalize($0)), characters) })
        return matches.count == 1 ? matches.first : nil
    }

    private func normalize(_ value: String) -> String {
        value.folding(options: [.caseInsensitive, .diacriticInsensitive, .widthInsensitive],
                      locale: Locale(identifier: "en_US_POSIX"))
            .filter { $0.isLetter || $0.isNumber }
    }

    private func differsByOne(_ first: [Character], _ second: [Character]) -> Bool {
        guard abs(first.count - second.count) <= 1 else { return false }
        let prefix = zip(first, second).prefix(while: { $0 == $1 }).count
        if first.count == second.count {
            return first.dropFirst(prefix + 1).elementsEqual(second.dropFirst(prefix + 1))
        }
        return first.count < second.count
            ? first.dropFirst(prefix).elementsEqual(second.dropFirst(prefix + 1))
            : first.dropFirst(prefix + 1).elementsEqual(second.dropFirst(prefix))
    }
}
