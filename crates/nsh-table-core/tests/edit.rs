//! Integration tests for stable-ID editing and atomic batch validation.

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use nsh_table_core::edit::{CellEdit, EditErrorKind, commit_edits};
use nsh_table_core::{ProcessingMode, TableSchema, TableState, col, evaluate};

#[derive(Debug, Clone, PartialEq, Eq)]
struct Row {
    id: String,
    name: String,
    count: u32,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            id: "b".into(),
            name: "Beta".into(),
            count: 2,
        },
        Row {
            id: "a".into(),
            name: "Alpha".into(),
            count: 1,
        },
        Row {
            id: "c".into(),
            name: "Gamma".into(),
            count: 3,
        },
    ]
}

fn schema() -> TableSchema<Row> {
    TableSchema::builder(|r: &Row| r.id.clone())
        .column(col::text("id", "ID", |r: &Row| r.id.clone()))
        .column(
            col::text("name", "Name", |r: &Row| r.name.clone())
                .sortable_natural()
                .editable_with(|r, input| {
                    // Deliberately mutate before rejecting to exercise staged rollback.
                    r.name = input.into();
                    if input.is_empty() {
                        return Err("name is required".into());
                    }
                    Ok(())
                }),
        )
        .column(
            col::text("count", "Count", |r: &Row| r.count.to_string()).editable_with(|r, input| {
                r.count = input
                    .parse()
                    .map_err(|_| "expected a positive integer".to_string())?;
                if r.count == 0 {
                    return Err("count must be positive".into());
                }
                Ok(())
            }),
        )
        .build()
}

#[test]
fn edits_use_stable_ids_after_sorting_not_display_indices() {
    let schema = schema();
    let mut rows = rows();
    let mut state = TableState::default();
    state.sorting.toggle("name", false);
    let snapshot = evaluate(&schema, &rows, &state, ProcessingMode::Client);
    assert_eq!(snapshot.source_index_at(0), Some(1));
    let edit = CellEdit::new(snapshot.row_id_at(0).unwrap(), "name", "Changed");
    commit_edits(&schema, &mut rows, &[edit]).unwrap();
    assert_eq!(rows[0].name, "Beta");
    assert_eq!(rows[1].name, "Changed");
}

#[test]
fn commits_multiple_rows_and_columns_in_input_order() {
    let mut rows = rows();
    commit_edits(
        &schema(),
        &mut rows,
        &[
            CellEdit::new("a", "name", "First"),
            CellEdit::new("b", "count", "20"),
            CellEdit::new("a", "name", "Final"),
            CellEdit::new("a", "count", "10"),
        ],
    )
    .unwrap();
    assert_eq!(rows[0].count, 20);
    assert_eq!(rows[1].name, "Final");
    assert_eq!(rows[1].count, 10);
    assert_eq!(rows[2], self::rows()[2]);
}

#[test]
fn later_validation_failure_rolls_back_all_rows_including_failed_mutation() {
    let mut rows = rows();
    let before = rows.clone();
    let error = commit_edits(
        &schema(),
        &mut rows,
        &[
            CellEdit::new("a", "name", "Valid"),
            CellEdit::new("b", "count", "0"),
            CellEdit::new("c", "name", "Not reached"),
        ],
    )
    .unwrap_err();
    assert_eq!(error.edit_index, 1);
    assert_eq!(error.row_id, "b");
    assert_eq!(error.column_key, "count");
    assert_eq!(
        error.kind,
        EditErrorKind::Validation {
            message: "count must be positive".into()
        }
    );
    assert_eq!(rows, before);
    assert!(error.to_string().contains("count must be positive"));
    let _: &dyn std::error::Error = &error;
}

#[test]
fn repeated_edit_failure_discards_earlier_change_to_same_row() {
    let mut rows = rows();
    let before = rows.clone();
    let error = commit_edits(
        &schema(),
        &mut rows,
        &[
            CellEdit::new("a", "name", "Valid"),
            CellEdit::new("a", "name", ""),
        ],
    )
    .unwrap_err();
    assert!(matches!(error.kind, EditErrorKind::Validation { .. }));
    assert_eq!(rows, before);
}

