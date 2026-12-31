//! Generate WOFF2 fonts for a page's Unicode coverage, including ruby and IVS.
//!
//! Build a [`Coverage`] from rendered HTML or plain text, then pass it and the
//! font bytes to [`subset_woff2`]. Use [`FontFace`] to emit the associated CSS.

#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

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

/// Maximum allowed source font size (64 MiB).
pub const MAX_FONT_BYTES: usize = 64 * 1024 * 1024;
/// Maximum allowed HTML input size (16 MiB).
pub const MAX_HTML_BYTES: usize = 16 * 1024 * 1024;
/// Maximum allowed HTML ancestor nesting depth.
pub const MAX_HTML_DEPTH: usize = 128;
/// Maximum allowed unique characters or variation sequences collected into [`Coverage`].
pub const MAX_COVERAGE_CHARS: usize = 131_072;

impl Coverage {
    /// Collect visible text from rendered HTML, failing closed on oversized or
    /// deeply nested input.
    #[cfg(feature = "html")]
    pub fn try_from_html(html: &str) -> Result<Self, Error> {
        use scraper::{ElementRef, Html};

        if html.len() > MAX_HTML_BYTES {
            return Err(Error::InputTooLarge {
                label: "html",
                size: html.len(),
                max: MAX_HTML_BYTES,
            });
        }
        let document = Html::parse_document(html);
        let root = document.root_element();
        let mut coverage = Self::default();
        for node in root.descendants() {
            if let Some(text) = node.value().as_text() {
                let mut depth = 0usize;
                let mut hidden = false;
                for element in node.ancestors().filter_map(ElementRef::wrap) {
                    depth = depth.saturating_add(1);
                    if depth > MAX_HTML_DEPTH {
                        return Err(Error::HtmlDepthExceeded(MAX_HTML_DEPTH));
                    }
                    if matches!(
                        element.value().name(),
                        "script" | "style" | "template" | "noscript"
                    ) || element.attr("hidden").is_some()
                    {
                        hidden = true;
                    }
                }
                if !hidden {
                    coverage.add_text(text);
                    if coverage.characters.len() >= MAX_COVERAGE_CHARS
                        || coverage.variation_sequences.len() >= MAX_COVERAGE_CHARS
                    {
                        return Err(Error::InputTooLarge {
                            label: "coverage",
                            size: coverage
                                .characters
                                .len()
                                .max(coverage.variation_sequences.len()),
                            max: MAX_COVERAGE_CHARS,
                        });
                    }
                }
            }
        }
        Ok(coverage)
    }

    /// Collect visible text from rendered HTML, including the title and ruby.
    /// Script, style, templates and HTML `hidden` elements are omitted.
    /// Inputs beyond [`MAX_HTML_BYTES`] or [`MAX_HTML_DEPTH`] are safely truncated/skipped.
    #[cfg(feature = "html")]
    pub fn from_html(html: &str) -> Self {
        use scraper::{ElementRef, Html};

        let bounded = truncate_utf8(html, MAX_HTML_BYTES);
        let document = Html::parse_document(bounded);
        let root = document.root_element();
        let mut coverage = Self::default();
        for node in root.descendants() {
            if let Some(text) = node.value().as_text() {
                let mut depth = 0usize;
                let mut skip = false;
                for element in node.ancestors().filter_map(ElementRef::wrap) {
                    depth = depth.saturating_add(1);
                    if depth > MAX_HTML_DEPTH
                        || matches!(
                            element.value().name(),
                            "script" | "style" | "template" | "noscript"
                        )
                        || element.attr("hidden").is_some()
                    {
                        skip = true;
                        break;
                    }
                }
                if !skip {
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
                if let Some(base) = base.take()
                    && self.variation_sequences.len() < MAX_COVERAGE_CHARS
                {
                    self.variation_sequences.insert((base, character));
                }
            } else if character.is_control() {
                base = None;
            } else {
                if self.characters.len() < MAX_COVERAGE_CHARS {
                    self.characters.insert(character);
                }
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
    #[error("{label} input size {size} exceeds maximum allowed {max}")]
    InputTooLarge {
        label: &'static str,
        size: usize,
        max: usize,
    },
    #[error("HTML nesting depth exceeds maximum allowed {0}")]
    HtmlDepthExceeded(usize),
    #[error("disallowed font URL: {0}")]
    InvalidUrl(String),
}

#[cfg(feature = "html")]
fn truncate_utf8(input: &str, max_bytes: usize) -> &str {
    if input.len() <= max_bytes {
        return input;
    }
    let mut end = max_bytes;
    while end > 0 && !input.is_char_boundary(end) {
        end -= 1;
    }
    &input[..end]
}

/// Subset a single TTF or OTF and encode it as WOFF2 with pure Rust dependencies.
///
/// Missing glyphs are reported so applications can arrange fallback. The
/// OpenType subset is checked for mapped characters and variation sequences
/// before WOFF2 encoding.
pub fn subset_woff2(font_bytes: &[u8], coverage: &Coverage) -> Result<WebFont, Error> {
    if font_bytes.len() > MAX_FONT_BYTES {
        return Err(Error::InputTooLarge {
            label: "font",
            size: font_bytes.len(),
            max: MAX_FONT_BYTES,
        });
    }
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
        validate_font_url(self.url)?;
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

fn validate_font_url(url: &str) -> Result<(), Error> {
    let trimmed = url.trim();
    if trimmed.starts_with("//") {
        return Err(Error::InvalidUrl(
            "protocol-relative URLs are disallowed".into(),
        ));
    }
    let first_delim = trimmed.find(['/', '?', '#']).unwrap_or(trimmed.len());
    if let Some(colon) = trimmed[..first_delim].find(':') {
        let scheme: String = trimmed[..colon]
            .chars()
            .filter(|c| !c.is_control() && !c.is_ascii_whitespace())
            .collect();
        if !scheme.eq_ignore_ascii_case("https") {
            return Err(Error::InvalidUrl(format!(
                "unsupported URL scheme '{scheme}'; only https or relative paths are allowed"
            )));
        }
    }
    Ok(())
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
