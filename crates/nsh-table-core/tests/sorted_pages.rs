//! Sorted pages are windows of a stable full sort, including at tie boundaries.

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering::Relaxed},
};

use nsh_table_core::{
    PaginationState, ProcessingMode, SortEntry, SortValue, TableSchema, TableState, col, evaluate,
};

#[test]
fn lower_priority_keys_are_read_once_only_in_unresolved_groups() {
    type Row = (u32, i64, i64, i64);
    let counters = Arc::new([
        AtomicUsize::new(0),
        AtomicUsize::new(0),
        AtomicUsize::new(0),
    ]);
    let mut schema = TableSchema::builder(|r: &Row| r.0.to_string());
    let mut state = TableState::default();
    for (index, key) in ["a", "b", "c"].into_iter().enumerate() {
        let reads = Arc::clone(&counters);
        schema = schema.column(col::text(key, key, |_: &Row| String::new()).sortable_by(
            move |r| {
                reads[index].fetch_add(1, Relaxed);
                SortValue::Int([r.1, r.2, r.3][index])
            },
        ));
        state.sorting.entries.push(if index == 1 {
            SortEntry::desc(key)
        } else {
            SortEntry::asc(key)
        });
    }
    let schema = schema.build();
    let rows = [
        (0, 3, 2, 1),
        (1, 0, 5, 6),
        (2, 0, 4, 3),
        (3, 1, 1, 1),
        (4, 0, 5, 5),
        (5, 1, 1, 1),
        (6, 2, 0, 0),
        (7, 0, 5, 4),
    ];
    let full = evaluate(&schema, &rows, &state, ProcessingMode::Client);
    assert_eq!(full.visible_indices, [7, 4, 1, 2, 3, 5, 6, 0]);
    assert_eq!(counters.each_ref().map(|n| n.swap(0, Relaxed)), [8, 6, 5]);
    state.pagination = Some(PaginationState {
        page_index: 2,
        page_size: 2,
    });
    let page = evaluate(&schema, &rows, &state, ProcessingMode::Client);
    assert_eq!(page.visible_indices, [3, 5]);
    assert_eq!(counters.each_ref().map(|n| n.load(Relaxed)), [8, 2, 2]);
}

