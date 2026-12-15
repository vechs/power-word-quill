import CoreGraphics
import CoreText
import CoreVideo
import Foundation

func expect(_ condition: Bool, _ message: String) {
    guard condition else {
        FileHandle.standardError.write(Data(("FAIL: " + message + "\n").utf8))
        exit(1)
    }
}

let width = 1240, height = 760
var buffer: CVPixelBuffer?
expect(CVPixelBufferCreate(nil, width, height, kCVPixelFormatType_32BGRA,
                           nil, &buffer) == kCVReturnSuccess, "Allocate fixture screen frame")
let frame = buffer!
CVPixelBufferLockBaseAddress(frame, [])
let context = CGContext(data: CVPixelBufferGetBaseAddress(frame), width: width, height: height,
                        bitsPerComponent: 8, bytesPerRow: CVPixelBufferGetBytesPerRow(frame), space: CGColorSpaceCreateDeviceRGB(),
                        bitmapInfo: CGBitmapInfo.byteOrder32Little.rawValue | CGImageAlphaInfo.premultipliedFirst.rawValue)!
context.setFillColor(red: 0.13, green: 0.13, blue: 0.15, alpha: 1)
context.fill(CGRect(x: 0, y: 0, width: width, height: height))
let green = CGColor(red: 35.0 / 255, green: 165.0 / 255, blue: 90.0 / 255, alpha: 1)
context.setStrokeColor(green)
context.setFillColor(green)
context.setLineWidth(3)
context.strokeEllipse(in: CGRect(x: 80, y: 555, width: 32, height: 32))
context.strokeEllipse(in: CGRect(x: 80, y: 495, width: 32, height: 32))
context.fillEllipse(in: CGRect(x: 85, y: 442, width: 24, height: 24))
context.stroke(CGRect(x: 560, y: 205, width: 370, height: 270))
for (name, x, y) in [
    ("Avery Nightshade", 124, 565), ("Sam's Music Player", 125, 507),
    ("Online Presence", 124, 447), ("Drake Rivers", 576, 220),
    ("Unrelated chat", 420, 565),
] {
    let label = NSAttributedString(string: name, attributes: [
        NSAttributedString.Key(kCTFontAttributeName as String): CTFontCreateWithName("Helvetica" as CFString, 19, nil),
        NSAttributedString.Key(kCTForegroundColorAttributeName as String): CGColor(gray: 0.95, alpha: 1),
    ])
    context.textPosition = CGPoint(x: x, y: y)
    CTLineDraw(CTLineCreateWithAttributedString(label), context)
}
let image = context.makeImage()!
CVPixelBufferUnlockBaseAddress(frame, [])
let rings = DiscordSpeakingIndicator.find(in: frame)
expect(rings.count == 3, "Detect two avatar rings and a call tile, excluding a solid online status dot. Got \(rings.map(\.bounds))")
let labels = rings.compactMap { $0.readLabel(in: image) }
let names = Set(labels.map(\.name))
expect(names == ["Avery Nightshade", "Sam's Music Player", "Drake Rivers"], "Read and match active speaker names. Got \(names), OCR \(labels.map(\.name))")

let relativeRing = DiscordSpeakingIndicator(bounds: CGRect(x: 10, y: 10, width: 30, height: 30), shape: .avatar)
let nearTie = [
    DiscordSpeakerLabel(name: "Name A", bounds: CGRect(x: 47, y: 17, width: 90, height: 14)),
    DiscordSpeakerLabel(name: "Name B", bounds: CGRect(x: 48, y: 18, width: 90, height: 14)),
]
expect(relativeRing.matchingLabel(in: nearTie) == nil, "Leave competing labels unidentified")
var timeline = DiscordSpeakerTimeline()
let botOnly = rings.filter { $0.matchingLabel(in: labels)?.name == "Sam's Music Player" }
timeline.observe(.init(time: 100.20, indicators: botOnly, manualNames: []))
timeline.observe(.init(time: 100.50, indicators: rings, manualNames: []))
let policy = IgnoredSpeakers(["Sam's Music Player"])
let loud = Array(repeating: Float(0.15), count: 3_600)
func gateSpeech(names: Set<String>) -> Speech {
    var gate = SpeechGate()
    _ = gate.ingest(loud, time: Date(), source: .discord, remote: names, rms: 0.15)
    return gate.finish(.discord)!
}
expect(policy.filtered(gateSpeech(names: timeline.names(forAudioAt: 100.12, using: labels))) == nil,
       "Music player alone is ignored")
let overlap = timeline.names(forAudioAt: 100.42, using: labels)
expect(overlap == names, "Audio selects the correct visual frame from its host timestamp")
let humanNames = names.subtracting(["Sam's Music Player"])
expect(policy.filtered(gateSpeech(names: overlap))?.speakerNames == humanNames,
       "The other speakers are retained during overlap with the ignored bot")
expect(timeline.names(forAudioAt: 102.5, using: labels).isEmpty, "Stale visual evidence expires")
print("PASS: detected avatar and tile names, skipped online dots, aligned speech to visual frames, and kept humans during bot overlap")
