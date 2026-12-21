import Foundation

func check(_ condition: Bool, _ message: String) {
    guard condition else {
        FileHandle.standardError.write(Data(("FAIL: " + message + "\n").utf8))
        exit(1)
    }
}

func decode(_ bytes: Data) throws -> [[String: Any]] {
    try bytes.split(separator: 0x0a).map {
        try JSONSerialization.jsonObject(with: Data($0)) as! [String: Any]
    }
}

let root = FileManager.default.temporaryDirectory.appendingPathComponent("CallNotesFeed-" + UUID().uuidString)
defer { try? FileManager.default.removeItem(at: root) }
let archive = try TranscriptArchive(folder: root.appendingPathComponent("archive"))
let session = UUID()
let location = TranscriptFeed.output(for: session, folder: root.appendingPathComponent("Transcript"))
let journal = try archive.journal(for: session)
let writer = try TranscriptFeed(journal: journal, output: location)
let start = Date(timeIntervalSince1970: 1_797_012_000)
let first = TranscriptLine(id: UUID(), session: session, sessionStart: start, time: start,
                           speaker: "Archie", source: .discord, text: "🎲 The text was misheard.", durationMs: 2100)
let second = TranscriptLine(id: UUID(), session: session, sessionStart: start, time: start.addingTimeInterval(12.4),
                            speaker: "Archie", source: .discord, text: "When did you first learn?", durationMs: 3700)
try writer.openOutput()
let readerA = try FileHandle(forReadingFrom: location)
let readerB = try FileHandle(forReadingFrom: location)

try writer.addSpeech(first, publishAt: start.addingTimeInterval(3))
try writer.correct(first, with: .actor("Kelemvor"), now: start.addingTimeInterval(1))
try writer.addSpeech(second, publishAt: start.addingTimeInterval(4))
try writer.correct(first, with: .text("🎲 The text was corrected.\nThis stays on one JSONL line."),
                   now: start.addingTimeInterval(2))
let due = try writer.publishDue(now: start.addingTimeInterval(2.9))
check(due == start.addingTimeInterval(3), "Before the speech deadline nothing can be published")
check(try Data(contentsOf: location).isEmpty, "Readers see the empty feed until the deadline")

let next = try writer.publishDue(now: start.addingTimeInterval(3))
check(next == start.addingTimeInterval(4), "Every speech record has its own deadline")
let prefix = try readerA.readToEnd() ?? Data()
let prefixB = try readerB.readToEnd() ?? Data()
check(prefix == prefixB, "Two already-open readers see the same append")
let firstTwo = try decode(prefix)
check(firstTwo.count == 2, "The early actor correction follows its original speech")
let speech = firstTwo[0]
check(Set(speech.keys) == ["seq", "type", "start_ms", "end_ms", "speaker", "actor", "text"], "Exact speech schema")
check(speech["seq"] as? Int == 1 && speech["type"] as? String == "speech", "First speech sequence and type")
check(speech["start_ms"] as? Int == 0 && speech["end_ms"] as? Int == 2100, "Time zero is the capture origin")
check(speech["actor"] is NSNull && speech["speaker"] as? String == "Archie", "The actor starts unassigned")
check(Set(firstTwo[1].keys) == ["seq", "type", "ref", "actor"], "Actor correction contains only the actor change")
check(firstTwo[1]["ref"] as? Int == 1 && firstTwo[1]["actor"] as? String == "Kelemvor", "Actor correction refers to the original")

let done = try writer.publishDue(now: start.addingTimeInterval(4))
check(done == nil, "All eligible records are appended")
let tail = try readerA.readToEnd() ?? Data()
let tailB = try readerB.readToEnd() ?? Data()
check(tail == tailB, "Both readers keep the same append position")
let nextTwo = try decode(tail)
check(nextTwo.count == 2 && nextTwo[0]["start_ms"] as? Int == 12400 && nextTwo[0]["end_ms"] as? Int == 16100,
      "Start and end use relative milliseconds")
