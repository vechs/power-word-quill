// Device access for the GPUI desktop. Only PCM, RGB24 or the requested
// metadata goes to stdout. Rust owns the session, timing and speech gates.
import AVFoundation
import CoreAudio
import CoreGraphics
import PDFKit
import ScreenCaptureKit
import Vision

enum AppError: LocalizedError {
    case message(String)
    var errorDescription: String? {
        switch self { case let .message(text): return text }
    }
}

private func fail(_ error: Error) -> Never {
    FileHandle.standardError.write(Data((error.localizedDescription + "\n").utf8))
    exit(1)
}

// Ask from the same bundled executable that performs capture. Never create a
// capture session or enumerate windows just to ask for privacy permissions.
private func permissions(request: Bool) async throws {
    if request && AVCaptureDevice.authorizationStatus(for: .audio) == .notDetermined {
        _ = await AVCaptureDevice.requestAccess(for: .audio)
    }
    var screen = CGPreflightScreenCaptureAccess()
    if request && !screen {
        screen = CGRequestScreenCaptureAccess()
    }
    let access = [
        "microphone": AVCaptureDevice.authorizationStatus(for: .audio) == .authorized,
        "screen": screen
    ]
    FileHandle.standardOutput.write(try JSONEncoder().encode(access))
}

private final class Reader: NSObject, AVCaptureAudioDataOutputSampleBufferDelegate, SCStreamOutput, SCStreamDelegate {
    private var converter = AudioNormalizer()
    let queue = DispatchQueue(label: "CallNotes.media")
    var session: AVCaptureSession?
    var stream: SCStream?
    var width = 0, height = 0

