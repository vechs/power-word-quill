import AVFoundation
import Foundation

func check(_ condition: Bool, _ message: String) {
    guard condition else {
        FileHandle.standardError.write(Data(("FAIL: " + message + "\n").utf8))
        exit(1)
    }
}

let root = FileManager.default.temporaryDirectory.appendingPathComponent("CallNotesMerge-" + UUID().uuidString)
defer { try? FileManager.default.removeItem(at: root) }
let archive = try TranscriptArchive(folder: root.appendingPathComponent(".callnotes"))
let first = UUID()
let second = UUID()
let early = Date(timeIntervalSince1970: 1_797_012_000)
let late = early.addingTimeInterval(86_400)

func record(_ id: UUID, codec: RecordingCodec, date: Date, sample: Float) throws -> URL {
    let output = try archive.prepareRecording(for: id, start: date, codec: codec)
    let recorder = try SessionAudioRecorder(destination: output, hostStart: 10)
    recorder.ingest(Array(repeating: sample, count: 16_000), source: .microphone, hostTime: 10)
    check(try recorder.finish(), "Native recorder publishes its output")
    return output
}

let nativeAIFF = try record(first, codec: .aiff, date: early, sample: 0.35)
let nativeWAV = try record(second, codec: .wav, date: late, sample: -0.35)
let aiff = try AVAudioFile(forReading: nativeAIFF)
check(aiff.length == 16_000 && aiff.fileFormat.sampleRate == 16_000, "Core Audio opens native AIFF")

for codec in RecordingCodec.allCases where !codec.recordsNatively {
    let file = root.appendingPathComponent("test." + codec.rawValue)
    let raw = root.appendingPathComponent("decoded-" + codec.rawValue + ".pcm")
    try RecordingConversion.transcode(nativeWAV, to: file, codec: codec)
    try RecordingConversion.decodePCM(file, to: raw)
    check(try Data(contentsOf: raw).count >= 30_000, "Round-trip for \(codec.label)")
}
let secondPackage = nativeWAV.deletingLastPathComponent()
try FileManager.default.removeItem(at: secondPackage.appendingPathComponent("recording-format.json"))
check(try archive.recording(for: second)?.codec == .wav, "Older recordings default to WAV")
try archive.finalizeRecording(for: second, codec: .flac)
let sourceRecordings = try archive.loadRecordings()
check(sourceRecordings[first]?.codec == .aiff && sourceRecordings[second]?.codec == .flac,
      "The archive loads each session's actual recording codec")

let lines = [
    TranscriptLine(id: UUID(), session: first, sessionStart: early, time: early.addingTimeInterval(0.25),
                   speaker: "Taylor", source: .microphone, text: "First"),
    TranscriptLine(id: UUID(), session: second, sessionStart: late, time: late.addingTimeInterval(0.5),
                   speaker: "Cameron", source: .discord, text: "Second"),
]
try archive.append(lines[0])
let chapter = ChapterBook.Marker(id: UUID(), lineID: lines[0].id, kind: "chapter", title: "Arrival")
_ = try ChapterBook.request(.save(chapter, new: true), folder: archive.folder, session: first)
let sessions = TranscriptSession.list(lines: lines, recordings: sourceRecordings)
let mark = TranscriptHighlight(lineID: lines[0].id, range: NSRange(location: 0, length: 5), quote: "First")
let merge = SessionMerge(sessions: sessions, lines: lines.reversed(), recordings: sourceRecordings,
                         merged: [:], highlights: [first: [mark]])
let mergedID = UUID()
let mergedFeed = root.appendingPathComponent(mergedID.uuidString + ".jsonl")
try merge.save(name: "Audio merge", mergeAudio: true, codec: .wav,
               id: mergedID, destination: archive, output: mergedFeed)
