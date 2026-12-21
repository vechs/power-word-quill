import Foundation

struct Campaign: Codable, Equatable, Identifiable, Sendable {
    let id: UUID
    let name: String
    let serverName: String
    var channelMembers: [String]? = nil
    var defaultActors: [String: String]? = nil

    func defaultActor(for speaker: String) -> String? {
        let name = speaker.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        return defaultActors?.first { $0.key.lowercased() == name }?.value
    }
}

// Paths are local to this computer and never part of a portable campaign.
struct CampaignVaults {
    private let defaults: UserDefaults
    private var paths: [String: String]

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        paths = defaults.dictionary(forKey: "whisperVaults") as? [String: String] ?? [:]
    }

    subscript(campaign: UUID) -> String? {
        get { paths[campaign.uuidString] }
        set {
            paths[campaign.uuidString] = newValue
            defaults.set(paths, forKey: "whisperVaults")
        }
    }
}

struct CampaignStorage: Sendable {
    let root: URL

    static var defaultRoot: URL {
        if let path: String = try? RustTranscriptStorage.value("default_root") {
            return URL(fileURLWithPath: path, isDirectory: true)
        }
        let documents = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask).first
            ?? FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Documents", isDirectory: true)
        return documents.appendingPathComponent("Transcripts", isDirectory: true)
    }

    init(root: URL) throws {
        self.root = root.standardizedFileURL
        try RustTranscriptStorage.execute("directory", ["path": self.root.path])
    }

    func loadCampaigns() throws -> [Campaign] {
        try RustTranscriptStorage.value("campaign_list", ["root": root.path])
    }

    func createCampaign(name: String, serverName: String) throws -> Campaign {
        try RustTranscriptStorage.value("campaign_create", ["root": root.path, "name": name, "server_name": serverName])
    }

    func updateCampaign(_ campaign: Campaign, name: String, serverName: String, members: [String], defaultActors: [String: String]) throws -> Campaign {
        try RustTranscriptStorage.value("campaign_update", [
            "root": root.path, "id": campaign.id.uuidString, "name": name,
            "server_name": serverName, "channel_members": members, "default_actors": defaultActors,
        ])
    }

    func migrateLegacy(archive: URL, feeds: URL) throws {
        try RustTranscriptStorage.execute("migrate_legacy", [
            "root": root.path, "archive": archive.path, "feeds": feeds.path,
        ])
    }

    func archive(for campaign: Campaign) throws -> TranscriptArchive {
        try TranscriptArchive(folder: directory(for: campaign).appendingPathComponent(".callnotes", isDirectory: true))
    }

    func output(for session: UUID, campaign: Campaign) -> URL {
        directory(for: campaign).appendingPathComponent(session.uuidString + ".jsonl")
    }

    func relocate(to destination: URL) throws -> CampaignStorage {
        try RustTranscriptStorage.execute("relocate", ["source": root.path, "destination": destination.path])
        return try CampaignStorage(root: destination)
    }

    private func directory(for campaign: Campaign) -> URL {
        root.appendingPathComponent(campaign.name, isDirectory: true)
    }
}

enum RustTranscriptStorage {
    private struct Reply<Result: Decodable>: Decodable {
        let value: Result?
        let error: String?
    }

    static func optionalValue<Result: Decodable>(_ operation: String, _ fields: [String: Any] = [:]) throws -> Result? {
        var request = fields
        request["op"] = operation
        let payload = try JSONSerialization.data(withJSONObject: request)
        let pointer = payload.withUnsafeBytes {
            call_notes_storage_request($0.bindMemory(to: UInt8.self).baseAddress, payload.count)
        }
        guard let pointer else { throw AppError.message("The transcript storage backend returned no response.") }
        defer { call_notes_storage_free(pointer) }
        let reply = try JSONDecoder().decode(Reply<Result>.self, from: Data(String(cString: pointer).utf8))
        if let error = reply.error { throw AppError.message(error) }
        return reply.value
    }

    static func value<Result: Decodable>(_ operation: String, _ fields: [String: Any] = [:]) throws -> Result {
        guard let result: Result = try optionalValue(operation, fields) else {
            throw AppError.message("The transcript storage backend returned no value.")
        }
        return result
    }

    static func execute(_ operation: String, _ fields: [String: Any]) throws {
        let _: Bool = try value(operation, fields)
    }

    static func encoded(_ value: some Encodable) throws -> Any {
        try JSONSerialization.jsonObject(with: JSONEncoder().encode(value), options: .fragmentsAllowed)
    }

    static func append(_ data: Data, to url: URL, journal: Bool = false) throws {
        let error = url.path.withCString { path in
            data.withUnsafeBytes {
                call_notes_storage_append(path, $0.bindMemory(to: UInt8.self).baseAddress, data.count, journal)
            }
        }
        if let error {
            defer { call_notes_storage_free(error) }
            throw AppError.message(String(cString: error))
        }
    }

    static func readCompleteLines(of url: URL) throws -> [Data] {
        let lines: [String] = try value("complete_lines", ["path": url.path])
        return lines.map { Data($0.utf8) }
    }
}
