//! Timeline navigation without retaining dialogue or per-word timings.
use super::*;
use std::collections::HashMap;

/// Placement, grouping and audio identity of a transcript row. Independent
/// of text, word timing and highlight content.
#[derive(Clone, Debug, PartialEq)]
pub struct EntryHeader {
    /// Stable transcript identifier.
    pub id: Uuid,
    /// Session containing this row.
    pub session: Uuid,
    /// Start of the containing session in archive seconds.
    pub session_start: f64,
    /// Presentation timestamp in archive seconds.
    pub time: f64,
    /// Interned speaker and actor pair. Compare only within one directory
    /// and one session. Foundry events always form separate panels.
    pub panel: u32,
    /// Whether this is an immutable Foundry event.
    pub foundry: bool,
    /// Whether this came from the Discord audio source.
    pub discord: bool,
    /// Original line for a merged session copy.
    pub origin_line_id: Option<Uuid>,
    /// Child lines folded into this row by fragment merges.
    pub absorbed_ids: Vec<Uuid>,
    /// Speech duration where available.
    pub duration_ms: Option<u64>,
    /// Explicit playback offset in seconds, excluding pauses.
    pub recording_offset: Option<f64>,
    /// Recording source when it differs from the containing session.
    pub audio_session_id: Option<Uuid>,
}

// Keep the indexed expressions identical to the projection so SQLite can
// walk the timeline without opening each row's text and word timing payload.
// Only a Foundry event has a NULL tag in this projection.
const COLUMNS: &str = "id,time,speaker,actor,tag IS NULL,source='Discord',
    json_extract(data,'$.sessionStart'),json_extract(data,'$.originLineID'),
    json_extract(data,'$.absorbedIDs'),json_extract(data,'$.durationMs'),
    json_extract(data,'$.recordingOffset'),json_extract(data,'$.audioSessionID')";

pub(super) fn install(conn: &Connection) -> StorageResult<()> {
    conn.execute_batch(&format!(
        "CREATE INDEX timeline ON entries(sort_time,session,position,{COLUMNS});
         CREATE INDEX binned ON entries(sort_time,session,position) WHERE binned=1;
         CREATE INDEX needs_legacy_replay ON sessions(id) WHERE json_extract(metadata,'$.inferOrigins')=1;"
    ))?;
    Ok(())
}

impl Index {
    /// Read lightweight navigation metadata in [`Self::visit_pages`] order,
    /// including hidden rows, so filters can preserve turn boundaries.
    ///
    /// # Errors
    /// Fails if the snapshot or projected entry metadata is invalid.
    pub fn directory(&self) -> StorageResult<Vec<EntryHeader>> {
        let scope = self.scope(None)?;
        let order = if scope.is_some() {
            "WHERE session=?1 ORDER BY position"
        } else {
            "ORDER BY sort_time,session,position"
        };
        let mut stmt = self
            .conn
            .prepare(&format!("SELECT session,{COLUMNS} FROM entries {order}"))?;
        let mut rows = stmt.query(rusqlite::params_from_iter(scope))?;
        let mut panels = HashMap::new();
        let mut entries = Vec::new();
        while let Some(row) = rows.next()? {
            let pair: (String, Option<String>) = (row.get(3)?, row.get(4)?);
            let next = u32::try_from(panels.len())?;
            let panel = *panels.entry(pair).or_insert(next);
            let optional_id = |i: usize| -> StorageResult<Option<Uuid>> {
                Ok(row
                    .get_ref(i)?
                    .as_str_or_null()?
                    .map(Uuid::parse_str)
                    .transpose()?)
            };
            entries.push(EntryHeader {
                id: row.get_ref(1)?.as_str()?.parse()?,
                session: row.get_ref(0)?.as_str()?.parse()?,
                time: row.get(2)?,
                panel,
                foundry: row.get(5)?,
                discord: row.get(6)?,
                session_start: row.get(7)?,
                origin_line_id: optional_id(8)?,
                absorbed_ids: row
                    .get_ref(9)?
                    .as_str_or_null()?
                    .map(serde_json::from_str)
                    .transpose()?
                    .unwrap_or_default(),
                duration_ms: row
                    .get::<_, Option<i64>>(10)?
                    .map(u64::try_from)
                    .transpose()?,
                recording_offset: row.get(11)?,
                audio_session_id: optional_id(12)?,
            });
        }
        Ok(entries)
    }

    /// Load word details for viewport IDs in this snapshot, including
    /// alternatives. A row without timing data has an empty word list.
    ///
    /// # Errors
    /// Rejects missing or out-of-scope entries and unreadable metadata.
    pub fn words_batch(&self, ids: &[Uuid]) -> StorageResult<HashMap<Uuid, Vec<Word>>> {
        let scope = self.scope(None)?;
        let mut stmt = self.conn.prepare_cached(
            "SELECT words FROM entries WHERE id=?1 AND (?2 IS NULL OR session=?2)",
        )?;
        let mut result = HashMap::with_capacity(ids.len());
        for &id in ids {
            let raw: Option<String> =
                stmt.query_row(params![id.to_string(), scope], |row| row.get(0))?;
            result.insert(id, serde_json::from_str(raw.as_deref().unwrap_or("[]"))?);
        }
        Ok(result)
    }