#[test]
fn malformed_numeric_input_is_a_validation_error() {
    let mut rows = rows();
    let before = rows.clone();
    let error =
        commit_edits(&schema(), &mut rows, &[CellEdit::new("a", "count", "nan")]).unwrap_err();
    assert!(matches!(error.kind, EditErrorKind::Validation { .. }));
    assert_eq!(rows, before);
}

#[test]
fn invalid_addresses_and_read_only_columns_reject_the_entire_batch() {
    for (edit, kind) in [
        (
            CellEdit::new("missing", "name", "New"),
            EditErrorKind::UnknownRow,
        ),
        (CellEdit::new("", "name", "New"), EditErrorKind::EmptyRowId),
        (
            CellEdit::new("a", "missing", "New"),
            EditErrorKind::UnknownColumn,
        ),
        (CellEdit::new("a", "", "New"), EditErrorKind::EmptyColumnKey),
        (CellEdit::new("a", "id", "New"), EditErrorKind::ReadOnly),
        (
            CellEdit::new(" a ", "name", "New"),
            EditErrorKind::UnknownRow,
        ),
        (
            CellEdit::new("a", "NAME", "New"),
            EditErrorKind::UnknownColumn,
        ),
    ] {
        let mut rows = rows();
        let before = rows.clone();
        let error = commit_edits(
            &schema(),
            &mut rows,
            &[CellEdit::new("b", "name", "Valid"), edit],
        )
        .unwrap_err();
        assert_eq!(error.edit_index, 1);
        assert_eq!(error.kind, kind);
        assert_eq!(rows, before);
    }
}

#[test]
fn duplicate_target_ids_are_ambiguous_and_unrelated_duplicates_are_allowed() {
    let mut rows = rows();
    rows[2].id = "a".into();
    let before = rows.clone();
    let error =
        commit_edits(&schema(), &mut rows, &[CellEdit::new("a", "name", "New")]).unwrap_err();
    assert_eq!(error.kind, EditErrorKind::AmbiguousRow);
    assert_eq!(rows, before);
    commit_edits(&schema(), &mut rows, &[CellEdit::new("b", "name", "New")]).unwrap();
    assert_eq!(rows[0].name, "New");
}

#[test]
fn changed_id_is_rejected_even_if_a_later_edit_would_restore_it() {
    let schema = TableSchema::builder(|r: &Row| r.id.clone())
        .column(
            col::text("id", "ID", |r: &Row| r.id.clone()).editable_with(|r, value| {
                r.id = value.into();
                Ok(())
            }),
        )
        .build();
    for new_id in ["other", "b", ""] {
        let mut rows = rows();
        let before = rows.clone();
        let error = commit_edits(
            &schema,
            &mut rows,
            &[
                CellEdit::new("a", "id", new_id),
                CellEdit::new("a", "id", "a"),
            ],
        )
        .unwrap_err();
        assert_eq!(error.edit_index, 0);
        assert_eq!(
            error.kind,
            EditErrorKind::RowIdChanged {
                new_id: new_id.into()
            }
        );
        assert_eq!(rows, before);
    }
}

#[test]
fn editors_observe_prior_staged_changes_and_receive_untrimmed_input() {
    let schema = TableSchema::builder(|r: &Row| r.id.clone())
        .column(
            col::text("name", "Name", |r: &Row| r.name.clone()).editable_with(|r, input| {
                r.name.push_str(input);
                Ok(())
            }),
        )
        .build();
    let mut rows = rows();
    commit_edits(
        &schema,
        &mut rows,
        &[
            CellEdit::new("a", "name", " one "),
            CellEdit::new("a", "name", "two"),
        ],
    )
    .unwrap();
    assert_eq!(rows[1].name, "Alpha one two");
}

