//! Expose pastey's macros under the dependency name required by rav1e.
pub use pastey::{expr, item, paste};

#[cfg(test)]
mod tests {
    // Mirror the item macro used by rav1e for its CPU dispatch tables.
    super::item! {
        fn [<dispatch _ test>]() -> u8 { 42 }
    }

    #[test]
    fn joins_identifiers() {
        assert_eq!(super::paste! { [<dispatch _ test>]() }, 42);
    }
}
