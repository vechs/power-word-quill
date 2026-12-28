use quill_design::Glyph;
use quill_portal::Node;

pub(super) fn symbol(node: &Node) -> Option<Glyph> {
    if node.has("format-tool") {
        return quill_design::composer::FORMATS
            .iter()
            .find(|tool| tool.glyph.path() == node.glyph)
            .map(|tool| tool.glyph);
    }
    if node.glyph.ends_with(".svg") {
        return Glyph::ALL.iter().copied().find(|g| g.path() == node.glyph);
    }
    Some(match node.glyph.as_str() {
        "edit" => Glyph::Edit,
        "home" | "home.svg" => Glyph::Home,
        "globe" | "globe.svg" => Glyph::Globe,
        "book.svg" => Glyph::Book,
        "add" => Glyph::Add,
        "refresh" => Glyph::Refresh,
        "delete" => Glyph::Bin,
        "accept" => Glyph::Check,
        "stop" => Glyph::Close,
        "ascending" => Glyph::ArrowDownShortWide,
        "descending" => Glyph::ArrowDownWideShort,
        "next" => Glyph::Next,
        "previous" => Glyph::Previous,
        "search" => Glyph::Search,
        "note" => Glyph::Note,
        "bookmark" => Glyph::Bookmark,
        "eye" => Glyph::Eye,
        "eye-closed" => Glyph::EyeClosed,
        "highlight" => Glyph::Quill,
        _ if node.key == "close" => Glyph::Close,
        _ if node.has("cue") => Glyph::Play,
        _ => match node.message.unwrap_or_default() {
            "Home" => Glyph::Home,
            "Sessions" | "Transcript" => Glyph::Headphones,
            "Knowledge" | "Graph" => Glyph::Graph,
            "Foundry" => Glyph::Fort,
            "Board" => Glyph::Board,
            "Audio" => Glyph::AudioBars,
            "Jobs" => Glyph::Checklist,
            "Timeline" => Glyph::Clock,
            "Notebook" | "Journal" | "Open entry" => Glyph::Book,
            "Transfer" => Glyph::Transfer,
            "New entry" | "New material" | "New campaign" => Glyph::Add,
            "Save" | "Confirm" => Glyph::Check,
            "Sign in" => Glyph::Next,
            _ => return None,
        },
    })
}
