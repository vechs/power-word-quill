import ScreenCaptureKit
import SwiftUI
import UniformTypeIdentifiers

enum DiscordCampaignMatch {
    static func fromTitle(_ title: String?, campaigns: [Campaign]) -> Campaign? {
        guard let title else { return nil }
        let separators = [" | ", " — ", " – ", " - ", " / "]
        let fragments = separators.reduce([title]) { parts, separator in
            parts.flatMap { $0.components(separatedBy: separator) }
        }
        let fields = [title] + fragments + separators.flatMap { title.components(separatedBy: $0) }
        return uniqueMatch(for: fields, campaigns: campaigns)
    }

    @MainActor
    static func fromWindow(_ window: SCWindow, using grantedFilter: SCContentFilter? = nil,
                           campaigns: [Campaign]) async -> Campaign? {
        let filter = grantedFilter ?? SCContentFilter(desktopIndependentWindow: window)
        let configuration = SCStreamConfiguration()
        let scale = min(1.5, 1400 / max(window.frame.width, 1))
        configuration.width = max(2, Int(window.frame.width * scale) / 2 * 2)
        configuration.height = max(2, Int(window.frame.height * scale) / 2 * 2)
        configuration.showsCursor = false
        configuration.ignoreShadowsSingleWindow = true
        guard !Task.isCancelled,
              let image = try? await SCScreenshotManager.captureImage(contentFilter: filter, configuration: configuration)
        else { return nil }
        return await Task.detached(priority: .userInitiated) {
            // Discord puts the current server name above the channel list. Limit
            // recognition to its heading area so chat text cannot choose a campaign.
            let region = CGRect(x: 0, y: 0, width: min(Double(image.width) * 0.48, 525),
                                height: min(Double(image.height) * 0.24, 140))
            let titles = DiscordSpeakerLabel.read(in: image, region: region).map(\.name)
            return uniqueMatch(for: titles, campaigns: campaigns)
        }.value
    }

    private static func uniqueMatch(for titles: [String], campaigns: [Campaign]) -> Campaign? {
        let fields = Set(titles.map(normalized))
        let matches = campaigns.filter { fields.contains(normalized($0.serverName)) }
        return matches.count == 1 ? matches.first : nil
    }

    private static func normalized(_ value: String) -> String {
        value.split(whereSeparator: \.isWhitespace).joined(separator: " ")
            .folding(options: [.caseInsensitive, .widthInsensitive], locale: Locale(identifier: "en_US_POSIX"))
    }
}

struct NewCampaignSheet: View {
    @ObservedObject var call: CallSession
    @Environment(\.dismiss) private var dismiss
    let campaign: Campaign?
    @ViewState private var name: String
    @ViewState private var serverName: String
    @ViewState private var vault: String?
    @ViewState private var choosingVault = false
    @ViewState private var showingFoundry = false
    @ViewState private var loadedFoundry = false
    @ViewState private var originalFoundry: FoundryRegistration?
    @ViewState private var foundry: FoundryRegistration?
    @ViewState private var members: [Member]
    private struct Member: Identifiable {
        let id = UUID()
        var name: String
        var defaultActor = ""
    }

