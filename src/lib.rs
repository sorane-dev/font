//! Generate WOFF2 fonts for a page's Unicode coverage, including ruby and IVS.
//!
//! Build a [`Coverage`] from rendered HTML or plain text, then pass it and the
//! font bytes to [`subset_woff2`]. Use [`FontFace`] to emit the associated CSS.

use std::collections::BTreeSet;
use std::fmt::Write;
use std::ops::RangeInclusive;

use read_fonts::{FontRef, collections::IntSet, tables::cmap::MapVariant};
use skera::{DEFAULT_DROP_TABLES, Plan, SubsetFlags};
use skrifa::MetadataProvider;

/// Unicode characters and requested variation sequences needed by a page.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Coverage {
    characters: BTreeSet<char>,
    variation_sequences: BTreeSet<(char, char)>,
}

impl Coverage {
    /// Collect visible text from rendered HTML, including the title and ruby.
    /// Script, style, templates and HTML `hidden` elements are omitted.
    #[cfg(feature = "html")]
    pub fn from_html(html: &str) -> Self {
        use scraper::{ElementRef, Html};

        let document = Html::parse_document(html);
        let root = document.root_element();
        let mut coverage = Self::default();
        for node in root.descendants() {
            if let Some(text) = node.value().as_text() {
                let hidden = node
                    .ancestors()
                    .filter_map(ElementRef::wrap)
                    .any(|element| {
                        matches!(
                            element.value().name(),
                            "script" | "style" | "template" | "noscript"
                        ) || element.attr("hidden").is_some()
                    });
                if !hidden {
                    coverage.add_text(text);
                }
            }
        }
        coverage
    }

    /// Add a run of plain text. Variation selectors are associated with the
    /// preceding character in the same run.
    pub fn add_text(&mut self, text: &str) {
        let mut base = None;
        for character in text.chars() {
            if is_variation_selector(character) {
                if let Some(base) = base.take() {
                    self.variation_sequences.insert((base, character));
                }
            } else if character.is_control() {
                base = None;
            } else {
                self.characters.insert(character);
                base = Some(character);
            }
        }
    }

    /// Base characters in ascending scalar order.
    pub fn characters(&self) -> impl Iterator<Item = char> + '_ {
        self.characters.iter().copied()
    }

    /// Explicitly requested (base, selector) pairs.
    pub fn variation_sequences(&self) -> impl Iterator<Item = (char, char)> + '_ {
        self.variation_sequences.iter().copied()
    }
}

fn is_variation_selector(character: char) -> bool {
    matches!(character, '\u{180B}'..='\u{180D}' | '\u{180F}' | '\u{FE00}'..='\u{FE0F}' | '\u{E0100}'..='\u{E01EF}')
}

/// Generated font and the coverage the input font could not supply.
#[derive(Debug)]
#[non_exhaustive]
pub struct WebFont {
    pub woff2: Vec<u8>,
    pub missing_characters: Vec<char>,
    pub missing_variation_sequences: Vec<(char, char)>,
}

