/// Validate a local Gregorian date, including the private fantasy calendar epoch.
/// Use `valid_server_range` before sharing stored dates.
pub fn valid_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || !bytes
            .iter()
            .enumerate()
            .all(|(i, b)| i == 4 || i == 7 || b.is_ascii_digit())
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
    (1..=last).contains(&day)
}

/// Check optional story dates before building a server request. Keep the local
/// fantasy epoch out of shared records without shifting dates in existing books.
pub fn valid_server_range(start: Option<&str>, end: Option<&str>) -> bool {
    let allowed = |s: &str| !s.starts_with("0000-") && valid_date(s);
    start.is_none_or(allowed) && end.is_none_or(|e| allowed(e) && start.is_some_and(|s| s <= e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_epoch_never_crosses_the_server_boundary() {
        assert!(valid_server_range(None, None));
        assert!(valid_server_range(Some("0001-01-01"), Some("2027-01-01")));
        assert!(!valid_server_range(None, Some("2027-01-01")));
        assert!(!valid_server_range(Some("2027-02-01"), Some("2027-01-01")));
        for day in ["0000-01-01", "0000-02-29", "0000-12-31"] {
            assert!(valid_date(day));
            assert!(!valid_server_range(Some(day), None));
            assert!(!valid_server_range(Some(day), Some(day)));
        }
    }
}
