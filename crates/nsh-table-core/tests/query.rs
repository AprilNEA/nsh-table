//! Query and saved-view integration tests.

use nsh_table_core::{
    FilterOption, FilterValue, PaginationState, ProcessingMode, SortEntry, TableSchema, TableState,
    col, evaluate,
    query::{SavedView, TableQuery},
};

#[derive(Clone)]
struct Row {
    id: u64,
    name: String,
    status: String,
    score: f64,
    time: i64,
}

fn schema() -> TableSchema<Row> {
    TableSchema::builder(|row: &Row| row.id.to_string())
        .column(
            col::text("name", "Name", |row: &Row| row.name.clone())
                .filter_text()
                .pin_left(),
        )
        .column(
            col::text("status", "Status", |row: &Row| row.status.clone())
                .filter_enum(vec![FilterOption::same("known")], |row| row.status.clone()),
        )
        .column(
            col::number(
                "score",
                "Score",
                |row: &Row| Some(row.score),
                |v| v.to_string(),
            )
            .filter_number_range(None, |row| Some(row.score)),
        )
        .column(col::timestamp(
            "time",
            "Time",
            |row: &Row| Some(row.time),
            |v| v.to_string(),
        ))
        .column(
            col::text("plain", "Plain", |row: &Row| row.name.clone())
                .unsortable()
                .hidden(),
        )
        .build()
}

fn state(schema: &TableSchema<Row>) -> TableState {
    let mut state = TableState {
        columns: schema.default_preferences(),
        ..TableState::default()
    };
    state.columns.set_width("name", 180.0);
    state.filters.set_search("host");
    state.filters.set_text("name", "host");
    state.filters.set_enum("status", ["discovered".into()]);
    state
        .filters
        .set_number_range("score", Some(1.0), Some(9.0));
    state.filters.set_time_range("time", Some(1), Some(9));
    state.sorting.entries = vec![SortEntry::desc("score"), SortEntry::asc("name")];
    state.pagination = Some(PaginationState {
        page_index: 1,
        page_size: 2,
    });
    state.selection.toggle("off-page");
    state
}

#[test]
fn query_snapshot_and_application_preserve_layout_and_selection() {
    let schema = schema();
    let source = state(&schema);
    let query = source.query();
    assert!(query.restore(&schema).issues.is_empty());
    let mut target = TableState {
        columns: schema.default_preferences(),
        ..TableState::default()
    };
    target.columns.set_width("name", 77.0);
    target.selection.toggle("anchor");
    target.selection.toggle("off-page");
    let columns = target.columns.clone();
    let selection = target.selection.clone();
    target.apply_query(&query);
    assert_eq!(target.query(), query);
    assert_eq!(target.columns, columns);
    assert_eq!(target.selection, selection);
    target.apply_query(&TableQuery::default());
    assert_eq!(target.query(), TableQuery::default());
    assert_eq!(target.selection, selection);
    assert_eq!(target.columns, columns);
    assert_eq!(source.query(), query);
}

#[test]
fn query_restore_drops_stale_and_duplicate_sorts_and_repairs_zero_page_size() {
    let schema = schema();
    let mut query = TableQuery::default();
    query.sorting.entries = vec![
        SortEntry::asc("deleted"),
        SortEntry::asc("plain"),
        SortEntry::desc("score"),
        SortEntry::asc("score"),
        SortEntry::asc("name"),
    ];
    query.pagination = Some(PaginationState {
        page_index: usize::MAX,
        page_size: 0,
    });
    let restored = query.restore(&schema);
    assert_eq!(
        restored.query.sorting.entries,
        vec![SortEntry::desc("score"), SortEntry::asc("name")]
    );
    assert_eq!(
        restored.query.pagination,
        Some(PaginationState {
            page_index: usize::MAX,
            page_size: 1
        })
    );
    assert_eq!(restored.issues.len(), 4);
    assert!(restored.issues[0].to_string().contains("deleted"));
    assert!(restored.issues[1].message.contains("sortable"));
    assert!(restored.issues[2].message.contains("duplicate"));
    assert!(restored.query.restore(&schema).issues.is_empty());
    assert_eq!(query.pagination.unwrap().page_size, 0);
}