let copied = try archive.load().filter { $0.session == mergedID }
check(copied.map(\.time) == lines.map(\.time), "The original wall-clock times and chronology survive the merge")
check(copied.map(\.recordingOffset) == [0.25, 1.5], "Offsets follow the actual concatenated audio length")
check(try archive.loadHighlights(for: mergedID).first?.lineID == copied[0].id, "Highlights follow copied entries")
let mergedNotes = try ChapterBook.request(.load, folder: archive.folder, session: mergedID)
check(!mergedNotes.stale && mergedNotes.markers.first?.lineID == copied[0].id, "Merge remaps chapter and refreshes notes")
let combined = try archive.recording(for: mergedID)!
let pcm = root.appendingPathComponent("merged.pcm")
try RecordingConversion.decodePCM(combined.url, to: pcm)
let samples = try Data(contentsOf: pcm)
check(samples.count == 64_000, "The two recordings are joined without a wall-clock gap")
check(samples[8_001] < 127 && samples[48_001] > 127, "Both entry offsets land in their own audio")
let feedRows = try Data(contentsOf: mergedFeed).split(separator: 0x0a).map {
    try JSONDecoder().decode(TranscriptFeedRecord.self, from: Data($0))
}
check(feedRows.map(\.recording_offset_ms) == [250, 1500], "The public feed includes playback offsets")

let textID = UUID()
let textFeed = root.appendingPathComponent(textID.uuidString + ".jsonl")
try merge.save(name: "Text merge", mergeAudio: false, codec: .aiff, id: textID, destination: archive, output: textFeed)
let textCopies = try archive.load().filter { $0.session == textID }
let metadata = try archive.loadMergedSessions()
check(try archive.recording(for: textID) == nil, "Text merge writes no duplicate audio")
for (copy, original) in zip(textCopies, lines) {
    let location = SessionMerge.audioLocation(for: copy, recordings: sourceRecordings, merged: metadata)
    check(location?.0 == original.session && location?.1 == original.time.timeIntervalSince(original.sessionStart),
          "A text-only merge can still seek in its source audio")
}
let listed = TranscriptSession.list(lines: lines + copied + textCopies, recordings: sourceRecordings, merged: metadata)
check(listed[0].name != nil && listed[1].name != nil && listed[2].id == second,
      "Merged items sort above original sessions on the last transcription day")
check(sourceRecordings.values.allSatisfy { FileManager.default.fileExists(atPath: $0.url.path) }, "The merge preserves source audio")

let vault = root.appendingPathComponent("Vault")
try FileManager.default.createDirectory(at: vault.appendingPathComponent(".obsidian"), withIntermediateDirectories: true)
try RustTranscriptStorage.execute("vault_initialize", ["vault": vault.path])
let earliest = TranscriptSession.vaultPosition(first, in: listed)!
let next = TranscriptSession.vaultPosition(second, in: listed)!
let live = TranscriptSession.vaultPosition(UUID(), in: listed, starting: late.addingTimeInterval(30))!
check(earliest.number == 1 && next.number == 2 && live.number == 3 && earliest.date.count == 10,
      "Live and saved notes reverse the full picker, including merge priority")
let spells = vault.appendingPathComponent("Power Word Quill/References/Spells.md")
try "# Shadow Step\nStep from one shadow into another.".write(to: spells, atomically: true, encoding: .utf8)
let synced = try ReferenceLibrary.syncVault(vault.path, folder: archive.folder, previous: nil)!
let docs = try ReferenceLibrary.load(from: archive.folder).documents
check(synced.1.isEmpty && docs.count == 1, "Swift imports vault references through the Rust bridge")
check(try ReferenceLibrary.syncVault(vault.path, folder: archive.folder, previous: synced.0) == nil, "Skip unchanged vault")
let vaultTarget = ChapterBook.Destination(vault: vault.path, campaign: "Adventure", position: next)
let created = try ChapterBook.request(.live, folder: archive.folder, session: second, destination: vaultTarget)
let filename = "Session 002 - \(next.date).md"
check(created.exported?.hasSuffix("/Power Word Quill/Sessions/" + filename) == true, "Create notes before the first line")
let player = vault.appendingPathComponent("Player Notes/Sessions/" + filename)
let custom = try String(contentsOf: player, encoding: .utf8) + "**My clue**"
try custom.write(to: player, atomically: true, encoding: .utf8)
try archive.append(lines[1])
_ = try ChapterBook.request(.generate(model: nil), folder: archive.folder, session: second, destination: vaultTarget)
check(try String(contentsOf: player, encoding: .utf8) == custom, "Refreshing summaries leaves player edits untouched")
check(try String(contentsOfFile: created.exported!, encoding: .utf8).contains("Cameron"), "Summary refresh includes new dialogue")
_ = try ReferenceLibrary.syncVault(nil, folder: archive.folder, previous: synced.0)
check(try ReferenceLibrary.load(from: archive.folder).documents.isEmpty, "Disconnect removes linked references")

