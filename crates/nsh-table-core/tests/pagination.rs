//! Logical positions are local to a page, but absolute in a server window.

use nsh_table_core::{
    EmptyKind, PaginationState, ProcessingMode, TableSchema, TableState, evaluate,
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