#[test]
fn filters_restore_checks_kind_and_column_without_trimming_search() {
    let schema = schema();
    let mut query = TableQuery::default();
    query.filters.search = "  global query  ".into();
    query.filters.set_text("deleted", "x");
    query.filters.set_text("plain", "x");
    query.filters.set_number_range("name", Some(1.0), None);
    query.filters.set_enum("status", ["not-in-options".into()]);
    let restored = query.restore(&schema);
    assert_eq!(restored.issues.len(), 3);
    assert_eq!(restored.query.filters.search, query.filters.search);
    assert_eq!(restored.query.filters.columns.len(), 1);
    assert_eq!(
        restored.query.filters.columns["status"],
        query.filters.columns["status"]
    );
}

#[test]
fn ranges_reject_reversed_and_nonfinite_bounds_but_keep_equal_and_open_bounds() {
    let schema = schema();
    for (min, max, valid) in [
        (Some(9.0), Some(1.0), false),
        (Some(f64::NAN), None, false),
        (None, Some(f64::INFINITY), false),
        (Some(f64::NEG_INFINITY), Some(1.0), false),
        (Some(2.0), Some(2.0), true),
        (None, Some(2.0), true),
        (Some(-2.0), None, true),
        (None, None, true),
    ] {
        let mut query = TableQuery::default();
        query
            .filters
            .columns
            .insert("score".into(), FilterValue::NumberRange { min, max });
        let restored = query.restore(&schema);
        assert_eq!(restored.query.filters.columns.contains_key("score"), valid);
        assert_eq!(restored.issues.is_empty(), valid);
    }
    for (start, end, valid) in [
        (Some(9), Some(1), false),
        (Some(2), Some(2), true),
        (Some(i64::MIN), Some(i64::MAX), true),
        (None, Some(2), true),
        (Some(2), None, true),
        (None, None, true),
    ] {
        let mut query = TableQuery::default();
        query
            .filters
            .columns
            .insert("time".into(), FilterValue::TimeRange { start, end });
        let restored = query.restore(&schema);
        assert_eq!(restored.query.filters.columns.contains_key("time"), valid);
        assert_eq!(restored.issues.is_empty(), valid);
    }
}

#[test]
fn saved_view_restores_evolved_preferences_and_preserves_target_selection() {
    let schema = schema();
    let mut saved = SavedView::from_state(&state(&schema));
    saved.columns.order = vec![
        "score".into(),
        "removed".into(),
        "name".into(),
        "score".into(),
    ];
    saved.columns.visibility = [
        ("name".into(), false),
        ("status".into(), false),
        ("score".into(), false),
        ("time".into(), false),
        ("plain".into(), false),
        ("removed".into(), true),
    ]
    .into_iter()
    .collect();
    saved.columns.widths.insert("removed".into(), 30.0);
    saved.columns.widths.insert("score".into(), f32::NAN);
    saved.columns.widths.insert("time".into(), 0.0);
    saved.columns.widths.insert("status".into(), -1.0);
    let mut target = TableState::default();
    target.selection.toggle("anchor");
    target.selection.toggle("unloaded");
    let selection = target.selection.clone();
    let restored = saved.restore_into(&schema, &mut target);
    assert_eq!(target.selection, selection);
    assert_eq!(
        target.columns.order,
        vec!["name", "score", "status", "time", "plain"]
    );
    assert_eq!(target.columns.visible_count(), 1);
    assert!(target.columns.is_visible("name"));
    assert_eq!(target.columns.widths.len(), 1);
    assert_eq!(target.columns.widths["name"], 180.0);
    assert_eq!(target.query(), saved.query);
    assert!(!restored.issues.is_empty());
    assert!(
        restored
            .issues
            .iter()
            .any(|issue| issue.to_string().contains("removed"))
    );
    assert!(
        restored
            .issues
            .iter()
            .any(|issue| issue.path.contains("widths"))
    );
    assert!(restored.view.restore(&schema).issues.is_empty());
    assert_eq!(saved.columns.order.len(), 4);
}

#[test]
fn new_columns_use_defaults_and_empty_schema_can_restore() {
    let schema = schema();
    let mut saved = SavedView::default();
    saved.columns.order.push("name".into());
    saved.columns.visibility.insert("name".into(), true);
    let restored = saved.restore(&schema);
    assert_eq!(
        restored.view.columns.order,
        vec!["name", "status", "score", "time", "plain"]
    );
    assert!(!restored.view.columns.is_visible("plain"));
    assert!(
        restored
            .issues
            .iter()
            .any(|issue| issue.path.contains("plain"))
    );
    let empty = TableSchema::builder(|row: &Row| row.id.to_string()).build();
    let restored = restored.view.restore(&empty);
    assert!(restored.view.columns.order.is_empty());
    assert!(restored.view.columns.visibility.is_empty());
    assert!(restored.view.columns.widths.is_empty());
    assert!(restored.view.restore(&empty).issues.is_empty());
}

