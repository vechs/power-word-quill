import AppKit
import Security
import SwiftUI

private enum Provider: String, CaseIterable, Identifiable {
    case openai, gemini, claude, ollama
    var id: String { rawValue }
    var title: String {
        switch self {
        case .openai: "OpenAI / ChatGPT"
        case .gemini: "Google Gemini"
        case .claude: "Anthropic Claude"
        case .ollama: "Ollama · local"
        }
    }
    private static let presets: [String: [String]] =
        (try? RustTranscriptStorage.value("assistant", ["input": ["action": "models"]])) ?? [:]
    var models: [String] { Self.presets[rawValue] ?? [] }
    var defaultModel: String { models.first ?? "" }

    // One generic password per provider. Never persist a key in defaults,
    // campaign files, model history or process arguments.
    private var item: [String: Any] {
        [kSecClass as String: kSecClassGenericPassword,
         kSecAttrService as String: "Call Notes AI",
         kSecAttrAccount as String: rawValue,
         kSecAttrSynchronizable as String: false]
    }
    private func check(_ status: OSStatus) throws {
        guard status == errSecSuccess else {
            let message = SecCopyErrorMessageString(status, nil) as String? ?? "Keychain access failed."
            throw AppError.message(message)
        }
    }
    func store(_ key: String?) throws {
        guard let key else {
            let status = SecItemDelete(item as CFDictionary)
            if status != errSecItemNotFound { try check(status) }
            return
        }
        let data = [kSecValueData as String: Data(key.utf8)]
        let status = SecItemUpdate(item as CFDictionary, data as CFDictionary)
        if status == errSecItemNotFound {
            var new = item
            new[kSecAttrAccessible as String] = kSecAttrAccessibleWhenUnlockedThisDeviceOnly
            try check(SecItemAdd(new.merging(data) { _, value in value } as CFDictionary, nil))
        } else { try check(status) }
    }
    func read() throws -> String {
        var query = item
        query[kSecReturnData as String] = true
        var result: CFTypeRef?
        try check(SecItemCopyMatching(query as CFDictionary, &result))
        guard let data = result as? Data, let key = String(data: data, encoding: .utf8) else {
            throw AppError.message("Save a provider key in Settings first.")
        }
        return key
    }
}

private struct Proposal: Decodable, Identifiable, Equatable {
    let id: UUID
    let line: UUID
    let before: String
    let after: String
    let reason: String
}

private struct AssistantProgress: Decodable {
    let completed: Int
    let total: Int
    let stopped: Bool
    let toolLimit: Int?
    let tools: [String]
}

private struct Endpoint: Decodable {
    let url: String
    let token: String
}

@MainActor
final class Assistant: ObservableObject {
    @Published fileprivate var provider: Provider {
        didSet {
            UserDefaults.standard.set(provider.rawValue, forKey: "aiProvider")
            model = UserDefaults.standard.string(forKey: "model-" + provider.rawValue) ?? provider.defaultModel
        }
    }
    @Published var model: String {
        didSet { UserDefaults.standard.set(model, forKey: "model-" + provider.rawValue) }
    }
    var localModel: String {
        provider == .ollama ? model : (UserDefaults.standard.string(forKey: "model-ollama") ?? Provider.ollama.defaultModel)
    }
    @Published var history = UserDefaults.standard.bool(forKey: "aiHistory") {
        didSet { UserDefaults.standard.set(history, forKey: "aiHistory") }
    }
    @Published var references = UserDefaults.standard.bool(forKey: "aiReferences") {
        didSet { UserDefaults.standard.set(references, forKey: "aiReferences") }
    }
    @Published var toolLimit = UserDefaults.standard.object(forKey: "aiToolLimit") as? Int ?? 8 {
        didSet { UserDefaults.standard.set(toolLimit, forKey: "aiToolLimit") }
    }
    @Published var reviewCents = UserDefaults.standard.integer(forKey: "solReviewCents") {
        didSet { UserDefaults.standard.set(reviewCents, forKey: "solReviewCents") }
    }
    @Published var monthlyCents = UserDefaults.standard.integer(forKey: "solMonthlyCents") {
        didSet { UserDefaults.standard.set(monthlyCents, forKey: "solMonthlyCents") }
    }
    @Published var port = UserDefaults.standard.integer(forKey: "mcpPort")
    @Published fileprivate var endpoint: Endpoint?
    @Published var listenerStatus = ""
    @Published var busy = false
    @Published fileprivate var progress: AssistantProgress?
    @Published fileprivate var toolsUsed: [String] = []
    @Published var answer = ""
    @Published fileprivate var proposals: [Proposal] = []
    private var folder = ""
    private var generation = UUID()

