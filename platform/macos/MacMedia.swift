// Device access for the GPUI desktop. Only PCM, RGB24 or the requested
// metadata goes to stdout. Rust owns the session, timing and speech gates.
import AVFoundation
import CoreAudio
import CoreGraphics
import PDFKit
import Vision

private func fail(_ error: Error) -> Never {
    FileHandle.standardError.write(Data((error.localizedDescription + "\n").utf8))
    exit(1)
}

// The system picker in the host handles Discord consent separately.
private func permissions(requestMicrophone: Bool) async throws {
    if requestMicrophone && AVCaptureDevice.authorizationStatus(for: .audio) == .notDetermined {
        _ = await AVCaptureDevice.requestAccess(for: .audio)
    }
    let access = [
        "microphone": AVCaptureDevice.authorizationStatus(for: .audio) == .authorized
    ]
    FileHandle.standardOutput.write(try JSONEncoder().encode(access))
}

private final class Reader: NSObject, AVCaptureAudioDataOutputSampleBufferDelegate {
    private var converter = AudioNormalizer()
    let queue = DispatchQueue(label: "PowerWordQuill.media")
    var session: AVCaptureSession?
    func microphone(_ uid: String, array: Bool) async throws {
        converter.array = array
        guard AVCaptureDevice.authorizationStatus(for: .audio) == .authorized else {
            throw AppError.message("Allow Microphone access for Power Word Quill in System Settings.")
        }
        guard let device = uid.isEmpty ? AVCaptureDevice.default(for: .audio) : AVCaptureDevice(uniqueID: uid) else {
            throw AppError.message("Reconnect the microphone or choose another input.")
        }
        let capture = AVCaptureSession()
        let input = try AVCaptureDeviceInput(device: device)
        let output = AVCaptureAudioDataOutput()
        guard capture.canAddInput(input) else { throw AppError.message("Microphone unavailable.") }
        capture.addInput(input)
        guard capture.canAddOutput(output) else { throw AppError.message("Microphone cannot deliver audio.") }
        capture.addOutput(output)
        output.setSampleBufferDelegate(self, queue: queue)
        session = capture
        capture.startRunning()
    }

    func captureOutput(_ output: AVCaptureOutput, didOutput sample: CMSampleBuffer, from connection: AVCaptureConnection) {
        audio(sample)
    }

    private func audio(_ sample: CMSampleBuffer) {
        do { write(try converter.samples(from: sample).withUnsafeBytes { Data($0) }) }
        catch { fail(error) }
    }

    private func write(_ data: Data) {
        do { try FileHandle.standardOutput.write(contentsOf: data) }
        catch { exit(0) }
    }
}

@main
struct MacMedia {
    static func main() async {
        do {
            let args = CommandLine.arguments
            let action = args.dropFirst().first ?? ""
            let target = args.dropFirst(2).first ?? ""
            let reader = Reader()
            switch action {
            case "permissions", "request-microphone":
                try await permissions(requestMicrophone: action == "request-microphone")
                return
            case "devices":
                let devices = AVCaptureDevice.DiscoverySession(deviceTypes: [.microphone], mediaType: .audio, position: .unspecified)
                var inputs = [String:String](), outputs = [String:String]()
                var formats = [String:[String:Int]]()
                for mic in devices.devices where mic.isConnected {
                    inputs[mic.uniqueID] = mic.localizedName
                    // Inspect the current descriptor only. Never open the microphone during discovery.
                    if let pcm = mic.activeFormat.formatDescription.audioStreamBasicDescription,
                       let rate = Int(exactly: pcm.mSampleRate), rate > 0, pcm.mChannelsPerFrame > 0 {
                        formats[mic.uniqueID] = ["channels":Int(pcm.mChannelsPerFrame), "rate":rate]
                    }
                }
                for device in try AudioHardwareSystem.shared.devices {
                    guard (try? device.isAlive) == true,
                          let streams = try? device.streams,
                          streams.contains(where: { (try? $0.direction) == .output }),
                          let uid = try? device.uid, let name = try? device.name else { continue }
                    outputs[uid] = name
                }
                FileHandle.standardOutput.write(try JSONSerialization.data(withJSONObject: ["inputs":inputs, "outputs":outputs, "formats":formats]))
                return
            case "play": try play(target); return
            case "pdf":
                guard let pdf = PDFDocument(url: URL(fileURLWithPath: target)) else { throw AppError.message("Cannot read PDF.") }
                let pages = (0..<pdf.pageCount).map { pdf.page(at: $0)?.string ?? "" }
                FileHandle.standardOutput.write(Data(pages.joined(separator: "\u{c}").utf8))
                return
            case "ocr": try recognize(); return
            case "mic", "array": try await reader.microphone(target, array: action == "array")
            default: throw AppError.message("Unknown media operation.")
            }
            // Close capture if the desktop disappears, even when the device has stalled.
            while getppid() != 1 {
                try await Task.sleep(for: .seconds(1))
                withExtendedLifetime(reader) {}
            }
        } catch { fail(error) }
    }

