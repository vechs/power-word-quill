import Foundation
import PDFKit

struct ReferenceDocument: Codable, Identifiable, Sendable {
    let id: UUID
    let title: String
    let sections: [ReferenceSection]
    let active: Bool

    private enum CodingKeys: String, CodingKey { case id, title, sections, active }

    init(from decoder: Decoder) throws {
        let fields = try decoder.container(keyedBy: CodingKeys.self)
        id = try fields.decode(UUID.self, forKey: .id)
        title = try fields.decode(String.self, forKey: .title)
        sections = try fields.decode([ReferenceSection].self, forKey: .sections)
        active = try fields.decodeIfPresent(Bool.self, forKey: .active) ?? true
    }
}

struct ReferenceSection: Codable, Sendable {
    let heading: String
    let body: String
    let page: Int?
    let depth: Int
    let citation: String?
    let title: String

    var label: String {
        guard citation != nil, let separator = heading.range(of: ": ") else { return heading }
        return String(heading[..<separator.lowerBound])
    }

    var preview: String {
        let text = body.split(whereSeparator: \.isWhitespace).joined(separator: " ")
        guard text.count > 215 else { return text }
        let prefix = text.prefix(215)
        return (prefix.lastIndex(of: " ").map { String(prefix[..<$0]) } ?? String(prefix)) + "…"
    }
}

struct ReferenceCitation: Codable, Hashable, Sendable {
    let document: UUID
    let section: Int
}

final class ReferenceLibrary: @unchecked Sendable {
    let documents: [ReferenceDocument]
    // Rust owns the index. The pointer is read-only after initialization and the
    // Swift owner retains it for each query, including background exports.
    private let index: UnsafeMutableRawPointer?

    init(_ documents: [ReferenceDocument] = []) {
        self.documents = documents
        let encoded = try? JSONEncoder().encode(documents)
        index = encoded?.withUnsafeBytes {
            call_notes_reference_index($0.bindMemory(to: UInt8.self).baseAddress, $0.count)
        }
    }

    deinit { call_notes_reference_index_free(index) }

    static func load(from folder: URL) throws -> ReferenceLibrary {
        ReferenceLibrary(try RustTranscriptStorage.value("reference_load", ["folder": folder.path]))
    }

    static func renaming(_ id: UUID, to title: String, in folder: URL) throws -> ReferenceLibrary {
        ReferenceLibrary(try RustTranscriptStorage.value("reference_rename", [
            "folder": folder.path, "id": id.uuidString, "title": title
        ]))
    }

    static func toggling(_ id: UUID, in folder: URL) throws -> ReferenceLibrary {
        ReferenceLibrary(try RustTranscriptStorage.value("reference_toggle", [
            "folder": folder.path, "id": id.uuidString
        ]))
    }

    private static func pages(_ url: URL) throws -> [String] {
        guard let pdf = PDFDocument(url: url), !pdf.isLocked else {
            throw AppError.message("Could not read \(url.lastPathComponent).")
        }
        return (0..<pdf.pageCount).map { pdf.page(at: $0)?.string ?? "" }
    }

    struct VaultScan: Decodable, Sendable {
        let token: String
        let pdfs: [String]
    }

    static func syncVault(_ vault: String?, folder: URL, previous: String?) throws -> (String, [String])? {
        var fields: [String: Any] = ["folder": folder.path]
        fields["vault"] = vault
        fields["previous"] = previous
        guard let scan: VaultScan = try RustTranscriptStorage.optionalValue("vault_scan", fields) else { return nil }
        var pdfs: [String: [String]] = [:]
        for path in scan.pdfs {
            try Task.checkCancellation()
            pdfs[path] = try? pages(URL(fileURLWithPath: path))
        }
        try Task.checkCancellation()
        fields["token"] = scan.token
        fields["pdfs"] = pdfs
        guard let warnings: [String] = try RustTranscriptStorage.optionalValue("vault_sync", fields) else { return nil }
        return (scan.token, warnings)
    }

    static func importing(_ urls: [URL], into folder: URL) throws -> ReferenceLibrary {
        let files: [[String: Any]] = try urls.map { url in
            var fields: [String: Any] = ["path": url.path]
            if url.pathExtension.lowercased() == "pdf" {
                fields["pdf_pages"] = try pages(url)
            }
            return fields
        }
        return ReferenceLibrary(try RustTranscriptStorage.value("reference_import", ["folder": folder.path, "files": files]))
    }

    func references(in text: String) -> [ReferenceCitation] {
        guard let index, !documents.isEmpty,
              let result = text.withCString({ call_notes_reference_matches(index, $0) }) else { return [] }
        defer { call_notes_storage_free(result) }
        return (try? JSONDecoder().decode([ReferenceCitation].self, from: Data(String(cString: result).utf8))) ?? []
    }

    func section(for citation: ReferenceCitation) -> ReferenceSection? {
        guard let document = documents.first(where: { $0.id == citation.document }),
              document.sections.indices.contains(citation.section) else { return nil }
        return document.sections[citation.section]
    }

    func exportHeading(for citation: ReferenceCitation) -> String? {
        guard let document = documents.first(where: { $0.id == citation.document }),
              let section = section(for: citation) else { return nil }
        return "\(document.title) · \(section.heading)"
    }
}
