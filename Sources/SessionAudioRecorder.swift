import Foundation

// macOS capture supplies timestamps and PCM; the Rust recorder mixes and writes the WAV.
final class SessionAudioRecorder {
    static let maximumSourceAge: TimeInterval = 2.25
    private var recorder: OpaquePointer?

    init(destination: URL, hostStart: TimeInterval) throws {
        var error: UnsafeMutablePointer<CChar>?
        recorder = call_notes_recording_open(destination.path, hostStart, &error)
        try check(error)
        guard recorder != nil else { throw AppError.message("Could not open the WAV recorder.") }
    }

    deinit { call_notes_recording_free(recorder) }

    func ingest(_ samples: [Float], source: AudioSource, hostTime: TimeInterval) {
        samples.withUnsafeBufferPointer {
            call_notes_recording_ingest(recorder, $0.baseAddress, $0.count, source == .microphone, hostTime)
        }
    }

    func flush(hostTime: TimeInterval) throws {
        try check(call_notes_recording_flush(recorder, hostTime))
    }

    func finish() throws -> Bool {
        var published = false
        try check(call_notes_recording_finish(recorder, &published))
        return published
    }

    func discardIncomplete() {
        call_notes_recording_free(recorder)
        recorder = nil
    }

    private func check(_ error: UnsafeMutablePointer<CChar>?) throws {
        guard let error else { return }
        defer { call_notes_audio_text_free(error) }
        throw AppError.message(String(cString: error))
    }
}
