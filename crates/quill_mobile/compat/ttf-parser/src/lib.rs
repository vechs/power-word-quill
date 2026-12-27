//! Minimal compatibility surface for gpui and gpui_renderer_wgpu 0.3.0.
//! All font parsing is done by Skrifa. Remove once gpui-mobile moves past
//! the two ttf_parser calls in svg_renderer and cosmic_text_system.
#![deny(unsafe_code, missing_docs)]

use skrifa::{
    FontRef, GlyphId, MetadataProvider,
    raw::{
        ReadError, TableProvider,
        tables::{cbdt::Cbdt, colr::Colr, sbix::Sbix},
    },
};

/// A single face, including a face in a font collection.
pub struct Face<'a>(FontRef<'a>);

impl<'a> Face<'a> {
    /// Select the indexed face.
    ///
    /// # Errors
    /// Returns a font read error for invalid data or a missing face.
    pub fn parse(data: &'a [u8], index: u32) -> Result<Self, ReadError> {
        FontRef::from_index(data, index).map(Self)
    }

    /// GPUI uses this to select a font that covers an SVG character.
    pub fn glyph_index(&self, ch: char) -> Option<GlyphId> {
        self.0.charmap().map(ch)
    }

    /// Look up the colour glyph tables used by the WGPU renderer.
    pub fn tables(&self) -> FaceTables<'a> {
        FaceTables {
            colr: self.0.colr().ok(),
            cbdt: self.0.cbdt().ok(),
            sbix: self.0.sbix().ok(),
        }
    }
}

/// Colour glyph data for the selected face.
pub struct FaceTables<'a> {
    /// Layered colour glyphs.
    pub colr: Option<Colr<'a>>,
    /// Embedded colour bitmaps.
    pub cbdt: Option<Cbdt<'a>>,
    /// Bitmap strikes.
    pub sbix: Option<Sbix<'a>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_coverage_and_colour_tables_for_svg_and_wgpu() {
        let data = include_bytes!(
            "../../../../../vendor/gpui/assets/fonts/ibm-plex-sans/IBMPlexSans-Regular.ttf"
        );
        let face = Face::parse(data, 0).expect("bundled Plex");
        assert!(face.glyph_index('A').is_some());
        assert!(face.glyph_index(char::MAX).is_none());
        let tables = face.tables();
        assert!(tables.colr.is_none() && tables.cbdt.is_none() && tables.sbix.is_none());
        assert!(Face::parse(data, 1).is_err());
        assert!(Face::parse(&[], 0).is_err());
    }
}
