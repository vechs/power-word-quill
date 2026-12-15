import CoreVideo
import Foundation
import Vision

struct DiscordSpeakerLabel: Sendable {
    let name: String
    // Pixel coordinates with the same top-left origin as the capture buffer.
    let bounds: CGRect

    static func read(in image: CGImage, region: CGRect? = nil) -> [Self] {
        if let region {
            let crop = region.integral.intersection(CGRect(x: 0, y: 0, width: image.width, height: image.height))
            guard !crop.isEmpty, let cropped = image.cropping(to: crop) else { return [] }
            return read(in: cropped).map {
                Self(name: $0.name, bounds: $0.bounds.offsetBy(dx: crop.minX, dy: crop.minY))
            }
        }
        let request = VNRecognizeTextRequest()
        request.recognitionLevel = .accurate
        request.usesLanguageCorrection = false
        guard (try? VNImageRequestHandler(cgImage: image).perform([request])) != nil else { return [] }
        let width = CGFloat(image.width)
        let height = CGFloat(image.height)
        return (request.results ?? []).compactMap { observation in
            guard let candidate = observation.topCandidates(1).first else { return nil }
            let name = candidate.string.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !name.isEmpty else { return nil }
            let box = observation.boundingBox
            return Self(name: name, bounds: CGRect(x: box.minX * width, y: (1 - box.maxY) * height,
                                                   width: box.width * width, height: box.height * height))
        }
    }
}

struct DiscordSpeakingIndicator {
    enum Shape { case avatar, tile }

    let bounds: CGRect
    let shape: Shape

    func readLabel(in image: CGImage) -> DiscordSpeakerLabel? {
        let region: CGRect
        switch shape {
        case .avatar:
            region = CGRect(x: bounds.maxX + 1, y: bounds.midY - bounds.height * 0.48,
                            width: max(175, bounds.width * 7), height: bounds.height * 0.96)
        case .tile:
            let height = min(48, bounds.height * 0.28)
            region = CGRect(x: bounds.minX + 2, y: bounds.maxY - height,
                            width: bounds.width * 0.72, height: height - 2)
        }
        return matchingLabel(in: DiscordSpeakerLabel.read(in: image, region: region))
    }

    static func readNames(in image: CGImage, beside indicators: [Self]) -> [DiscordSpeakerLabel] {
        let nearby = indicators.compactMap { $0.readLabel(in: image) }
        // A visible roster ring anchors the text column, including the quiet rows.
        guard let avatar = indicators.first(where: {
            $0.shape == .avatar && $0.bounds.maxX < CGFloat(image.width) * 0.55
        }) else { return nearby }
        let ring = avatar.bounds
        let span = max(290, ring.height * 10)
        let roster = CGRect(x: ring.maxX + 1, y: ring.midY - span,
                            width: max(175, ring.width * 7), height: span * 2)
        return nearby + DiscordSpeakerLabel.read(in: image, region: roster).filter { label in
            !nearby.contains { abs($0.bounds.midY - label.bounds.midY) < ring.height * 0.35 }
        }
    }

    func matchingLabel(in labels: [DiscordSpeakerLabel]) -> DiscordSpeakerLabel? {
        let possible: [(label: DiscordSpeakerLabel, score: CGFloat)] = labels.compactMap { label in
            let text = label.bounds
            guard label.name.count <= 80, text.height >= 5 else { return nil }
            switch shape {
            case .avatar:
                let gap = text.minX - bounds.maxX
                let offset = abs(text.midY - bounds.midY)
                guard gap >= -3, gap <= bounds.width * 1.8,
                      offset <= bounds.height * 0.37, text.height <= bounds.height * 0.85 else { return nil }
                return (label, max(0, gap) + offset * 2.5)
            case .tile:
                let offset = bounds.maxY - text.maxY
                let inset = text.minX - bounds.minX
                guard offset >= -2, offset < min(48, bounds.height * 0.28),
                      inset >= 0, inset < bounds.width * 0.48,
                      text.maxX <= bounds.maxX, text.height <= 42 else { return nil }
                return (label, max(0, offset) + inset * 0.7)
            }
        }.sorted { $0.score < $1.score }

        guard let best = possible.first else { return nil }
        if let other = possible.dropFirst().first(where: { $0.label.name != best.label.name }), other.score - best.score < 4 {
            return nil
        }
        return best.label
    }

