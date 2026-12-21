//! Atomic cell editing through the editors declared on schema columns.

use std::{collections::BTreeMap, fmt};

use crate::schema::TableSchema;

/// One text input addressed by stable domain row ID and schema column key.
///
/// IDs and keys are matched exactly, without trimming or case conversion.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct CellEdit {
    /// Stable row ID, never a sorted or paginated display index.
    pub row_id: String,
    /// Column key in the schema.
    pub column_key: String,
    /// Input passed unchanged to the column's editor.
    pub value: String,
}

impl CellEdit {
    /// Creates an edit addressed by row ID and column key.
    pub fn new(
        row_id: impl Into<String>,
        column_key: impl Into<String>,
        value: impl Into<String>,
    ) -> Self {
        Self {
            row_id: row_id.into(),
            column_key: column_key.into(),
            value: value.into(),
        }
    }
}

/// Machine-readable reason a batch could not be committed.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum EditErrorKind {
    /// The requested row ID is empty. Editing requires nonempty IDs.
    EmptyRowId,
    /// No loaded row has the requested ID.
    UnknownRow,
    /// More than one loaded row has the requested ID.
    AmbiguousRow,
    /// The requested column key is empty.
    EmptyColumnKey,
    /// No schema column has the requested key.
    UnknownColumn,
    /// More than one schema column has the requested key.
    AmbiguousColumn,
    /// The column has no editor.
    ReadOnly,
    /// The column's parser or validator rejected the input.
    Validation {
        /// Application-provided validation message.
        message: String,
    },
    /// A successful editor changed the staged row's stable ID.
    RowIdChanged {
        /// ID extracted after the editor ran.
        new_id: String,
    },
}

/// A rejected request, with its zero-based position and stable address.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct EditError {
    /// Zero-based index in the supplied batch, not a row index.
    pub edit_index: usize,
    /// Requested stable row ID.
    pub row_id: String,
    /// Requested schema column key.
    pub column_key: String,
    /// Structured rejection reason.
    pub kind: EditErrorKind,
}

impl EditError {
    fn new(edit_index: usize, edit: &CellEdit, kind: EditErrorKind) -> Self {
        Self {
            edit_index,
            row_id: edit.row_id.clone(),
            column_key: edit.column_key.clone(),
            kind,
        }
    }
}

impl fmt::Display for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "edit {} (row {:?}, column {:?}): ",
            self.edit_index, self.row_id, self.column_key
        )?;
        match &self.kind {
            EditErrorKind::EmptyRowId => f.write_str("empty row ID"),
            EditErrorKind::UnknownRow => f.write_str("row not found"),
            EditErrorKind::AmbiguousRow => f.write_str("ambiguous row ID"),
            EditErrorKind::EmptyColumnKey => f.write_str("empty column key"),
            EditErrorKind::UnknownColumn => f.write_str("column not found"),
            EditErrorKind::AmbiguousColumn => f.write_str("ambiguous column key"),
            EditErrorKind::ReadOnly => f.write_str("read-only column"),
            EditErrorKind::Validation { message } => write!(f, "validation failed: {message}"),
            EditErrorKind::RowIdChanged { new_id } => write!(f, "row ID changed to {new_id:?}"),
        }
    }
}

impl std::error::Error for EditError {}

