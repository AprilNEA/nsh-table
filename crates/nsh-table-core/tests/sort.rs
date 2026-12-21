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
