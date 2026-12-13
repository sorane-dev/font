use sorane_font::{Coverage, Error, FontFace, subset_woff2};

const FONT: &[u8] = include_bytes!("fixtures/sorane-fixture.ttf");

#[cfg(feature = "html")]
#[test]
fn collects_title_and_ruby_and_decodes_variation_selector_entities() {
    let coverage = Coverage::from_html(concat!(
        "<!doctype html><title>A</title><ruby>朝<rt>あさ</rt></ruby>",
        "<span>辻&#xE0100;</span><span hidden>裏</span>",
        "<script>無</script><style>描</style><template>型</template>",
    ));
    assert_eq!(coverage.characters().collect::<String>(), "Aあさ朝辻");
    assert_eq!(
        coverage.variation_sequences().collect::<Vec<_>>(),
        [('辻', '\u{E0100}')]
    );
}

#[test]
fn encodes_fonts_with_default_and_nondefault_variants_and_reports_missing_glyphs() {
    let mut coverage = Coverage::default();
    coverage.add_text("朝あさ 辻\u{E0100} 辻\u{E0101} 𠮷\u{E0102}");
    let font = subset_woff2(FONT, &coverage).unwrap();
    assert_eq!(&font.woff2[..4], b"wOF2");
    assert_eq!(font.missing_characters, ['𠮷']);
    assert_eq!(font.missing_variation_sequences, [('𠮷', '\u{E0102}')]);
    assert_eq!(font.woff2, subset_woff2(FONT, &coverage).unwrap().woff2);
}

#[test]
fn rejects_invalid_input_and_no_matching_glyphs() {
    assert!(matches!(
        subset_woff2(b"not a font", &Coverage::default()),
        Err(Error::Font(_))
    ));
    let mut coverage = Coverage::default();
    coverage.add_text("未収録");
    assert!(matches!(
        subset_woff2(FONT, &coverage),
        Err(Error::EmptyCoverage)
    ));
}

#[test]
fn css_quotes_user_text_and_supports_variable_weights() {
    let face = FontFace {
        family: "A\"</style>",
        url: "a\\b\n.woff2",
        weight: 100..=900,
    };
    let css = face.to_css().unwrap();
    assert!(css.contains(r#"font-family: "A\22 \3c /style>";"#));
    assert!(css.contains(r#"url("a\5c b\a .woff2")"#));
    assert!(css.contains("font-weight: 100 900;"));
    let invalid = FontFace {
        weight: 0..=900,
        ..face
    };
    assert!(matches!(invalid.to_css(), Err(Error::InvalidWeight)));
}
