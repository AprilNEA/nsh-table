//! Logical positions are local to a page, but absolute in a server window.

use nsh_table_core::{
    CheckState, ColumnFacet, EmptyKind, FilterValue, PaginationState, ProcessingMode, SortEntry,
    TableSchema, TableState, col, evaluate,
};

#[test]
fn restored_zero_size_does_not_produce_an_empty_page() {
    let schema = TableSchema::builder(|n: &u32| n.to_string()).build();
    let state = TableState {
        pagination: Some(PaginationState {
            page_size: 0,
            page_index: usize::MAX,
        }),
        ..TableState::default()
    };
    let last = evaluate(&schema, &[1, 2, 3], &state, ProcessingMode::Client);
    assert_eq!(last.filtered_rows, 3);
    assert_eq!(last.row_count, 1);
    assert_eq!(last.row_id_at(0), Some("3"));
    assert_eq!(last.row_id_at(1), None);
    let empty = evaluate(&schema, &[], &state, ProcessingMode::Client);
    assert_eq!(empty.empty_kind, EmptyKind::EmptyDataset);
    assert_eq!(empty.row_count, 0);
    assert_eq!(empty.row_id_at(0), None);
}

#[test]
fn a_manual_window_maps_only_loaded_positions_within_the_result() {
    let schema = TableSchema::builder(|n: &u32| n.to_string()).build();
    let mode = ProcessingMode::Manual {
        total_rows: 52,
        data_start: 50,
    };
    let view = evaluate(&schema, &[7, 8], &TableState::default(), mode);
    assert_eq!(view.row_count, 52);
    assert_eq!(view.row_id_at(49), None);
    assert_eq!(view.row_id_at(50), Some("7"));
    assert_eq!(view.row_id_at(51), Some("8"));
    assert_eq!(view.row_id_at(52), None);
}

#[test]
fn positions_recover_the_source_after_filter_sort_and_page() {
    let schema = TableSchema::builder(|name: &&str| name.to_string())
        .column(col::text("name", "Name", |name: &&str| name.to_string()))
        .build();
    let rows = ["host-9", "other", "host-20", "host-2"];
    let mut state = TableState::default();
    state.filters.set_search("host");
    state.sorting.toggle("name", false);
    state.pagination = Some(PaginationState {
        page_size: 2,
        page_index: 0,
    });
    let first = evaluate(&schema, &rows, &state, ProcessingMode::Client);
    assert_eq!(first.source_index_at(0), Some(3));
    assert_eq!(first.source_index_at(1), Some(0));
    assert_eq!(first.source_index_at(2), None);
    state.pagination.as_mut().unwrap().page_index = 1;
    let last = evaluate(&schema, &rows, &state, ProcessingMode::Client);
    assert_eq!(last.source_index_at(0), Some(2));
    assert_eq!(last.row_id_at(0), Some(rows[2]));
    assert_eq!(last.source_index_at(1), None);
}

#[test]
fn server_windows_exclude_rows_outside_the_logical_extent() {
    let schema = TableSchema::builder(|n: &u32| n.to_string()).build();
    let state = TableState::default();
    let window = |data_start| {
        evaluate(
            &schema,
            &[7, 8, 9],
            &state,
            ProcessingMode::Manual {
                total_rows: 52,
                data_start,
            },
        )
    };
    let page = window(50);
    assert_eq!(page.source_index_at(49), None);
    assert_eq!(page.source_index_at(50), Some(0));
    assert_eq!(page.source_index_at(51), Some(1));
    assert_eq!(page.source_index_at(52), None);
    assert_eq!(page.visible_ids, ["7", "8"]);
    assert_eq!(page.visible_indices, [0, 1]);
    assert!(window(usize::MAX).visible_ids.is_empty());
}

#[test]
fn unfiltered_pages_ignore_stale_keys_and_select_only_visible_ids() {
    let schema = TableSchema::builder(|n: &u32| n.to_string())
        .column(col::text("id", "ID", |n: &u32| n.to_string()).unsortable())
        .build();
    let rows: Vec<_> = (0..100_003).collect();
    let mut state = TableState::default();
    state.filters.set_search(" \t ");
    state.filters.set_text("removed", "stale");
    state
        .filters
        .columns
        .insert("id".into(), FilterValue::Text(" ".into()));
    state.sorting.entries = vec![SortEntry::asc("unknown"), SortEntry::desc("id")];
    for id in 100_000..100_003 {
        state.selection.set(id.to_string(), true);
    }
    state.selection.set("50002", true);
    for (page_index, start, count, selection) in [
        (0, 0, 25, CheckState::Unchecked),
        (2_000, 50_000, 25, CheckState::Indeterminate),
        (usize::MAX, 100_000, 3, CheckState::Checked),
    ] {
        state.pagination = Some(PaginationState {
            page_index,
            page_size: 25,
        });
        let page = evaluate(&schema, &rows, &state, ProcessingMode::Client);
        assert_eq!(
            page.visible_indices,
            (start..start + count).collect::<Vec<_>>()
        );
        assert_eq!(page.row_count, count);
        assert_eq!(page.filtered_rows, rows.len());
        assert_eq!(page.total_rows, rows.len());
        assert_eq!(page.data_start, 0);
        assert_eq!(page.source_index_at(0), Some(start));
        assert_eq!(page.row_id_at(count), None);
        assert_eq!(page.select_all_state, selection);
        assert_eq!(state.pagination.unwrap().page_index, page_index);
    }
    // A known column without an extractor is different from an unknown column.
    state.filters.set_text("id", "50002");
    let empty = evaluate(&schema, &rows, &state, ProcessingMode::Client);
    assert_eq!(empty.empty_kind, EmptyKind::FilteredEmpty);
    assert_eq!(empty.select_all_state, CheckState::Unchecked);
}

#[test]
fn unsorted_pages_match_full_results_and_preserve_off_page_facets() {
    let schema = TableSchema::builder(|n: &u32| n.to_string())
        .column(col::text("name", "Name", |n: &u32| format!("host-{n}")))
        .column(col::timestamp(
            "time",
            "Time",
            |n: &u32| Some(i64::from(*n)),
            |n| n.to_string(),
        ))
        .build();
    let rows: Vec<_> = (0..113).collect();
    for (search, start) in [
        ("", None),
        ("", Some(13)),
        ("HOST-1", Some(13)),
        ("offline", None),
    ] {
        let mut state = TableState::default();
        state.filters.set_search(search);
        state.filters.set_time_range("time", start, None);
        let full = evaluate(&schema, &rows, &state, ProcessingMode::Client);
        if search.is_empty() {
            assert_eq!(
                full.facets["time"],
                ColumnFacet::TimeBounds { start: 0, end: 112 }
            );
        }
        for page_size in [0, 1, 2, 5, 10, 25, 50, 113, usize::MAX] {
            for page_index in [0, 1, 2, 3, 4, 5, 111, usize::MAX] {
                state.pagination = Some(PaginationState {
                    page_size,
                    page_index,
                });
                let view = evaluate(&schema, &rows, &state, ProcessingMode::Client);
                let mut pages = full.visible_indices.chunks(page_size.max(1));
                let expected = pages
                    .nth(page_index.min(pages.len().saturating_sub(1)))
                    .unwrap_or(&[]);
                assert_eq!(view.visible_indices, expected);
                assert_eq!(view.filtered_rows, full.filtered_rows);
                assert_eq!(view.row_count, expected.len());
                assert_eq!(view.facets, full.facets);
                assert_eq!(view.empty_kind, full.empty_kind);
                assert_eq!(view.row_id_at(expected.len()), None);
            }
        }
    }
}
