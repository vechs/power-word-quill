import SwiftUI

struct SpeakerPreferences: View {
    @ObservedObject var call: CallSession
    @ViewState private var name = ""

    var body: some View {
        Form {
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
        .frame(width: 490, height: 390)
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
