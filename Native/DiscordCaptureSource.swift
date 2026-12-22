import AppKit
import ScreenCaptureKit

enum DiscordCaptureSource {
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
    static func validate(_ selection: SCContentFilter) throws {
        switch selection.style {
        case .window:
            guard selection.includedWindows.count == 1, let window = selection.includedWindows.first,
                  isDiscord(window.owningApplication?.bundleIdentifier) else {
                throw AppError.message("Choose the Discord call window in the macOS picker.")
            }
        case .application:
            guard selection.includedApplications.count == 1, let application = selection.includedApplications.first,
                  isDiscord(application.bundleIdentifier) else {
                throw AppError.message("Choose the Discord app in the macOS picker.")
            }
        default:
            throw AppError.message("Choose a Discord window or application.")
        }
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

    func choose() async throws -> SCContentFilter? {
        guard result == nil else { return nil }
        let selection: Selection? = try await withCheckedThrowingContinuation { continuation in
            result = continuation
            var config = SCContentSharingPickerConfiguration()
            config.allowedPickerModes = [.singleWindow, .singleApplication]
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
