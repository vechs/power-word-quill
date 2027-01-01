//! The semantic glyph key is independent of its host action and accessible label.
macro_rules! glyphs {
    ($($name:ident => $path:literal),+ $(,)?) => {
        /// Swappable SVG pictograms for controls.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Glyph {
            $(#[doc = concat!("Asset `", $path, "`.")] $name),+
        }
        impl Glyph {
            /// All glyphs, for inspection in the gallery.
            pub const ALL: &'static [Self] = &[$(Self::$name),+];

            /// Asset key accepted by the host renderer.
            pub const fn path(self) -> &'static str {
                match self { $(Self::$name => $path),+ }
            }
        }
    };
}

glyphs! {
    ActionFree => "action-free.svg",
    ActionReaction => "action-reaction.svg",
    ActionOne => "action-one.svg",
    ActionTwo => "action-two.svg",
    ActionThree => "action-three.svg",
    Add => "add.svg",
    ArrowDownShortWide => "arrow-down-short-wide.svg",
    ArrowDownWideShort => "arrow-down-wide-short.svg",
    Anvil => "anvil.svg",
    AudioBars => "audio-bars.svg",
    Back => "back.svg",
    Bin => "bin.svg",
    Board => "board.svg",
    Book => "book.svg",
    Bookmark => "bookmark.svg",
    Broadcast => "broadcast.svg",
    CalendarPlus => "calendar-plus.svg",
    Check => "check.svg",
    Checklist => "checklist.svg",
    ChevronsUp => "chevrons-up.svg",
    ChevronsDown => "chevrons-down.svg",
    ClipStart => "clip-start.svg",
    ClipEnd => "clip-end.svg",
    ChevronDown => "chevron-down.svg",
    ChevronRight => "chevron-right.svg",
    Clock => "clock.svg",
    Close => "close.svg",
    CloudConnected => "cloud-connected.svg",
    CloudDownload => "cloud-download.svg",
    CloudUpload => "cloud-upload.svg",
    CloudExchange => "cloud-exchange.svg",
    CloudOffline => "cloud-offline.svg",
    Cloud => "cloud.svg",
    CollapseVertical => "collapse-vertical.svg",
    Copy => "copy.svg",
    Crack => "crack.svg",
    D20 => "d20.svg",
    Die => "die.svg",
    Ear => "ear.svg",
    Edit => "edit.svg",
    Ellipsis => "ellipsis.svg",
    EmojiAdd => "emoji-add.svg",
    ExpandVertical => "expand-vertical.svg",
    Export => "export.svg",
    Eye => "eye.svg",
    EyeClosed => "eye-closed.svg",
    Filter => "filter.svg",
    FilterCircleXmark => "filter-circle-xmark.svg",
    Fingerprint => "fingerprint.svg",
    Flag => "flag.svg",
    Folder => "folder.svg",
    FolderAdd => "folder-add.svg",
    Fort => "fort.svg",
    Globe => "globe.svg",
    Group => "group.svg",
    GroupAdd => "group-add.svg",
    Headphones => "headphones.svg",
    History => "history.svg",
    Home => "home.svg",
    Import => "import.svg",
    InputText => "input-text.svg",
    Keyboard => "keyboard.svg",
    Jump => "jump.svg",
    Graph => "knowledge.svg",
    Link => "link.svg",
    Lock => "lock.svg",
    Menu => "menu.svg",
    Merge => "merge.svg",
    Mic => "mic.svg",
    Moon => "moon.svg",
    Muted => "muted.svg",
    Next => "next.svg",
    Note => "note.svg",
    Palette => "palette.svg",
    Panel => "panel.svg",
    Pause => "pause.svg",
    Pin => "pin.svg",
    Play => "play.svg",
    Preview => "preview.svg",
    Previous => "previous.svg",
    Quill => "quill.svg",
    Record => "record.svg",
    Refresh => "refresh.svg",
    Remove => "remove.svg",
    Rewind => "rewind.svg",
    Scissors => "scissors.svg",
    Search => "search.svg",
    Send => "send.svg",
    Settings => "settings.svg",
    Shades => "shades.svg",
    Spark => "spark.svg",
    Stop => "stop.svg",
    Sun => "sun.svg",
    Transfer => "swap.svg",
    Sword => "sword.svg",
    Template => "template.svg",
    Tools => "tools.svg",
    UserTag => "user-tag.svg",
    TypeBold => "type-bold.svg",
    TypeCallout => "type-callout.svg",
    TypeHeading => "type-heading.svg",
    TypeItalic => "type-italic.svg",
    TypeList => "type-list.svg",
    TypeTable => "type-table.svg",
    Volume => "volume.svg",
    WandMagic => "wand-magic.svg",
    WindowClose => "window-close.svg",
    WindowMax => "window-max.svg",
    WindowMin => "window-min.svg",
    WindowRestore => "window-restore.svg",
}