#[test]
fn preflight_errors_do_not_invoke_editors() {
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    let schema = TableSchema::builder(|r: &Row| r.id.clone())
        .column(
            col::text("name", "Name", |r: &Row| r.name.clone()).editable_with(move |_, _| {
                counter.fetch_add(1, Ordering::Relaxed);
                Ok(())
            }),
        )
        .build();
    let mut rows = rows();
    commit_edits(
        &schema,
        &mut rows,
        &[
            CellEdit::new("a", "name", "New"),
            CellEdit::new("missing", "name", "New"),
        ],
    )
    .unwrap_err();
    assert_eq!(calls.load(Ordering::Relaxed), 0);
}

#[test]
fn clones_only_affected_rows_once_and_empty_batch_does_nothing() {
    struct Counted {
        id: String,
        clones: Arc<AtomicUsize>,
    }
    impl Clone for Counted {
        fn clone(&self) -> Self {
            self.clones.fetch_add(1, Ordering::Relaxed);
            Self {
                id: self.id.clone(),
                clones: self.clones.clone(),
            }
        }
    }
    let clones = Arc::new(AtomicUsize::new(0));
    let mut rows: Vec<_> = ["a", "b", "c"]
        .into_iter()
        .map(|id| Counted {
            id: id.into(),
            clones: clones.clone(),
        })
        .collect();
    let schema = TableSchema::builder(|r: &Counted| r.id.clone())
        .column(col::text("value", "Value", |_: &Counted| "".into()).editable_with(|_, _| Ok(())))
        .build();
    commit_edits(&schema, &mut rows, &[]).unwrap();
    assert_eq!(clones.load(Ordering::Relaxed), 0);
    commit_edits(
        &schema,
        &mut rows,
        &[
            CellEdit::new("a", "value", "1"),
            CellEdit::new("b", "value", "2"),
            CellEdit::new("a", "value", "3"),
        ],
    )
    .unwrap();
    assert_eq!(clones.load(Ordering::Relaxed), 2);
}

#[test]
fn schema_and_read_operations_do_not_require_clone() {
    struct NonClone {
        id: String,
    }
    let schema = TableSchema::builder(|r: &NonClone| r.id.clone())
        .column(col::text("id", "ID", |r: &NonClone| r.id.clone()).editable_with(|_, _| Ok(())))
        .build();
    let rows = [NonClone { id: "a".into() }];
    assert!(schema.column("id").unwrap().is_editable());
    assert_eq!(schema.column("id").unwrap().cell_of(&rows[0]).text, "a");
    assert_eq!(
        evaluate(
            &schema,
            &rows,
            &TableState::default(),
            ProcessingMode::Client
        )
        .row_id_at(0),
        Some("a")
    );
}

#[test]
fn empty_data_rejects_an_unknown_row_but_empty_batch_succeeds() {
    let mut rows: Vec<Row> = Vec::new();
    commit_edits(&schema(), &mut rows, &[]).unwrap();
    assert_eq!(
        commit_edits(&schema(), &mut rows, &[CellEdit::new("a", "name", "New")])
            .unwrap_err()
            .kind,
        EditErrorKind::UnknownRow
    );
    assert!(!schema().column("id").unwrap().is_editable());
}

// The schema builder rejects duplicate keys with a debug assertion. Release
// schemas still need a structured error rather than silently choosing a column.
#[cfg(not(debug_assertions))]
#[test]
fn duplicate_column_keys_are_rejected_in_release_schemas() {
    let schema = TableSchema::builder(|r: &Row| r.id.clone())
        .column(col::text("name", "First", |r: &Row| r.name.clone()).editable_with(|_, _| Ok(())))
        .column(col::text("name", "Second", |r: &Row| r.name.clone()).editable_with(|_, _| Ok(())))
        .build();
    let mut rows = rows();
    let before = rows.clone();
    assert_eq!(
        commit_edits(&schema, &mut rows, &[CellEdit::new("a", "name", "New")])
            .unwrap_err()
            .kind,
        EditErrorKind::AmbiguousColumn
    );
    assert_eq!(rows, before);
}