    /// Read compact rows in caller order, preserving duplicate IDs and avoiding
    /// offset scans even for widely separated hits.
    ///
    /// # Errors
    /// Fails the entire request if any ID is missing, invalid or outside the scope.
    pub fn entries_by_id(&self, ids: &[Uuid]) -> StorageResult<Vec<Value>> {
        let scope = self.scope(None)?;
        let mut stmt = self.conn.prepare_cached(
            "SELECT data,confidence FROM entries WHERE id=?1 AND (?2 IS NULL OR session=?2)",
        )?;
        let mut result = Vec::with_capacity(ids.len());
        for id in ids {
            let mut rows = stmt.query(params![id.to_string(), scope])?;
            let row = rows
                .next()?
                .ok_or_else(|| invalid("Missing timeline row."))?;
            let line = decode(row, false)?;
            if archive::line_id(&line, "id") != Some(*id) {
                return Err(invalid("Unexpected timeline row."));
            }
            result.push(line);
        }
        Ok(result)
    }

    // Decode only the visible neighbourhood requested by the Assistant.
    // Both scans use the (session, position) index and the same snapshot.
    pub(crate) fn passage(&self, id: Uuid, radius: usize) -> StorageResult<Vec<Value>> {
        let scope = self
            .scope(None)?
            .ok_or_else(|| invalid("Select a session."))?;
        let mut stmt=self.conn.prepare_cached(
            "WITH anchor AS (SELECT position FROM entries WHERE session=?1 AND id=?2 AND binned=0),
             earlier AS (SELECT position,data FROM entries WHERE session=?1 AND binned=0
                  AND position < (SELECT position FROM anchor) ORDER BY position DESC LIMIT ?3),
             later AS (SELECT position,data FROM entries WHERE session=?1 AND binned=0
                  AND position >= (SELECT position FROM anchor) ORDER BY position LIMIT ?4)
             SELECT position,data FROM earlier UNION ALL SELECT position,data FROM later ORDER BY position"
        )?;
        let radius = i64::try_from(radius)?;
        let mut rows = stmt.query(params![
            scope,
            id.to_string(),
            radius,
            radius.saturating_add(1)
        ])?;
        let mut result = Vec::new();
        while let Some(row) = rows.next()? {
            result.push(serde_json::from_str(row.get_ref(1)?.as_str()?)?);
        }
        Ok(result)
    }

    /// Read one visible proposal anchor with timings. For a recovery gap,
    /// require the original next visible anchor and an unchanged empty interval.
    /// Binned rows inside the gap still prevent an accidental reinsertion.
    ///
    /// # Errors
    /// Fails on an invalid session scope, database error or malformed record.
    pub fn review_anchor(
        &self,
        session: Uuid,
        id: Uuid,
        next: Option<(Uuid, f64)>,
    ) -> StorageResult<Option<Value>> {
        let scope = self.scope(Some(session))?;
        let mut stmt = self.conn.prepare_cached(
            "SELECT data, words, time FROM entries WHERE id=?1 AND session=?2 AND binned=0",
        )?;
        let mut rows = stmt.query(params![id.to_string(), scope])?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };
        if let Some((next_id, next_time)) = next {
            let start: f64 = row.get(2)?;
            if next_time <= start
                || !self
                    .conn
                    .prepare_cached(
                        "SELECT 1 FROM entries
                 WHERE id=?1 AND session=?2 AND time=?3 AND binned=0
                   AND NOT EXISTS (SELECT 1 FROM entries WHERE session=?2 AND time>?4 AND time<?3)",
                    )?
                    .exists(params![next_id.to_string(), scope, next_time, start])?
            {
                return Ok(None);
            }
        }
        let line = decode(row, true)?;
        if archive::line_id(&line, "id") != Some(id) {
            return Err(invalid("Unexpected timeline row."));
        }
        Ok(Some(line))
    }

    /// Stream editable dialogue in timeline order to a literal find/replace
    /// scan. The callback receives session ID, entry ID and text. The caller
    /// decides which merged copies are visible in the selected view.
    ///
    /// # Errors
    /// Fails if the index or row is unreadable or the callback returns an error.
    pub fn visit_dialogue(
        &self,
        mut visit: impl FnMut(Uuid, Uuid, &str) -> StorageResult<()>,
    ) -> StorageResult<()> {
        let scope = self.scope(None)?;
        let order = if scope.is_some() {
            "AND session=?1 ORDER BY position"
        } else {
            "ORDER BY sort_time,session,position"
        };
        let mut stmt = self.conn.prepare(&format!(
            "SELECT session,id,text FROM entries WHERE binned=0 AND tag IS NOT NULL {order}"
        ))?;
        let mut rows = stmt.query(rusqlite::params_from_iter(scope))?;
        while let Some(row) = rows.next()? {
            visit(
                row.get_ref(0)?.as_str()?.parse()?,
                row.get_ref(1)?.as_str()?.parse()?,
                row.get_ref(2)?.as_str()?,
            )?;
        }
        Ok(())
    }

    /// Read only individually binned rows, in compact transcript order.
    ///
    /// # Errors
    /// Fails if the index or any binned row is unreadable.
    pub fn binned_entries(&self) -> StorageResult<Vec<Value>> {
        let mut stmt = self.conn.prepare(
            "SELECT data,confidence FROM entries WHERE binned=1 AND (?1 IS NULL OR session=?1)
             ORDER BY sort_time,session,position",
        )?;
        let mut rows = stmt.query([self.scope(None)?])?;
        let mut result = Vec::new();
        while let Some(row) = rows.next()? {
            result.push(decode(row, false)?);
        }
        Ok(result)
    }
}
