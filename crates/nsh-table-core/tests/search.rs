//! Quick search and text filters use whole-string lowercase, not case folding.

use nsh_table_core::{
    CellContent, ColumnFacet, FilterDatum, FilterOption, FilterValue, ProcessingMode, TableSchema,
    TableState, col, evaluate,
};

#[test]
fn text_filters_follow_unicode_lowercase_including_context_and_expansion() {
    for (text, query, expected) in [
        ("Kernel", " K ", true),
        ("Kernel", "K", true),
        ("İ", "i\u{307}", true),
        ("İstanbul", "istanbul", false),
        ("ΟΣ", "ος", true),
        ("ΟΣ", "οσ", false),
        ("ΟΣΑ", "οσ", true),
        ("ÉCOLE", "\u{a0}école\u{3000}", true),
        ("Straße", "STRASSE", false),
        ("東京・大阪", "京・大", true),
        ("a\tb", "a b", false),
        ("hOsT-01", "HOST", true),
        ("", " \t\n", true),
    ] {
        let filter = FilterValue::Text(query.into());
        for datum in [
            FilterDatum::Text(text.into()),
            FilterDatum::Enum(text.into()),
            FilterDatum::Tags(vec![text.into()]),
        ] {
            assert_eq!(datum.matches(&filter), expected, "{text:?} vs {query:?}");
        }
        let schema = TableSchema::builder(|_: &&str| String::from("id"))
            .column(col::text("value", "Value", |row: &&str| (*row).into()).filter_text())
            .build();
        let mut state = TableState::default();
        state.filters.set_search(query);
        assert_eq!(
            evaluate(&schema, &[text], &state, ProcessingMode::Client).filtered_rows,
            usize::from(expected)
        );
        state.filters.clear();
        state.filters.set_text("value", query);
        assert_eq!(
            evaluate(&schema, &[text], &state, ProcessingMode::Client).filtered_rows,
            usize::from(expected)
        );
    }
}

#[test]
fn search_uses_separate_fields_and_falls_back_to_all_columns() {
    let rows = [
        ("one", "alpha", "beta", "other"),
        ("two", "Beta", "delta", "other"),
    ];
    type Row = (&'static str, &'static str, &'static str, &'static str);
    for searchable in [true, false] {
        let status = col::status("state", "State", |r: &Row| {
            CellContent::text(r.1).with_secondary(r.2)
        })
        .filter_text();
        let schema = TableSchema::builder(|r: &Row| r.0.to_owned())
            .column(if searchable {
                status.searchable()
            } else {
                status
            })
            .column(col::status("hidden", "Hidden", |r: &Row| CellContent::text(r.3)).hidden())
            .build();
        let mut state = TableState::default();
        let ids = |state: &TableState| {
            evaluate(&schema, &rows, state, ProcessingMode::Client).visible_ids
        };
        state.filters.set_search("Ha · Be");
        assert!(ids(&state).is_empty());
        state.filters.set_search("other");
        assert_eq!(ids(&state).len(), if searchable { 0 } else { 2 });
        state.filters.set_search("BetA");
        assert_eq!(ids(&state), ["one", "two"]);
        state.filters.set_text("state", "beta");
        assert_eq!(ids(&state), ["two"]);
        state.filters.set_text("state", "ALPHA");
        assert_eq!(ids(&state), ["one"]);
    }
}

