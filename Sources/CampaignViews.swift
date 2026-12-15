import ScreenCaptureKit
import SwiftUI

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
    static func fromWindow(_ window: SCWindow, campaigns: [Campaign]) async -> Campaign? {
        let filter = SCContentFilter(desktopIndependentWindow: window)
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
    @ViewState private var name = ""
    @ViewState private var serverName = ""
    @ViewState private var failure: String?
    @FocusState private var editingName: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("New Campaign").font(.system(size: 25, design: .serif))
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
            if let failure {
                Label(failure, systemImage: "exclamationmark.circle").font(.callout).foregroundStyle(.secondary)
            }
            HStack {
                Spacer()
                Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
                Button("Create Campaign", action: create)
                    .keyboardShortcut(.defaultAction)
                    .disabled(name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ||
                              serverName.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
        }
        .padding(22)
        .frame(width: 470)
        .onAppear { editingName = true }
    }

    private func create() {
        do {
            try call.createCampaign(name: name, serverName: serverName)
            dismiss()
        } catch {
            failure = error.localizedDescription
        }
    }
}
