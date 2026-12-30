//! Integration tests for natural comparison and single/multi-column sorting.

use std::cmp::Ordering;

use nsh_table_core::{SortEntry, SortValue, SortingState, natural_cmp};

#[test]
fn natural_comparison_orders_embedded_numbers_and_case_predictably() {
    assert_eq!(natural_cmp("host-2", "host-10"), Ordering::Less);
    assert_eq!(natural_cmp("host-02", "host-2"), Ordering::Greater);
    assert_eq!(natural_cmp("us-east-1", "US-EAST-2"), Ordering::Less);
    assert_eq!(
        natural_cmp("999999999999999999999", "100"),
        Ordering::Greater
    );
}

#[test]
fn single_and_multi_column_toggle_cycles() {
    let mut s = SortingState::new();
    s.toggle("cpu", false);
    assert_eq!(s.entries, vec![SortEntry::asc("cpu")]);
    s.toggle("cpu", false);
    assert_eq!(s.entries, vec![SortEntry::desc("cpu")]);
    s.toggle("cpu", false);
    assert!(s.is_empty());

    s.toggle("region", true);
    s.toggle("cpu", true);
    assert_eq!(
        s.entries,
        vec![SortEntry::asc("region"), SortEntry::asc("cpu")]
    );
    assert_eq!(s.priority_of("cpu"), Some(1));

    s.toggle("cpu", true);
    assert_eq!(
        s.entries,
        vec![SortEntry::asc("region"), SortEntry::desc("cpu")]
    );
    s.toggle("cpu", true);
    assert_eq!(s.entries, vec![SortEntry::asc("region")]);
}

#[test]
fn missing_and_nan_values_sort_last_ascending() {
    assert_eq!(
        SortValue::Float(1.0).cmp_asc(&SortValue::None),
        Ordering::Less
    );
    assert_eq!(
        SortValue::Float(1.0).cmp_asc(&SortValue::Float(f64::NAN)),
        Ordering::Less
    );
    assert_eq!(
        SortValue::Float(f64::NAN).cmp_asc(&SortValue::Float(f64::NAN)),
        Ordering::Equal
    );
}

#[test]
fn client_sort_reads_each_matching_primary_key_once_and_preserves_ties() {
    use nsh_table_core::{ProcessingMode, TableSchema, TableState, col, evaluate};
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::Relaxed},
    };

    type Row = (u32, &'static str, u32);
    let reads = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&reads);
    let schema = TableSchema::builder(|row: &Row| row.0.to_string())
        .column(col::text("host", "Host", move |row: &Row| {
            count.fetch_add(1, Relaxed);
            row.1.to_owned()
        }))
        .column(
            col::number(
                "load",
                "Load",
                |row: &Row| Some(row.2.into()),
                |n| n.to_string(),
            )
            .filter_number_range(None, |row| Some(row.2.into())),
        )
        .build();
    let rows = [
        (1, "h10", 7),
        (2, "h2", 8),
        (3, "h1", 0),
        (4, "h2", 9),
        (5, "h2", 8),
    ];
    let mut state = TableState::default();
    state.filters.set_number_range("load", Some(1.0), None);
    state.sorting.entries = vec![SortEntry::asc("host"), SortEntry::desc("load")];
    let result = evaluate(&schema, &rows, &state, ProcessingMode::Client);
    assert_eq!(result.visible_indices, [3, 1, 4, 0]);
    assert_eq!(reads.load(Relaxed), 4);
}