/// Errors from font generation or CSS configuration.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid or unsupported OpenType font: {0}")]
    Font(#[from] read_fonts::ReadError),
    #[error("the input font has no glyphs for the requested characters")]
    EmptyCoverage,
    #[error("font subsetting failed: {0}")]
    Subset(#[from] skera::SubsetError),
    #[error("subsetting lost U+{0:04X}")]
    LostCharacter(u32),
    #[error("subsetting changed or lost the variation sequence U+{0:04X} U+{1:04X}")]
    LostVariation(u32, u32),
    #[error("WOFF2 encoding failed: {0}")]
    Encode(#[from] ttf2woff2::Error),
    #[error("font family and URL must be nonempty")]
    EmptyFace,
    #[error("font weight must be a range in ascending order from 1 to 1000")]
    InvalidWeight,
}

/// Subset a single TTF or OTF and encode it as WOFF2 with pure Rust dependencies.
///
/// Missing glyphs are reported so applications can arrange fallback. The
/// OpenType subset is checked for mapped characters and variation sequences
/// before WOFF2 encoding.
pub fn subset_woff2(font_bytes: &[u8], coverage: &Coverage) -> Result<WebFont, Error> {
    let font = FontRef::new(font_bytes)?;
    let charmap = font.charmap();
    let mut wanted = IntSet::empty();
    let mut missing_characters = Vec::new();
    for character in coverage.characters() {
        if charmap.map(character).is_some() {
            wanted.insert(u32::from(character));
        } else {
            missing_characters.push(character);
        }
    }
    let mut missing_variation_sequences = Vec::new();
    let mut mapped_variations = Vec::new();
    for (base, selector) in coverage.variation_sequences() {
        if let Some(variant) = charmap.map_variant(base, selector) {
            wanted.insert(u32::from(base));
            wanted.insert(u32::from(selector));
            mapped_variations.push((base, selector, variant));
        } else {
            missing_variation_sequences.push((base, selector));
        }
    }
    if wanted.is_empty() {
        return Err(Error::EmptyCoverage);
    }

    let plan = Plan::new(
        &IntSet::empty(),
        &wanted,
        &font,
        SubsetFlags::default(),
        &DEFAULT_DROP_TABLES.iter().copied().collect(),
        &IntSet::all(),
        &IntSet::all(),
        &IntSet::all(),
        &IntSet::all(),
    );
    let subset = skera::subset_font(&font, &plan)?;
    let subset_font = FontRef::new(&subset)?;
    let subset_charmap = subset_font.charmap();
    for codepoint in wanted.iter() {
        if charmap.map(codepoint).is_some() && subset_charmap.map(codepoint).is_none() {
            return Err(Error::LostCharacter(codepoint));
        }
    }
    for (base, selector, original) in mapped_variations {
        let subset_variant = subset_charmap.map_variant(base, selector);
        let same_kind = matches!(
            (original, subset_variant),
            (MapVariant::UseDefault, Some(MapVariant::UseDefault))
                | (MapVariant::Variant(_), Some(MapVariant::Variant(_)))
        );
        if !same_kind {
            return Err(Error::LostVariation(u32::from(base), u32::from(selector)));
        }
    }
    let woff2 = ttf2woff2::encode(&subset, ttf2woff2::BrotliQuality::default())?;
    Ok(WebFont {
        woff2,
        missing_characters,
        missing_variation_sequences,
    })
}

/// Configuration for the CSS rule pointing to a generated font.
#[derive(Debug, Clone)]
pub struct FontFace<'a> {
    pub family: &'a str,
    pub url: &'a str,
    /// Inclusive range of OpenType weights. For a static font use `400..=400`.
    pub weight: RangeInclusive<u16>,
}

impl FontFace<'_> {
    /// Produce a CSS `@font-face` rule.
    pub fn to_css(&self) -> Result<String, Error> {
        if self.family.trim().is_empty() || self.url.trim().is_empty() {
            return Err(Error::EmptyFace);
        }
        let (start, end) = (*self.weight.start(), *self.weight.end());
        if start == 0 || start > end || end > 1000 {
            return Err(Error::InvalidWeight);
        }
        let weight = if start == end {
            start.to_string()
        } else {
            format!("{start} {end}")
        };
        Ok(format!(
            "@font-face {{\n  font-family: \"{}\";\n  src: url(\"{}\") format(\"woff2\");\n  font-weight: {weight};\n  font-style: normal;\n  font-display: swap;\n}}\n",
            css_fragment(self.family),
            css_fragment(self.url),
        ))
    }
}

fn css_fragment(value: &str) -> String {
    let mut result = String::new();
    for character in value.chars() {
        if matches!(character, '"' | '\\' | '<') || character.is_control() {
            let _ = write!(&mut result, "\\{:x} ", u32::from(character));
        } else {
            result.push(character);
        }
    }
    result
}