check(Set(nextTwo[1].keys) == ["seq", "type", "ref", "text"], "Text correction contains only the text change")
check(nextTwo[1]["ref"] as? Int == 1 && nextTwo[1]["seq"] as? Int == 4, "A later correction still refers to the original")
let complete = try Data(contentsOf: location)
check(complete == prefix + tail, "Earlier bytes stay intact")

try writer.correct(first, with: .actor(nil), now: start.addingTimeInterval(5))
let journalEntries = try TranscriptFeed.read(journal)
let encoder = JSONEncoder()
encoder.outputFormatting = [.sortedKeys]
let lastEvent = try encoder.encode(journalEntries.last!.record)
let file = try FileHandle(forWritingTo: location)
try file.seekToEnd()
try file.write(contentsOf: lastEvent.prefix(19))
try file.close()

let recovered = try TranscriptFeed(journal: journal, output: location)
_ = try recovered.publishDue(now: start.addingTimeInterval(6))
let repaired = try Data(contentsOf: location)
check(repaired == complete + lastEvent + Data([0x0a]), "Restart completes a partial append without rewriting reader offsets")
let finalRows = try decode(repaired)
check(finalRows.last?["actor"] is NSNull && finalRows.last?["ref"] as? Int == 1, "Clearing an actor writes null")
let loaded = try archive.load()
check(loaded.count == 2 && loaded[0].actor == nil && loaded[0].text.contains("was corrected"), "Archive replays edits on restart")
check(loaded[0].originalText == first.text, "Archive keeps original wording for highlight anchors")
try archive.move(session, toBin: true)
check(try archive.load(inBin: true).first?.text == loaded[0].text, "Binning retains corrections")
try archive.move(session, toBin: false)
check(try archive.feedSessions() == [session], "Restored sessions retain live feed history")
print("PASS: live delays, exact JSON schemas, two simultaneous readers, partial-write recovery, and durable corrections")

let overlap = TranscriptLine(id: UUID(), session: session, sessionStart: start, time: start.addingTimeInterval(7),
                             speaker: "Archie / Grimnar", source: .discord, text: "We heard both.",
                             durationMs: 1500, speakerDurationsMs: ["Archie": 1150, "Grimnar": 700])
let resumed = try TranscriptFeed(journal: archive.journal(for: session), output: location)
try resumed.addSpeech(overlap, publishAt: start.addingTimeInterval(7))
try resumed.correct(overlap, with: .speaker("Archie"), now: start.addingTimeInterval(7))
_ = try resumed.publishDue(now: start.addingTimeInterval(7))
let overlapRows = Array(try decode(Data(contentsOf: location)).suffix(2))
check(overlapRows[0]["speaker_durations_ms"] as? [String: Int] == ["Archie": 1150, "Grimnar": 700],
      "Overlapping speech retains each person's duration")
check(Set(overlapRows[1].keys) == ["seq", "type", "ref", "speaker"]
      && overlapRows[1]["ref"] as? Int == overlapRows[0]["seq"] as? Int,
      "Speaker correction references the original and changes only speaker")
check(try archive.load().first { $0.id == overlap.id }?.speaker == "Archie", "Speaker corrections replay in the archive")

try resumed.correct(first, with: .actor("Kelemvor"), now: start)
try resumed.correct(first, with: .entry(speaker: "Grimnar", actor: .some(nil), text: "Revised transcript."), now: start)
_ = try resumed.publishDue(now: start.addingTimeInterval(7))
let combined = try decode(Data(contentsOf: location)).last!
check(Set(combined.keys) == ["seq", "type", "ref", "speaker", "actor", "text"], "The entry edit emits one correction with all changed fields")
check(combined["ref"] as? Int == 1 && combined["actor"] is NSNull, "Combined edits refer to the original and can clear the actor")
let edited = try archive.load()
check(edited[0].speaker == "Grimnar" && edited[0].actor == nil && edited[0].text == "Revised transcript.",
      "The archive replays every field from the same correction")
check(edited.first { $0.id == overlap.id }?.speaker == "Archie" && edited.first { $0.id == second.id }?.text == second.text,
      "The entry edit leaves its neighbours unchanged")
_ = try TranscriptFeed(journal: archive.journal(for: session), output: location).publishDue(now: start)
print("PASS: single-entry multi-field correction and feed restart")

