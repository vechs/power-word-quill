import AVFoundation
import CoreAudio
import SwiftUI

struct AudioEndpoint: Identifiable, Equatable {
    let id: String
    let name: String
}

// Keep the user's selection even when a Bluetooth endpoint vanishes. The empty
// preference follows the system default. A nil resolved UID means unavailable.
@MainActor
final class AudioDevices: ObservableObject {
    static let shared = AudioDevices()
    @Published private(set) var inputs: [AudioEndpoint] = []
    @Published private(set) var outputs: [AudioEndpoint] = []
    @Published private(set) var currentInput: String?
    @Published private(set) var currentOutput: String?
    @Published var input = UserDefaults.standard.string(forKey: "inputDeviceUID") ?? "" {
        didSet {
            UserDefaults.standard.set(input, forKey: "inputDeviceUID")
            refresh()
        }
    }
    @Published var output = UserDefaults.standard.string(forKey: "outputDeviceUID") ?? "" {
        didSet {
            UserDefaults.standard.set(output, forKey: "outputDeviceUID")
            refresh()
        }
    }
    private let discovery = AVCaptureDevice.DiscoverySession(deviceTypes: [.microphone], mediaType: .audio, position: .unspecified)
    private var refreshTask: Task<Void, Never>?
    private var observation: NSKeyValueObservation?

    private init() {
        refresh()
        // These listeners have the lifetime of the shared app-wide inventory.
        for selector in [kAudioHardwarePropertyDevices, kAudioHardwarePropertyDefaultInputDevice,
                         kAudioHardwarePropertyDefaultOutputDevice] {
            var property = AudioObjectPropertyAddress(mSelector: selector, mScope: kAudioObjectPropertyScopeGlobal,
                                                      mElement: kAudioObjectPropertyElementMain)
            AudioObjectAddPropertyListenerBlock(AudioObjectID(kAudioObjectSystemObject), &property, .main) { [weak self] _, _ in
                Task { @MainActor in self?.scheduleRefresh() }
            }
        }
        observation = discovery.observe(\.devices) { [weak self] _, _ in
            Task { @MainActor in self?.scheduleRefresh() }
        }
    }

    // A headset can announce input, output and the new default in separate events.
    private func scheduleRefresh() {
        refreshTask?.cancel()
        refreshTask = Task {
            try? await Task.sleep(for: .milliseconds(180))
            if !Task.isCancelled { refresh() }
        }
    }

    func refresh() {
        let defaultMic = AVCaptureDevice.default(for: .audio)
        var available = discovery.devices.filter(\.isConnected)
        if let defaultMic, defaultMic.isConnected, !available.contains(where: { $0.uniqueID == defaultMic.uniqueID }) {
            available.append(defaultMic)
        }
        inputs = available.map { AudioEndpoint(id: $0.uniqueID, name: $0.localizedName) }
        let system = AudioHardwareSystem.shared
        let defaultOutput = try? system.defaultOutputDevice?.uid
        outputs = (try? system.devices)?.compactMap { device in
            guard (try? device.isAlive) == true,
                  let streams = try? device.streams,
                  streams.contains(where: { (try? $0.direction) == .output }),
                  let uid = try? device.uid, let name = try? device.name else { return nil }
            return AudioEndpoint(id: uid, name: name)
        } ?? []
        let mic = input.isEmpty ? defaultMic?.uniqueID : input
        let speaker = output.isEmpty ? defaultOutput : output
        currentInput = inputs.first { $0.id == mic }?.id
        currentOutput = outputs.first { $0.id == speaker }?.id
    }
}

struct AudioDevicePickers: View {
    @ObservedObject private var devices = AudioDevices.shared

    var body: some View {
        picker("Input", selection: $devices.input, choices: devices.inputs)
        picker("Output", selection: $devices.output, choices: devices.outputs)
        Text("Input records your microphone. Output plays Power Word Quill recordings. Discord uses its own output settings.")
            .font(.caption).foregroundStyle(.secondary)
    }

    private func picker(_ label: String, selection: Binding<String>, choices: [AudioEndpoint]) -> some View {
        Picker(label, selection: selection) {
            Text("System default").tag("")
            if !selection.wrappedValue.isEmpty && !choices.contains(where: { $0.id == selection.wrappedValue }) {
                Text("Selected device unavailable").tag(selection.wrappedValue)
            }
            ForEach(choices) { endpoint in Text(endpoint.name).tag(endpoint.id) }
        }
    }
}

struct AudioDevicePrompt: View {
    @ObservedObject var call: CallSession
    @ObservedObject private var devices = AudioDevices.shared

    private var issue: String? {
        let missingInput = devices.currentInput == nil && (!devices.input.isEmpty || call.state == .live)
        let missingOutput = devices.currentOutput == nil && !devices.output.isEmpty
        if missingInput || missingOutput {
            let names = [missingInput ? "input" : nil, missingOutput ? "output" : nil].compactMap { $0 }
            return "Reconnect your \(names.joined(separator: " and ")) or choose another device in Settings."
        }
        guard call.state == .live, !call.capturePaused else { return nil }
        if let error = call.micError { return "Microphone unavailable. \(error)" }
        if call.micStatus == .noBuffers { return "No microphone audio received. Retrying. Check your input in Settings." }
        if call.micStatus == .silent { return "The microphone is sending silence. Check mute or reconnect the input." }
        return nil
    }

    var body: some View {
        if let issue {
            HStack {
                Label(issue, systemImage: "exclamationmark.triangle")
                Spacer()
                if call.micStatus == .silent || call.micStatus == .noBuffers {
                    Button("Retry microphone", action: call.retryMicrophone)
                }
                if call.micError != nil && AVCaptureDevice.authorizationStatus(for: .audio) == .denied {
                    Button("Microphone privacy…") {
                        if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone") {
                            NSWorkspace.shared.open(url)
                        }
                    }
                }
                SettingsLink { Text("Audio settings…") }
            }
            .padding(.horizontal, 24).padding(.vertical, 8)
            .background(Color.orange.opacity(0.16))
        }
    }
}