    init() {
        let choice = Provider(rawValue: UserDefaults.standard.string(forKey: "aiProvider") ?? "") ?? .openai
        provider = choice
        model = UserDefaults.standard.string(forKey: "model-" + choice.rawValue) ?? choice.defaultModel
    }

    func changeCampaign(_ directory: URL?) {
        if busy { stopReview() }
        progress = nil
        toolsUsed = []
        folder = directory?.appendingPathComponent(".callnotes").path ?? ""
        generation = UUID()
        answer = ""
        busy = false
        proposals = []
        listen(folder.isEmpty ? 0 : port, persist: false)
    }

    func listen(_ newPort: Int, persist: Bool = true) {
        do {
            endpoint = try RustTranscriptStorage.optionalValue("assistant", ["input": [
                "action": "listen", "folder": folder, "port": newPort
            ] as [String: Any]])
            if persist {
                port = newPort
                UserDefaults.standard.set(newPort, forKey: "mcpPort")
            }
            listenerStatus = ""
        } catch {
            endpoint = nil
            listenerStatus = error.localizedDescription
        }
    }

    func stopReview() {
        do {
            try RustTranscriptStorage.execute("assistant", ["input": ["action": "stop", "folder": folder]])
        } catch { answer = error.localizedDescription }
    }

    func refresh() {
        guard !folder.isEmpty else { return }
        do {
            if busy {
                progress = try RustTranscriptStorage.optionalValue("assistant", ["input": [
                    "action": "progress", "folder": folder
                ]])
            }
            let list: [Proposal] = try RustTranscriptStorage.value("assistant", ["input": [
                "action": "suggestions", "folder": folder
            ]])
            if list != proposals { proposals = list }
        } catch { answer = error.localizedDescription }
    }

    fileprivate func resolve(_ item: Proposal, accept: Bool, call: CallSession) {
        guard folder == call.campaignDirectory?.appendingPathComponent(".callnotes").path else { return }
        if accept {
            guard let row = call.lines.first(where: { $0.id == item.line }), !call.isEntryBinned(row),
                  row.text == item.before else {
                answer = "This entry has changed. Discard this suggestion and review it again."
                return
            }
            guard call.correctLine(row.id, with: .text(item.after), source: "Assistant") else { return }
        }
        do {
            try RustTranscriptStorage.execute("assistant", ["input": [
                "action": "resolve", "folder": folder, "id": item.id.uuidString
            ]])
            refresh()
        } catch { answer = error.localizedDescription }
    }

    fileprivate func plan(_ prompt: String, session: UUID?, ids: [UUID], force: Bool) async -> ReviewPlan {
        let provider = provider.rawValue, model = model, history = history, references = references, folder = folder
        let reviewCents = reviewCents, monthlyCents = monthlyCents
        return await Task.detached(priority: .userInitiated) {
            do {
                var fields: [String: Any] = [
                    "action": "reviewPlan", "folder": folder, "prompt": prompt, "provider": provider,
                    "model": model, "history": history, "references": references,
                    "review": true, "reviewIds": ids.map(\.uuidString), "forceReview": force,
                    "reviewCents": reviewCents, "monthlyCents": monthlyCents
                ]
                if let session { fields["session"] = session.uuidString }
                return try RustTranscriptStorage.value("assistant", ["input": fields])
            } catch { return ReviewPlan(answer: error.localizedDescription, entries: 0) }
        }.value
    }