#[test]
fn shared_search_and_text_filters_read_each_cell_only_once() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::Relaxed},
    };

    type Row = (&'static str, &'static str, &'static str, &'static str);
    let rows = [
        ("0", "École", "active", "West"),
        ("1", "École active", "idle", "West"),
        ("2", "Office", "active", "West"),
        ("3", "École", "idle", "West active"),
        ("4", "École", "active", "East"),
        ("5", "École", "idle", "West"),
    ];
    let calls = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&calls);
    let schema = TableSchema::builder(|r: &Row| r.0.to_owned())
        .column(
            col::status("host", "Host", move |r: &Row| {
                count.fetch_add(1, Relaxed);
                CellContent::text(r.1).with_secondary(r.2)
            })
            .searchable()
            .filter_text(),
        )
        .column(col::text("area", "Area", |r: &Row| r.3.to_owned()).filter_text())
        .build();
    let mut state = TableState::default();
    state.filters.set_text("host", "éCOLE");
    state.filters.set_text("area", "West");
    state.filters.set_search("active");
    let page = evaluate(&schema, &rows, &state, ProcessingMode::Client);
    assert_eq!(page.visible_indices, [0, 1, 3]);
    assert_eq!(calls.swap(0, Relaxed), rows.len());
    state.filters.set_search(" École ");
    let page = evaluate(&schema, &rows, &state, ProcessingMode::Client);
    assert_eq!(page.visible_indices, [0, 1, 3, 5]);
    assert_eq!(calls.load(Relaxed), rows.len());
}

#[test]
fn borrowed_text_can_match_across_lowercase_buffer_boundaries() {
    for n in [32, 33, 64, 513, 2048, 2049, 6000] {
        let query = format!("{}b", "A".repeat(n - 1));
        let filter = FilterValue::Text(query.clone());
        let step = 4096.max(n * 2) - n + 1;
        for start in [step - 1, step, step + 1, step * 2 - 1, step * 2] {
            let text = format!("{}{}B", "x".repeat(start), "a".repeat(n - 1));
            let tags = FilterDatum::Tags(vec!["ignored".into(), text.clone()]);
            assert!(tags.matches(&filter), "length {n}, offset {start}");
            assert!(!FilterDatum::Enum(text.replace('B', "C")).matches(&filter));
        }
    }
}

#[test]
fn filtering_by_text_preserves_original_facet_keys_and_enum_selection_is_exact() {
    let schema = TableSchema::builder(|row: &&str| (*row).to_owned())
        .column(
            col::text("tags", "Tags", |row: &&str| (*row).to_owned())
                .filter_tags(vec![FilterOption::same("Other")], |row| {
                    vec![(*row).to_owned(), (*row).to_owned()]
                }),
        )
        .build();
    let rows = ["Host", "host", "OS", "Kernel", "Kernel"];
    let mut state = TableState::default();
    for (query, expected) in [("HOST", [0, 1]), ("k", [3, 4])] {
        state.filters.set_text("tags", query);
        let page = evaluate(&schema, &rows, &state, ProcessingMode::Client);
        assert_eq!(page.visible_indices, expected);
        let ColumnFacet::Counts(counts) = &page.facets["tags"] else {
            panic!("missing tag counts")
        };
        assert_eq!(counts["Other"], 0);
        for key in rows {
            assert_eq!(counts[key], 1);
        }
    }
    state.filters.set_enum("tags", ["Host".into()]);
    assert_eq!(
        evaluate(&schema, &rows, &state, ProcessingMode::Client).visible_indices,
        [0]
    );
}

#[test]
fn repetitive_prefixes_match_at_every_search_boundary() {
    for n in [1, 2, 7, 8, 15, 16, 31, 32, 63, 64, 127, 128, 511, 1024] {
        let query = format!("{}B", "a".repeat(n));
        let prefix = "aA".repeat(1024);
        let rows = [
            format!("{prefix}b"),
            format!("{prefix}c"),
            format!("{query}z"),
            String::from("a"),
        ];
        let schema = TableSchema::builder(|r: &String| r.clone())
            .column(col::text("text", "Text", String::clone).filter_text())
            .build();
        let mut state = TableState::default();
        state.filters.set_search(&query);
        assert_eq!(
            evaluate(&schema, &rows, &state, ProcessingMode::Client).visible_indices,
            [0, 2]
        );
        state.filters.clear();
        state.filters.set_text("text", &query);
        assert_eq!(
            evaluate(&schema, &rows, &state, ProcessingMode::Client).visible_indices,
            [0, 2]
        );
    }
}