var editedSpeaker = second
editedSpeaker.speaker = "Grimnar"
var rows = TranscriptPanelRow.layout([first, editedSpeaker]) { _ in true }
check(rows.count == 2 && rows[1].startsPanel, "Different speakers occupy separate panels")
editedSpeaker.apply(.speaker(first.speaker))
rows = TranscriptPanelRow.layout([first, editedSpeaker]) { _ in true }
check(rows.count == 2 && !rows[0].endsPanel && !rows[1].startsPanel, "A speaker correction joins adjacent entries with the same actor")
editedSpeaker.apply(.actor("Kelemvor"))
rows = TranscriptPanelRow.layout([first, editedSpeaker]) { _ in true }
check(rows.count == 2 && rows[0].endsPanel && rows[1].startsPanel, "Different actors stay in separate panels after a speaker correction")
print("PASS: speaker corrections regroup entries only when actors match")

let mergedID = UUID()
let combinedCopy = TranscriptLine(id: UUID(), session: mergedID, sessionStart: start, time: first.time,
                                  speaker: first.speaker, source: first.source, text: first.text,
                                  originLineID: first.id)
let history = [combinedCopy, first, second]
check(TranscriptLine.hidingMergedCopies(history) { _ in false }.map(\.id) == [first.id, second.id],
      "All sessions shows the originals even when the merged copy sorts first")
check(TranscriptLine.hidingMergedCopies(history) { $0.id == first.id }.first?.id == combinedCopy.id,
      "A saved merged copy is visible when its original entry is in the Bin")
check(history.filter { $0.session == mergedID }.map(\.id) == [combinedCopy.id],
      "Selecting a merged session still shows its own entry")
print("PASS: merged copies are shown once in All Sessions")

let beforeInsert = try Data(contentsOf: location)
let manual = TranscriptLine(id: UUID(), session: session, sessionStart: start, time: start,
                            speaker: "Discord speaker", source: .discord, text: "", recordingOffset: 1.25)
let nested = TranscriptLine(id: UUID(), session: session, sessionStart: start, time: start,
                            speaker: "Discord speaker", source: .discord, text: "")
try resumed.insert(manual, after: first.id, now: start)
let reopened = try TranscriptFeed(journal: archive.journal(for: session), output: location)
try reopened.insert(nested, after: manual.id, now: start)
try reopened.correct(manual, with: .text("Recovered speech"), now: start)
_ = try reopened.publishDue(now: start.addingTimeInterval(7))
let withInserts = try Data(contentsOf: location)
check(withInserts.starts(with: beforeInsert), "Manual inserts preserve all existing JSONL bytes")
let inserts = Array(try decode(withInserts).suffix(3))
check(inserts[0]["manual"] as? Int == 1 && inserts[0]["after"] as? Int == 1 && inserts[0]["after_type"] as? String == "seq",
      "The first insertion points at the speech sequence")
check(inserts[1]["manual"] as? Int == 2 && inserts[1]["after"] as? Int == 1 && inserts[1]["after_type"] as? String == "manual",
      "The second insertion points at the manual entry and keeps counting after reopening")
check(inserts[2]["ref"] as? Int == inserts[0]["seq"] as? Int, "Edits refer to the insertion’s append sequence")
let withManualRows = try archive.load()
check(withManualRows.map(\.id) == [first.id, manual.id, nested.id, overlap.id, second.id],
      "Manual entries occupy their insertion position even at an identical timestamp")
check(withManualRows[1].recordingOffset == 1.25 && withManualRows[1].text == "Recovered speech",
      "A manual entry retains its waypoint and later edits")
print("PASS: durable manual ordering, unchanged JSONL prefix, and seek metadata")

