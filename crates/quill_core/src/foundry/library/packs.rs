//! Rebuildable directory cache. A hit only proposes a validator. No cached
//! names leave the network worker unless Foundry confirms this exact index.
use super::*;
use rusqlite::{params, Connection};

#[derive(Default)]
pub(super) struct Cache {
    db: Option<Connection>,
    scope: String,
    packs: HashSet<String>,
    pending: Option<(String, Option<Value>)>,
}

fn hash(scope: &str, id: &str, bytes: &[u8]) -> Vec<u8> {
    let mut h = ring::digest::Context::new(&SHA256);
    h.update(scope.as_bytes());
    h.update(id.as_bytes());
    h.update(bytes);
    h.finish().as_ref().to_vec()
}

impl Cache {
    pub(super) fn bind(&mut self, folder: &Path, config: &Config, list: &Value) {
        self.pending = None;
        self.scope =
            json!([fingerprint(config), list["world"], list["user"], list["gm"]]).to_string();
        self.packs = list["packs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| p["id"].as_str().map(str::to_owned))
            .collect();
        // Resolve platform aliases such as macOS /var before asking SQLite
        // to reject symbolic links. Never canonicalize the cache file itself.
        self.db = None;
        if folder.is_symlink() {
            return;
        }
        let Ok(parent) = folder.canonicalize() else {
            return;
        };
        let path = parent.join(".foundry-packs.sqlite3");
        if self.packs.is_empty() && !path.exists() {
            return;
        }
        self.db = Self::open(&path, &self.scope, &self.packs).ok();
    }

    fn open(path: &Path, scope: &str, packs: &HashSet<String>) -> rusqlite::Result<Connection> {
        let db = Connection::open_with_flags(
            path,
            rusqlite::OpenFlags::default() | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        db.busy_timeout(Duration::from_millis(50))?;
        db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA secure_delete=ON; CREATE TABLE IF NOT EXISTS pack_v1 (
            id TEXT PRIMARY KEY, scope TEXT NOT NULL, payload BLOB NOT NULL, checksum BLOB NOT NULL);")?;
        db.execute("DELETE FROM pack_v1 WHERE scope<>?1", [scope])?;
        let mut stmt = db.prepare("SELECT id FROM pack_v1")?;
        let ids = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        drop(stmt);
        for id in ids {
            if !packs.contains(&id) {
                db.execute("DELETE FROM pack_v1 WHERE id=?1", [id])?;
            }
        }
        Ok(db)
    }

    fn get(&self, id: &str) -> Option<Value> {
        let (bytes, checksum): (Vec<u8>, Vec<u8>) = self.db.as_ref()?.query_row(
            "SELECT payload,checksum FROM pack_v1 WHERE id=?1 AND scope=?2 AND length(payload)<=4194304",
            params![id, self.scope], |row| Ok((row.get(0)?, row.get(1)?)),
        ).ok()?;
        if hash(&self.scope, id, &bytes) != checksum {
            return None;
        }
        let value: Value = serde_json::from_slice(&bytes).ok()?;
        (value["pack"] == id && value["docs"].is_array() && value["revision"].is_string())
            .then_some(value)
    }

    pub(super) fn prepare(&mut self, cmd: &mut Value) -> Result<(), Failure> {
        let id = cmd["pack"]
            .as_str()
            .filter(|id| self.packs.contains(*id))
            .ok_or(Failure::Stop(BAD_REPLY))?
            .to_owned();
        let hit = self.get(&id);
        *cmd = json!({"op":"pack","pack":id});
        if let Some(value) = &hit {
            cmd["revision"] = value["revision"].clone();
        }
        self.pending = Some((id, hit));
        Ok(())
    }

    pub(super) fn accept(&mut self, reply: &mut Value) -> Result<(), Failure> {
        let (id, hit) = self.pending.take().ok_or(Failure::Stop(BAD_REPLY))?;
        if reply["pack"] != id
            || !reply["revision"]
                .as_str()
                .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return Err(Failure::Stop(BAD_REPLY));
        }
        if reply["unchanged"] == true {
            let old = hit
                .filter(|v| {
                    v["revision"] == reply["revision"] && v["truncated"] == reply["truncated"]
                })
                .ok_or(Failure::Stop(BAD_REPLY))?;
            *reply = old;
        } else if reply["unchanged"] == false
            && reply["docs"].as_array().is_some_and(|docs| {
                docs.iter().all(|d| {
                    d.as_object().is_some_and(|m| {
                        m.get("pf2eKind").is_none_or(|v| {
                            matches!(
                                v.as_str(),
                                Some("actions" | "attacks" | "passives" | "items" | "effects")
                            )
                        }) && m.keys().all(|k| {
                            matches!(
                                k.as_str(),
                                "uuid"
                                    | "name"
                                    | "kind"
                                    | "pf2eKind"
                                    | "parent"
                                    | "access"
                                    | "revision"
                                    | "links"
                                    | "managed"
                                    | "audience"
                            )
                        })
                    })
                })
            })
        {
            if let Some(db) = &self.db {
                let bytes = json!({
                    "op":"pack", "pack":id, "docs":reply["docs"],
                    "revision":reply["revision"], "truncated":reply["truncated"], "unchanged":false
                })
                .to_string()
                .into_bytes();
                let _ = db.execute(
                    "INSERT OR REPLACE INTO pack_v1 VALUES(?1,?2,?3,?4)",
                    params![id, self.scope, bytes, hash(&self.scope, &id, &bytes)],
                );
                let _ = db.execute(
                    "DELETE FROM pack_v1 WHERE rowid NOT IN
                     (SELECT rowid FROM pack_v1 ORDER BY rowid DESC LIMIT 16)",
                    [],
                );
            }
        } else {
            return Err(Failure::Stop(BAD_REPLY));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reuses_only_a_positive_confirmation_under_the_same_grant() -> StorageResult<()> {
        let temp = tempfile::tempdir()?;
        let config = Config {
            url: "https://relay.example.org".into(),
            secret: "a".repeat(64),
            excluded: Vec::new(),
        };
        let mut list = json!({"world":"A","user":"user","gm":false,"packs":[{"id":"world.tools"}]});
        let mut c = Cache::default();
        c.bind(temp.path(), &config, &list);
        assert!(c.db.is_some(), "temporary index must be writable");
        let mut cmd = json!({"op":"pack","pack":"world.tools"});
        assert!(c.prepare(&mut cmd).is_ok() && cmd.get("revision").is_none());
        let mut page = json!({"op":"pack","pack":"world.tools","revision":"b".repeat(64),"truncated":false,"unchanged":false,"docs":[{"name":"Map"}]});
        assert!(c.accept(&mut page).is_ok());
        drop(c);
        let mut c = Cache::default();
        c.bind(temp.path(), &config, &list);
        assert!(c.prepare(&mut cmd).is_ok() && cmd["revision"] == page["revision"]);
        page["unchanged"] = json!(true);
        page["docs"] = json!([]);
        assert!(c.accept(&mut page).is_ok());
        assert_eq!(page["docs"][0]["name"], "Map");
        assert!(c.prepare(&mut cmd).is_ok());
        page["unchanged"] = json!(true);
        page["revision"] = json!("c".repeat(64));
        assert!(c.accept(&mut page).is_err());
        list["user"] = json!("other");
        c.bind(temp.path(), &config, &list);
        assert!(c.prepare(&mut cmd).is_ok() && cmd.get("revision").is_none());
        list["packs"] = json!([]);
        c.bind(temp.path(), &config, &list);
        assert!(c.prepare(&mut cmd).is_err());
        Ok(())
    }
}
