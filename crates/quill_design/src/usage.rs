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

/// The public billing interval. Legacy summaries can omit it.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Default)]
pub enum Interval {
    /// Charged each month.
    #[default]
    Monthly,
    /// Charged once a year.
    Annual,
}

impl Interval {
    /// Match only explicitly published intervals. A custom offer name is opaque.
    pub fn read(value: &str) -> Option<Self> {
        match value {
            "month" => Some(Self::Monthly),
            "year" => Some(Self::Annual),
            _ => None,
        }
    }

    /// Exact catalogue amounts without assuming a currency, a period or a scale.
    pub fn price(self, amount: u64, currency: &str, exponent: u64) -> Option<String> {
        if currency.len() != 3 || !currency.bytes().all(|b| b.is_ascii_uppercase()) {
            return None;
        }
        let number = match exponent {
            0 => amount.to_string(),
            2 => format!("{}.{:02}", amount / 100, amount % 100),
            3 => format!("{}.{:03}", amount / 1000, amount % 1000),
            _ => return None,
        };
        let period = match self {
            Self::Monthly => "month",
            Self::Annual => "year",
        };
        Some(format!("{currency} {number} / {period}"))
    }
}

/// Only compare a pair of explicit tier priorities supplied by the same catalogue.
pub fn offer_action(current: Option<i64>, target: Option<i64>, sandbox: bool) -> &'static str {
    if sandbox {
        return "Test checkout";
    }
    match current.zip(target) {
        Some((a, b)) if b > a => "Upgrade",
        Some((a, b)) if b < a => "Downgrade",
        Some(_) => "Change plan",
        None => "View pricing",
    }
}

#[cfg(test)]
mod price_tests {
    use super::*;

    #[test]
    fn prices_use_the_catalogue_period_and_precision() {
        let month = Interval::Monthly;
        let year = Interval::Annual;
        assert_eq!(
            month.price(999, "USD", 2).as_deref(),
            Some("USD 9.99 / month")
        );
        assert_eq!(year.price(111, "JPY", 0).as_deref(), Some("JPY 111 / year"));
        assert_eq!(
            month.price(7, "BHD", 3).as_deref(),
            Some("BHD 0.007 / month")
        );
        assert_eq!(
            month.price(0, "AUD", 2).as_deref(),
            Some("AUD 0.00 / month")
        );
        assert!(month.price(5, "EUR", 100).is_none());
        assert!(month.price(5, "U$D", 2).is_none());
        assert!(Interval::read("monthly").is_none());
        assert_eq!(offer_action(Some(0), Some(2), false), "Upgrade");
        assert_eq!(offer_action(Some(5), Some(2), false), "Downgrade");
        assert_eq!(offer_action(Some(0), Some(2), true), "Test checkout");
        assert_eq!(offer_action(None, Some(2), false), "View pricing");
    }
}
