import SwiftUI
import UniformTypeIdentifiers

struct SpeakerPreferences: View {
    @ObservedObject var call: CallSession
    @ViewState private var name = ""
    @ViewState private var choosingFolder = false
    @ViewState private var choosingVault = false
    @ViewState private var vaultCampaign: UUID?
    @ViewState private var editingCampaign: Campaign?
    @ViewState private var folderError: String?

    var body: some View {
        Form {
            Section("Transcripts") {
                LabeledContent("Transcript folder") {
                    Text(call.transcriptRoot.path)
                        .lineLimit(1).truncationMode(.middle)
                        .help(call.transcriptRoot.path)
                }
                Button("Choose Folder…") { choosingFolder = true }
                    .disabled(!call.canEditCampaign)
                if call.movingTranscriptRoot { ProgressView("Moving campaign transcripts…") }
                if let folderError {
                    Label(folderError, systemImage: "exclamationmark.circle").foregroundStyle(.secondary)
                }
            }
            Section("Campaigns") {
                Menu("Edit Campaign") {
                    ForEach(call.campaigns) { campaign in
                        Button(campaign.name) { editingCampaign = campaign }
                    }
                }
                .disabled(call.campaigns.isEmpty || !call.canEditCampaign)
            }
            if let campaign = call.selectedCampaign {
                Section("Whisper · Obsidian · " + campaign.name) {
                    if let path = call.whisperVault {
                        Text(path).lineLimit(1).truncationMode(.middle).help(path)
                        if let count = call.vaultCount, count >= 0 {
                            Text("\(count) names in the last scan").font(.caption)
                        }
                    }
                    HStack {
                        Button("Choose Vault Folder…") {
                            vaultCampaign = campaign.id
                            choosingVault = true
                        }
                        if call.whisperVault != nil {
                            Button("Disconnect") { call.configureVault(nil, for: campaign.id) }
                        }
                    }
                    .disabled(!call.canEditCampaign)
                    .fileImporter(isPresented: $choosingVault, allowedContentTypes: [.folder]) { result in
                        guard let id = vaultCampaign else { return }
                        switch result {
                        case .success(let url): call.configureVault(url, for: id)
                        case .failure(let error): folderError = error.localizedDescription
                        }
                    }
                    Text("At recording start, Whisper looks up matching note titles and name aliases locally. Notes stay unchanged.")
                        .font(.caption).foregroundStyle(.secondary)
                }
            }
            Section("Audio") {
                AudioDevicePickers()
                Picker("Recording format", selection: $call.recordingCodec) {
                    ForEach(RecordingCodec.allCases) { Text($0.label).tag($0) }
                }
                Text("New recordings use this format. Existing recordings keep their format.")
                    .font(.caption).foregroundStyle(.secondary)
            }
            Section("Playback") {
                TextField("Skip forward (seconds)", value: Binding(
                    get: { call.playbackForward }, set: { call.playbackForward = max(1, $0) }
                ), format: .number)
                TextField("Skip backward (seconds)", value: Binding(
                    get: { call.playbackBackward }, set: { call.playbackBackward = max(1, $0) }
                ), format: .number)
                Text("Space plays or pauses. Use the arrow keys to seek and Shift–arrow to change entries.")
                    .font(.caption).foregroundStyle(.secondary)
            }
            AssistantSettings()
            Section("Editing") {
                Picker("Submit transcript edits with", selection: $call.transcriptSubmitKey) {
                    ForEach(TranscriptSubmitKey.allCases) { Text($0.rawValue).tag($0) }
                }
            }
            Section {
                HStack {
                    TextField("Discord display name", text: $name)
                        .textFieldStyle(.roundedBorder)
                        .onSubmit(addName)
                    Button("Add", action: addName).disabled(!canAdd)
                }
                if call.ignoredSpeakers.names.isEmpty {
                    Text("No ignored speakers").foregroundStyle(.secondary)
                }
                ForEach(call.ignoredSpeakers.names, id: \.self) { speaker in
                    HStack {
                        Text(speaker)
                        Spacer()
                        Button("Remove \(speaker)", systemImage: "minus.circle") {
                            call.removeIgnoredSpeaker(speaker)
                        }
                        .labelStyle(.iconOnly).buttonStyle(.borderless)
                    }
                }
            } header: {
                Text("Ignored Discord speakers")
            } footer: {
                Text("Use the Discord display name. Call Notes skips new transcript entries when it recognizes that speaker.")
            }
            Section {
                Toggle("Skip unidentified Discord audio", isOn: Binding(
                    get: { call.ignoredSpeakers.skipUnidentifiedWhenFiltering },
                    set: { call.setSkipUnidentifiedSpeakers($0) }
                ))
            } footer: {
                Text("Applies while the ignore list has names. Keep Discord’s voice roster or call tiles visible so speakers can be identified.")
            }
        }
        .formStyle(.grouped)
        .frame(width: 540, height: 520)
        .sheet(item: $editingCampaign) { NewCampaignSheet(call: call, campaign: $0) }
        .fileImporter(isPresented: $choosingFolder, allowedContentTypes: [.folder]) { result in
            switch result {
            case .success(let url):
                Task {
                    let access = url.startAccessingSecurityScopedResource()
                    defer { if access { url.stopAccessingSecurityScopedResource() } }
                    folderError = nil
                    do { try await call.changeTranscriptRoot(to: url) }
                    catch { folderError = error.localizedDescription }
                }
            case .failure(let error):
                folderError = error.localizedDescription
            }
        }
    }

    private var canAdd: Bool {
        !name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && !call.ignoredSpeakers.contains(name)
    }

    private func addName() {
        guard canAdd else { return }
        call.addIgnoredSpeaker(name)
        name = ""
    }
}