/// Validates and commits all edits, or leaves the supplied row values unchanged.
///
/// All addresses are resolved against the original loaded `rows`, not display
/// indices. Each targeted row ID and column key must be nonempty and unique.
/// Unrelated duplicate row IDs are not rejected. For server-side tables, only
/// loaded rows can be edited; an unloaded ID returns [`EditErrorKind::UnknownRow`].
///
/// Address checks run for the whole batch before invoking any editors. Editors
/// then run in input order on staged rows, so repeated edits to the same row or
/// cell see earlier staged changes. The first failed address check or editor
/// returns an [`EditError`]. After each successful editor the stable row ID must
/// still match the requested ID, even if a later edit would restore it. An empty
/// batch is a no-op. Only affected rows are cloned, once per row; the schema and
/// all read operations remain usable without `T: Clone`.
///
/// # Atomicity limits
///
/// This is value-level staging, not a transaction for external effects. `Clone`
/// must isolate all state the editor mutates. Shallow clones of `Arc`, `Rc`, or
/// interior-mutable fields can share state with original rows; mutations through
/// those fields cannot be rolled back. Editors and row-ID extractors must not
/// perform external side effects. Panics (including in cloning or dropping rows)
/// are not caught and are outside the `Result` atomicity guarantee. Validation
/// stops at the first failure; this function does not collect all diagnostics or
/// provide a separate whole-row or cross-row validator.
///
/// # Example
///
/// ```
/// use nsh_table_core::{TableSchema, col};
/// use nsh_table_core::edit::{CellEdit, commit_edits};
///
/// #[derive(Clone)]
/// struct Row { id: String, name: String }
/// let schema = TableSchema::builder(|r: &Row| r.id.clone())
///     .column(col::text("name", "Name", |r: &Row| r.name.clone())
///         .editable_with(|r, input| {
///             if input.is_empty() { return Err("name is required".into()); }
///             r.name = input.into();
///             Ok(())
///         }))
///     .build();
/// let mut rows = vec![Row { id: "a".into(), name: "Old".into() }];
/// commit_edits(&schema, &mut rows, &[CellEdit::new("a", "name", "New")])?;
/// assert_eq!(rows[0].name, "New");
/// # Ok::<(), nsh_table_core::edit::EditError>(())
/// ```
pub fn commit_edits<T: Clone + 'static>(
    schema: &TableSchema<T>,
    rows: &mut [T],
    edits: &[CellEdit],
) -> Result<(), EditError> {
    if edits.is_empty() {
        return Ok(());
    }

    // Scan for duplicates, but retain only the IDs targeted by this batch.
    // A one-cell edit must not allocate a second index of the whole table.
    let mut row_indices: BTreeMap<_, _> = edits
        .iter()
        .map(|edit| (edit.row_id.as_str(), Err(EditErrorKind::UnknownRow)))
        .collect();
    for (index, row) in rows.iter().enumerate() {
        if let Some(slot) = row_indices.get_mut(schema.row_id_of(row).as_str()) {
            *slot = match slot {
                Err(EditErrorKind::UnknownRow) => Ok(index),
                _ => Err(EditErrorKind::AmbiguousRow),
            };
        }
    }
    let mut targets = Vec::with_capacity(edits.len());
    for (edit_index, edit) in edits.iter().enumerate() {
        let error = |kind| EditError::new(edit_index, edit, kind);
        if edit.row_id.is_empty() {
            return Err(error(EditErrorKind::EmptyRowId));
        }
        let row_index = row_indices[edit.row_id.as_str()].clone().map_err(error)?;
        if edit.column_key.is_empty() {
            return Err(error(EditErrorKind::EmptyColumnKey));
        }
        let mut columns = schema.columns().iter().filter(|c| c.key == edit.column_key);
        let column = columns
            .next()
            .ok_or_else(|| error(EditErrorKind::UnknownColumn))?;
        if columns.next().is_some() {
            return Err(error(EditErrorKind::AmbiguousColumn));
        }
        if !column.is_editable() {
            return Err(error(EditErrorKind::ReadOnly));
        }
        targets.push((row_index, column));
    }

    let mut staged = BTreeMap::new();
    for (edit_index, (edit, (row_index, column))) in edits.iter().zip(targets).enumerate() {
        let row = staged
            .entry(row_index)
            .or_insert_with(|| rows[row_index].clone());
        column.edit_cell(row, &edit.value).map_err(|message| {
            EditError::new(edit_index, edit, EditErrorKind::Validation { message })
        })?;
        let new_id = schema.row_id_of(row);
        if new_id != edit.row_id {
            return Err(EditError::new(
                edit_index,
                edit,
                EditErrorKind::RowIdChanged { new_id },
            ));
        }
    }

    for (index, row) in staged {
        rows[index] = row;
    }
    Ok(())
}