let dayOne = Calendar.current.startOfDay(for: start).addingTimeInterval(18 * 3600)
let dayTwo = Calendar.current.date(byAdding: .day, value: 7, to: dayOne)!
let dayRows = [dayOne, dayTwo].map { time in
    TranscriptLine(id: UUID(), session: session, sessionStart: dayOne, time: time,
                   speaker: "Archie", source: .discord, text: "Flagged dialogue", durationMs: 500)
}
let separated = TranscriptPanelRow.layout(dayRows, separateDays: true) { _ in true }
check(separated[0].endsPanel && separated[1].startsPanel, "All Sessions starts a new speaker panel at a date boundary")
check(separated.allSatisfy(\.startsDay), "Each day's first entry carries its date separator")
let filteredDay = TranscriptPanelRow.layout(dayRows, separateDays: true) { $0.time == dayTwo }
check(filteredDay.first?.startsDay == true, "Filtering to a later day still shows the date")
let withinSession = TranscriptPanelRow.layout(dayRows) { _ in true }
check(!withinSession[0].endsPanel && !withinSession[1].startsPanel, "A selected session keeps contiguous dialogue grouped across midnight")
let reviewEntries = [
    TranscriptLine(id: UUID(), session: session, sessionStart: dayOne, time: dayTwo,
                   speaker: "Discord speaker", source: .discord, text: "Unknown"),
    TranscriptLine(id: UUID(), session: session, sessionStart: dayOne, time: dayOne,
                   speaker: "Discord speaker", source: .discord, text: "Unknown")
]
let reviewArgs: [String: Any] = ["folder": archive.folder.path,
                                "entries": try RustTranscriptStorage.encoded(reviewEntries),
                                "speakers": ["Archie"], "actors": []]
let queued: [ReviewFinding] = try RustTranscriptStorage.value("review_scan", reviewArgs)
check(queued.map(\.id) == [reviewEntries[1].id, reviewEntries[0].id], "The shared review queue is chronological across dates")
try RustTranscriptStorage.execute("review_mark", ["folder": archive.folder.path,
                                                 "entry": try RustTranscriptStorage.encoded(reviewEntries[1])])
let remaining: [ReviewFinding] = try RustTranscriptStorage.value("review_scan", reviewArgs)
check(remaining.map(\.id) == [reviewEntries[0].id], "Saving a review removes that entry from subsequent scans")
print("PASS: date boundaries and persistent review ordering")

var selection = TranscriptSelection()
let order = withManualRows.map(\.id)
selection.select(first.id)
selection.select(second.id, toggling: true)
selection.select(overlap.id, extending: true, in: order)
check(!selection.active && selection.ids.isEmpty, "Ordinary row clicks cannot start Multi-Select")
selection.begin(at: manual.id)
check(selection.active && selection.ids == [manual.id], "Explicit Multi-Select starts on exactly one row")
selection.select(overlap.id, extending: true, in: order)
check(selection.ids == [manual.id, nested.id, overlap.id], "A range uses displayed order, including nested inserts")
check(selection.step(-1, in: order) == nested.id && selection.ids == [manual.id, nested.id], "Reversing the range shrinks it")
selection.select(second.id, toggling: true)
check(selection.step(-1, in: order) == overlap.id && selection.ids == [manual.id, nested.id, overlap.id, second.id],
      "Extending a Control-click keeps earlier picks")
selection.select(nested.id, toggling: true)
check(!selection.ids.contains(nested.id), "A second Control-click removes a pick")
selection.select(first.id)
selection.select(second.id, extending: true, in: [first.id, second.id])
check(selection.ids == [first.id, second.id], "Search-hidden entries are not selected by a range")
print("PASS: multi-selection, manual entry ordering and filtered ranges")

let scratch = try TranscriptArchive(folder: root.appendingPathComponent(".callnotes"))
let nextSession = UUID()
func roster(_ action: ActorRoster.Action, _ id: UUID, name: String = "", group: String = "",
            inherit: UUID? = nil) throws -> ActorRoster {
    try ActorRoster.update(folder: scratch.folder, session: id, inherit: inherit, action: action, name: name, group: group)
}
_ = try roster(.group, session, group: "Guild")
let stage = try roster(.add, session, name: "Former Herald", group: "Guild")
check(stage.current == ["Former Herald"] && stage.groups["Guild"] == stage.current, "Adding an actor to a group stages it")
let inherited = try roster(.load, nextSession, inherit: session)
check(inherited.current == stage.current, "A new session inherits the previous cast")
let dismissed = try roster(.dismiss, nextSession, name: "Former Herald")
check(dismissed.current.isEmpty && dismissed.actors == stage.current, "Dismissing preserves the campaign actor")
check(try roster(.load, session).current == stage.current, "An older session keeps its original cast")
check(try roster(.import, nextSession, name: "Former Herald").current == stage.current, "Import restores a cast member")
check(try roster(.remove, nextSession, name: "Former Herald").actors.isEmpty, "Roster removal persists")

