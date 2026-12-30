//! Cross-filtered counts and bounds must describe rows, not the displayed page.

use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::Relaxed},
    },
};

use nsh_table_core::{
    ColumnFacet, FilterOption, PaginationState, ProcessingMode, TableSchema, TableState, col,
    evaluate,
};

#[test]
fn every_facet_excludes_exactly_its_own_filter() {
    // A bit per independent condition gives a complete pass/fail truth table.
    let rows: Vec<u8> = (0..32).collect();
    let schema = TableSchema::builder(|n: &u8| n.to_string())
        .column(
            col::text("name", "Name", |n: &u8| {
                if n & 1 != 0 { "worker" } else { "server" }.into()
            })
            .filter_text(),
        )
        .column(
            col::text("team", "Team", |_: &u8| String::new())
                .filter_enum(vec![FilterOption::same("idle")], |n| {
                    if n & 2 != 0 { "east" } else { "west" }.into()
                }),
        )
        .column(col::timestamp(
            "time",
            "Time",
            |n: &u8| Some(i64::from(n & 4)),
            |ts| ts.to_string(),
        ))
        .column(
            col::number(
                "load",
                "Load",
                |n: &u8| Some(f64::from(*n)),
                |v| v.to_string(),
            )
            .filter_number_range(None, |n| Some(f64::from(n & 8))),
        )
        .column(col::text("query", "Query", |n: &u8| {
            if n & 16 != 0 { "active" } else { "idle" }.into()
        }))
        .build();
    for flags in 0u8..32 {
        let mut state = TableState::default();
        if flags & 1 != 0 {
            state.filters.set_text("name", "WORK");
        }
        if flags & 2 != 0 {
            state.filters.toggle_enum("team", "east");
        }
        if flags & 4 != 0 {
            state.filters.set_time_range("time", Some(4), None);
        }
        if flags & 8 != 0 {
            state.filters.set_number_range("load", Some(8.0), None);
        }
        if flags & 16 != 0 {
            state.filters.set_search("active");
        }
        state.pagination = Some(PaginationState::new(1));
        let page = evaluate(&schema, &rows, &state, ProcessingMode::Client);
        let eligible = |excluding: u8| {
            let required = flags & !excluding;
            rows.iter()
                .copied()
                .filter(move |n| n & required == required)
        };
        assert_eq!(page.filtered_rows, eligible(0).count());
        assert_eq!(page.visible_indices, [usize::from(flags)]);
        assert_eq!(page.facets.len(), 3);
        let east = eligible(2).filter(|n| n & 2 != 0).count();
        let west = eligible(2).count() - east;
        assert_eq!(
            page.facets["team"],
            ColumnFacet::Counts(BTreeMap::from([
                ("east".into(), east),
                ("idle".into(), 0),
                ("west".into(), west),
            ]))
        );
        let time = eligible(4).map(|n| i64::from(n & 4));
        assert_eq!(
            page.facets["time"],
            ColumnFacet::TimeBounds {
                start: time.clone().min().unwrap(),
                end: time.max().unwrap(),
            }
        );
        let load = eligible(8).map(|n| n & 8);
        assert_eq!(
            page.facets["load"],
            ColumnFacet::NumberBounds {
                min: f64::from(load.clone().min().unwrap()),
                max: f64::from(load.max().unwrap()),
            }
        );
    }
}

#[test]
fn repeated_tags_count_matching_rows_not_occurrences() {
    let schema = TableSchema::builder(|row: &&[&str]| format!("{row:?}"))
        .column(
            col::text("tags", "Tags", |_: &&[&str]| String::new())
                .filter_tags(vec![FilterOption::same("unknown")], |row| {
                    row.iter().map(|s| (*s).to_owned()).collect()
                }),
        )
        .build();
    let rows: [&[&str]; 5] = [
        &["gpu", "online", "gpu"],
        &["gpu"],
        &[],
        &["GPU", "GPU"],
        &["", ""],
    ];
    let mut state = TableState::default();
    state.filters.toggle_enum("tags", "gpu");
    let result = evaluate(&schema, &rows, &state, ProcessingMode::Client);
    assert_eq!(result.visible_indices, [0, 1]);
    assert_eq!(
        result.facets["tags"],
        ColumnFacet::Counts(BTreeMap::from([
            ("gpu".into(), 2),
            ("online".into(), 1),
            ("GPU".into(), 1),
            ("".into(), 1),
            ("unknown".into(), 0),
        ]))
    );
}

#[test]
fn each_active_facet_reads_its_datum_once_per_eligible_row() {
    let reads = Arc::new(AtomicUsize::new(0));
    let mut builder = TableSchema::builder(|n: &i64| n.to_string());
    let mut state = TableState::default();
    for key in ["start", "updated", "end", "expires"] {
        let count = Arc::clone(&reads);
        builder = builder.column(col::timestamp(
            key,
            key,
            move |n: &i64| {
                count.fetch_add(1, Relaxed);
                Some(*n)
            },
            |ts| ts.to_string(),
        ));
        state.filters.set_time_range(key, Some(0), None);
    }
    let schema = builder.build();
    let rows: Vec<i64> = (0..100).collect();
    let result = evaluate(&schema, &rows, &state, ProcessingMode::Client);
    assert_eq!(result.filtered_rows, rows.len());
    assert_eq!(result.facets.len(), 4);
    assert_eq!(reads.load(Relaxed), 4 * rows.len());
}

#[test]
fn bounds_skip_missing_values_and_nan_but_retain_infinity() {
    type Row = (usize, Option<f64>, Option<i64>);
    let schema = TableSchema::builder(|row: &Row| row.0.to_string())
        .column(
            col::number("n", "N", |r: &Row| r.1, |v| v.to_string())
                .filter_number_range(None, |r| r.1),
        )
        .column(col::timestamp("t", "T", |r: &Row| r.2, |t| t.to_string()))
        .build();
    let rows = [
        (1, None, None),
        (2, Some(f64::NAN), None),
        (3, Some(f64::NEG_INFINITY), Some(i64::MIN)),
        (4, Some(f64::INFINITY), Some(i64::MAX)),
    ];
    let mut state = TableState::default();
    for len in 0..=2 {
        let result = evaluate(&schema, &rows[..len], &state, ProcessingMode::Client);
        assert!(result.facets.is_empty());
        assert_eq!(result.filtered_rows, len);
    }
    state.filters.set_number_range("n", Some(f64::NAN), None);
    let result = evaluate(&schema, &rows, &state, ProcessingMode::Client);
    assert_eq!(result.filtered_rows, 0);
    assert_eq!(
        result.facets["n"],
        ColumnFacet::NumberBounds {
            min: f64::NEG_INFINITY,
            max: f64::INFINITY,
        }
    );
    assert!(!result.facets.contains_key("t"));
    state.filters.set_time_range("t", Some(1), None);
    let narrowed = evaluate(&schema, &rows, &state, ProcessingMode::Client);
    assert_eq!(
        narrowed.facets["n"],
        ColumnFacet::NumberBounds {
            min: f64::INFINITY,
            max: f64::INFINITY,
        }
    );
    assert!(!narrowed.facets.contains_key("t"));
}
