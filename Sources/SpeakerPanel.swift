import SwiftUI

struct SpeakerPanel: View {
    @ObservedObject var call: CallSession
    @ObservedObject var preview: DiscordPreview
    var previewWidth: CGFloat = 360
    var onEnlarge: (() -> Void)?
    @ViewState private var draft: CGRect?
    @ViewState private var lookupID = UUID()
    @ViewState private var name = ""
    @ViewState private var candidates: [String] = []
    @ViewState private var reading = false

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Text("Discord speakers").font(.system(size: 25, design: .serif))
                Spacer()
                if let onEnlarge, preview.image != nil {
                    Button("Enlarge preview", systemImage: "arrow.up.left.and.arrow.down.right", action: onEnlarge)
                        .labelStyle(.iconOnly).buttonStyle(.borderless)
                }
            }
            if call.state != .live {
                Text("Speaker detection starts with your transcript.")
                    .font(.callout).foregroundStyle(.secondary)
            } else if call.capturePaused {
                Text("Speaker detection is paused.").font(.callout).foregroundStyle(.secondary)
            } else if let image = preview.image {
                Text("Keep Discord’s voice roster or call tiles visible. Call Notes reads names beside active speaking rings automatically.")
                    .font(.callout).foregroundStyle(.secondary)
                Text(detectionStatus).font(.caption).foregroundStyle(.secondary)
                if call.ignoredSpeakers.skipsUnidentified {
                    Text("Unidentified Discord audio is skipped.")
                        .font(.caption).foregroundStyle(.secondary)
                }
                RingPreview(image: image, regions: call.regions, active: call.active, draft: draft, width: previewWidth) { region in
                    recognizeName(image: image, ring: region)
                }
                Text("If a name is missed, drag around the avatar while they’re quiet to mark it manually.")
                    .font(.caption).foregroundStyle(.secondary)
                if let draft {
                    HStack {
                        TextField(reading ? "Reading Discord name…" : "Discord display name", text: $name)
                            .textFieldStyle(.roundedBorder).onSubmit { save(draft) }
                        Button("Add") { save(draft) }
                            .disabled(name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                        Button("Cancel", systemImage: "xmark") { clearDraft() }
                            .labelStyle(.iconOnly).buttonStyle(.borderless)
                    }
                    if candidates.count > 1 {
                        Menu("Other text nearby") {
                            ForEach(candidates, id: \.self) { candidate in
                                Button(candidate) { name = candidate }
                            }
                        }.controlSize(.small)
                    }
                }
                if !call.regions.isEmpty {
                    ScrollView {
                        VStack(alignment: .leading, spacing: 9) {
                            ForEach(call.regions) { region in
                                HStack(spacing: 9) {
                                    Circle().fill(call.active.contains(region.name) ? accentColor : Color.secondary.opacity(0.4))
                                        .frame(width: 7, height: 7)
                                    Text(region.name).font(.callout).lineLimit(1)
                                    Spacer()
                                    if call.ignoredSpeakers.contains(region.name) {
                                        Text("Ignored").font(.caption).foregroundStyle(.secondary)
                                    }
                                    Button("Remove \(region.name)", systemImage: "minus.circle") {
                                        call.removeRegion(region.id)
                                    }.labelStyle(.iconOnly).buttonStyle(.borderless)
                                }
                            }
                        }.padding(.vertical, 5)
                    }.frame(maxHeight: 150)
                }
            } else {
                ProgressView("Waiting for a Discord window frame…")
                    .controlSize(.small)
            }
        }.onChange(of: call.state) { _, state in
            if state != .live { clearDraft() }
        }
    }

    private var detectionStatus: String {
        if !call.active.isEmpty {
            return "Detected " + call.active.sorted().joined(separator: ", ")
        }
        if call.detectedSpeakingIndicators > 0 { return "Speaking indicator visible. Reading the name…" }
        return "Watching Discord for speaking indicators."
    }

    private var accentColor: Color { .accentColor }

    private func recognizeName(image: CGImage, ring: CGRect) {
        let id = UUID()
        lookupID = id
        draft = ring
        name = ""
        candidates = []
        reading = true
        Task {
            let names = await Task.detached(priority: .userInitiated) {
                SpeakerNameReader.suggestions(in: image, beside: ring)
            }.value
            guard lookupID == id else { return }
            reading = false
            candidates = names
            if name.isEmpty { name = names.first ?? "" }
        }
    }

    private func save(_ ring: CGRect) {
        guard !name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return }
        call.addRegion(name: name, rect: ring)
        clearDraft()
    }

    private func clearDraft() {
        lookupID = UUID()
        draft = nil
        name = ""
        reading = false
        candidates = []
    }
}

private struct RingPreview: View {
    let image: CGImage
    let regions: [SpeakerRegion]
    let active: Set<String>
    let draft: CGRect?
    let width: CGFloat
    let onSelect: (CGRect) -> Void
    @ViewState private var drag: CGRect?

    var body: some View {
        GeometryReader { geometry in
            let size = geometry.size
            let scale = min(size.width / CGFloat(image.width), size.height / CGFloat(image.height))
            let canvas = CGSize(width: CGFloat(image.width) * scale, height: CGFloat(image.height) * scale)
            ZStack(alignment: .topLeading) {
                Image(decorative: image, scale: 1)
                    .resizable().frame(width: canvas.width, height: canvas.height)
                ForEach(regions) { region in
                    outline(region.rect, in: canvas, color: active.contains(region.name) ? .green : .white)
                }
                if let candidate = drag ?? draft {
                    outline(candidate, in: canvas, color: .yellow)
                }
            }
            .frame(width: canvas.width, height: canvas.height)
            .contentShape(Rectangle())
            .gesture(DragGesture(minimumDistance: 4)
                .onChanged { gesture in drag = rectangle(gesture, in: canvas) }
                .onEnded { gesture in
                    let rect = rectangle(gesture, in: canvas)
                    drag = nil
                    if rect.width * CGFloat(image.width) >= 8 && rect.height * CGFloat(image.height) >= 8 {
                        onSelect(rect)
                    }
                })
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .frame(height: min(width * 0.79, width * CGFloat(image.height) / CGFloat(image.width)))
        .background(.black, in: RoundedRectangle(cornerRadius: 9))
        .clipShape(RoundedRectangle(cornerRadius: 9))
        .accessibilityLabel("Discord window preview. Drag around an avatar to mark its speaking ring.")
    }

    private func rectangle(_ gesture: DragGesture.Value, in size: CGSize) -> CGRect {
        let x1 = max(0, min(1, gesture.startLocation.x / size.width))
        let x2 = max(0, min(1, gesture.location.x / size.width))
        let y1 = max(0, min(1, gesture.startLocation.y / size.height))
        let y2 = max(0, min(1, gesture.location.y / size.height))
        return CGRect(x: min(x1, x2), y: min(y1, y2), width: abs(x2 - x1), height: abs(y2 - y1))
    }

    private func outline(_ rect: CGRect, in size: CGSize, color: Color) -> some View {
        RoundedRectangle(cornerRadius: 2)
            .strokeBorder(color, lineWidth: 1.5)
            .frame(width: rect.width * size.width, height: rect.height * size.height)
            .offset(x: rect.minX * size.width, y: rect.minY * size.height)
            .allowsHitTesting(false)
    }
}
