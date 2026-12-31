//! Shared interpolation for translated UI labels, independent of locale selection.
use std::fmt::Display;

/// Treat interpolation values as opaque. A value containing braces cannot
/// introduce another placeholder. Named values can move within the sentence.
pub fn interpolate(
    mut text: &str,
    named: &[(&str, &dyn Display)],
    args: &[&dyn Display],
) -> Option<String> {
    use std::fmt::Write;
    let mut result = String::with_capacity(text.len());
    let mut args = args.iter();
    while let Some((prefix, after)) = text.split_once('{') {
        let (key, rest) = after.split_once('}')?;
        let value = if key.is_empty() {
            *args.next()?
        } else {
            named.iter().find(|(name, _)| *name == key)?.1
        };
        result.push_str(prefix);
        write!(result, "{value}").ok()?;
        text = rest;
    }
    result.push_str(text);
    args.next().is_none().then_some(result)
}

#[cfg(test)]
mod tests {
    use super::interpolate;

    #[test]
    fn reject_unresolved_placeholders_and_keep_values_opaque() {
        assert_eq!(interpolate("{} {}", &[], &[&3]), None);
        assert_eq!(interpolate("{source}", &[], &[]), None);
        assert_eq!(interpolate("{}", &[], &[&1, &2]), None);
        assert_eq!(
            interpolate("{} {source}", &[("source", &"{}")], &[&"{source}"]).as_deref(),
            Some("{source} {}")
        );
    }
}