#[test]
fn restored_dynamic_enum_query_runs_without_clipping_selection() {
    let schema = schema();
    let mut target = state(&schema);
    target.pagination = Some(PaginationState::new(1));
    let saved = SavedView::from_state(&target);
    let selection = target.selection.clone();
    assert!(saved.restore_into(&schema, &mut target).issues.is_empty());
    let rows = vec![
        Row {
            id: 1,
            name: "host-1".into(),
            status: "discovered".into(),
            score: 2.0,
            time: 2,
        },
        Row {
            id: 2,
            name: "host-2".into(),
            status: "discovered".into(),
            score: 8.0,
            time: 2,
        },
        Row {
            id: 3,
            name: "host-3".into(),
            status: "known".into(),
            score: 9.0,
            time: 2,
        },
    ];
    let snapshot = evaluate(&schema, &rows, &target, ProcessingMode::Client);
    assert_eq!(snapshot.filtered_rows, 2);
    assert_eq!(snapshot.visible_ids, vec!["2"]);
    assert_eq!(target.selection, selection);
    let manual = evaluate(
        &schema,
        &rows[..1],
        &target,
        ProcessingMode::Manual {
            total_rows: 50,
            data_start: 40,
        },
    );
    assert_eq!(manual.visible_ids, vec!["1"]);
    assert_eq!(target.selection, selection);
}

#[cfg(feature = "serde")]
#[test]
fn serde_roundtrip_excludes_selection_and_keeps_existing_state_format() {
    let schema = schema();
    let source = state(&schema);
    let query = source.query();
    let query_json = serde_json::to_value(&query).unwrap();
    assert_eq!(query_json.as_object().unwrap().len(), 3);
    assert!(query_json.get("selection").is_none());
    assert!(query_json.get("columns").is_none());
    let decoded: TableQuery = serde_json::from_value(query_json).unwrap();
    assert_eq!(decoded, query);
    assert!(decoded.restore(&schema).issues.is_empty());
    let saved = SavedView::from_state(&source);
    let saved_json = serde_json::to_value(&saved).unwrap();
    assert_eq!(saved_json.as_object().unwrap().len(), 2);
    assert!(saved_json.get("selection").is_none());
    let text = serde_json::to_string(&saved_json).unwrap();
    assert!(!text.contains("off-page"));
    assert!(!text.contains("anchor"));
    let decoded: SavedView = serde_json::from_value(saved_json).unwrap();
    assert_eq!(decoded, saved);
    assert!(decoded.restore(&schema).issues.is_empty());
    let state_json = serde_json::to_value(&source).unwrap();
    assert_eq!(state_json.as_object().unwrap().len(), 5);
    assert!(state_json.get("query").is_none());
    let decoded_state: TableState = serde_json::from_value(state_json).unwrap();
    assert_eq!(decoded_state, source);
}

#[cfg(feature = "serde")]
#[test]
fn serde_defaults_and_changed_schema_restore_explicitly() {
    assert_eq!(
        serde_json::from_str::<TableQuery>("{}").unwrap(),
        TableQuery::default()
    );
    assert_eq!(
        serde_json::from_str::<SavedView>("{}").unwrap(),
        SavedView::default()
    );
    let old = schema();
    let saved = SavedView::from_state(&state(&old));
    let json = serde_json::to_string(&saved).unwrap();
    let decoded: SavedView = serde_json::from_str(&json).unwrap();
    let evolved = TableSchema::builder(|row: &Row| row.id.to_string())
        .column(col::text("name", "Renamed", |row: &Row| row.name.clone()).filter_text())
        .column(col::text("status", "Changed kind", |row: &Row| row.status.clone()).filter_text())
        .column(col::text("new", "New", |row: &Row| row.name.clone()).hidden())
        .build();
    assert_eq!(decoded, saved);
    let restored = decoded.restore(&evolved);
    assert_eq!(
        restored.view.query.sorting.entries,
        vec![SortEntry::asc("name")]
    );
    assert_eq!(restored.view.query.filters.columns.len(), 1);
    assert_eq!(restored.view.columns.order, vec!["name", "status", "new"]);
    assert!(!restored.view.columns.is_visible("new"));
    assert!(
        restored
            .issues
            .iter()
            .any(|issue| issue.message.contains("type"))
    );
    assert!(
        restored
            .issues
            .iter()
            .any(|issue| issue.message.contains("no longer exists"))
    );
    assert!(restored.view.restore(&evolved).issues.is_empty());
}