let referenceURL = root.appendingPathComponent("Example.md")
try "# Trade Routes\nEvery merchant needs a permit.".write(to: referenceURL, atomically: true, encoding: .utf8)
let referenceLibrary = try ReferenceLibrary.importing([referenceURL], into: scratch.folder)
let citation = referenceLibrary.references(in: "Trade routes")
check(citation.count == 1 && referenceLibrary.documents[0].active, "New documents offer suggestions")
let disabled = try ReferenceLibrary.toggling(citation[0].document, in: scratch.folder)
check(disabled.references(in: "Trade routes").isEmpty && disabled.section(for: citation[0]) != nil,
      "A disabled reference remains readable")
check(try ReferenceLibrary.load(from: scratch.folder).documents[0].active == false, "Reference status survives reopening")
let enabled = try ReferenceLibrary.toggling(citation[0].document, in: scratch.folder)
check(enabled.references(in: "Trade routes") == citation, "Reactivation immediately restores citations with stable identifiers")
check(try ReferenceLibrary.load(from: scratch.folder).references(in: "Trade routes") == citation,
      "Reactivated references still offer suggestions after reopening")
print("PASS: session casts, actor groups, imports and persistent reference activation")

// Every actor appears twice when the whole catalogue is on stage. SwiftUI
// must keep all of their session and catalogue controls independently addressable.
let names = (1...120).map { "Actor \($0)" }
let fullCast = ActorRoster(actors: names, groups: ["Guild": Array(names.prefix(40))], current: names)
func actorRows(collapsing sections: Set<ActorSection>) -> [ActorSection.Member] {
    ActorSection.current.rows(fullCast.current, collapsed: sections)
    + ActorSection.group("Guild").rows(fullCast.groups["Guild"]!, collapsed: sections)
    + ActorSection.ungrouped.rows(fullCast.ungrouped, collapsed: sections)
}
check(Set(actorRows(collapsing: [])).count == 240, "Cast and catalogue rows have independent identities")
check(actorRows(collapsing: [.current]).map(\.name) == names, "Collapsing Current Actors leaves the full catalogue")
check(actorRows(collapsing: [.group("Guild")]).count == 200, "Named groups collapse independently")
check(actorRows(collapsing: [.current, .ungrouped]).map(\.name) == Array(names.prefix(40)), "Ungrouped collapses independently")
check(ActorSection.group("Ungrouped") != .ungrouped, "Group names cannot shadow built-in sections")
var moved = fullCast
moved.groups["Guild"]!.append(names[41])
moved.current.remove(at: 1)
let afterMove = ActorSection.ungrouped.rows(moved.ungrouped, collapsed: [])
check(afterMove[1].name == names[42] && afterMove.count == 79, "Moving a middle row closes its Ungrouped slot")
check(ActorSection.current.rows(moved.current, collapsed: [])[1].name == names[2], "The cast closes a dismissed row")
check(moved.actors == names, "Changing the cast or group does not delete catalogue entries")
print("PASS: independent actor sections and unique identities across a large overlapping cast")

let audio = try scratch.prepareRecording(for: session, start: start)
try Data("recording".utf8).write(to: audio)
try scratch.append(first)
let retained = TranscriptLine(id: UUID(), session: mergedID, sessionStart: start, time: start,
                              speaker: "Archie", source: .discord, text: "Retained", audioSessionID: session, recordingOffset: 1.5)
