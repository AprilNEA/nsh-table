//! Single-line display text is independent of search and raw cell content.

use nsh_table_core::{CellContent, StatusTone, flatten_single_line};

#[test]
fn line_separators_and_spaces_are_normalized_without_a_trailing_trigger() {
    for separator in [
        '\u{2028}', '\u{2029}', '\u{85}', '\u{b}', '\u{c}', '\t', '\r', '\n', ' ', '\u{a0}',
        '\u{1680}', '\u{2000}', '\u{2001}', '\u{2002}', '\u{2003}', '\u{2004}', '\u{2005}',
        '\u{2006}', '\u{2007}', '\u{2008}', '\u{2009}', '\u{200a}', '\u{202f}', '\u{205f}',
        '\u{3000}',
    ] {
        for tail in ["", "\n", "\t", "  "] {
            let input = format!("東京{separator}東京{separator}{separator}A{tail}");
            let flat = flatten_single_line(&input);
            assert_eq!(flat, "東京 東京 A", "separator U+{:04X}", separator as u32);
            assert_eq!(flatten_single_line(&flat), flat);
        }
    }
    for unchanged in [
        "a\u{200b}b",
        "x\u{feff}",
        "a\0b",
        "e\u{301}",
        "A · B",
        "हिन्दी",
    ] {
        assert_eq!(flatten_single_line(unchanged), unchanged);
    }
}

#[test]
fn long_fields_recognize_every_standard_whitespace_character() {
    for c in (0..=char::MAX as u32)
        .filter_map(char::from_u32)
        .filter(|c| c.is_whitespace())
    {
        for n in 0..64 {
            let prefix = "x".repeat(n);
            let suffix = "東京・品質保証 Élève";
            let expected = format!("{prefix}A {suffix}");
            for whitespace in [format!("{c}"), format!(" {c}"), format!("{c} ")] {
                let text = format!("{prefix}A{whitespace}{suffix}");
                assert_eq!(
                    flatten_single_line(&text),
                    expected,
                    "U+{:04X} at {n}",
                    c as u32
                );
            }
        }
    }
}

#[test]
fn only_nonempty_fields_contribute_to_the_display_line() {
    for (primary, secondary, expected) in [
        ("", None, ""),
        ("host", Some(""), "host"),
        (" \r\n", Some(" \u{2003} "), ""),
        ("\t", Some(" active\n"), "active"),
        (" up  now ", Some(" \t"), "up now"),
        (" host\t 17", Some("up\r\nnow"), "host 17 · up now"),
        (
            "臺北\u{a0}東京",
            Some("Δέλτα\u{2029}A"),
            "臺北 東京 · Δέλτα A",
        ),
    ] {
        let mut cell = CellContent::badge(primary, StatusTone::Success);
        cell.secondary = secondary.map(str::to_owned);
        cell.numeric = Some(12.5);
        let original = cell.clone();
        assert_eq!(cell.full_single_line(), expected);
        assert_eq!(cell, original);
    }
    let retained = CellContent::text("p")
        .with_secondary("old")
        .with_secondary("");
    assert_eq!(retained.full_single_line(), "p · old");
}

#[test]
fn normalized_single_fields_reuse_the_owned_string() {
    for field in ["host 17", "東京 · 臺北", "node-name-without-spaces"] {
        let cell = CellContent::text(field);
        let original = cell.text.as_ptr();
        let line = cell.into_single_line();
        assert_eq!(line, field);
        assert_eq!(line.as_ptr(), original);

        let cell = CellContent::text(" \n").with_secondary(field);
        let original = cell.secondary.as_ref().unwrap().as_ptr();
        let line = cell.into_single_line();
        assert_eq!(line, field);
        assert_eq!(line.as_ptr(), original);
    }
}

#[test]
fn collapsed_fields_do_not_keep_input_sized_buffers() {
    let padded = format!("A{}B", " \t\u{2003}".repeat(64 * 1024));
    for (cell, expected) in [
        (CellContent::text(&padded), "A B"),
        (CellContent::text("p").with_secondary(&padded), "p · A B"),
        (
            CellContent::text(&padded).with_secondary(&padded),
            "A B · A B",
        ),
    ] {
        for line in [cell.full_single_line(), cell.into_single_line()] {
            assert_eq!(line, expected);
            assert!(line.capacity() <= 4096, "capacity: {}", line.capacity());
        }
    }
}

#[test]
fn both_apis_agree_with_the_whitespace_reference_for_mixed_fields() {
    let parts = [
        "", "a", " ", "  ", "\t", "\r\n", "\u{2003}", "臺北", "\u{200b}", "\u{b}",
    ];
    let fields: Vec<_> = parts
        .iter()
        .flat_map(|a| parts.iter().map(move |b| format!("{a}{b}")))
        .collect();
    for primary in &fields {
        for secondary in std::iter::once(None).chain(fields.iter().map(Some)) {
            let mut cell = CellContent::text(primary);
            cell.secondary = secondary.cloned();
            let expected = std::iter::once(primary)
                .chain(secondary)
                .map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            assert_eq!(cell.full_single_line(), expected, "{cell:?}");
            assert_eq!(cell.into_single_line(), expected);
        }
    }
}
