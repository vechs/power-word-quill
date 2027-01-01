//! The only settings projection permitted on this private resource. Incoming
//! UUIDs are adopted only on an explicit review against the same roster.
use super::*;
use crate::identity;

pub(super) fn snapshot(c: &campaigns::Campaign, settings: &Settings) -> StorageResult<Value> {
    let mut rows = serde_json::Map::new();
    if let Some(bindings) = settings.speaker_bindings.get(&c.id) {
        identity::validate(&c.channel_members, bindings)?;
        if !bindings.is_empty() {
            let ids = settings.speaker_ids.get(&c.id).ok_or_else(invalid)?;
            for name in &c.channel_members {
                let id = ids.get(name).ok_or_else(invalid)?;
                let values: Vec<_> = bindings
                    .get(name)
                    .into_iter()
                    .flatten()
                    .map(|v| {
                        let key = identity::key(v);
                        if let Some(snowflake) = key.strip_prefix("discord:") {
                            json!({"kind":"discord_id","value":snowflake})
                        } else {
                            json!({"kind":"alias","value":v})
                        }
                    })
                    .collect();
                if rows
                    .insert(id.to_string(), json!({"name":name,"bindings":values}))
                    .is_some()
                {
                    return Err(invalid().into());
                }
            }
        }
    }
    let body = Value::Object(rows);
    if !quill_core::speaker_replica::valid(&body) {
        return Err(invalid().into());
    }
    Ok(body)
}

pub(super) fn install(
    c: &campaigns::Campaign,
    settings: &mut Settings,
    body: &Value,
) -> StorageResult<()> {
    if !quill_core::speaker_replica::valid(body) {
        return Err(invalid().into());
    }
    let rows = body.as_object().ok_or_else(invalid)?;
    let mut ids = BTreeMap::new();
    let mut bindings = identity::Bindings::new();
    for (id, row) in rows {
        let name = row["name"].as_str().ok_or_else(invalid)?;
        if !c.channel_members.iter().any(|m| m == name) {
            return Err(invalid().into());
        }
        ids.insert(name.to_owned(), Uuid::parse_str(id).map_err(|_| invalid())?);
        for v in row["bindings"].as_array().ok_or_else(invalid)? {
            let text = v["value"].as_str().ok_or_else(invalid)?;
            bindings
                .entry(name.to_owned())
                .or_default()
                .push(if v["kind"] == "discord_id" {
                    format!("discord:{text}")
                } else {
                    text.to_owned()
                });
        }
    }
    if !rows.is_empty() && (ids.len() != c.channel_members.len() || bindings.is_empty()) {
        return Err(invalid().into());
    }
    identity::validate(&c.channel_members, &bindings)?;
    if bindings.is_empty() {
        settings.speaker_bindings.remove(&c.id);
    } else {
        settings.speaker_ids.insert(c.id, ids);
        settings.speaker_bindings.insert(c.id, bindings);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reviewed_roundtrip_preserves_types_and_rejects_changed_roster() -> StorageResult<()> {
        let mut c = campaigns::Campaign {
            id: Uuid::new_v4(),
            name: "Test".into(),
            server_name: String::new(),
            channel_members: vec!["Robin".into(), "Sam".into()],
            gm: None,
            default_actors: Default::default(),
            character_levels: Default::default(),
        };
        let mut s = Settings::default();
        s.speaker_bindings.insert(
            c.id,
            [(
                "Robin".into(),
                vec![
                    "123456789012345678".into(),
                    "discord:123456789012345678".into(),
                ],
            )]
            .into(),
        );
        assert!(snapshot(&c, &s).is_err());
        s.ensure_speaker_ids(&c);
        let payload = snapshot(&c, &s)?;
        let mut restored = Settings::default();
        install(&c, &mut restored, &payload)?;
        assert_eq!(snapshot(&c, &restored)?, payload);
        c.channel_members[0] = "Elsewhere".into();
        assert!(install(&c, &mut restored, &payload).is_err());
        install(&c, &mut restored, &json!({}))?;
        assert!(restored.speaker_bindings.is_empty());
        Ok(())
    }
}