    static func find(in buffer: CVPixelBuffer) -> [Self] {
        guard CVPixelBufferGetPixelFormatType(buffer) == kCVPixelFormatType_32BGRA,
              CVPixelBufferLockBaseAddress(buffer, .readOnly) == kCVReturnSuccess else { return [] }
        defer { CVPixelBufferUnlockBaseAddress(buffer, .readOnly) }
        guard let pixels = CVPixelBufferGetBaseAddress(buffer)?.assumingMemoryBound(to: UInt8.self) else { return [] }
        let width = CVPixelBufferGetWidth(buffer)
        let height = CVPixelBufferGetHeight(buffer)
        let stride = CVPixelBufferGetBytesPerRow(buffer)
        var mask = [UInt8](repeating: 0, count: width * height)
        mask.withUnsafeMutableBufferPointer { green in
            for y in 0..<height {
                let row = pixels.advanced(by: y * stride)
                for x in 0..<width {
                    let pixel = row.advanced(by: x * 4)
                    let value = Int(pixel[1])
                    if value > 110 && value - Int(pixel[2]) > 39 && value - Int(pixel[0]) > 17 {
                        green[y * width + x] = 1
                    }
                }
            }
        }

        var indicators: [Self] = []
        var component: [Int] = []
        for index in mask.indices where mask[index] != 0 {
            component.removeAll(keepingCapacity: true)
            component.append(index)
            mask[index] = 0
            var minX = index % width
            var maxX = minX
            var minY = index / width
            var maxY = minY
            var head = 0
            while head < component.count {
                let point = component[head]
                head += 1
                let x = point % width
                let y = point / width
                minX = min(minX, x)
                maxX = max(maxX, x)
                minY = min(minY, y)
                maxY = max(maxY, y)
                for row in max(0, y - 1)...min(height - 1, y + 1) {
                    for column in max(0, x - 1)...min(width - 1, x + 1) {
                        let neighbor = row * width + column
                        if mask[neighbor] != 0 {
                            mask[neighbor] = 0
                            component.append(neighbor)
                        }
                    }
                }
            }
            let w = maxX - minX + 1
            let h = maxY - minY + 1
            guard w >= 14, h >= 14 else { continue }
            let box = CGRect(x: minX, y: minY, width: w, height: h)
            let fill = Double(component.count) / Double(w * h)
            if w <= 105, h <= 105, (0.76...1.32).contains(Double(w) / Double(h)), (0.045...0.52).contains(fill),
               isAvatar(component, bounds: box, imageWidth: width) {
                indicators.append(Self(bounds: box, shape: .avatar))
            } else if w >= 95, h >= 55, fill < 0.22,
                      isTile(component, bounds: box, imageWidth: width) {
                indicators.append(Self(bounds: box, shape: .tile))
            }
        }
        return indicators
    }

    private static func isAvatar(_ component: [Int], bounds: CGRect, imageWidth: Int) -> Bool {
        var octants: UInt8 = 0
        var border = 0
        for point in component {
            let x = (CGFloat(point % imageWidth) + 0.5 - bounds.midX) / (bounds.width / 2)
            let y = (CGFloat(point / imageWidth) + 0.5 - bounds.midY) / (bounds.height / 2)
            if (0.55...1.23).contains(x * x + y * y) {
                border += 1
                let quadrant = (x >= 0 ? 0 : 2) + (y >= 0 ? 0 : 4)
                let octant = quadrant + (abs(x) > abs(y) ? 1 : 0)
                octants |= 1 << octant
            }
        }
        return octants.nonzeroBitCount >= 7 && border * 5 >= component.count * 4
    }

    private static func isTile(_ component: [Int], bounds: CGRect, imageWidth: Int) -> Bool {
        var horizontal = [Int](repeating: 0, count: 2)
        var vertical = [Int](repeating: 0, count: 2)
        let border = max(3, min(7, min(bounds.width, bounds.height) * 0.035))
        for point in component {
            let x = CGFloat(point % imageWidth) - bounds.minX
            let y = CGFloat(point / imageWidth) - bounds.minY
            if x > bounds.width * 0.12 && x < bounds.width * 0.88 {
                if y < border { horizontal[0] += 1 }
                if y >= bounds.height - border { horizontal[1] += 1 }
            }
            if y > bounds.height * 0.12 && y < bounds.height * 0.88 {
                if x < border { vertical[0] += 1 }
                if x >= bounds.width - border { vertical[1] += 1 }
            }
        }
        return horizontal.allSatisfy { CGFloat($0) >= bounds.width * 0.55 }
            && vertical.allSatisfy { CGFloat($0) >= bounds.height * 0.55 }
    }
}

struct DiscordSpeakerTimeline {
    struct Frame {
        let time: TimeInterval
        let indicators: [DiscordSpeakingIndicator]
        let manualNames: Set<String>
    }

    private var frames: [Frame] = []

    mutating func observe(_ frame: Frame) {
        frames.append(frame)
        frames.removeAll { $0.time < frame.time - 3 }
    }

    func names(forAudioAt time: TimeInterval, using labels: [DiscordSpeakerLabel]) -> Set<String> {
        // The visible ring can lag the voice slightly, even when both samples use the host clock.
        let target = time + 0.08
        guard let nearest = frames.min(by: { abs($0.time - target) < abs($1.time - target) }) else { return [] }
        // Reuse a recent preceding frame while the window is visually unchanged.
        guard (-0.30...1.5).contains(target - nearest.time) else { return [] }
        return nearest.manualNames.union(nearest.indicators.compactMap { $0.matchingLabel(in: labels)?.name })
    }
}