    func send(_ prompt: String, session: UUID?, reviewIDs: [UUID]? = nil, forceReview: Bool = false, confirmedEntries: Int? = nil) {
        guard !folder.isEmpty, !busy, reviewIDs?.isEmpty != true else { return }
        busy = true
        answer = ""
        toolsUsed = []
        let ticket = generation
        let toolLimit = toolLimit, reviewCents = reviewCents, monthlyCents = monthlyCents
        let provider = provider, model = model, history = history, references = references, folder = folder
        Task {
            let result = await Task.detached(priority: .userInitiated) { () -> (String, [String]) in
                struct Reply: Decodable {
                    let answer: String
                    let tools: [String]?
                }
                do {
                    var fields: [String: Any] = [
                        "action": "ask", "folder": folder, "prompt": prompt, "provider": provider.rawValue,
                        "model": model, "history": history,
                        "references": references, "review": reviewIDs != nil, "toolLimit": toolLimit,
                        "forceReview": forceReview, "reviewCents": reviewCents, "monthlyCents": monthlyCents
                    ]
                    if provider != .ollama { fields["key"] = try provider.read() }
                    if let reviewIDs { fields["reviewIds"] = reviewIDs.map(\.uuidString) }
                    if let confirmedEntries { fields["confirmedEntries"] = confirmedEntries }
                    if let session { fields["session"] = session.uuidString }
                    let reply: Reply = try RustTranscriptStorage.value("assistant", ["input": fields])
                    return (reply.answer, reply.tools ?? [])
                } catch { return (error.localizedDescription, []) }
            }.value
            guard ticket == generation else { return }
            busy = false
            progress = nil
            (answer, toolsUsed) = result
            refresh()
        }
    }
}

struct AssistantSettings: View {
    @EnvironmentObject private var ai: Assistant
    @ViewState private var key = ""
    @ViewState private var keyStatus = ""
    @ViewState private var port = "8765"

    var body: some View {
        Section("AI assistant") {
            Picker("Provider", selection: $ai.provider) {
                ForEach(Provider.allCases) { Text($0.title).tag($0) }
            }.onChange(of: ai.provider) { key = ""; keyStatus = "" }
            HStack {
                TextField("Model ID", text: $ai.model)
                Menu("Models") {
                    ForEach(ai.provider.models, id: \.self) { name in Button(name) { ai.model = name } }
                }.fixedSize()
            }
            if ai.provider == .ollama {
                Text("Start Ollama on this Mac and install the chosen model first. Power Word Quill contacts localhost only when asked. For less memory pressure, wait until recording finishes.")
                    .font(.caption).foregroundStyle(.secondary)
            } else {
                SecureField("API key", text: $key)
                HStack {
                    Button("Save to Keychain") { updateKey(key.trimmingCharacters(in: .whitespacesAndNewlines)) }
                        .disabled(key.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    Button("Forget key") { updateKey(nil) }
                }
                if !keyStatus.isEmpty { Text(keyStatus).font(.caption) }
            }
            Toggle("Include other sessions in this campaign", isOn: $ai.history)
            Toggle("Include active references", isOn: $ai.references)
            Stepper("Tool calls per question · \(ai.toolLimit)", value: $ai.toolLimit, in: 0...32)
            Text("Ask can retrieve more text and queue suggested edits.\(ai.provider == .ollama ? "" : " Each follow-up can cost extra.") Set the limit to 0 for a single request.")
                .font(.caption).foregroundStyle(.secondary)
        }
        Section("GPT-6.2 Sol review budgets") {
            Stepper("Per review · \(budget(ai.reviewCents))", value: $ai.reviewCents, in: 0...100000, step: 10)
            Stepper("Per campaign per UTC month · \(budget(ai.monthlyCents))", value: $ai.monthlyCents, in: 0...100000, step: 100)
            Text("Set 0 for unlimited. Limits estimate Standard charges for Sol reviews on this device. A limited review reserves room for input and caps output before sending each batch. Other models and Ask are excluded.")
                .font(.caption).foregroundStyle(.secondary)
        }
        Section("Local MCP server") {
            Text("For external clients only. The built-in Assistant works with this server off. A client with the bearer token can read this campaign’s sessions, roster and active references and suggest edits. Keep the token private.")
                .font(.caption).foregroundStyle(.secondary)
            HStack {
                TextField("Loopback port", text: $port).disabled(ai.endpoint != nil)
                if let endpoint = ai.endpoint {
                    Button("Stop") { ai.listen(0) }
                    Button("Copy bearer token") {
                        NSPasteboard.general.clearContents()
                        NSPasteboard.general.setString(endpoint.token, forType: .string)
                    }
                } else {
                    Button("Enable") { if let number = UInt16(port) { ai.listen(Int(number)) } }
                        .disabled((UInt16(port) ?? 0) == 0)
                }
            }
            if let endpoint = ai.endpoint { Text(endpoint.url).textSelection(.enabled) }
            if !ai.listenerStatus.isEmpty { Text(ai.listenerStatus).foregroundStyle(.red) }
        }.onAppear { if ai.port > 0 { port = String(ai.port) } }
    }

    private func budget(_ cents: Int) -> String {
        cents == 0 ? "Unlimited" : String(format: "US$%.2f", Double(cents) / 100)
    }

    private func updateKey(_ value: String?) {
        let provider = ai.provider
        key = ""
        Task {
            let status = await Task.detached {
                do {
                    try provider.store(value)
                    return value == nil ? "Key removed." : "Saved in Keychain."
                } catch { return error.localizedDescription }
            }.value
            if provider == ai.provider { keyStatus = status }
        }
    }
}

private struct ReviewPlan: Decodable, Sendable {
    let answer: String
    let entries: Int
}

struct QueueReviewButton: View {
    @EnvironmentObject private var ai: Assistant
    let session: UUID?
    let ids: [UUID]
    let onSubmit: () -> Void
    @ViewState private var instructions = ""
    @ViewState private var confirm = false
    @ViewState private var force = false
    @ViewState private var estimate: ReviewPlan?

