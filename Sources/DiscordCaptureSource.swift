import AppKit
import ScreenCaptureKit

struct DiscordCaptureSource {
    let filter: SCContentFilter
    let label: String
    let routingWindow: SCWindow?

    static func isDiscord(_ bundleID: String?) -> Bool {
        guard let id = bundleID?.lowercased() else { return false }
        return ["com.hnc.discord", "com.hnc.discordptb", "com.hnc.discordcanary"].contains(id)
    }

    static func isCallWindow(_ window: SCWindow) -> Bool {
        isDiscord(window.owningApplication?.bundleIdentifier) &&
            window.windowLayer == 0 && window.frame.width >= 200 && window.frame.height >= 120
    }

    @available(macOS 15.2, *)
    @MainActor
    static func resolve(_ selection: SCContentFilter, pickerOnly: Bool = false) async throws -> Self {
        switch selection.style {
        case .window:
            guard selection.includedWindows.count == 1, let window = selection.includedWindows.first,
                  isDiscord(window.owningApplication?.bundleIdentifier) else {
                throw AppError.message("Choose the Discord call window in the macOS picker.")
            }
            return Self(filter: selection, label: "Discord window", routingWindow: window)
        case .application:
            guard selection.includedApplications.count == 1, let application = selection.includedApplications.first,
                  isDiscord(application.bundleIdentifier) else {
                throw AppError.message("Choose the Discord app in the macOS picker.")
            }
            var windows = selection.includedWindows
            if !pickerOnly, windows.isEmpty, CGPreflightScreenCaptureAccess(),
               let content = try? await SCShareableContent.excludingDesktopWindows(true, onScreenWindowsOnly: true) {
                windows = content.windows.filter { $0.owningApplication?.processID == application.processID }
            }
            return Self(filter: selection, label: "Discord app", routingWindow: largestCallWindow(windows))
        case .display where !pickerOnly:
            guard selection.includedDisplays.count == 1, let display = selection.includedDisplays.first else {
                throw AppError.message("Choose the display that shows Discord.")
            }
            // A display picker result can carry other apps' audio. Use the selected display
            // with an inclusion filter so only Discord contributes video and playback.
            guard CGPreflightScreenCaptureAccess() || CGRequestScreenCaptureAccess() else {
                throw AppError.message("Allow Screen & System Audio Recording to use a display for Discord, or choose the Discord window or app.")
            }
            let content = try await SCShareableContent.excludingDesktopWindows(true, onScreenWindowsOnly: true)
            let bounds = CGDisplayBounds(display.displayID)
            let windows = content.windows.filter { bounds.intersects($0.frame) && isCallWindow($0) }
            guard let window = largestCallWindow(windows), let application = window.owningApplication else {
                throw AppError.message("Move the Discord call window onto the selected display and try again.")
            }
            let filter = SCContentFilter(display: display, including: [application], exceptingWindows: [])
            filter.includeMenuBar = false
            return Self(filter: filter, label: "Discord on selected display", routingWindow: window)
        default:
            throw AppError.message(pickerOnly ? "Choose a Discord window or application." :
                "Choose a Discord window, the Discord app, or its display.")
        }
    }

    private static func largestCallWindow(_ windows: [SCWindow]) -> SCWindow? {
        windows.filter(isCallWindow).max { $0.frame.width * $0.frame.height < $1.frame.width * $1.frame.height }
    }
}

@MainActor
final class DiscordSourcePicker: NSObject, SCContentSharingPickerObserver {
    // The picker hands off a finished selection. Access its filter on the main actor
    // and leave the system-supplied filter unmodified.
    private struct Selection: @unchecked Sendable {
        let filter: SCContentFilter
    }

    private var result: CheckedContinuation<Selection?, Error>?

    func choose(allowDisplay: Bool = true) async throws -> SCContentFilter? {
        guard result == nil else { return nil }
        let selection: Selection? = try await withCheckedThrowingContinuation { continuation in
            result = continuation
            var config = SCContentSharingPickerConfiguration()
            config.allowedPickerModes = [.singleWindow, .singleApplication]
            if allowDisplay { config.allowedPickerModes.insert(.singleDisplay) }
            config.allowsChangingSelectedContent = false
            config.excludedBundleIDs = NSWorkspace.shared.runningApplications.compactMap { $0.bundleIdentifier }
                .filter { !DiscordCaptureSource.isDiscord($0) }
            let picker = SCContentSharingPicker.shared
            picker.defaultConfiguration = config
            picker.maximumStreamCount = 1
            picker.add(self)
            picker.isActive = true
            picker.present()
        }
        return selection?.filter
    }

    func cancel() {
        finish(.success(nil))
    }

    nonisolated func contentSharingPicker(_ picker: SCContentSharingPicker, didCancelFor stream: SCStream?) {
        guard stream == nil else { return }
        Task { @MainActor [weak self] in self?.finish(.success(nil)) }
    }

    nonisolated func contentSharingPicker(_ picker: SCContentSharingPicker, didUpdateWith filter: SCContentFilter,
                                          for stream: SCStream?) {
        guard stream == nil else { return }
        let selection = Selection(filter: filter)
        Task { @MainActor [weak self] in self?.finish(.success(selection)) }
    }

    nonisolated func contentSharingPickerStartDidFailWithError(_ error: Error) {
        Task { @MainActor [weak self] in self?.finish(.failure(error)) }
    }

    private func finish(_ selection: Result<Selection?, Error>) {
        guard let result else { return }
        self.result = nil
        SCContentSharingPicker.shared.remove(self)
        result.resume(with: selection)
    }
}
