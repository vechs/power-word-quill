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
let archive = try TranscriptArchive(folder: root.appendingPathComponent("archive"))
let session = UUID()
let location = TranscriptFeed.output(for: session, folder: root.appendingPathComponent("Transcript"))
let journal = try archive.journal(for: session)
let writer = try TranscriptFeed(journal: journal, output: location)
let start = Date(timeIntervalSince1970: 1_797_012_000)
let first = TranscriptLine(id: UUID(), session: session, sessionStart: start, time: start,
                           speaker: "Taylor", source: .discord, text: "🎲 The text was misheard.", durationMs: 2100)
let second = TranscriptLine(id: UUID(), session: session, sessionStart: start, time: start.addingTimeInterval(12.4),
                            speaker: "Taylor", source: .discord, text: "When did you arrive?", durationMs: 3700)
try writer.openOutput()
let readerA = try FileHandle(forReadingFrom: location)
let readerB = try FileHandle(forReadingFrom: location)

try writer.addSpeech(first, publishAt: start.addingTimeInterval(3))
try writer.correct(first, with: .actor("Marigold"), now: start.addingTimeInterval(1))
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
check(speech["actor"] is NSNull && speech["speaker"] as? String == "Taylor", "The actor starts unassigned")
check(Set(firstTwo[1].keys) == ["seq", "type", "ref", "actor"], "Actor correction contains only the actor change")
check(firstTwo[1]["ref"] as? Int == 1 && firstTwo[1]["actor"] as? String == "Marigold", "Actor correction refers to the original")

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
                             speaker: "Taylor / Cameron", source: .discord, text: "We heard both.",
                             durationMs: 1500, speakerDurationsMs: ["Taylor": 1150, "Cameron": 700])
let resumed = try TranscriptFeed(journal: archive.journal(for: session), output: location)
try resumed.addSpeech(overlap, publishAt: start.addingTimeInterval(7))
try resumed.correct(overlap, with: .speaker("Taylor"), now: start.addingTimeInterval(7))
_ = try resumed.publishDue(now: start.addingTimeInterval(7))
let overlapRows = Array(try decode(Data(contentsOf: location)).suffix(2))
check(overlapRows[0]["speaker_durations_ms"] as? [String: Int] == ["Taylor": 1150, "Cameron": 700],
      "Overlapping speech retains each person's duration")
check(Set(overlapRows[1].keys) == ["seq", "type", "ref", "speaker"]
      && overlapRows[1]["ref"] as? Int == overlapRows[0]["seq"] as? Int,
      "Speaker correction references the original and changes only speaker")
check(try archive.load().first { $0.id == overlap.id }?.speaker == "Taylor", "Speaker corrections replay in the archive")

try resumed.correct(first, with: .actor("Marigold"), now: start)
try resumed.correct(first, with: .entry(speaker: "Cameron", actor: .some(nil), text: "Revised transcript."), now: start)
_ = try resumed.publishDue(now: start.addingTimeInterval(7))
let combined = try decode(Data(contentsOf: location)).last!
check(Set(combined.keys) == ["seq", "type", "ref", "speaker", "actor", "text"], "The entry edit emits one correction with all changed fields")
check(combined["ref"] as? Int == 1 && combined["actor"] is NSNull, "Combined edits refer to the original and can clear the actor")
let edited = try archive.load()
check(edited[0].speaker == "Cameron" && edited[0].actor == nil && edited[0].text == "Revised transcript.",
      "The archive replays every field from the same correction")
check(edited.first { $0.id == overlap.id }?.speaker == "Taylor" && edited.first { $0.id == second.id }?.text == second.text,
      "The entry edit leaves its neighbours unchanged")
_ = try TranscriptFeed(journal: archive.journal(for: session), output: location).publishDue(now: start)
print("PASS: single-entry multi-field correction and feed restart")
