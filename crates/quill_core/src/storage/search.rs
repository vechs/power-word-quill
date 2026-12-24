//! Rebuildable, literal substring index over Rust-normalized transcript text.
pub(super) const SCHEMA: &str = r#"
CREATE INDEX IF NOT EXISTS entries_with_origin ON entries(session)
    WHERE json_extract(data,'$.originLineID') IS NOT NULL;
CREATE INDEX IF NOT EXISTS entries_by_speaker ON entries(speaker_key);
CREATE INDEX IF NOT EXISTS entries_by_actor ON entries(actor_key);
CREATE INDEX IF NOT EXISTS entries_by_tag ON entries(tag);
CREATE INDEX IF NOT EXISTS entries_by_confidence ON entries(confidence);
CREATE VIRTUAL TABLE IF NOT EXISTS transcript_fts USING fts5(
    text_key, speaker_key, actor_key, content='entries', content_rowid='rowid',
    tokenize='trigram case_sensitive 1'
);
"#;
pub(super) const TRIGGERS: &str = r#"
CREATE TRIGGER IF NOT EXISTS transcript_insert AFTER INSERT ON entries BEGIN
    INSERT INTO transcript_fts(rowid,text_key,speaker_key,actor_key)
    VALUES(new.rowid,new.text_key,new.speaker_key,new.actor_key);
END;
CREATE TRIGGER IF NOT EXISTS transcript_delete AFTER DELETE ON entries BEGIN
    INSERT INTO transcript_fts(transcript_fts,rowid,text_key,speaker_key,actor_key)
    VALUES('delete',old.rowid,old.text_key,old.speaker_key,old.actor_key);
END;
CREATE TRIGGER IF NOT EXISTS transcript_update AFTER UPDATE OF text_key,speaker_key,actor_key ON entries
WHEN old.text_key IS NOT new.text_key OR old.speaker_key IS NOT new.speaker_key OR old.actor_key IS NOT new.actor_key BEGIN
    INSERT INTO transcript_fts(transcript_fts,rowid,text_key,speaker_key,actor_key)
    VALUES('delete',old.rowid,old.text_key,old.speaker_key,old.actor_key);
    INSERT INTO transcript_fts(rowid,text_key,speaker_key,actor_key)
    VALUES(new.rowid,new.text_key,new.speaker_key,new.actor_key);
END;
"#;

use super::Index;
use crate::{
    references::Library,
    search::{Plan, Query},
    StorageResult,
};
use rusqlite::params_from_iter;
use std::collections::HashSet;
use uuid::Uuid;

impl Index {
    /// Stream lightweight Assistant rows in chronology. Keep sessions with
    /// markers intact so chapter and scene context advances on non-hits too.
    pub(crate) fn visit_matches(
        &self,
        query: Option<&Query>,
        mut visit: impl FnMut(&str, Option<f32>) -> StorageResult<()>,
    ) -> StorageResult<()> {
        let mut sql = String::from("SELECT data, confidence FROM entries WHERE binned=0");
        let mut bindings = Vec::new();
        if let Some(plan) = query.and_then(|query| query.index_plan(None)) {
            // Origin visibility in All Sessions depends on *other* rows,
            // including absorbed originals that don't match the query.
            if self.scope.is_some() || !self.conn.prepare(
                "SELECT 1 FROM entries WHERE json_extract(data,'$.originLineID') IS NOT NULL LIMIT 1"
            )?.exists([])? {
                sql.push_str(" AND ((");
                sql.push_str(&plan.sql);
                sql.push_str(") OR session IN (SELECT id FROM sessions WHERE json_array_length(metadata,'$.markers') > 0))");
                bindings = plan.bindings;
            }
        }
        if let Some(id) = self.scope {
            sql.push_str(" AND session=? ORDER BY position");
            bindings.push(id.to_string().into());
        } else {
            sql.push_str(" ORDER BY sort_time, session, position");
        }
        let mut stmt = self.conn.prepare(&sql)?;
        let mut rows = stmt.query(params_from_iter(bindings))?;
        while let Some(row) = rows.next()? {
            visit(row.get_ref(0)?.as_str()?, row.get(1)?)?;
        }
        Ok(())
    }

