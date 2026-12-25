//! Disposable, campaign-local SQLite projection of private session packages.
//! The public feed is never an input. Always fall back to archive replay on error.
use crate::{archive, invalid, timing::Word, StorageResult};
use rusqlite::{params, Connection, ErrorCode, OpenFlags};
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};
use uuid::Uuid;

mod paging;
pub use paging::EntryHeader;
mod search;
mod sync;
pub use sync::{reference_revision, session_revision, session_revisions};
#[cfg(test)]
mod tests;

const DATABASE: &str = "campaign.sqlite3";
const APPLICATION: i64 = 0x50575149;
const VERSION: i64 = 2;

/// A read snapshot refreshed from the source files when opened. Keep it short-lived.
/// An index opened for one session is restricted to that session.
pub struct Index {
    conn: Connection,
    scope: Option<Uuid>,
}

impl std::fmt::Debug for Index {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Index").finish_non_exhaustive()
    }
}

fn database_path(folder: &Path) -> StorageResult<PathBuf> {
    if folder.is_symlink() || !folder.is_dir() {
        return Err(invalid("Unavailable campaign directory."));
    }
    let path = folder.canonicalize()?.join(DATABASE);
    for name in [
        DATABASE,
        "campaign.sqlite3-journal",
        "campaign.sqlite3-wal",
        "campaign.sqlite3-shm",
    ] {
        if folder.join(name).is_symlink() {
            return Err(invalid("Refusing a linked campaign index."));
        }
    }
    Ok(path)
}

fn version(conn: &Connection) -> StorageResult<(i64, i64)> {
    let app = conn.query_row("PRAGMA application_id", [], |r| r.get(0))?;
    let version = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    Ok((app, version))
}

fn connect(path: &Path) -> StorageResult<Connection> {
    let mut conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    conn.busy_timeout(Duration::from_millis(250))?;
    // Use SQLite's rollback journal. Campaign folders can live on removable
    // storage and no WAL sidecar has to accompany a copied cache.
    conn.execute_batch(
        "PRAGMA foreign_keys=ON; PRAGMA trusted_schema=OFF; PRAGMA cache_size=-8192;",
    )?;
    let (app, version) = version(&conn)?;
    if app == 0
        && version == 0
        && !conn
            .prepare("SELECT 1 FROM sqlite_schema LIMIT 1")?
            .exists([])?
    {
        let tx = conn.transaction()?;
        tx.execute_batch(include_str!("schema.sql"))?;
        paging::install(&tx)?;
        tx.execute_batch(search::SCHEMA)?;
        tx.execute_batch(search::TRIGGERS)?;
        tx.pragma_update(None, "application_id", APPLICATION)?;
        tx.pragma_update(None, "user_version", VERSION)?;
        tx.commit()?;
    } else if app != APPLICATION || version > VERSION {
        return Err(invalid("Unrecognized campaign database. Using JSONL."));
    } else if version == 1 {
        // The journal projection did not change. Upgrade only the indexes.
        let tx = conn.transaction()?;
        tx.execute_batch("DROP INDEX IF EXISTS chronological")?;
        paging::install(&tx)?;
        tx.pragma_update(None, "user_version", VERSION)?;
        tx.commit()?;
    } else if version != VERSION {
        return Err(invalid("Obsolete campaign index."));
    }
    Ok(conn)
}

fn decode(record: &rusqlite::Row<'_>, full: bool) -> StorageResult<Value> {
    let mut row: Value = serde_json::from_str(record.get_ref(0)?.as_str()?)?;
    if full {
        if let Some(words) = record.get_ref(1)?.as_str_or_null()? {
            row["words"] = serde_json::from_str(words)?;
        }
    } else if let Some(mean) = record.get::<_, Option<f64>>(1)? {
        row["indexedConfidence"] = Value::from(mean);
    }
    Ok(row)
}

impl Index {
    /// Refresh all changed sessions and remove obsolete rows.
    ///
    /// # Errors
    /// Fails if the cache cannot be opened or the sources cannot be read consistently.
    pub fn open(folder: &Path) -> StorageResult<Self> {
        Self::refresh(folder, None)
    }

    /// Refresh a single session without scanning the rest of the campaign.
    ///
    /// # Errors
    /// Fails if the index or requested archive cannot be read consistently.
    pub fn open_session(folder: &Path, session: Uuid) -> StorageResult<Self> {
        Self::refresh(folder, Some(session))
    }

    /// Pin the existing cache for a viewport read without scanning source files.
    /// Compare [`Self::revisions`] against the directory's revisions before using
    /// the result. Use [`Self::open`] to discover changes to source files.
    ///
    /// # Errors
    /// Fails if the cache is missing, locked, obsolete or unreadable.
    pub fn snapshot(folder: &Path) -> StorageResult<Self> {
        Self::read_only(folder, None)
    }

