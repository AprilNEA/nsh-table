//! Standalone comparison of two library revisions through their common public API.
//! Link the old revision as `base` and the new revision as `next`.
//! Timing: no arguments, or `--reverse` to invert the first block's order.
//! Allocation counting (`--cfg 'feature="alloc"'`): no arguments.
//! Each stdout line is TSV: case, ABBA/BAAB, calls per slot, four raw slot values.
//! Values are process CPU nanoseconds or successful allocation/reallocation calls.

use std::cmp::Reverse;
use std::hint::black_box;

mod meter;

const ROW_COUNT: u32 = 100_000;
const PAGE_SIZE: usize = 25;
const CASES: [&str; 9] = [
    "plain",
    "filter",
    "facets",
    "unicode",
    "sorted",
    "two_keys",
    "combined",
    "full_sort",
    "manual",
];

struct Row {
    id: String,
    load: u32,
    label: String,
}

fn reverse_round() -> usize {
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    if first.is_none() {
        return 0;
    }
    #[cfg(not(feature = "alloc"))]
    if first.as_deref() == Some(std::ffi::OsStr::new("--reverse")) && args.next().is_none() {
        return 1;
    }
    #[cfg(feature = "alloc")]
    eprintln!("usage: queries-alloc (no arguments)");
    #[cfg(not(feature = "alloc"))]
    eprintln!("usage: queries [--reverse]");
    std::process::exit(2);
}

fn reference_indices(kind: &str, rows: &[Row]) -> Vec<usize> {
    let mut indices: Vec<_> = (0..rows.len())
        .filter(|&i| match kind {
            "filter" => (40..=60).contains(&rows[i].load),
            "facets" => (0..8).all(|k| (rows[i].load + k * 13) % 101 >= 7),
            "unicode" => i % 10 == 0,
            "combined" => i % 10 == 0 && (40..=60).contains(&rows[i].load),
            "manual" => i < 128,
            _ => true,
        })
        .collect();
    match kind {
        "sorted" | "full_sort" => indices.sort_by_key(|&i| rows[i].load),
        "two_keys" | "combined" => indices.sort_by_key(|&i| (rows[i].load, Reverse(i))),
        _ => {}
    }
    indices
}