let roster = DiscordMemberRoster(members: ["Cameron Brookfield", "Captain Taylor Woods"])
for noise in ["XQTR", "SXQTR", "9A5 S", "Other Member", "   "] {
    check(roster.resolve(noise, ignored: []) == nil, "Unmatched screen text cannot become a campaign speaker")
}
check(DiscordMemberRoster(members: []).resolve("Guest", ignored: []) == "Guest", "Unconfigured rosters still support OCR")
check(DiscordMemberRoster(members: ["Fern"]).resolve("Fern", ignored: []) == "Fern", "Short exact names still work")
check(roster.resolve("Captain Taylor ... • LIV", ignored: []) == "Captain Taylor Woods", "Recognize a unique clipped display name")
check(roster.resolve("Captain Taylor…", ignored: ["Captain Taylor Smith"]) == nil, "Reject ambiguous clipped names")
check(roster.resolve("Sam’s Music Pl", ignored: ["Sam's Music Player"]) == "Sam's Music Player",
      "A cropped ignored label remains excluded")
check(roster.resolve("Cameron Brookfiel", ignored: []) == "Cameron Brookfield", "The roster resolves a one-character OCR omission")
check(roster.resolve("Sam’s Music Player", ignored: ["Sam's Music Player"]) == "Sam's Music Player",
      "Ignored names are recognized despite OCR punctuation")
print("PASS: roster matching, all codecs, mixed-format merge, timestamps, playback, highlights, and sorting")

// Transfer both kinds of merge, without accidentally copying the source sessions.
let label: String = try RustTranscriptStorage.value("rename_session", [
    "folder": archive.folder.path, "session": textID.uuidString, "name": "  The return  ",
])
let portable = root.appendingPathComponent("transfer.zip")
let campaign = Campaign(id: UUID(), name: "Adventure", serverName: "The Table",
                        channelMembers: ["Taylor", "Cameron"], defaultActors: ["Taylor": "Mira"])
try await TranscriptZIP.export(to: portable, campaign: campaign, folder: archive.folder,
                               lines: copied + textCopies, recordings: [mergedID: combined],
                               references: ReferenceLibrary(), highlights: [:])
let target = try CampaignStorage(root: root.appendingPathComponent("another computer"))
let restored = try TranscriptZIP.restore(portable, root: target.root)
let transferred = try target.archive(for: restored.campaign)
check(restored.sessions == 2 && !restored.legacy && restored.campaign.defaultActor(for: "Taylor") == "Mira",
      "The import creates a campaign with the original roster")
check(try transferred.loadSessionNames()[textID] == label && label == "The return", "The custom session name transfers")
check(try transferred.loadMergedSessions()[textID]?.name == "Text merge", "Renaming preserves the original merge")
let importedNotes = try ChapterBook.request(.load, folder: transferred.folder, session: mergedID)
check(importedNotes.markers.first?.lineID == copied[0].id && !importedNotes.stale, "ZIP restores chapters and notes")
let importedLines = try transferred.load()
check(importedLines.count == 4 && Set(importedLines.map(\.id)) == Set((copied + textCopies).map(\.id)),
      "The imported archive contains exactly the selected sessions")
let shared = try transferred.loadSharedRecordings()
check(shared.count == 2 && shared[first]?.codec == .aiff && shared[second]?.codec == .flac,
      "Text-only merge sources are shared recordings")
