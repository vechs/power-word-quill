//! A story date has no time zone. It never falls back to server revision time.
use super::*;

// An omitted field means keep the old value, while null or "" clears it.
pub(super) fn optional<'de, D>(d: D) -> Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<String>::deserialize(d).map(|s| Some(s.unwrap_or_default()))
}

// Match the private journal's Gregorian YYYY-MM-DD format. The server image
// builds from this crate alone and does not depend on desktop libraries.
pub(crate) fn date(value: &str) -> bool {
    let b = value.as_bytes();
    if b.len() != 10
        || b[4] != b'-'
        || b[7] != b'-'
        || !b
            .iter()
            .enumerate()
            .all(|(i, c)| matches!(i, 4 | 7) || c.is_ascii_digit())
    {
        return false;
    }
    let (Ok(year), Ok(month), Ok(day)) = (
        value[..4].parse::<u16>(),
        value[5..7].parse::<u8>(),
        value[8..].parse::<u8>(),
    ) else {
        return false;
    };
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let last = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => 0,
    };
    year != 0 && (1..=last).contains(&day)
}

pub(super) async fn prepare(
    tx: &mut auth::Tx,
    item: &Material,
    (wid, cid, id): (Uuid, Uuid, Uuid),
    author: Uuid,
    body: &mut Value,
) -> ApiResult<()> {
    if item.kind != "knowledge" {
        return if item.event_date.is_some() || item.event_end.is_some() || item.progress.is_some() {
            Err(INVALID)
        } else {
            Ok(())
        };
    }
    // Read only these fields, never the full image payload. The final write
    // requires the same author, type and revision, including on concurrent edits.
    let previous = if item.base > 0 {
        sqlx::query_scalar::<_,Value>(
            "SELECT jsonb_build_object('event_date',body->'event_date','event_end',body->'event_end',
              'progress',body->'progress','category',body->'category')
             FROM materials WHERE workspace_id=$1 AND campaign_id=$2 AND id=$3
             AND author=$4 AND version=$5 AND kind='knowledge'"
        ).bind(wid).bind(cid).bind(id).bind(author).bind(item.base).fetch_optional(&mut **tx).await?
        .ok_or(ApiError(StatusCode::CONFLICT, "Material changed or unavailable"))?
    } else {
        Value::Null
    };
    let start = item
        .event_date
        .as_deref()
        .or_else(|| previous["event_date"].as_str())
        .filter(|s| !s.is_empty());
    let end = item
        .event_end
        .as_deref()
        .or_else(|| previous["event_end"].as_str())
        .filter(|s| !s.is_empty());
    if start.is_some_and(|s| !date(s))
        || end.is_some_and(|e| !date(e) || start.is_none_or(|s| e < s))
    {
        return Err(INVALID);
    }
    if let Some(s) = start {
        body["event_date"] = json!(s);
    }
    if let Some(e) = end {
        body["event_end"] = json!(e);
    }
    let quest = item
        .category
        .as_deref()
        .or_else(|| previous["category"].as_str())
        == Some("Quest");
    if let Some(progress) = item
        .progress
        .as_deref()
        .or_else(|| {
            if quest {
                previous["progress"].as_str()
            } else {
                None
            }
        })
        .filter(|s| !s.is_empty())
    {
        if !quest || !matches!(progress, "open" | "active" | "blocked" | "done") {
            return Err(INVALID);
        }
        body["progress"] = json!(progress);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_real_and_sortable() {
        for invalid in [
            "",
            "0000-01-01",
            "1900-02-29",
            "1901-02-29",
            "2027-01-00",
            "2027-13-01",
            "2027-04-31",
            "2027-2-01",
            "2027-01-１",
            "2027-00-01",
        ] {
            assert!(!date(invalid));
        }
        assert!(date("2000-02-29"));
        assert!(date("2027-12-31"));
    }
}