    static func recognize() throws {
        // The detector sends one grayscale PGM crop per invocation.
        let input = FileHandle.standardInput.readDataToEndOfFile()
        let lines = input.split(separator: 10, maxSplits: 3, omittingEmptySubsequences: false)
        guard lines.count == 4, lines[0] == Data("P5".utf8), lines[2] == Data("255".utf8) else {
            throw AppError.message("Expected PGM.")
        }
        let size = String(decoding: lines[1], as: UTF8.self).split(separator: " ").compactMap { Int($0) }
        guard size.count == 2, size.allSatisfy({ (1...8192).contains($0) }), lines[3].count == size[0]*size[1],
              let provider = CGDataProvider(data: Data(lines[3]) as CFData),
              let image = CGImage(width: size[0], height: size[1], bitsPerComponent: 8, bitsPerPixel: 8,
                bytesPerRow: size[0], space: CGColorSpaceCreateDeviceGray(), bitmapInfo: [],
                provider: provider, decode: nil, shouldInterpolate: false, intent: .defaultIntent) else {
            throw AppError.message("Invalid OCR crop.")
        }
        let request = VNRecognizeTextRequest()
        request.recognitionLevel = .fast
        request.usesLanguageCorrection = false
        try VNImageRequestHandler(cgImage: image).perform([request])
        for text in request.results ?? [] {
            if let best = text.topCandidates(1).first { print(best.string) }
        }
    }

    static func play(_ uid: String) throws {
        let engine = AVAudioEngine()
        let player = AVAudioPlayerNode()
        if !uid.isEmpty {
            guard let device = try AudioHardwareSystem.shared.devices.first(where: { (try? $0.uid) == uid }),
                  let unit = engine.outputNode.audioUnit else { throw AppError.message("Playback device unavailable.") }
            var id = device.id
            guard AudioUnitSetProperty(unit, kAudioOutputUnitProperty_CurrentDevice, kAudioUnitScope_Global, 0,
                                       &id, UInt32(MemoryLayout.size(ofValue: id))) == noErr else {
                throw AppError.message("Could not select playback device.")
            }
        }
        guard let format = AVAudioFormat(standardFormatWithSampleRate: 16_000, channels: 1) else {
            throw AppError.message("Could not configure the playback format.")
        }
        engine.attach(player)
        engine.connect(player, to: engine.mainMixerNode, format: format)
        try engine.start()
        defer { engine.stop() }
        // Read whole Int16 frames even when FFmpeg splits a sample across writes.
        var input = [Int16](repeating: 0, count: 640)
        try streamPlayback(read: {
            let n = try input.withUnsafeMutableBufferPointer { samples in
                guard let base = samples.baseAddress else {
                    throw AppError.message("Could not allocate the playback input.")
                }
                return fread(base, MemoryLayout<Int16>.size, samples.count, stdin)
            }
            guard n > 0 else { return nil }
            guard let pcm = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(n)),
                  let output = pcm.floatChannelData?.pointee else {
                throw AppError.message("Could not allocate the playback buffer.")
            }
            pcm.frameLength = pcm.frameCapacity
            for i in 0..<n { output[i] = Float(Int16(littleEndian: input[i])) / 32768 }
            return pcm
        }, start: { player.play() }) { pcm, type, complete in
            player.scheduleBuffer(pcm, completionCallbackType: type, completionHandler: complete)
        }
        if ferror(stdin) != 0 { throw AppError.message("Could not read playback audio.") }
    }
}