try scratch.append(retained)
try scratch.append(combinedCopy)
try scratch.writeBinnedEntries([combinedCopy.id], for: mergedID)
try scratch.move(session, toBin: true)
try RustTranscriptStorage.execute("empty_bin", ["folder": scratch.folder.path])
check(try scratch.load(inBin: true).isEmpty, "Binned sessions cannot be restored after confirmation")
check(try scratch.load().map(\.id) == [retained.id], "Only binned entries are removed from retained sessions")
check(try scratch.loadSharedRecordings()[session]?.start == start, "Merged audio remains available after emptying the Bin")
print("PASS: permanent removal retains shared recordings and unrelated entries")

let presets: [String: [String]] = try RustTranscriptStorage.value("assistant", ["input": ["action": "models"]])
for key in ["openai", "gemini", "claude", "ollama"] {
    check(presets[key]?.first?.isEmpty == false, "Each provider has a default model from the shared backend")
}
print("PASS: provider menus use the shared Rust model presets")

// Linux emits lower-case UUIDs, unescaped slashes and a different key order.
let portableID = UUID()
let portableJournal = try archive.journal(for: portableID)
let portableFeed = root.appendingPathComponent("foreign.jsonl")
let portableWriter = try TranscriptFeed(journal: portableJournal, output: portableFeed)
let portableLine = TranscriptLine(id: UUID(), session: portableID, sessionStart: start, time: start,
                                  speaker: "A", source: .discord, text: "One/two", audioSessionID: session)