/// Collect the SVG catalogue for a host asset provider.
pub fn icons() -> std::collections::HashMap<&'static str, &'static [u8]> {
    // Front diamond, then the exposed halves of the rear diamonds. Each
    // centre advances 8 units. The clear seam shows the underlying theme.
    macro_rules! pips {
        ($glyph:ident, $width:literal, $rear:literal) => {
            (
                Glyph::$glyph.path(),
                concat!(
                    r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 "#,
                    $width,
                    r#" 16"><path d="M0 8 8 0 16 8 8 16Z"#,
                    $rear,
                    r#""/></svg>"#
                ),
            )
        };
    }
    macro_rules! outline {
        ($name:expr, $shapes:literal) => {
            (
                $name,
                concat!(
                    r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">"#,
                    $shapes,
                    "</svg>"
                ),
            )
        };
    }
    [
        (Glyph::ActionFree.path(), r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill-rule="evenodd" d="M0 8 8 0 16 8 8 16Z M2.6 8 8 2.6 13.4 8 8 13.4Z"/></svg>"#),
        (Glyph::ActionReaction.path(), r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path d="M2 2H9.5a5 5 0 0 1 0 10H2M5 9l-3 3 3 3" fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>"#),
        pips!(ActionOne, "16", ""),
        pips!(ActionTwo, "24", "M13 3 16 0 24 8 16 16 13 13 18 8Z"),
        pips!(ActionThree, "32", "M13 3 16 0 24 8 16 16 13 13 18 8Z M21 3 24 0 32 8 24 16 21 13 26 8Z"),
        (Glyph::EmojiAdd.path(), include_str!("../../quill_server/web/emoji-add.svg")),
        (Glyph::Home.path(), include_str!("../../quill_server/web/home.svg")),
        (Glyph::Globe.path(), include_str!("../../quill_server/web/globe.svg")),
        (Glyph::Eye.path(), include_str!("../../quill_server/web/eye.svg")),
        (Glyph::EyeClosed.path(), include_str!("../../quill_server/web/eye-closed.svg")),
        outline!(Glyph::UserTag.path(), r#"<circle cx="9" cy="7" r="4"/><path d="M2 20v-1a6 6 0 0 1 6-6h2M13 12h4l5 5-5 5-5-5v-4a1 1 0 0 1 1-1ZM15.3 15.3h.1"/>"#),
        outline!(Glyph::InputText.path(), r#"<path d="M7 5H4a2 2 0 0 0-2 2v10a2 2 0 0 0 2 2h3M17 5h3a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2h-3M9 2h6M12 2v20M9 22h6M10 12h4"/>"#),
        outline!(Glyph::Filter.path(), r#"<path d="M2 4h20l-8 9v6l-4 2v-8Z"/>"#),
        // Leave a clear seam at the badge instead of painting a theme-specific disc.
        outline!(Glyph::FilterCircleXmark.path(), r#"<path d="M9 20v-7L2 4h19l-5 5.5"/><circle cx="17.5" cy="17.5" r="5.5"/><path d="m15.7 15.7 3.6 3.6m0-3.6-3.6 3.6"/>"#),
        outline!(Glyph::Fingerprint.path(), r#"<path d="M5 5a10 10 0 0 1 17 7M2 13v-1q0-2 .8-3.8M4 18c1.3-2 1.4-4 1.4-6a6.6 6.6 0 0 1 13.2 0q0 4-1 7M7 20q2-4 2-8a3 3 0 0 1 6 0v2M14.6 17q-.4 2.5-1.5 5M12 12c0 4-.8 7-2 10M21.8 15.5l-.5 2"/>"#),
        outline!(Glyph::Keyboard.path(), r#"<rect x="2" y="5" width="20" height="14" rx="2"/><path d="M6 9h.1M10 9h.1M14 9h.1M18 9h.1M6 12h.1M10 12h.1M14 12h.1M18 12h.1M8 15h8"/>"#),
        outline!(Glyph::Palette.path(), r#"<path d="M12 2a10 10 0 0 0 0 20c2 0 3-1.7 2-3.5S14 15 16 15h2c2.5 0 4-2 4-4C22 6 17.6 2 12 2Z"/><path stroke-width="3" d="M6.5 12h.01M9 7.5h.01M14 6.5h.01M18 10h.01"/>"#),
        outline!(Glyph::Stop.path(), r#"<rect x="5" y="5" width="14" height="14" rx="1" fill="black" stroke="none"/>"#),
        outline!(Glyph::Menu.path(), r#"<path d="M3 5h18M3 12h18M3 19h18"/>"#),
        outline!(Glyph::Copy.path(), r#"<rect x="8" y="8" width="13" height="13" rx="2"/><path d="M15 5V4a1 1 0 0 0-1-1H5a2 2 0 0 0-2 2v9a1 1 0 0 0 1 1h1"/>"#),
        outline!(Glyph::CalendarPlus.path(), r#"<path d="M11 20H5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h13a2 2 0 0 1 2 2v5M3 9h17M7 2v4M16 2v4M18 14v8M14 18h8"/>"#),
        outline!(Glyph::Template.path(), r#"<rect x="3" y="3" width="18" height="18" rx="2"/><path d="M3 9h18M10 9v12M13 13h5m-5 4h3"/>"#),
        outline!(Glyph::TypeHeading.path(), r#"<path stroke-width="2.6" d="M5 4v16M19 4v16M5 12h14"/>"#),
        outline!(Glyph::TypeBold.path(), r#"<path stroke-width="3" d="M6 12h8a4 4 0 0 0 0-8H6v16h9a4 4 0 0 0 0-8Z"/>"#),
        outline!(Glyph::TypeItalic.path(), r#"<path stroke-width="2.4" d="M11 4h9M4 20h9M15.5 4l-7 16"/>"#),
        outline!(Glyph::TypeList.path(), r#"<path d="M9 5h12M9 12h12M9 19h12"/><path stroke-width="3.5" d="M4 5h.1M4 12h.1M4 19h.1"/>"#),
        outline!(Glyph::TypeTable.path(), r#"<rect x="3" y="4" width="18" height="16" rx="2"/><path d="M3 9h18M3 14.5h18M10 9v11"/>"#),
        outline!(Glyph::TypeCallout.path(), r#"<path d="M4 4v16M9 7h11M9 12h11M9 17h7"/>"#),
        outline!(Glyph::Preview.path(), r#"<path d="M2 12Q12-3 22 12Q12 27 2 12Z"/><circle cx="12" cy="12" r="3"/>"#),
        outline!(Glyph::CloudConnected.path(), r#"<path d="M5.5 16a4.5 4.5 0 0 1-.4-9 7 7 0 0 1 13.6 1A4 4 0 0 1 19 16H5.5"/>"#),
        outline!(Glyph::CloudDownload.path(), r#"<path d="M5.5 16a4.5 4.5 0 0 1-.4-9 7 7 0 0 1 13.6 1A4 4 0 0 1 19 16H11 M8.5 12v10m-3-3 3 3 3-3"/>"#),
        outline!(Glyph::CloudUpload.path(), r#"<path d="M5.5 16a4.5 4.5 0 0 1-.4-9 7 7 0 0 1 13.6 1A4 4 0 0 1 21 15.5M5.5 16H9 M15.5 22V12m-2.75 2.75 2.75-2.75 2.75 2.75"/>"#),
        outline!(Glyph::CloudExchange.path(), r#"<path d="M3.5 15.55A4.5 4.5 0 0 1 5.1 7 7 7 0 0 1 18.7 8A4 4 0 0 1 21 15.5 M8.5 12v10m-3-3 3 3 3-3 M15.5 22V12m-2.75 2.75 2.75-2.75 2.75 2.75"/>"#),
        outline!(Glyph::CloudOffline.path(), r#"<path d="M2 3l20 18M8 5a16 16 0 0 1 14 3M2 8l2-1M5 12a11 11 0 0 1 4-2m5 0 5 2M8 16q4-3 8 0M12 20h.01"/>"#),
        outline!(Glyph::Cloud.path(), r#"<path d="M6 19a5 5 0 1 1 0-10 6 6 0 0 1 12 1 4.5 4.5 0 0 1 0 9Z"/>"#),
        outline!(Glyph::Clock.path(), r#"<circle cx="12" cy="12" r="10"/><path d="M12 6v6l5 3"/>"#),
        outline!(Glyph::Transfer.path(), r#"<path d="M3 8h18l-4-4M21 16H3l4 4"/>"#),
        outline!(Glyph::Lock.path(), r#"<rect x="4" y="10" width="16" height="12" rx="2"/><path d="M7 10V7a5 5 0 0 1 10 0v3m-5 5v2"/>"#),
        outline!(Glyph::Group.path(), r#"<circle cx="9" cy="7" r="4"/><path d="M2 21v-3a6 5 0 0 1 6-5h2a6 5 0 0 1 6 5v3M16 3a4 4 0 0 1 0 8m1 3q5 1 5 7"/>"#),
        outline!(Glyph::Flag.path(), r#"<path d="M4 22V4c6-5 10 5 16 0v11c-6 5-10-5-16 0"/>"#),
        outline!(Glyph::Spark.path(), r#"<path d="m13 4 2 7 7 2-7 2-2 7-2-7-7-2 7-2ZM5 2v6M2 5h6"/>"#),
        outline!(Glyph::Board.path(), r#"<rect x="2" y="4" width="20" height="16" rx="2"/><path d="M12 4v16"/>"#),
        outline!(Glyph::Sword.path(), r#"<path d="m7 13 10-10 5-1-1 5-10 10M5 11l8 8M9 15l-5 5M2 18l4 4"/>"#),
        outline!(Glyph::AudioBars.path(), r#"<path d="M2 10v4M7 5v14M12 2v20M17 7v10M22 10v4"/>"#),
        outline!(Glyph::Book.path(),r#"<path d="M12 6c-2-2-6-3-10-2v15c4-1 8 0 10 2 2-2 6-3 10-2V4c-4-1-8 0-10 2Zm0 0v15"/>"#),
        outline!(Glyph::Graph.path(),r#"<circle cx="12" cy="5" r="3"/><circle cx="5" cy="18" r="3"/><circle cx="19" cy="18" r="3"/><path d="m10.5 8-4 7m7-7 4 7M8 18h8"/>"#),
        outline!(Glyph::Anvil.path(),r#"<path d="M2 7h6V5h14v4h-3a5 5 0 0 0-5 5v1c0 2 2 3 5 3v2H5v-2c3 0 5-1 5-3v-2C6 13 3 11 2 7ZM8 7v3m2 3h4"/>"#),
        outline!(Glyph::Fort.path(),r#"<path d="M3 21V4h4v4h3V3h4v5h3V4h4v17H3Zm6 0v-5a3 3 0 0 1 6 0v5"/>"#),
        outline!(Glyph::Tools.path(),r#"<rect x="2" y="4" width="20" height="16" rx="3"/><path d="M15 4v16m3-11h1m-1 3h1m-1 3h1"/>"#),
        outline!(Glyph::Broadcast.path(), r#"<circle cx="12" cy="12" r="2.7" fill="black" stroke="none"/><path stroke-width="2.2" d="M7.5 7.5a6.4 6.4 0 0 0 0 9m9-9a6.4 6.4 0 0 1 0 9M4.4 4.4a10.8 10.8 0 0 0 0 15.2m15.2-15.2a10.8 10.8 0 0 1 0 15.2"/>"#),
        outline!(Glyph::CollapseVertical.path(), r#"<path d="M4 12h16M12 2v7m-4-4 4 4 4-4M12 22v-7m-4 4 4-4 4 4"/>"#),
        outline!(Glyph::ExpandVertical.path(), r#"<path d="M4 12h16M12 9V2M8 6l4-4 4 4M12 15v7m-4-4 4 4 4-4"/>"#),
        outline!(Glyph::ArrowDownShortWide.path(), r#"<path d="M5 4v16m-3-3 3 3 3-3M11 6h3m-3 6h6m-6 6h10"/>"#),
        outline!(Glyph::ArrowDownWideShort.path(), r#"<path d="M5 4v16m-3-3 3 3 3-3M11 6h10m-10 6h6m-6 6h3"/>"#),
        outline!(Glyph::ChevronsUp.path(), r#"<path d="m5 12 7-6 7 6M5 18l7-6 7 6"/>"#),
        outline!(Glyph::ChevronsDown.path(), r#"<path d="m5 6 7 6 7-6M5 12l7 6 7-6"/>"#),
        outline!(Glyph::ClipStart.path(), r#"<path d="M8 3H3v18h5M8 10v4m4-8v12m4-10v8m4-6v4"/>"#),
        outline!(Glyph::ClipEnd.path(), r#"<path d="M16 3h5v18h-5M16 10v4m-4-8v12M8 8v8m-4-6v4"/>"#),
        outline!(Glyph::ChevronDown.path(), r#"<path d="m4 8 8 8 8-8"/>"#),
        outline!(Glyph::ChevronRight.path(), r#"<path d="m8 4 8 8-8 8"/>"#),
        outline!(
            Glyph::Refresh.path(),
            r#"<path d="M20 4v6h-6M20 10a8.5 8.5 0 1 0-.5 5"/>"#
        ),
        outline!(
            Glyph::Rewind.path(),
            r#"<path d="M4 4v6h6M4 10a8.5 8.5 0 1 1 .5 5"/>"#
        ),
        outline!(Glyph::Next.path(), r#"<path d="M19 4v16M5 4v16l11-8z"/>"#),
        outline!(Glyph::Previous.path(), r#"<path d="M5 4v16M19 4v16L8 12z"/>"#),
        outline!(
            Glyph::Pause.path(),
            r#"<circle cx="12" cy="12" r="9"/><path stroke-width="2.6" d="M10 9v6m4-6v6"/>"#
        ),
        outline!(
            Glyph::Volume.path(),
            r#"<path d="M3 9h4l5-5v16l-5-5H3zM16 8q4 4 0 8m3-11q6 7 0 14"/>"#
        ),
        outline!(
            Glyph::Muted.path(),
            r#"<path d="M3 9h4l5-5v16l-5-5H3zM16 10l5 5m0-5-5 5"/>"#
        ),
        outline!(
            Glyph::Mic.path(),
            r#"<rect x="9" y="2" width="6" height="12" rx="3"/><path d="M5 10a7 7 0 0 0 14 0m-7 7v4m-3 0h6"/>"#
        ),
        outline!(
            Glyph::Headphones.path(),
            r#"<path d="M3 15v-3a9 9 0 1 1 18 0v3M3 13h4v7H6q-3 0-3-4zm18 0h-4v7h1q3 0 3-4z"/>"#
        ),
        outline!(Glyph::Export.path(), r#"<path d="M12 15V3m-5 5 5-5 5 5M3 13v6a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2v-6"/>"#),
        outline!(
            Glyph::Ellipsis.path(),
            r#"<circle cx="12" cy="12" r="9"/><path stroke-width="2.5" d="M8 12h.1m3.9 0h.1m3.9 0h.1"/>"#
        ),
        outline!(
            Glyph::Merge.path(),
            r#"<path d="M5 21v-3c0-6 7-4 7-10V3m0 0L8 7m4-4 4 4m3 14v-3c0-4-3-4-5-6"/>"#
        ),
        outline!(
            Glyph::Settings.path(),
            r#"<circle cx="12" cy="12" r="3.4"/><path d="m10 2-.6 2.4-2 .9L5 4l-2 3.5L5 9l-.1 2.4-2.4 1 .9 4 2.5-.2 1.5 1.9-.6 2.2 3.9 1.4 1.3-2 2.3-.2 1.5 1.8 3.4-2.2-.9-2.3 1.1-2.3 2.3-.5v-4l-2.3-.5-1.1-2.2 1.1-2L16 3l-1.5 1.8-2.1-.5L12 2Z"/>"#
        ),
        outline!(
            Glyph::Search.path(),
            r#"<circle cx="10" cy="10" r="7"/><path d="m15 15 6 6"/>"#
        ),
        outline!(
            Glyph::WandMagic.path(),
            r#"<path d="m3 18 13-13 3 3L6 21zM13 8l3 3M6 3v6M3 6h6m9 8v6m-3-3h6"/>"#
        ),
        outline!(Glyph::WindowMin.path(), r#"<path d="M4 12h16"/>"#),
        outline!(Glyph::WindowMax.path(), r#"<rect x="4.5" y="4.5" width="15" height="15" rx="1"/>"#),
        outline!(Glyph::WindowRestore.path(), r#"<rect x="4" y="8" width="12" height="12" rx="1"/><path d="M8 8V4h12v12h-4"/>"#),
        outline!(Glyph::WindowClose.path(), r#"<path d="M5 5l14 14m0-14L5 19"/>"#),
        outline!(
            Glyph::Close.path(),
            r#"<circle cx="12" cy="12" r="9"/><path d="m9 9 6 6m0-6-6 6"/>"#
        ),
        outline!(
            Glyph::Folder.path(),
            r#"<path d="M2 19V5a1 1 0 0 1 1-1h6l2 3h10a1 1 0 0 1 1 1v3M2 19l3-9h17l-3 10H3a1 1 0 0 1-1-1Z"/>"#
        ),
        outline!(
            Glyph::Link.path(),
            r#"<path d="M10 13a5 5 0 0 0 7 0l3-3a5 5 0 0 0-7-7l-2 2M14 11a5 5 0 0 0-7 0l-3 3a5 5 0 0 0 7 7l2-2"/>"#
        ),
        outline!(Glyph::Send.path(), r#"<path d="m3 3 18 9-18 9 3-9-3-9Zm3 9h15"/>"#),
        outline!(Glyph::Scissors.path(), r#"<circle cx="5.5" cy="6" r="3.5"/><circle cx="5.5" cy="18" r="3.5"/><path d="m8 8 13 12M8 16 21 4"/>"#),
        outline!(Glyph::Pin.path(), r#"<path d="m14 3 7 7-2 1-4 4v4L5 9h4l4-4zM10 14l-7 7"/>"#),
        outline!(Glyph::Back.path(), r#"<path d="M21 12H3m8-8-8 8 8 8"/>"#),
        outline!(
            Glyph::Record.path(),
            r#"<circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="4" fill="black"/>"#
        ),
        outline!(
            Glyph::Checklist.path(),
            r#"<path d="m2 7 2 2 4-5m-6 12 2 2 4-5m4-6h9m-9 9h9"/>"#
        ),
        outline!(
            Glyph::GroupAdd.path(),
            r#"<path d="m2 7 10-5 10 5-10 5zM2 12l10 5 2-1M2 17l10 5 2-1m5-8v8m-4-4h8"/>"#
        ),
        outline!(
            Glyph::FolderAdd.path(),
            r#"<path d="M12 19H2V5h7l2 2h10v4M2 10h13m3 4v6m-3-3h6"/>"#
        ),
        outline!(
            Glyph::Import.path(),
            r#"<path d="M12 3v12m-5-5 5 5 5-5M3 15v5h18v-5"/>"#
        ),
        outline!(
            Glyph::Add.path(),
            r#"<circle cx="12" cy="12" r="9"/><path d="M8 12h8m-4-4v8"/>"#
        ),
        (
            Glyph::Remove.path(),
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round"><circle cx="12" cy="12" r="9"/><path d="M8 12h8"/></svg>"#,
        ),
        (
            Glyph::Play.path(),
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.8"><circle cx="12" cy="12" r="9"/><path fill="black" stroke="none" d="M10 7.5v9l7-4.5Z"/></svg>"#,
        ),
        (
            Glyph::Panel.path(),
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.7"><rect x="2" y="4" width="20" height="16" rx="3"/><path d="M9 4v16M5 8h1m-1 3h1m-1 3h1"/></svg>"#,
        ),
        (Glyph::Die.path(), include_str!("../../quill/assets/die.svg")),
        outline!(Glyph::Crack.path(), r#"<path stroke-width="1.3" d="M14 0 10 4l3 1-2 2M10 24l2-5-2-1 2-2"/>"#),
        (Glyph::Shades.path(), r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48"><path d="M6 19 35 17 35 19 30 20Q29 26 23 26Q19 26 18 21L16 21Q15 26 10 25Q7 24 7 21L6 21Z"/></svg>"#),
        (Glyph::D20.path(), include_str!("../../quill/assets/d20.svg")),
        (Glyph::Quill.path(), include_str!("../../quill/assets/quill.svg")),
        outline!(Glyph::Check.path(), r#"<path d="m4 12 5 5L20 6"/>"#),
        (
            Glyph::Bookmark.path(),
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M6 3h12v18l-6-4-6 4z"/></svg>"#,
        ),
        (
            Glyph::Sun.path(),
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round"><circle cx="12" cy="12" r="4"/><path d="M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1.4 1.4m11.2 11.2L19 19M5 19l1.4-1.4M17.6 6.4L19 5"/></svg>"#,
        ),
        (
            Glyph::Moon.path(),
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linejoin="round"><path d="M20 15a9 9 0 0 1-11-11 9 9 0 1 0 11 11Z"/></svg>"#,
        ),
        (
            Glyph::History.path(),
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M3 4v5h5M3 9a9 9 0 1 1 0 6m9-8v5l3 2"/></svg>"#,
        ),
        (
            Glyph::Note.path(),
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="black" d="M5 2h14a3 3 0 0 1 3 3v8h-6a3 3 0 0 0-3 3v6H5a3 3 0 0 1-3-3V5a3 3 0 0 1 3-3Zm10 19.5V16a1 1 0 0 1 1-1h5.5Z"/></svg>"#,
        ),
        (
            Glyph::Edit.path(),
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M12 4H5v16h14v-7M8 16l4-1 8-8-3-3-8 8zM15 6l3 3"/></svg>"#,
        ),
        (
            Glyph::Bin.path(),
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M4 6h16M9 6V3h6v3M6 6l1 14h10l1-14M10 10v6m4-6v6"/></svg>"#,
        ),
        (
            Glyph::Ear.path(),
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M6.5 10V8a6 6 0 0 1 12 0c0 4-2.5 4.7-4 6.5C13 16.3 14 21 10 21c-1.5 0-2.5-1-2.5-2.5m2-8V8a3 3 0 0 1 6 0c0 1.8-1.3 2.7-2.5 3.5"/></svg>"#,
        ),
        (
            Glyph::Jump.path(),
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="6" height="6" rx="1"/><rect x="15" y="15" width="6" height="6" rx="1"/><path d="M6 9v5a4 4 0 0 0 4 4h5m-3-3 3 3-3 3"/></svg>"#,
        ),
    ].into_iter().map(|(path,svg)| (path,svg.as_bytes())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glyph_catalogue_has_one_embedded_svg_per_key() {
        let icons = icons();
        assert_eq!(Glyph::ALL.len(), icons.len());
        for glyph in Glyph::ALL {
            let svg = std::str::from_utf8(icons[glyph.path()]).expect("UTF-8 svg");
            assert!(
                svg.contains("<svg") && svg.trim_end().ends_with("</svg>"),
                "{glyph:?}"
            );
        }
    }
}
