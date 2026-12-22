import AVFoundation

enum AppError: LocalizedError {
    case message(String)
    var errorDescription: String? {
        switch self { case let .message(text): return text }
    }
}

struct AudioNormalizer {
    private static let output = AVAudioFormat(commonFormat: .pcmFormatFloat32,
                                              sampleRate: 16_000, channels: 1, interleaved: false)!
    private var converter: AVAudioConverter?

    mutating func samples(from sample: CMSampleBuffer) throws -> [Float] {
        guard sample.numSamples > 0 else { return [] }
        guard var description = sample.formatDescription?.audioStreamBasicDescription,
              description.mFormatID == kAudioFormatLinearPCM,
              let format = AVAudioFormat(streamDescription: &description),
              format.sampleRate > 0 else {
            throw AppError.message("The input did not provide PCM audio.")
        }
        if converter?.inputFormat != format {
            converter = AVAudioConverter(from: format, to: Self.output)
            converter?.primeMethod = .none
        }
        guard let converter else { throw AppError.message("Could not configure the audio converter.") }
        return try sample.withAudioBufferList { buffers, _ in
            let frameCount = sample.numSamples
            let bytesPerFrame = Int(description.mBytesPerFrame)
            let expectedBuffers = format.isInterleaved ? 1 : Int(format.channelCount)
            guard bytesPerFrame > 0, buffers.count == expectedBuffers,
                  buffers.allSatisfy({ $0.mData != nil && Int($0.mDataByteSize) >= frameCount * bytesPerFrame }) else {
                throw AppError.message("The input provided an invalid audio buffer.")
            }
            let capacity = AVAudioFrameCount(ceil(Double(frameCount) * Self.output.sampleRate / format.sampleRate)) + 64
            guard let output = AVAudioPCMBuffer(pcmFormat: Self.output, frameCapacity: capacity) else {
                throw AppError.message("Could not allocate converted audio.")
            }

            var consumed = 0
            var conversionError: NSError?
            let result = converter.convert(to: output, error: &conversionError) { requested, status in
                let frames = min(Int(requested), frameCount - consumed)
                guard frames > 0,
                      let input = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(frames)) else {
                    status.pointee = .noDataNow
                    return nil
                }
                input.frameLength = AVAudioFrameCount(frames)
                let destination = UnsafeMutableAudioBufferListPointer(input.mutableAudioBufferList)
                for index in buffers.indices {
                    guard let source = buffers[index].mData, let target = destination[index].mData else {
                        status.pointee = .noDataNow
                        return nil
                    }
                    target.copyMemory(from: source.advanced(by: consumed * bytesPerFrame), byteCount: frames * bytesPerFrame)
                }
                // The converter can request fewer frames than the capture callback supplied.
                consumed += frames
                status.pointee = .haveData
                return input
            }
            guard result != .error, consumed == frameCount, let pointer = output.floatChannelData?.pointee else {
                converter.reset()
                throw conversionError ?? AppError.message("Could not convert audio for Whisper.")
            }
            return Array(UnsafeBufferPointer(start: pointer, count: Int(output.frameLength)))
        }
    }
}
