import AVFoundation

// Both inputs arrive on the capture queue. Keep a short window open for late audio
// from either source and write completed blocks immediately to bound memory usage.
final class SessionAudioRecorder {
    private static let framesPerBlock = 1_600
    static let maximumSourceAge: TimeInterval = 2.25
    private static let delay: TimeInterval = 2.5
    private let destination: URL
    private let temporary: URL
    private let hostStart: TimeInterval
    private let file: AVAudioFile
    private let output: AVAudioPCMBuffer
    private var blocks: [Int: [Float]] = [:]
    private var sourceEnds: [AudioSource: Int] = [:]
    private var written = 0
    private var end = 0

    init(destination: URL, hostStart: TimeInterval) throws {
        self.destination = destination
        self.hostStart = hostStart
        temporary = destination.deletingLastPathComponent().appendingPathComponent(".recording-in-progress.wav")
        let settings: [String: Any] = [
            AVFormatIDKey: kAudioFormatLinearPCM,
            AVSampleRateKey: SpeechGate.rate,
            AVNumberOfChannelsKey: 1,
            AVLinearPCMBitDepthKey: 16,
            AVLinearPCMIsFloatKey: false,
            AVLinearPCMIsBigEndianKey: false,
        ]
        file = try AVAudioFile(forWriting: temporary, settings: settings, commonFormat: .pcmFormatFloat32, interleaved: false)
        guard let buffer = AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: AVAudioFrameCount(Self.framesPerBlock)) else {
            throw AppError.message("Could not allocate the recording audio buffer.")
        }
        output = buffer
    }

    func ingest(_ samples: [Float], source: AudioSource, hostTime: TimeInterval) {
        var start = frame(at: hostTime)
        if let previous = sourceEnds[source], abs(previous - start) <= 160 { start = previous }
        let finish = start + samples.count
        var position = max(start, written, sourceEnds[source] ?? 0)
        guard finish > position else { return }
        sourceEnds[source] = finish
        end = max(end, finish)
        while position < finish {
            let index = position / Self.framesPerBlock
            let offset = position % Self.framesPerBlock
            let count = min(finish - position, Self.framesPerBlock - offset)
            if blocks[index] == nil { blocks[index] = Array(repeating: 0, count: Self.framesPerBlock) }
            for i in 0..<count {
                blocks[index]![offset + i] += samples[position - start + i] * 0.7
            }
            position += count
        }
    }

    func flush(hostTime: TimeInterval) throws {
        let through = min(end, frame(at: hostTime - Self.delay))
        while written + Self.framesPerBlock <= through {
            try write(count: Self.framesPerBlock)
        }
    }

    func finish() throws -> Bool {
        while written < end {
            try write(count: min(end - written, Self.framesPerBlock))
        }
        file.close()
        guard written > 0 else {
            try FileManager.default.removeItem(at: temporary)
            return false
        }
        try FileManager.default.moveItem(at: temporary, to: destination)
        return true
    }

    func discardIncomplete() {
        if file.isOpen { file.close() }
        try? FileManager.default.removeItem(at: temporary)
    }

    private func frame(at hostTime: TimeInterval) -> Int {
        Int(((hostTime - hostStart) * Double(SpeechGate.rate)).rounded())
    }

    private func write(count: Int) throws {
        let samples = blocks.removeValue(forKey: written / Self.framesPerBlock)
        let pointer = output.floatChannelData!.pointee
        for index in 0..<count {
            pointer[index] = max(-1, min(1, samples?[index] ?? 0))
        }
        output.frameLength = AVAudioFrameCount(count)
        try file.write(from: output)
        written += count
    }
}