    init(call: CallSession, campaign: Campaign? = nil) {
        self.call = call
        self.campaign = campaign
        _name = ViewState(wrappedValue: campaign?.name ?? "")
        _serverName = ViewState(wrappedValue: campaign?.serverName ?? "")
        _vault = ViewState(wrappedValue: campaign.flatMap { call.campaignVaults[$0.id] })
        _members = ViewState(wrappedValue: (campaign?.channelMembers ?? []).map { Member(name: $0, defaultActor: campaign?.defaultActor(for: $0) ?? "") })
    }
    @ViewState private var failure: String?
    @FocusState private var editingName: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text(campaign == nil ? "New Campaign" : "Campaign Settings").font(.system(size: 25, design: .serif))
            Grid(alignment: .leading, horizontalSpacing: 14, verticalSpacing: 11) {
                GridRow {
                    Text("Campaign Name")
                    TextField("Campaign Name", text: $name)
                        .labelsHidden().textFieldStyle(.roundedBorder).focused($editingName)
                        .accessibilityLabel("Campaign Name")
                }
                GridRow {
                    Text("Discord Server Name")
                    TextField("Discord Server Name", text: $serverName)
                        .labelsHidden().textFieldStyle(.roundedBorder)
                        .accessibilityLabel("Discord Server Name")
                }
            }
            VStack(alignment: .leading, spacing: 6) {
                HStack {
                    Text("Obsidian Vault").font(.headline)
                    Spacer()
                    Button(vault == nil ? "Choose Folder…" : "Change…") { choosingVault = true }
                    if vault != nil { Button("Disconnect") { vault = nil } }
                }
                if let vault {
                    Text(vault).lineLimit(1).truncationMode(.middle).help(vault)
                    if let campaign, campaign.id == call.selectedCampaignID,
                       vault == call.campaignVaults[campaign.id], let count = call.vaultCount, count >= 0 {
                        Text("\(count) names in the last scan").font(.caption).foregroundStyle(.secondary)
                    }
                }
                Text("Saving a blank vault creates campaign folders. Recording writes linked notes in Power Word Quill/Sessions and Player Notes/Sessions. Power Word Quill/References syncs to References. Whisper can use note names as hints.")
                    .font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            }
            .fileImporter(isPresented: $choosingVault, allowedContentTypes: [.folder]) { result in
                do {
                    vault = try result.get().resolvingSymlinksInPath().path
                    failure = nil
                } catch { failure = error.localizedDescription }
            }
            HStack {
                if let foundry {
                    Label(URL(string: foundry.url)?.host ?? "FoundryVTT", systemImage: "die.face.5")
                        .foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle)
                    Spacer()
                }
                Button(foundry == nil ? "Register FoundryVTT" : "Edit FoundryVTT…") { showingFoundry = true }
            }
            .sheet(isPresented: $showingFoundry) { FoundryRegistrationSheet(registration: $foundry) }
            if campaign != nil {
                HStack {
                    Text("Channel Members").font(.headline)
                    Spacer()
                    Button("Add member", systemImage: "plus") { members.append(Member(name: "")) }
                        .labelStyle(.iconOnly)
                }
                if members.isEmpty {
                    Text("Add members using their Discord display names.").font(.caption).foregroundStyle(.secondary)
                } else {
                    ScrollView {
                        VStack(spacing: 8) {
                            ForEach($members) { $member in
                                HStack {
                                    TextField("Discord display name", text: $member.name).textFieldStyle(.roundedBorder)
                                    TextField("Default Actor", text: $member.defaultActor).textFieldStyle(.roundedBorder)
                                    Button("Remove member", systemImage: "minus") {
                                        members.removeAll { $0.id == member.id }
                                    }.labelStyle(.iconOnly)
                                }
                            }
                        }
                    }
                    .frame(height: min(CGFloat(members.count) * 34, 225))
                }
            }
            if let failure {
                Label(failure, systemImage: "exclamationmark.circle").font(.callout).foregroundStyle(.secondary)
            }
            HStack {
                Spacer()
                Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
                Button(campaign == nil ? "Create Campaign" : "Save Changes", action: save)
                    .keyboardShortcut(.defaultAction)
                    .disabled(name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ||
                              serverName.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
        }
        .padding(22)
        .frame(width: 470)
        .onAppear {
            editingName = true
            guard let campaign, !loadedFoundry else { return }
            loadedFoundry = true
            do {
                originalFoundry = try call.foundryRegistration(for: campaign)
                foundry = originalFoundry
            } catch { failure = error.localizedDescription }
        }
    }

    private func save() {
        do {
            if let campaign {
                let actors = members.reduce(into: [String: String]()) { actors, member in
                    if actors[member.name] == nil { actors[member.name] = member.defaultActor }
                }
                try call.updateCampaign(campaign, name: name, serverName: serverName,
                                        members: members.map(\.name), defaultActors: actors, vault: vault,
                                        foundryChange: foundry == originalFoundry ? nil : .some(foundry))
            } else {
                try call.createCampaign(name: name, serverName: serverName, vault: vault, foundry: foundry)
            }
            dismiss()
        } catch {
            failure = error.localizedDescription
        }
    }
}