fn main() {
    let reverse = reverse_round();
    let rows: Vec<_> = (0..ROW_COUNT)
        .map(|i| Row {
            id: i.to_string(),
            load: i * 37 % 101,
            label: if i % 10 == 0 {
                format!("École: host-{i:08}.us-EAST-1.Prod")
            } else {
                format!("Réseau: host-{i:08}.us-EAST-1.dev")
            },
        })
        .collect();
    let allocations = cfg!(feature = "alloc");
    let rounds = if allocations { 3 } else { 21 };

    for kind in CASES {
        let expected = reference_indices(kind, &rows);
        let start = expected.len() / 2 / PAGE_SIZE * PAGE_SIZE;
        let page = !matches!(kind, "manual" | "full_sort");
        let wanted = if page {
            &expected[start..start + PAGE_SIZE]
        } else {
            &expected[..]
        };
        let batch = if allocations {
            1
        } else {
            match kind {
                "plain" | "manual" => 128,
                "filter" => 4,
                _ => 1,
            }
        };

        // A single expansion keeps construction and verification identical for
        // both revisions without requiring their concrete types to match.
        macro_rules! prepare {
            ($lib:ident) => {{
                use $lib::{
                    CheckState, ColumnFacet, EmptyKind, PaginationState, ProcessingMode, SortEntry,
                    TableSchema, TableState, col, evaluate,
                };
                let mut schema = TableSchema::builder(|r: &Row| r.id.clone());
                let mut state = TableState::default();
                let load = |r: &Row| Some(f64::from(r.load));
                if kind == "facets" {
                    for i in 0..8 {
                        let key = format!("attr{i}");
                        let f = move |r: &Row| Some(f64::from((r.load + i * 13) % 101));
                        schema = schema.column(
                            col::number(&key, "Load", f, |v| v.to_string())
                                .filter_number_range(None, f),
                        );
                        state.filters.set_number_range(key, Some(7.0), None);
                    }
                } else {
                    if matches!(kind, "unicode" | "combined") {
                        schema = schema.column(
                            col::text("label", "Label", |r: &Row| r.label.clone()).filter_text(),
                        );
                        state.filters.set_search(" ÉCOLE ");
                        state.filters.set_text("label", "PROD");
                    }
                    if kind != "unicode" {
                        let mut column = col::number("load", "Load", load, |v| v.to_string());
                        if matches!(kind, "filter" | "combined") {
                            column = column.filter_number_range(None, load);
                            state
                                .filters
                                .set_number_range("load", Some(40.0), Some(60.0));
                        }
                        schema = schema
                            .column(column)
                            .column(col::text("id", "ID", |r: &Row| r.id.clone()));
                    }
                    if matches!(kind, "sorted" | "two_keys" | "combined" | "full_sort") {
                        state.sorting.entries.push(SortEntry::asc("load"));
                        if matches!(kind, "two_keys" | "combined") {
                            state.sorting.entries.push(SortEntry::desc("id"));
                        }
                    }
                }
                if page {
                    state.pagination = Some(PaginationState {
                        page_index: start / PAGE_SIZE,
                        page_size: PAGE_SIZE,
                    });
                }
                let schema = schema.build();
                let (input, mode, offset) = if kind == "manual" {
                    (
                        &rows[32..160],
                        ProcessingMode::Manual {
                            total_rows: rows.len(),
                            data_start: 32,
                        },
                        32,
                    )
                } else {
                    (&rows[..], ProcessingMode::Client, 0)
                };
                let eval = move || {
                    evaluate(
                        black_box(&schema),
                        black_box(input),
                        black_box(&state),
                        mode,
                    )
                };

                // Verify against the same independent reference before timing.
                let s = eval();
                assert_eq!(s.visible_indices, wanted, "{kind}");
                assert_eq!(s.visible_ids.len(), wanted.len());
                assert_eq!(
                    s.filtered_rows,
                    if kind == "manual" {
                        rows.len()
                    } else {
                        expected.len()
                    }
                );
                assert_eq!(
                    s.row_count,
                    if kind == "manual" {
                        rows.len()
                    } else {
                        wanted.len()
                    }
                );
                assert_eq!(s.total_rows, rows.len());
                assert_eq!(s.data_start, offset);
                assert_eq!(s.select_all_state, CheckState::Unchecked);
                assert_eq!(s.empty_kind, EmptyKind::NonEmpty);
                for (i, &index) in wanted.iter().enumerate() {
                    assert_eq!(s.row_id_at(i + offset), Some(input[index].id.as_str()));
                    assert_eq!(s.source_index_at(i + offset), Some(index));
                }
                if kind == "facets" {
                    assert_eq!(s.facets.len(), 8);
                    for j in 0..8_u32 {
                        let kept = (0..101_u32)
                            .filter(|&n| (0..8).all(|k| k == j || (n + k * 13) % 101 >= 7))
                            .map(|n| (n + j * 13) % 101);
                        assert_eq!(
                            s.facets[&format!("attr{j}")],
                            ColumnFacet::NumberBounds {
                                min: f64::from(kept.clone().min().unwrap()),
                                max: f64::from(kept.max().unwrap()),
                            }
                        );
                    }
                }
                if matches!(kind, "filter" | "combined") {
                    assert_eq!(
                        s.facets["load"],
                        ColumnFacet::NumberBounds {
                            min: 0.0,
                            max: 100.0
                        }
                    );
                }
                let description = format!("{:?}", s.facets);
                (description, move || {
                    let t = meter::tick();
                    for _ in 0..batch {
                        // Include destruction, as in the original probe's
                        // `black_box(eval());` statement. No reference checks here.
                        drop(black_box(eval()));
                    }
                    let value = meter::tick() - t;
                    assert!(value > 0);
                    value
                })
            }};
        }

        let (fa, a) = prepare!(base);
        let (fb, b) = prepare!(next);
        assert_eq!(fa, fb);
        // Exactly one discarded batch per arm after the verification call.
        black_box(a());
        black_box(b());
        for block in 0..rounds {
            let (order, sequence) = if (block + reverse).is_multiple_of(2) {
                ("ABBA", [0, 1, 1, 0])
            } else {
                ("BAAB", [1, 0, 0, 1])
            };
            let [v0, v1, v2, v3] = sequence.map(|arm| if arm == 0 { a() } else { b() });
            println!("{kind}\t{order}\t{batch}\t{v0}\t{v1}\t{v2}\t{v3}");
        }
        eprintln!(
            "verified {kind}: {} matching, {} loaded, {} blocks",
            expected.len(),
            wanted.len(),
            rounds
        );
    }
}