    func microphone(_ uid: String) async throws {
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

    func discord(_ action: String, _ args: [String]) async throws {
        guard CGPreflightScreenCaptureAccess() else {
            throw AppError.message("Allow Screen & System Audio Recording for Power Word Quill in System Settings.")
        }
        let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
        let candidates = content.windows.filter {
            guard let bundle = $0.owningApplication?.bundleIdentifier.lowercased() else { return false }
            return ["com.hnc.discord", "com.hnc.discordptb", "com.hnc.discordcanary"].contains(bundle)
                && $0.windowLayer == 0 && $0.frame.width > 100 && $0.frame.height > 100
        }
        guard let window = candidates.max(by: { $0.frame.width * $0.frame.height < $1.frame.width * $1.frame.height }) else {
            throw AppError.message("Open the Discord desktop window and allow Screen & System Audio Recording.")
        }
        if action == "check" { return }
        let filter = SCContentFilter(desktopIndependentWindow: window)
        let config = SCStreamConfiguration()
        config.queueDepth = 3
        config.showsCursor = false
        config.ignoreShadowsSingleWindow = true
        config.pixelFormat = kCVPixelFormatType_32BGRA
        config.minimumFrameInterval = CMTime(value: 1, timescale: 5)
        let audio = action == "discord"
        if audio {
            config.width = 2
            config.height = 2
            config.capturesAudio = true
            config.excludesCurrentProcessAudio = true
            config.sampleRate = 48_000
            config.channelCount = 1
        } else {
            guard args.count == 4, let w = Int(args[2]), let h = Int(args[3]),
                  (1...4096).contains(w), (1...4096).contains(h) else { throw AppError.message("Invalid frame size.") }
            width = w
            height = h
            config.width = w
            config.height = h
            config.preservesAspectRatio = true
        }
        let capture = SCStream(filter: filter, configuration: config, delegate: self)
        try capture.addStreamOutput(self, type: audio ? .audio : .screen, sampleHandlerQueue: queue)
        stream = capture
        try await capture.startCapture()
    }

    func stream(_ stream: SCStream, didStopWithError error: Error) { fail(error) }

    func captureOutput(_ output: AVCaptureOutput, didOutput sample: CMSampleBuffer, from connection: AVCaptureConnection) {
        audio(sample)
    }

    func stream(_ stream: SCStream, didOutputSampleBuffer sample: CMSampleBuffer, of type: SCStreamOutputType) {
        if type == .audio { audio(sample); return }
        guard type == .screen, let frame = sample.imageBuffer,
              CVPixelBufferGetWidth(frame) == width, CVPixelBufferGetHeight(frame) == height,
              CVPixelBufferLockBaseAddress(frame, .readOnly) == kCVReturnSuccess else { return }
        defer { CVPixelBufferUnlockBaseAddress(frame, .readOnly) }
        guard let data = CVPixelBufferGetBaseAddress(frame) else { return }
        let stride = CVPixelBufferGetBytesPerRow(frame)
        var rgb = Data(count: width * height * 3)
        rgb.withUnsafeMutableBytes { (raw: UnsafeMutableRawBufferPointer) in
            let dst = raw.bindMemory(to: UInt8.self)
            let src = data.assumingMemoryBound(to: UInt8.self)
            for y in 0..<height {
                for x in 0..<width {
                    let i = y * stride + 4 * x, j = 3 * (y * width + x)
                    dst[j] = src[i+2]
                    dst[j+1] = src[i+1]
                    dst[j+2] = src[i]
                }
            }
        }
        write(rgb)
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
            case "permissions", "request-permissions":
                try await permissions(request: action == "request-permissions")
                return
            case "devices":
                let devices = AVCaptureDevice.DiscoverySession(deviceTypes: [.microphone], mediaType: .audio, position: .unspecified)
                var inputs = [String:String](), outputs = [String:String]()
                for mic in devices.devices where mic.isConnected { inputs[mic.uniqueID] = mic.localizedName }
                for device in try AudioHardwareSystem.shared.devices {
                    guard (try? device.isAlive) == true,
                          let streams = try? device.streams,
                          streams.contains(where: { (try? $0.direction) == .output }),
                          let uid = try? device.uid, let name = try? device.name else { continue }
                    outputs[uid] = name
                }
                FileHandle.standardOutput.write(try JSONEncoder().encode(["inputs":inputs, "outputs":outputs]))
                return
            case "play": try play(target); return
            case "pdf":
                guard let pdf = PDFDocument(url: URL(fileURLWithPath: target)) else { throw AppError.message("Cannot read PDF.") }
                let pages = (0..<pdf.pageCount).map { pdf.page(at: $0)?.string ?? "" }
                FileHandle.standardOutput.write(Data(pages.joined(separator: "\u{c}").utf8))
                return
            case "ocr": try recognize(); return
            case "mic": try await reader.microphone(target)
            case "check", "frames", "discord":
                try await reader.discord(action, args)
                if action == "check" { return }
                if action == "discord" && target == "--notify-ready" {
                    // Discord may be silent. A successful SCStream start is
                    // sufficient. Keep this acknowledgement out of the PCM.
                    FileHandle.standardError.write(Data("stream-ready\n".utf8))
                }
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
        let format = AVAudioFormat(standardFormatWithSampleRate: 16_000, channels: 1)!
        engine.attach(player)
        engine.connect(player, to: engine.mainMixerNode, format: format)
        try engine.start()
        player.play()
        // Bound queued PCM so changing a track's volume is audible promptly.
        // Read whole Int16 frames even when FFmpeg splits a sample across writes.
        let slots = DispatchSemaphore(value: 3)
        let drain = DispatchGroup()
        var input = [Int16](repeating: 0, count: 640)
        while true {
            let n = input.withUnsafeMutableBufferPointer { samples in
                fread(samples.baseAddress!, MemoryLayout<Int16>.size, samples.count, stdin)
            }
            if n == 0 { break }
            slots.wait()
            let pcm = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(n))!
            pcm.frameLength = pcm.frameCapacity
            let output = pcm.floatChannelData![0]
            for i in 0..<n { output[i] = Float(Int16(littleEndian: input[i])) / 32768 }
            drain.enter()
            player.scheduleBuffer(pcm, completionCallbackType: .dataPlayedBack) { _ in
                slots.signal()
                drain.leave()
            }
        }
        drain.wait()
        engine.stop()
        if ferror(stdin) != 0 { throw AppError.message("Could not read playback audio.") }
    }
}