    /// Pin a single session at the requested [`session_revision`] without
    /// building a missing or stale index during a read-only export.
    ///
    /// # Errors
    /// Fails if the index cannot be read or does not contain this revision.
    pub fn session_snapshot(folder: &Path, session: Uuid, revision: &str) -> StorageResult<Self> {
        let index = Self::read_only(folder, Some(session))?;
        if !index
            .conn
            .prepare("SELECT 1 FROM sessions WHERE id=? AND stamp=?")?
            .exists(params![session.to_string(), revision])?
        {
            return Err(invalid("The indexed session has changed."));
        }
        Ok(index)
    }

    fn read_only(folder: &Path, scope: Option<Uuid>) -> StorageResult<Self> {
        let conn = Connection::open_with_flags(
            database_path(folder)?,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        conn.busy_timeout(Duration::from_millis(250))?;
        conn.execute_batch("PRAGMA trusted_schema=OFF;")?;
        Self::pin(conn, scope)
    }

    fn pin(conn: Connection, scope: Option<Uuid>) -> StorageResult<Self> {
        // Pin the same snapshot for metadata, rows and candidate IDs.
        conn.execute_batch("BEGIN DEFERRED")?;
        if version(&conn)? != (APPLICATION, VERSION) {
            return Err(invalid("Unavailable campaign index snapshot."));
        }
        if scope.is_none() && conn
            .prepare("SELECT 1 FROM sessions WHERE json_extract(metadata,'$.inferOrigins')=1 LIMIT 1")?
            .exists([])?
        {
            return Err(invalid("Legacy merged sessions require cross-session replay."));
        }
        Ok(Self { conn, scope })
    }

    fn refresh(folder: &Path, scope: Option<Uuid>) -> StorageResult<Self> {
        let path = database_path(folder)?;
        let open = || -> StorageResult<Self> {
            let mut conn = connect(&path)?;
            sync::refresh(&mut conn, folder, scope)?;
            Self::pin(conn, scope)
        };
        match open() {
            // Never replace an unrelated database or a busy writer's files.
            Err(e)
                if e.downcast_ref::<rusqlite::Error>().is_some_and(|err| {
                    matches!(
                        err.sqlite_error_code(),
                        Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase)
                    )
                }) =>
            {
                let backup = folder.join(format!("campaign-{}.invalid", Uuid::new_v4()));
                fs::rename(&path, &backup)?;
                open()
            }
            result => result,
        }
    }

    /// Session names, start times, merge metadata, highlights and Bin membership.
    ///
    /// # Errors
    /// Fails if cached metadata is invalid.
    pub fn sessions(&self) -> StorageResult<Vec<Value>> {
        let mut stmt = self
            .conn
            .prepare("SELECT metadata FROM sessions WHERE ?1 IS NULL OR id=?1")?;
        let mut rows = stmt.query([self.scope.map(|id| id.to_string())])?;
        let mut items = Vec::new();
        while let Some(row) = rows.next()? {
            items.push(serde_json::from_str(row.get_ref(0)?.as_str()?)?);
        }
        Ok(items)
    }