check(try Data(contentsOf: shared[first]!.url) == Data(contentsOf: nativeAIFF), "Source audio bytes are preserved")
let importedAudio = try transferred.recording(for: mergedID)!
for source in ["microphone", "discord"] {
    let ext = source + ".wav"
    let original = combined.url.deletingPathExtension().appendingPathExtension(ext)
    let restored = importedAudio.url.deletingPathExtension().appendingPathExtension(ext)
    let sharedTrack = shared[first]!.url.deletingPathExtension().appendingPathExtension(ext)
    check(try Data(contentsOf: original).count == 64_044, "Merged tracks have the same duration as the mix")
    check(try Data(contentsOf: original) == Data(contentsOf: restored), "ZIP preserves merged " + source)
    check(try Data(contentsOf: sharedTrack).count == 32_044, "ZIP preserves shared " + source)
}
check(try Data(contentsOf: importedAudio.url) == Data(contentsOf: combined.url), "Combined audio bytes are preserved")
check(try transferred.loadHighlights(for: mergedID).first?.lineID == copied[0].id, "Highlight anchors are preserved")
let importedFeed = target.output(for: textID, campaign: restored.campaign)
check(try Data(contentsOf: importedFeed) == Data(contentsOf: textFeed), "The published prefix is byte identical")
let editor = try TranscriptFeed(journal: transferred.journal(for: textID), output: importedFeed)
try editor.correct(textCopies[0], with: .text("Edited after import"), now: late)
_ = try editor.publishDue(now: late)
check(try transferred.load().first(where: { $0.id == textCopies[0].id })?.text == "Edited after import",
      "Restored sequences remain editable")
let another = try TranscriptZIP.restore(portable, root: target.root)
check(another.campaign.name == "Adventure (2)" && another.campaign.id != restored.campaign.id,
      "Reimport keeps existing work")
check(try transferred.load().first(where: { $0.id == textCopies[0].id })?.text == "Edited after import",
      "Reimport never overwrites changes")
print("PASS: Swift ZIP round trip, scoped sessions, names, highlights, both merge types, edits and conflicts")

do {
    let secret = try FoundryRegistration.generate()
    check(secret.count == 64 && secret.allSatisfy(\.isHexDigit), "Foundry generates a 256-bit player token")
    let config = FoundryRegistration(url: "https://relay.example.org", secret: secret)
    try config.validate()
    try FoundryRegistration.save(config, to: archive.folder)
    check(try FoundryRegistration.load(from: archive.folder) == config, "Campaign registration persists")
    var filtered = config
    filtered.excluded = ["chat", "encounter"]
    try FoundryRegistration.save(filtered, to: archive.folder)
    check(try FoundryRegistration.load(from: archive.folder) == filtered, "Per-campaign Foundry exclusions persist")
    do {
        try FoundryRegistration(url: "http://relay.example.org", secret: secret).validate()
        check(false, "Refuse plaintext relay connections")
    } catch {}
    let event = FoundryEvent(id: "evt01", kind: "roll", user: "Taylor", token: "Mira", text: "Roll · 12", total: 12)
    let row = event.line(session: first, start: early, received: early.addingTimeInterval(0.75), timeline: CaptureTimeline())!
    let table = SessionMerge(sessions: sessions, lines: lines + [row], recordings: sourceRecordings, merged: [:], highlights: [:])
    let id = UUID()
    let feedURL = root.appendingPathComponent(id.uuidString + ".jsonl")
    try table.save(name: "Session with rolls", mergeAudio: false, codec: .aiff, id: id, destination: archive, output: feedURL)
    let rows = try archive.load().filter { $0.session == id }
    check(rows.count == 3 && rows[1].foundry == event && rows[1].audioSessionID == first, "Merged event keeps source metadata")
    let zip = root.appendingPathComponent("table.zip")
    try await TranscriptZIP.export(to: zip, campaign: campaign, folder: archive.folder, lines: rows,
                                   recordings: [:], references: ReferenceLibrary(), highlights: [:])
    let result = try TranscriptZIP.restore(zip, root: target.root)
    let copy = try target.archive(for: result.campaign)
    let restoredRows = try copy.load()
    check(restoredRows.count == 3 && restoredRows[1].foundry == event && restoredRows[1].recordingOffset == 0.75,
          "Foundry events survive session transfer with playback timing")
    check(try FoundryRegistration.load(from: copy.folder) == nil, "ZIP excludes player credentials")
    try FoundryRegistration.save(nil, to: archive.folder)
    check(try FoundryRegistration.load(from: archive.folder) == nil, "Remove only the campaign registration")
    print("PASS: Foundry registration, feed, merged timestamps and portable ZIP")
}