    private struct Options: Equatable {
        let instructions: String
        let force: Bool
        let ids: [UUID]
        let model: String
        let provider: String
        let history: Bool
        let references: Bool
    }

    var body: some View {
        Button(session == nil ? "Review all sessions" : "Review session") {
            estimate = nil
            force = false
            confirm = true
        }
        .disabled(ai.busy || ids.isEmpty)
        .help("Ask the AI assistant to review remaining flagged entries")
        .sheet(isPresented: $confirm) {
            VStack(alignment: .leading, spacing: 14) {
                Text("\(ai.provider == .ollama ? "Local" : "Paid") review · \(ids.count) queued").font(.title2)
                Text("\(ai.provider.title) · \(ai.model) will receive selected queue text, campaign context\(ai.history && session != nil ? ", matching history from other sessions" : "")\(ai.references ? ", matching active references" : "").\(ai.provider == .ollama ? "" : " This may use multiple paid requests.")")
                TextField("Optional review instructions", text: $instructions)
                Toggle("Review unchanged entries again", isOn: $force)
                Text("Completed batches are remembered locally. Resume with the same instructions or rerun to regenerate suggestions lost on quit.")
                    .foregroundStyle(.secondary).font(.callout)
                if let estimate {
                    Text(estimate.answer).font(.callout)
                } else {
                    ProgressView("Estimating locally…").controlSize(.small)
                }
                HStack {
                    Spacer()
                    Button("Cancel") { confirm = false }.keyboardShortcut(.cancelAction)
                    Button("Send for review") {
                        guard !ai.busy, !ids.isEmpty, (estimate?.entries ?? 0) > 0 else { return }
                        confirm = false
                        ai.send(instructions, session: session, reviewIDs: ids, forceReview: force,
                                confirmedEntries: estimate?.entries)
                        onSubmit()
                    }
                    .disabled(ai.busy || (estimate?.entries ?? 0) == 0)
                }
            }
            .padding(20).frame(width: 480)
            .task(id: Options(instructions: instructions, force: force, ids: ids,
                              model: ai.model, provider: ai.provider.rawValue,
                              history: ai.history, references: ai.references)) {
                estimate = nil
                do { try await Task.sleep(for: .milliseconds(250)) } catch { return }
                let value = await ai.plan(instructions, session: session, ids: ids, force: force)
                if !Task.isCancelled { estimate = value }
            }
        }
    }
}

struct AssistantActivity: View {
    @EnvironmentObject private var ai: Assistant

