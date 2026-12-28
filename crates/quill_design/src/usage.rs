//! Presentation for account quotas. Only the server decides what is allowed.

/// Units returned by the capabilities endpoint.
#[derive(Clone, Copy, Debug)]
pub enum Unit {
    /// Decimal storage and input bytes.
    Bytes,
    /// Individual resources.
    Count,
    /// Millionths of a US dollar.
    UsdMicros,
}
impl Unit {
    /// Keep small nonzero usage visible, including fractional cents.
    pub fn amount(self, value: u64) -> String {
        match self {
            Self::Count => value.to_string(),
            Self::Bytes => {
                for (threshold, suffix) in [(1_000_000_000, "GB"), (1_000_000, "MB"), (1000, "kB")]
                {
                    if value >= threshold {
                        let whole = value / threshold;
                        let hundredths = (value % threshold) * 100 / threshold;
                        return if hundredths == 0 {
                            format!("{whole} {suffix}")
                        } else {
                            format!("{whole}.{hundredths:02} {suffix}")
                        };
                    }
                }
                format!("{value} B")
            }
            Self::UsdMicros if (1..10_000).contains(&value) => "< $0.01".into(),
            Self::UsdMicros => format!("${}.{:02}", value / 1_000_000, (value / 10_000) % 100),
        }
    }
}

/// Usage text and status shared by visual and accessible controls.
#[derive(Debug, PartialEq)]
pub struct Gauge {
    /// Display value includes the amount and any applicable allowance.
    pub label: String,
    /// Clipped visual fill. No bar for unlimited, unavailable or excluded resources.
    pub percent: Option<u8>,
    /// Textual cue. The early warning is advisory only.
    pub warning: Option<&'static str>,
}

impl Gauge {
    /// Project one account allowance. A missing limit means unlimited.
    pub fn new(unit: Unit, used: Option<u64>, limit: Option<u64>) -> Self {
        let (label, percent, warning) = match (used, limit) {
            (None, _) => ("Usage unavailable".into(), None, None),
            (Some(used), None) => (format!("{} · Unlimited", unit.amount(used)), None, None),
            (Some(0), Some(0)) => ("Not included".into(), None, None),
            (Some(used), Some(0)) => (unit.amount(used), None, Some("Over limit")),
            (Some(used), Some(limit)) => {
                let pct = (u128::from(used) * 100 / u128::from(limit)).min(100) as u8;
                let warning = if used > limit {
                    Some("Over limit")
                } else if used == limit {
                    Some("Limit reached")
                } else if pct >= 90 {
                    Some("Nearing limit")
                } else {
                    None
                };
                (
                    format!("{} of {} · {pct}%", unit.amount(used), unit.amount(limit)),
                    Some(pct),
                    warning,
                )
            }
        };
        Self {
            label,
            percent,
            warning,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distinguishes_unavailable_excluded_and_unlimited() {
        assert_eq!(
            Gauge::new(Unit::Count, None, None).label,
            "Usage unavailable"
        );
        assert_eq!(
            Gauge::new(Unit::Count, Some(0), Some(0)).label,
            "Not included"
        );
        assert_eq!(
            Gauge::new(Unit::Count, Some(12), None).label,
            "12 · Unlimited"
        );
        assert_eq!(Unit::Bytes.amount(1_500_000_000), "1.50 GB");
        assert_eq!(Unit::UsdMicros.amount(120_000), "$0.12");
        assert_eq!(Unit::UsdMicros.amount(250), "< $0.01");
    }
    #[test]
    fn never_infers_a_block_from_an_advisory() {
        let gauge = |used, limit| Gauge::new(Unit::Bytes, Some(used), Some(limit));
        assert_eq!(gauge(89, 100).warning, None);
        assert_eq!(gauge(90, 100).warning, Some("Nearing limit"));
        assert_eq!(gauge(u64::MAX, u64::MAX).warning, Some("Limit reached"));
        assert_eq!(gauge(u64::MAX, 1).percent, Some(100));
        assert_eq!(gauge(1, 0).warning, Some("Over limit"));
    }
}