    // Only expose the first visible original per package. A merged copy
    // is described separately by its merge metadata in the tool registry.
    pub(crate) fn first_visible(&self) -> StorageResult<Vec<(Uuid, Option<f64>, Value)>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, (SELECT time FROM entries
              WHERE session=s.id AND binned=0 AND json_extract(data,'$.originLineID') IS NULL
              ORDER BY position LIMIT 1), metadata
             FROM sessions s WHERE ?1 IS NULL OR id=?1 ORDER BY id",
        )?;
        let mut rows = stmt.query([self.scope.map(|id| id.to_string())])?;
        let mut result = Vec::new();
        while let Some(row) = rows.next()? {
            result.push((
                row.get_ref(0)?.as_str()?.parse()?,
                row.get(1)?,
                serde_json::from_str(row.get_ref(2)?.as_str()?)?,
            ));
        }
        Ok(result)
    }

    pub(crate) fn markers(&self) -> StorageResult<Vec<(Uuid, Vec<crate::chapters::Marker>)>> {
        let mut stmt = self.conn.prepare(
            "SELECT id,json_extract(metadata,'$.markers') FROM sessions
             WHERE (?1 IS NULL OR id=?1) AND json_array_length(metadata,'$.markers')>0",
        )?;
        let mut rows = stmt.query([self.scope.map(|id| id.to_string())])?;
        let mut result = Vec::new();
        while let Some(row) = rows.next()? {
            result.push((
                row.get_ref(0)?.as_str()?.parse()?,
                serde_json::from_str(row.get_ref(1)?.as_str()?)?,
            ));
        }
        Ok(result)
    }

    // An unfiltered single-session tool request only needs a page and a
    // lookahead. With markers we also need preceding context, so stream it.
    pub(crate) fn visible_page(&self, offset: usize, limit: usize) -> StorageResult<Vec<Value>> {
        let session = self.scope.ok_or_else(|| invalid("Select a session."))?;
        if !self.markers()?.is_empty() {
            return Err(invalid("Chapter context required."));
        }
        let mut stmt=self.conn.prepare(
            "SELECT data FROM entries WHERE session=? AND binned=0 ORDER BY position LIMIT ? OFFSET ?")?;
        let mut rows = stmt.query(params![
            session.to_string(),
            i64::try_from(limit)?,
            i64::try_from(offset)?
        ])?;
        let mut result = Vec::new();
        while let Some(row) = rows.next()? {
            result.push(serde_json::from_str(row.get_ref(0)?.as_str()?)?);
        }
        Ok(result)
    }

    /// Source fingerprints used to discard stale asynchronous results.
    ///
    /// # Errors
    /// Fails on an unreadable session or invalid identifier.
    pub fn revisions(&self) -> StorageResult<Vec<(Uuid, String)>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id,stamp FROM sessions WHERE ?1 IS NULL OR id=?1")?;
        let mut rows = stmt.query([self.scope.map(|id| id.to_string())])?;
        let mut items = Vec::new();
        while let Some(row) = rows.next()? {
            items.push((row.get_ref(0)?.as_str()?.parse()?, row.get(1)?));
        }
        Ok(items)
    }

    fn scope(&self, session: Option<Uuid>) -> StorageResult<Option<String>> {
        if self.scope.is_some() && session.is_some() && self.scope != session {
            return Err(invalid("Session outside index scope."));
        }
        Ok(self.scope.or(session).map(|id| id.to_string()))
    }

    fn read(
        &self,
        session: Option<Uuid>,
        offset: usize,
        limit: i64,
        full: bool,
        mut visit: impl FnMut(Value) -> StorageResult<()>,
    ) -> StorageResult<()> {
        let id = self.scope(session)?;
        let cols = if full {
            "data,words"
        } else {
            "data,confidence"
        };
        let order = if id.is_some() {
            "WHERE session=?1 ORDER BY position"
        } else {
            "ORDER BY sort_time,session,position"
        };
        let sql = format!("SELECT {cols} FROM entries {order} LIMIT ?2 OFFSET ?3");
        let mut stmt = self.conn.prepare(&sql)?;
        let mut rows = stmt.query(params![id, limit, i64::try_from(offset)?])?;
        while let Some(record) = rows.next()? {
            visit(decode(record, full)?)?;
        }
        Ok(())
    }

    /// Fetch a bounded page without decoding word timings.
    ///
    /// # Errors
    /// Fails if the scope, requested bounds or stored rows are invalid.
    pub fn page(
        &self,
        session: Option<Uuid>,
        offset: usize,
        limit: usize,
    ) -> StorageResult<Vec<Value>> {
        let mut result = Vec::new();
        self.read(session, offset, limit.try_into()?, false, |row| {
            result.push(row);
            Ok(())
        })?;
        Ok(result)
    }

    /// Stream lightweight pages in transcript order using a single SQLite cursor.
    ///
    /// # Errors
    /// Fails on an invalid page size, database error, invalid row or visitor error.
    pub fn visit_pages(
        &self,
        session: Option<Uuid>,
        size: usize,
        mut visitor: impl FnMut(Vec<Value>) -> StorageResult<()>,
    ) -> StorageResult<()> {
        if size == 0 {
            return Err(invalid("Page size must be positive."));
        }
        let mut page = Vec::new();
        self.read(session, 0, -1, false, |row| {
            page.push(row);
            if page.len() == size {
                visitor(std::mem::take(&mut page))?;
            }
            Ok(())
        })?;
        if !page.is_empty() {
            visitor(page)?;
        }
        Ok(())
    }

    /// Read complete resolved entries, including timings, for compatibility consumers.
    ///
    /// # Errors
    /// Fails on invalid scope, database errors or invalid rows.
    pub fn load(&self, session: Option<Uuid>) -> StorageResult<Vec<Value>> {
        let mut result = Vec::new();
        self.read(session, 0, -1, true, |row| {
            result.push(row);
            Ok(())
        })?;
        Ok(result)
    }

    /// Fetch timing data only for the specified session and entry.
    ///
    /// # Errors
    /// Fails for missing entries, unreadable timings or an out-of-scope session.
    pub fn words(&self, session: Uuid, id: Uuid, text: &str) -> StorageResult<Vec<Word>> {
        let raw: Option<String> = self.conn.query_row(
            "SELECT words FROM entries WHERE session=? AND id=? AND text=?",
            params![self.scope(Some(session))?, id.to_string(), text],
            |r| r.get(0),
        )?;
        Ok(serde_json::from_str(raw.as_deref().unwrap_or("[]"))?)
    }
}

/// Read the requested archive with timings, falling back to JSONL if necessary.
///
/// # Errors
/// Fails if the primary archive cannot be replayed.
pub fn load(folder: &Path, session: Option<Uuid>) -> StorageResult<Vec<Value>> {
    Index::refresh(folder, session)
        .and_then(|index| index.load(session))
        .or_else(|_| archive::load_scope(folder, session))
}

// Cleanup must succeed even when another reader holds an index snapshot.
// The next open repeats source discovery and removes any obsolete rows.
pub(crate) fn after_purge(folder: &Path) {
    if folder.join(DATABASE).is_file() {
        drop(Index::open(folder));
    }
}