#[test]
fn every_page_agrees_with_an_independent_stable_sort() {
    let schema = TableSchema::builder(|n: &u32| n.to_string())
        .column(col::number(
            "bucket",
            "Bucket",
            |n: &u32| Some(f64::from((n * 37) % 11)),
            |v| v.to_string(),
        ))
        .column(col::text("rank", "Rank", |n: &u32| {
            format!("host-{}", n % 17)
        }))
        .column(col::text("fixed", "Fixed", |_: &u32| String::new()).unsortable())
        .column(col::timestamp(
            "time",
            "Time",
            |n: &u32| Some(i64::from(*n)),
            |t| t.to_string(),
        ))
        .build();
    let rows: Vec<_> = (0..1_031).map(|n| (n * 71) % 1_031).collect();
    for descending in [false, true] {
        for multi in [false, true] {
            for start in [None, Some(219), Some(1030), Some(1031)] {
                let mut state = TableState::default();
                state.filters.set_time_range("time", start, None);
                state.sorting.entries = vec![
                    SortEntry::asc("stale"),
                    SortEntry::desc("fixed"),
                    if descending {
                        SortEntry::desc("bucket")
                    } else {
                        SortEntry::asc("bucket")
                    },
                ];
                if multi {
                    state.sorting.entries.push(SortEntry::asc("rank"));
                    state.sorting.entries.push(SortEntry::desc("rank"));
                }
                let mut expected: Vec<_> = (0..rows.len())
                    .filter(|&i| i64::from(rows[i]) >= start.unwrap_or(0))
                    .collect();
                expected.sort_by_key(|&i| {
                    let bucket = (rows[i] * 37) % 11;
                    (
                        if descending { 10 - bucket } else { bucket },
                        if multi { rows[i] % 17 } else { 0 },
                    )
                });
                for size in [0, 1, 2, 13, 25, 63, 256, 511, 1_031, usize::MAX] {
                    let pages: Vec<_> = expected.chunks(size.max(1)).collect();
                    for page_index in [
                        0,
                        1,
                        pages.len() / 2,
                        pages.len().saturating_sub(1),
                        usize::MAX,
                    ] {
                        state.pagination = Some(PaginationState {
                            page_index,
                            page_size: size,
                        });
                        let page = evaluate(&schema, &rows, &state, ProcessingMode::Client);
                        let wanted = pages
                            .get(page_index)
                            .or_else(|| pages.last())
                            .copied()
                            .unwrap_or(&[]);
                        assert_eq!(page.visible_indices, wanted);
                        assert_eq!(page.filtered_rows, expected.len());
                        assert_eq!(page.row_count, wanted.len());
                        assert_eq!(page.source_index_at(wanted.len()), None);
                        for (i, &src) in wanted.iter().enumerate() {
                            assert_eq!(page.source_index_at(i), Some(src));
                            assert_eq!(page.visible_ids[i], rows[src].to_string());
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn equal_nan_and_null_keys_are_groups_but_signed_zeros_are_distinct() {
    type Row = (usize, Option<f64>, u32);
    let schema = TableSchema::builder(|r: &Row| r.0.to_string())
        .column(col::number("n", "N", |r: &Row| r.1, |n| n.to_string()))
        .column(col::text("id", "ID", |r: &Row| r.2.to_string()))
        .build();
    let rows = [
        (0, Some(f64::NAN), 3),
        (1, None, 2),
        (2, Some(-0.0), 9),
        (3, Some(-f64::NAN), 1),
        (4, Some(0.0), 1),
        (5, None, 0),
    ];
    let mut state = TableState::default();
    state.sorting.entries = vec![SortEntry::asc("n"), SortEntry::asc("id")];
    assert_eq!(
        evaluate(&schema, &rows, &state, ProcessingMode::Client).visible_indices,
        [2, 4, 3, 0, 5, 1]
    );
    state.sorting.entries[0] = SortEntry::desc("n");
    assert_eq!(
        evaluate(&schema, &rows, &state, ProcessingMode::Client).visible_indices,
        [5, 1, 3, 0, 4, 2]
    );
}

#[test]
fn final_key_partition_includes_both_sides_of_a_page_boundary() {
    let rows: Vec<_> = (0..1_012usize).map(|i| i * 73 % 1_012).collect();
    let schema = TableSchema::builder(|i: &usize| i.to_string())
        .column(col::text("section", "Section", |i: &usize| {
            (i / 253).to_string()
        }))
        .column(col::text("rank", "Rank", |i: &usize| (i % 23).to_string()))
        .build();
    for descending in [false, true] {
        let mut expected: Vec<_> = (0..rows.len()).collect();
        expected.sort_by_key(|&i| {
            let rank = rows[i] % 23;
            (rows[i] / 253, if descending { 22 - rank } else { rank })
        });
        let mut state = TableState::default();
        state.sorting.entries = vec![
            SortEntry::asc("section"),
            if descending {
                SortEntry::desc("rank")
            } else {
                SortEntry::asc("rank")
            },
        ];
        for (page_index, wanted) in expected.chunks(17).enumerate() {
            state.pagination = Some(PaginationState {
                page_index,
                page_size: 17,
            });
            let page = evaluate(&schema, &rows, &state, ProcessingMode::Client);
            assert_eq!(page.visible_indices, wanted, "page {page_index}");
        }
    }
}

#[test]
fn sorted_batches_keep_ties_in_input_order_across_page_edges() {
    let rows: Vec<_> = (0..8 * 257usize).collect();
    let schema = TableSchema::builder(|i: &usize| i.to_string())
        .column(col::text("rank", "Rank", |i: &usize| (i % 257).to_string()))
        .build();
    let mut state = TableState::default();
    for descending in [false, true] {
        state.sorting.toggle("rank", false);
        let expected: Vec<_> = (0..257)
            .flat_map(|rank| {
                let rank = if descending { 256 - rank } else { rank };
                (0..8).map(move |batch| batch * 257 + rank)
            })
            .collect();
        for page_index in [0, 1, 40, 41, 81, 82] {
            let start = page_index * 25;
            state.pagination = Some(PaginationState {
                page_index,
                page_size: 25,
            });
            let page = evaluate(&schema, &rows, &state, ProcessingMode::Client);
            assert_eq!(
                page.visible_indices,
                &expected[start..(start + 25).min(rows.len())]
            );
        }
    }
}

#[test]
fn oversized_secondary_keys_still_use_later_keys_and_keep_source_order() {
    let rows: Vec<_> = (0..40usize).rev().collect();
    let schema = TableSchema::builder(|i: &usize| i.to_string())
        .column(col::text("section", "Section", |i: &usize| {
            (i / 20).to_string()
        }))
        .column(col::text("large", "Large", |i: &usize| {
            let mut value = String::with_capacity(512 * 1024);
            value.push(if i.is_multiple_of(2) { 'A' } else { 'B' });
            value
        }))
        .column(col::text("rank", "Rank", |i: &usize| (i % 3).to_string()))
        .build();
    let mut state = TableState::default();
    state.sorting.entries = vec![
        SortEntry::asc("section"),
        SortEntry::desc("large"),
        SortEntry::asc("rank"),
    ];
    let mut expected: Vec<_> = (0..rows.len()).collect();
    expected.sort_by_key(|&i| (rows[i] / 20, std::cmp::Reverse(rows[i] % 2), rows[i] % 3));
    assert_eq!(
        evaluate(&schema, &rows, &state, ProcessingMode::Client).visible_indices,
        expected
    );
    for (page_index, wanted) in expected.chunks(7).enumerate() {
        state.pagination = Some(PaginationState {
            page_index,
            page_size: 7,
        });
        assert_eq!(
            evaluate(&schema, &rows, &state, ProcessingMode::Client).visible_indices,
            wanted
        );
    }
}

#[test]
fn partial_pages_resolve_complete_ties_in_source_order() {
    // Interleave 67 groups of 97 rows each. Some pages start and end in the
    // same group, others straddle two groups; the last key still has ties.
    let rows: Vec<usize> = (0..67 * 97).map(|i| i * 37 % (67 * 97)).collect();
    let reads = Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = Arc::clone(&reads);
    let schema = TableSchema::builder(|n: &usize| n.to_string())
        .column(col::text("group", "Group", |n: &usize| {
            (n % 67).to_string()
        }))
        .column(col::text("level", "Level", move |n: &usize| {
            seen.lock().unwrap().push(*n);
            (n / 67 % 11).to_string()
        }))
        .column(col::text("rank", "Rank", |n: &usize| {
            (n / 67 % 3).to_string()
        }))
        .build();
    let mut state = TableState::default();
    state.sorting.entries = vec![
        SortEntry::desc("group"),
        SortEntry::asc("level"),
        SortEntry::desc("rank"),
    ];
    let mut expected: Vec<_> = (0..rows.len()).collect();
    expected.sort_by_key(|&i| {
        let n = rows[i];
        (66 - n % 67, n / 67 % 11, 2 - n / 67 % 3)
    });
    for size in [1, 7, 25, 96, 97, 98] {
        let pages: Vec<_> = expected.chunks(size).collect();
        for page_index in [0, 1, 97 / size, pages.len() / 2, pages.len() - 1] {
            reads.lock().unwrap().clear();
            state.pagination = Some(PaginationState {
                page_index,
                page_size: size,
            });
            let page = evaluate(&schema, &rows, &state, ProcessingMode::Client);
            let wanted = pages[page_index];
            assert_eq!(page.visible_indices, wanted);
            let high = rows[wanted[0]] % 67;
            let low = rows[*wanted.last().unwrap()] % 67;
            let complete: Vec<_> = (low..=high)
                .rev()
                .flat_map(|group| rows.iter().copied().filter(move |n| n % 67 == group))
                .collect();
            assert_eq!(*reads.lock().unwrap(), complete);
        }
    }
}

#[test]
fn uncached_secondary_comparison_keeps_source_ties_after_partitioning() {
    // A stride of 65 visits all 16 primary keys, rather than repeatedly
    // sampling the same section and choosing a full stable sort.
    let rows: Vec<_> = (0..16 * 65usize).rev().collect();
    let schema = TableSchema::builder(|i: &usize| i.to_string())
        .column(col::text("section", "Section", |i: &usize| {
            (i * 7 % 16).to_string()
        }))
        .column(col::text("large", "Large", |i: &usize| {
            let mut text = String::with_capacity(128 * 1024);
            text.push(if i.is_multiple_of(3) { 'A' } else { 'B' });
            text
        }))
        .build();
    let mut state = TableState::default();
    state.sorting.entries = vec![SortEntry::asc("section"), SortEntry::desc("large")];
    let mut expected: Vec<_> = (0..rows.len()).collect();
    expected.sort_by_key(|&i| (rows[i] * 7 % 16, rows[i].is_multiple_of(3)));
    for page_index in [0, 3, 28, 60] {
        state.pagination = Some(PaginationState {
            page_index,
            page_size: 17,
        });
        let page = evaluate(&schema, &rows, &state, ProcessingMode::Client);
        let start = page_index * 17;
        assert_eq!(
            page.visible_indices,
            &expected[start..(start + 17).min(rows.len())]
        );
    }
}
