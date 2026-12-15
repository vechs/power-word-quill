import Foundation

struct DiscordMemberRoster {
    let members: [String]

    func resolve(_ detected: String, ignored: [String]) -> String? {
        let key = normalize(detected)
        let candidates = ignored + members
        if let exact = candidates.first(where: { $0.caseInsensitiveCompare(detected) == .orderedSame }) { return exact }
        if !key.isEmpty, let excluded = ignored.first(where: { normalize($0) == key }) { return excluded }
        guard !members.isEmpty else { return detected }
        let exact = members.filter { !key.isEmpty && normalize($0) == key }
        if exact.count == 1 { return exact.first }
        guard exact.isEmpty else { return nil }
        guard key.count >= 6 else { return detected }
        let matches = Set(candidates.filter { differsByOne(Array(normalize($0)), Array(key)) })
        if matches.isEmpty { return detected }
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
