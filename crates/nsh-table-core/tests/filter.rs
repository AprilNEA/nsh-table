//! Integration tests for filter state, datum matching, and optional serde persistence.

use nsh_table_core::{FilterDatum, FilterState, FilterValue};

#[test]
fn filter_state_and_datum_matching_cover_all_variants() {
    let mut state = FilterState::new();
    assert!(!state.is_active());

    state.set_search("worker");
    state.toggle_enum("status", "online");
    state.set_number_range("cpu", Some(20.0), Some(80.0));
    state.set_time_range("last_seen", Some(100), Some(500));
    assert_eq!(state.active_count(), 4);

    assert!(
        FilterDatum::Tags(vec!["gpu".into(), "online".into()])
            .matches(state.columns.get("status").unwrap())
    );
    assert!(FilterDatum::Number(50.0).matches(state.columns.get("cpu").unwrap()));
    assert!(!FilterDatum::Number(95.0).matches(state.columns.get("cpu").unwrap()));
    assert!(!FilterDatum::Number(f64::NAN).matches(state.columns.get("cpu").unwrap()));
    assert!(FilterDatum::Timestamp(250).matches(state.columns.get("last_seen").unwrap()));
    assert!(!FilterDatum::None.matches(&FilterValue::Text("a".into())));

    state.toggle_enum("status", "online");
    assert!(!state.columns.contains_key("status"));
    state.clear();
    assert!(!state.is_active());
}

#[cfg(feature = "serde")]
#[test]
fn table_state_round_trips_through_json() {
    use nsh_table_core::{PaginationState, TableState};

    let mut state = TableState::default();
    state.filters.set_search("node");
    state.filters.toggle_enum("region", "us-east-1");
    state.sorting.toggle("cpu", false);
    state.selection.toggle("h-1");
    state.pagination = Some(PaginationState::new(25));

    let json = serde_json::to_string(&state).unwrap();
    let decoded: TableState = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded, state);
}