try portableWriter.addSpeech(portableLine, publishAt: start)
let foreign = Data(#"{"type":"speech","seq":1,"audio_session_id":"\#(session.uuidString.lowercased())","speaker":"A","text":"One/two","actor":null,"start_ms":0,"end_ms":0}"#.utf8) + Data([0x0a])
try foreign.write(to: portableFeed)
try portableWriter.correct(portableLine, with: .speaker("B"), now: start)
_ = try portableWriter.publishDue(now: start)
let continued = try Data(contentsOf: portableFeed)
check(try continued.starts(with: foreign) && decode(continued).count == 2, "A Linux JSONL prefix survives an edit on macOS")
let altered = Data(String(decoding: foreign, as: UTF8.self).replacingOccurrences(of: "One/two", with: "Different").utf8)
try altered.write(to: portableFeed)
do {
    try TranscriptFeed(journal: portableJournal, output: portableFeed).openOutput()
    check(false, "A conflicting published feed must be rejected")
} catch {
    check(try Data(contentsOf: portableFeed) == altered, "A conflict leaves published bytes alone")
}
print("PASS: cross-platform feed continuation and conflict detection")

do {
    let sid = UUID()
    let folder = root.appendingPathComponent("merge-entries")
    let scratch = try TranscriptArchive(folder: folder)
    let journal = try scratch.journal(for: sid)
    let output = TranscriptFeed.output(for: sid, folder: root)
    let feed = try TranscriptFeed(journal: journal, output: output)
    let rows = ["Efforts.", "and...", "deliberations."].enumerated().map { index, text in
        TranscriptLine(id: UUID(), session: sid, sessionStart: start, time: start.addingTimeInterval(Double(index)),
                       speaker: "Red", source: .discord, text: text, durationMs: 750, recordingOffset: Double(index))
    }
    for row in rows { try feed.addSpeech(row, publishAt: start) }
    _ = try feed.publishDue(now: start)
    let prefix = try Data(contentsOf: output)
    let fields: [String: Any] = ["folder": folder.path, "session": sid.uuidString, "id": rows[0].id.uuidString]
    let scene = ChapterBook.Marker(id: UUID(), lineID: rows[2].id, kind: "scene", title: "Deliberations")
    let notes = try ChapterBook.request(.save(scene, new: true), folder: folder, session: sid)
    check(notes.markers.first?.lineID == rows[2].id, "Saved scene starts at the chosen entry")
    let merged: TranscriptVersion = try RustTranscriptStorage.value("revision_merge",
        fields.merging(["ids": rows.map { $0.id.uuidString }]) { _, value in value })
    check(merged.text == "Efforts and deliberations." && merged.merged_refs == [2, 3], "Merged punctuation and sequence refs")
    try feed.correct(rows[0], with: .text(merged.text), now: start, source: "Merge",
                     merged: merged.merged_refs, duration: merged.merged_duration_ms)
    _ = try feed.publishDue(now: start)
    let visible = try scratch.load()
    check(visible.count == 1 && visible[0].durationMs == 2750 && visible[0].id == rows[0].id, "Replayed merged duration")
    let report = try ChapterBook.request(.generate(model: nil), folder: folder, session: sid)
    check(!report.stale && report.model == nil && report.report.summary.first?.lineID == rows[0].id,
          "An offline summary links to the visible merged line")
    check(report.markers.first?.lineID == rows[0].id, "Scene follows its merged entry")
    let reopened = try TranscriptFeed(journal: journal, output: output)
    try reopened.openOutput()
    let history: [TranscriptVersion] = try RustTranscriptStorage.value("revision_history", fields)
    check(history.map(\.seq) == [1, 4], "Merged edit history")
    let undo: TranscriptVersion = try RustTranscriptStorage.value("revision_restore",
        fields.merging(["seq": 1, "expected": 4]) { _, value in value })
    try reopened.correct(rows[0], with: .text(undo.text), now: start, source: "Restore #1", merged: [])
    _ = try reopened.publishDue(now: start)
    let originals = try scratch.load()
    let published = try Data(contentsOf: output)
    check(published.starts(with: prefix) && originals.map(\.id) == rows.map(\.id), "Restored IDs, append-only feed")
    check(originals[0].durationMs == 750 && originals[2].recordingOffset == 2, "Restored timing")
    print("PASS: merged fragments, journal replay, undo, original audio waypoints")
    let restored = try ChapterBook.request(.load, folder: folder, session: sid)
    check(restored.stale && restored.markers.first?.lineID == rows[2].id, "Undo restores original scene and marks notes stale")
    let cleared = try ChapterBook.request(.remove(notes.markers[0].id), folder: folder, session: sid)
    check(cleared.markers.isEmpty, "Scene removal")
    check(try Data(contentsOf: output) == published, "Chapter actions leave the transcript feed intact")
    print("PASS: scene anchors, offline summaries and original feed preservation")
}

do {
    let suite = "CallNotesVaultTests-" + UUID().uuidString
    let defaults = UserDefaults(suiteName: suite)!
    defer { defaults.removePersistentDomain(forName: suite) }
    let first = UUID(), second = UUID()
    defaults.set([first.uuidString: "/First"], forKey: "whisperVaults")
    var vaults = CampaignVaults(defaults: defaults)
    check(vaults[first] == "/First" && vaults[second] == nil, "Existing vaults remain campaign-specific")
    vaults[second] = "/Second"
    var reopened = CampaignVaults(defaults: defaults)
    check(reopened[first] == "/First" && reopened[second] == "/Second", "Vault choices survive restart independently")
    reopened[second] = nil
    let saved = CampaignVaults(defaults: defaults)
    check(saved[first] == "/First" && saved[second] == nil, "Disconnect affects only the edited campaign")
    print("PASS: campaign vault isolation, restart, and disconnection")
}

do {
    let folder = root.appendingPathComponent("foundry")
    let storage = try TranscriptArchive(folder: folder)
    let sid = UUID()
    let journal = try storage.journal(for: sid)
    let output = TranscriptFeed.output(for: sid, folder: root)
    let feed = try TranscriptFeed(journal: journal, output: output)
    let example: [String: Any] = [
        "state": "connected",
        "events": [["id": "roll1", "kind": "hero_point", "user": "Archie", "token": "Mira",
                    "text": "Hero Point reroll · 21", "total": 21, "received": start.timeIntervalSinceReferenceDate + 22]]
    ]
    let batch = try JSONDecoder().decode(FoundryStream.Batch.self, from: JSONSerialization.data(withJSONObject: example))
    let receipt = batch.events[0]
    let event = receipt.event
    check(batch.state == .connected && event.label == "Hero Point reroll", "Foundry hero point event")
    let pending = try JSONDecoder().decode(FoundryStream.Batch.self, from: Data(
        #"{"state":"reconnecting","error":"Publisher offline. Retrying in 4s.","events":[]}"#.utf8))
    check(pending.state == .reconnecting && pending.error?.contains("4s") == true, "Foundry retry diagnostics")
    var timeline = CaptureTimeline()
    timeline.setPaused(true, at: start.timeIntervalSinceReferenceDate + 4)
    let paused = start.addingTimeInterval(12)
    check(event.line(session: sid, start: start, received: paused, timeline: timeline) == nil, "Suppress paused event")
    timeline.setPaused(false, at: start.timeIntervalSinceReferenceDate + 14)
    check(event.line(session: sid, start: start, received: paused, timeline: timeline) == nil, "Discard delayed pause event")
    let row = event.line(session: sid, start: start, received: receipt.received!, timeline: timeline)!
    check(row.recordingOffset == 12 && row.source == .foundry && row.actor == "Mira", "Foundry playback uses compressed time")
    let neighbor = TranscriptLine(id: UUID(), session: sid, sessionStart: start, time: start, speaker: "Archie",
                                  source: .discord, text: "Roll it", actor: "Mira")
    check(!row.sharesPanel(with: neighbor) && !neighbor.sharesPanel(with: row), "Foundry breaks split actor and speaker turns")
    try feed.addSpeech(neighbor, publishAt: start)
    try feed.addSpeech(row, publishAt: start)
    do {
        try feed.correct(row, with: .text("another result"), now: start)
        check(false, "Foundry rows must reject corrections")
    } catch {}
    _ = try feed.publishDue(now: start)
    let published = try decode(Data(contentsOf: output))
    let record = published[1]
    check(record["type"] as? String == "foundry" && record["seq"] as? Int == 2, "Shared feed sequence for Foundry")
    check(record["start_ms"] as? Int == 22000 && record["recording_offset_ms"] as? Int == 12000, "Event timestamps")
    check(Set(record.keys) == Set(["type", "seq", "start_ms", "recording_offset_ms", "foundry"]), "Event payload shape")
    let publicFields = record["foundry"] as! [String: Any]
    check(publicFields["received"] == nil && publicFields["total"] as? Int == 21, "Receipt time stays outside public metadata")
    let reopened = try TranscriptFeed(journal: journal, output: output)
    try reopened.openOutput()
    let inserted = TranscriptLine(id: UUID(), session: sid, sessionStart: start, time: row.time,
                                  speaker: "Discord speaker", source: .discord, text: "Great!")
    try reopened.insert(inserted, after: row.id, now: start)
    _ = try reopened.publishDue(now: start)
    let recovered = try storage.load()
    check(recovered.map(\.id) == [neighbor.id, row.id, inserted.id] && recovered[1].foundry == event,
          "Reopen a Foundry event with a manual entry anchored after it")
    let export = ObsidianExport(lines: recovered, references: ReferenceLibrary())!
    check(export.markdown.contains("Foundry · Hero Point reroll"), "Standalone export identifies Foundry events")
    let markers = [("encounter_start", "Encounter started"), ("round", "Round 1"),
                   ("turn", "Player turn"), ("encounter_end", "Encounter ended")]
    for (offset, (kind, text)) in markers.enumerated() {
        let marker = FoundryEvent(id: kind, kind: kind, user: kind == "turn" ? "Archie" : "Encounter",
                                  token: nil, text: text, total: nil)
        check(marker.isMarker && !event.isMarker && !marker.label.contains("_"), "Distinct encounter timeline markers")
        let arrival = row.time.addingTimeInterval(Double(offset + 1))
        let entry = marker.line(session: sid, start: start, received: arrival, timeline: timeline)!
        try reopened.addSpeech(entry, publishAt: start)
    }
    _ = try reopened.publishDue(now: start)
    let markerFeed = try decode(Data(contentsOf: output)).suffix(markers.count)
    check(markerFeed.allSatisfy { $0["type"] as? String == "foundry" }, "Encounter markers stay on the Foundry timeline")
    check(try storage.load().suffix(markers.count).compactMap { $0.foundry?.kind } == markers.map(\.0), "Encounter markers survive restart")
    check(try ChapterBook.request(.load, folder: folder, session: sid).markers.isEmpty, "Encounter markers never create chapters")
    print("PASS: Foundry event schema, hidden timing, pause, merge boundaries, immutable events and manual inserts")
}