    /// Return possible matches before the exact Rust filter, or None if no
    /// indexable predicate is available. Visibility still belongs to the caller.
    ///
    /// # Errors
    /// Returns an error for an unreadable index. Fall back to exact matching.
    pub fn candidates(
        &self,
        query: &Query,
        session: Option<Uuid>,
        references: Option<&Library>,
    ) -> StorageResult<Option<HashSet<Uuid>>> {
        query
            .index_plan(references)
            .map(|plan| self.run_plan(plan, session))
            .transpose()
    }

    /// Run a previously compiled candidate plan within the given session scope.
    ///
    /// # Errors
    /// Returns an error if the index cannot answer this query.
    pub fn run_plan(&self, mut plan: Plan, session: Option<Uuid>) -> StorageResult<HashSet<Uuid>> {
        let mut sql = format!("SELECT id FROM entries WHERE ({})", plan.sql);
        if let Some(id) = self.scope(session)? {
            sql.push_str(" AND session = ?");
            plan.bindings.push(id.into());
        }
        let mut stmt = self.conn.prepare(&sql)?;
        let mut rows = stmt.query(params_from_iter(plan.bindings))?;
        let mut ids = HashSet::new();
        while let Some(row) = rows.next()? {
            ids.insert(Uuid::parse_str(row.get_ref(0)?.as_str()?)?);
        }
        Ok(ids)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mutable_fts_and_boolean_candidates() -> StorageResult<()> {
        let tmp = tempfile::tempdir()?;
        let mut index = Index {
            conn: super::super::connect(&tmp.path().canonicalize()?.join("probe"))?,
            scope: None,
        };
        let session = Uuid::new_v4();
        let id = Uuid::new_v4();
        index.conn.execute(
            "INSERT INTO sessions VALUES (?, '{}', '', 0, x'')",
            [session.to_string()],
        )?;
        index.conn.execute("INSERT INTO entries(id,session,position,sort_time,time,source,speaker,speaker_key,text,text_key,binned,data) VALUES (?,?,0,0,0,'Test','Mira','mira','Café','café',0,'{}')", [id.to_string(),session.to_string()])?;
        let hits = |q: &str| index.candidates(&Query::parse(q).expect("valid Find"), None, None);
        let expected = Some(HashSet::from([id]));
        assert_eq!(hits("afé")?, expected);
        assert_eq!(
            hits("speaker:Mira AND (café OR chapter:crossing)")?,
            expected
        );
        assert_eq!(hits("chapter:crossing OR absent")?, None);
        assert_eq!(hits("NOT (chapter:crossing AND café)")?, None);
        assert_eq!(
            hits("NOT (chapter:crossing OR café)")?,
            Some(HashSet::new())
        );
        assert_eq!(hits("NOT actor:Ezra")?, expected);
        assert_eq!(hits("NOT confidence:<0.8")?, expected);
        index
            .conn
            .execute("UPDATE entries SET text_key=?", [r#"water "or" lantern"#])?;
        assert_eq!(hits("café")?, Some(HashSet::new()));
        assert_eq!(hits(&crate::search::quote(r#"water "OR""#))?, expected);
        index.conn.execute("DELETE FROM sessions", [])?;
        assert_eq!(hits("water")?, Some(HashSet::new()));
        index.conn.execute(
            "INSERT INTO transcript_fts(transcript_fts,rank) VALUES('integrity-check',1)",
            [],
        )?;
        index.scope = Some(session);
        assert!(index
            .candidates(
                &Query::parse("water").expect("valid"),
                Some(Uuid::new_v4()),
                None
            )
            .is_err());
        Ok(())
    }
}
