//! Address resolution and staging across different batch shapes.

use nsh_table_core::{CellEdit, EditErrorKind, TableSchema, col, commit_edits};

#[derive(Clone, Debug, PartialEq, Eq)]
struct Row {
    id: String,
    log: Vec<(usize, String)>,
}

fn rows() -> Vec<Row> {
    (0..17)
        .rev()
        .map(|i| Row {
            id: format!("r{i}"),
            log: Vec::new(),
        })
        .collect()
}

fn schema(keys: impl IntoIterator<Item = usize>) -> TableSchema<Row> {
    TableSchema::builder(|row: &Row| row.id.clone())
        .column(col::text("id", "ID", |row: &Row| row.id.clone()))
        .columns(keys.into_iter().map(|i| {
            col::text(format!("c{i}"), "Value", |_: &Row| String::new()).editable_with(
                move |row, input| {
                    row.log.push((i, input.to_owned()));
                    match input {
                        "reject" => Err("invalid".into()),
                        "unreachable" => panic!("address validation must run first"),
                        _ => Ok(()),
                    }
                },
            )
        }))
        .build()
}

#[test]
fn empty_first_id_does_not_read_loaded_rows() {
    let schema = TableSchema::builder(|_: &Row| panic!("unnecessary ID extraction")).build();
    let edits = [
        CellEdit::new("", "", ""),
        CellEdit::new("r0", "missing", ""),
    ];
    let error = commit_edits(&schema, &mut rows(), &edits).unwrap_err();
    assert_eq!(error.edit_index, 0);
    assert_eq!(error.kind, EditErrorKind::EmptyRowId);
}

#[test]
fn repeated_cells_and_interleaved_edits_keep_per_row_history() {
    for width in [4, 8, 32, 256] {
        let schema = schema(0..width);
        for count in [1, 4, 11, 12, 13, 512] {
            let mut rows = rows();
            let mut expected = rows.clone();
            let edits: Vec<_> = (0..count)
                .map(|i| {
                    let slot = (i * 7) % rows.len();
                    let key = (i * 5) % width;
                    let value = format!(" {i} ");
                    expected[slot].log.push((key, value.clone()));
                    CellEdit::new(&rows[slot].id, format!("c{key}"), value)
                })
                .collect();
            commit_edits(&schema, &mut rows, &edits).unwrap();
            assert_eq!(rows, expected);
        }
    }
}

#[test]
fn a_long_repeated_prefix_can_end_with_different_targets() {
    let schema = schema(0..64);
    let mut rows = rows();
    let mut edits = vec![CellEdit::new("r0", "c63", "first"); 256];
    commit_edits(&schema, &mut rows, &edits).unwrap();
    assert_eq!(rows[16].log.len(), 256);
    edits.push(CellEdit::new("r1", "c62", "second"));
    edits.push(CellEdit::new("r0", "c63", "again"));
    edits.push(CellEdit::new("r1", "c62", "last"));
    commit_edits(&schema, &mut rows, &edits).unwrap();
    assert_eq!(rows[16].log.len(), 513);
    assert_eq!(rows[16].log.last(), Some(&(63, "again".into())));
    assert_eq!(rows[15].log, [(62, "second".into()), (62, "last".into())]);
}

#[test]
fn address_errors_precede_editors_and_later_malformed_requests() {
    let schema = schema(0..64);
    let mut rows = rows();
    rows.push(rows[0].clone());
    let before = rows.clone();
    for (id, key, kind) in [
        ("r16", "", EditErrorKind::AmbiguousRow),
        ("r17", "id", EditErrorKind::UnknownRow),
        ("r1", "id", EditErrorKind::ReadOnly),
        ("r0", "", EditErrorKind::EmptyColumnKey),
        ("r0", "c64", EditErrorKind::UnknownColumn),
        ("", "c0", EditErrorKind::EmptyRowId),
    ] {
        let mut edits: Vec<_> = (0..32)
            .map(|i| CellEdit::new(format!("r{}", i % 16), format!("c{i}"), "unreachable"))
            .collect();
        edits.push(CellEdit::new(id, key, "unreachable"));
        edits.push(CellEdit::new("", "", ""));
        let error = commit_edits(&schema, &mut rows, &edits).unwrap_err();
        assert_eq!(error.edit_index, 32);
        assert_eq!(error.row_id, id);
        assert_eq!(error.column_key, key);
        assert_eq!(error.kind, kind);
        assert_eq!(rows, before);
    }
}

#[test]
fn late_validation_error_discards_the_whole_grid() {
    let mut rows = rows();
    let before = rows.clone();
    let mut edits: Vec<_> = (0..512)
        .map(|i| CellEdit::new(format!("r{}", i % 17), format!("c{}", i % 64), "ok"))
        .collect();
    edits[510].value = "reject".into();
    edits[511].value = "unreachable".into();
    let error = commit_edits(&schema(0..64), &mut rows, &edits).unwrap_err();
    assert_eq!(error.edit_index, 510);
    assert_eq!(
        error.kind,
        EditErrorKind::Validation {
            message: "invalid".into()
        }
    );
    assert_eq!(rows, before);
}

#[cfg(not(debug_assertions))]
#[test]
fn wide_release_schema_reports_only_requested_duplicate_columns() {
    let schema = schema((0..64).chain([3, 3]));
    let mut rows = rows();
    let mut edits = vec![CellEdit::new("r0", "c1", "ok"); 32];
    commit_edits(&schema, &mut rows, &edits).unwrap();
    let before = rows.clone();
    for edit in &mut edits {
        edit.value = "unreachable".into();
    }
    for i in (0..32).rev() {
        edits[i].column_key = "c3".into();
        let error = commit_edits(&schema, &mut rows, &edits).unwrap_err();
        assert_eq!(error.edit_index, i);
        assert_eq!(error.kind, EditErrorKind::AmbiguousColumn);
        assert_eq!(rows, before);
    }
}
