//! Dependency-free Curate order shared by intelligence and the sync clients.
//! Notebook is a presentation collection, never a claim category.

/// The category names exposed by PWQ's journal.
pub const CATEGORIES: [&str; 9] = [
    "Session",
    "Character",
    "Monster",
    "Lore",
    "Location",
    "Faction",
    "Item",
    "Quest",
    "Event",
];

#[test]
fn journal_order_is_stable_for_existing_collections() {
    assert_eq!(
        CATEGORIES.join("|"),
        "Session|Character|Monster|Lore|Location|Faction|Item|Quest|Event"
    );
}
