-- All rows are derived from the archive. A schema change can rebuild this file.
CREATE TABLE sessions(
 id TEXT PRIMARY KEY, metadata TEXT NOT NULL, stamp TEXT NOT NULL,
 journal_end INTEGER NOT NULL, prefix BLOB NOT NULL
);
CREATE TABLE entries(
 rowid INTEGER PRIMARY KEY, id TEXT NOT NULL UNIQUE,
 session TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
 position INTEGER NOT NULL, sort_time REAL NOT NULL, time REAL NOT NULL,
 source TEXT NOT NULL, speaker TEXT NOT NULL, actor TEXT, tag TEXT,
 speaker_key TEXT NOT NULL, actor_key TEXT, text_key TEXT NOT NULL,
 text TEXT NOT NULL, confidence REAL, binned INTEGER NOT NULL,
 data TEXT NOT NULL, words TEXT, UNIQUE(session, position)
);
CREATE INDEX chronological ON entries(sort_time,session,position);
CREATE TABLE highlights(
 session TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
 line_id TEXT NOT NULL, colour INTEGER
);
CREATE INDEX notes_by_session ON highlights(session);
CREATE INDEX notes_by_line ON highlights(line_id,colour);