    var body: some View {
        if let progress = ai.progress {
            if let limit = progress.toolLimit {
                ProgressView(progress.tools.last.map { "Tool \(progress.completed)/\(limit) · \($0)" }
                    ?? "Waiting for \(ai.provider.title)…").controlSize(.small)
                Button(progress.stopped ? "Stopping…" : "Stop after this request") { ai.stopReview() }
                    .disabled(progress.stopped)
            } else {
                ProgressView("Reviewed \(progress.completed) of \(progress.total)", value: Double(progress.completed), total: Double(progress.total))
                Button(progress.stopped ? "Stopping after this batch…" : "Stop after this batch") { ai.stopReview() }
                    .disabled(progress.stopped)
            }
        } else if ai.busy { ProgressView("Waiting for \(ai.provider.title)…").controlSize(.small) }
    }
}

struct AssistantPanel: View {
    @EnvironmentObject private var ai: Assistant
    @ObservedObject var call: CallSession
    let session: UUID?
    let showLine: (TranscriptLine) -> Void
    @ViewState private var prompt = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("Assistant").font(.system(size: 25, design: .serif))
                Spacer()
                SettingsLink { Image(systemName: "gearshape") }.help("Configure AI and MCP")
            }
            Text("\(ai.provider.title) · \(ai.model)").font(.caption).foregroundStyle(.secondary)
            TextField("Ask about this campaign…", text: $prompt, axis: .vertical)
                .lineLimit(2...6).textFieldStyle(.roundedBorder)
            Button("Ask") { ai.send(prompt, session: session) }
                .disabled(ai.busy || call.selectedCampaign == nil || call.emptyingBin ||
                          prompt.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            Text("Ask shares the roster and text from \(session == nil ? "all sessions" : "the selected session")\(ai.history && session != nil ? " and other sessions" : "")\(ai.references ? " and active references" : "") with \(ai.provider.title). Up to \(ai.toolLimit) tool calls per question.\(ai.provider == .ollama ? "" : " API charges may apply.")")
                .font(.caption).foregroundStyle(.secondary)
            AssistantActivity()
            Divider()
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 14) {
                    if !ai.answer.isEmpty { Text(ai.answer).textSelection(.enabled) }
                    if !ai.toolsUsed.isEmpty {
                        DisclosureGroup("Tool calls · \(ai.toolsUsed.count)") {
                            Text(ai.toolsUsed.joined(separator: "\n")).font(.caption)
                        }
                    }
                    if !ai.proposals.isEmpty { Text("Suggested edits · \(ai.proposals.count)").font(.headline) }
                    ForEach(ai.proposals) { item in proposal(item) }
                }.frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .padding(18).frame(width: 330)
        .task {
            repeat {
                ai.refresh()
                try? await Task.sleep(for: .milliseconds(ai.busy ? 400 : 2000))
            } while !Task.isCancelled
        }
    }

    private func proposal(_ item: Proposal) -> some View {
        let row = call.lines.first { $0.id == item.line && !call.isEntryBinned($0) }
        return VStack(alignment: .leading, spacing: 6) {
            if let row {
                Button("\(row.speaker) · \(row.time.formatted())") { showLine(row) }.buttonStyle(.link)
            }
            Text(item.before).foregroundStyle(.secondary).strikethrough()
            Text(item.after).fontWeight(.medium)
            Text(item.reason).font(.caption)
            HStack {
                Button("✅ Accept") { ai.resolve(item, accept: true, call: call) }
                    .disabled(row?.text != item.before || call.emptyingBin)
                Button("❌ Reject") { ai.resolve(item, accept: false, call: call) }
            }
            Divider()
        }
    }
}
