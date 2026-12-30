//! Atomic cell editing through the editors declared on schema columns.

use std::{
    collections::{BTreeMap, HashMap},
    fmt,
};

use crate::{column::ColumnDef, schema::TableSchema};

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
    let Some(first) = edits.first() else {
        return Ok(());
    };
    if first.row_id.is_empty() {
        return Err(EditError::new(0, first, EditErrorKind::EmptyRowId));
    }

    let targets = resolve_targets(schema, rows, edits)?;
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

fn resolve_targets<'a, T: 'static>(
    schema: &'a TableSchema<T>,
    rows: &[T],
    edits: &[CellEdit],
) -> Result<Vec<(usize, &'a ColumnDef<T>)>, EditError> {
    // Resolve only requested keys against the original inputs. Check the
    // results in request order before staging or invoking any editor.
    let row_indices = Matches::resolve(
        edits.iter().map(|edit| edit.row_id.as_str()),
        rows.iter().map(|row| schema.row_id_of(row)),
    );
    // On a narrow schema or short batch, an exact scan costs less than
    // building and probing a second index. Bound either dimension here.
    let columns = schema.columns();
    let column_indices = (edits.len() >= 12 && columns.len() > 8).then(|| {
        Matches::resolve(
            edits.iter().map(|edit| edit.column_key.as_str()),
            columns.iter().map(|column| column.key.as_str()),
        )
    });
    let mut targets = Vec::with_capacity(edits.len());
    for (edit_index, edit) in edits.iter().enumerate() {
        let error = |kind| EditError::new(edit_index, edit, kind);
        if edit.row_id.is_empty() {
            return Err(error(EditErrorKind::EmptyRowId));
        }
        let row_index = row_indices
            .get(&edit.row_id)
            .index(EditErrorKind::UnknownRow, EditErrorKind::AmbiguousRow)
            .map_err(error)?;
        if edit.column_key.is_empty() {
            return Err(error(EditErrorKind::EmptyColumnKey));
        }
        let location = match &column_indices {
            Some(indices) => indices.get(&edit.column_key),
            None => Location::find(
                &edit.column_key,
                columns.iter().map(|column| column.key.as_str()),
            ),
        };
        let column_index = location
            .index(EditErrorKind::UnknownColumn, EditErrorKind::AmbiguousColumn)
            .map_err(error)?;
        let column = &columns[column_index];
        if !column.is_editable() {
            return Err(error(EditErrorKind::ReadOnly));
        }
        targets.push((row_index, column));
    }
    Ok(targets)
}

/// Resolve only the addresses requested by this batch. The single-key case
/// doesn't allocate an index, even for a whole column pasted into many rows.
enum Matches<'a> {
    Single(Location),
    Few(Vec<(&'a str, Location)>),
    Multiple(HashMap<&'a str, Location>),
}

#[derive(Clone, Copy)]
enum Location {
    Missing,
    Unique(usize),
    Ambiguous,
}

impl Location {
    fn find<K: AsRef<str>>(key: &str, available: impl Iterator<Item = K>) -> Self {
        let mut hits = available
            .enumerate()
            .filter(|(_, item)| item.as_ref() == key);
        match hits.next() {
            None => Self::Missing,
            Some(_) if hits.next().is_some() => Self::Ambiguous,
            Some((index, _)) => Self::Unique(index),
        }
    }

    fn record(&mut self, index: usize) {
        *self = match self {
            Self::Missing => Self::Unique(index),
            _ => Self::Ambiguous,
        };
    }

    fn index(
        self,
        unknown: EditErrorKind,
        duplicate: EditErrorKind,
    ) -> Result<usize, EditErrorKind> {
        match self {
            Self::Missing => Err(unknown),
            Self::Unique(index) => Ok(index),
            Self::Ambiguous => Err(duplicate),
        }
    }
}

impl<'a> Matches<'a> {
    fn resolve<K: AsRef<str>>(
        mut requested: impl ExactSizeIterator<Item = &'a str>,
        available: impl ExactSizeIterator<Item = K>,
    ) -> Self {
        let first = requested.next().expect("nonempty edit batch");
        let Some(other) = requested.find(|&key| key != first) else {
            return Self::Single(Location::find(first, available));
        };
        // Small sets (including repeated edits) cost less to scan than to
        // hash for every loaded row. Keep only the distinct borrowed keys.
        let limit = if available.len() <= 32 { 8 } else { 4 };
        let mut few = Vec::with_capacity((requested.len() + 2).min(limit));
        few.push((first, Location::Missing));
        few.push((other, Location::Missing));
        while let Some(next) = requested.next() {
            if few.iter().any(|(key, _)| *key == next) {
                continue;
            }
            if few.len() == limit {
                // A long batch need not have many distinct addresses.
                let mut slots = HashMap::with_capacity((requested.len() + limit + 1).min(32));
                slots.extend(few);
                slots.insert(next, Location::Missing);
                for key in requested {
                    slots.insert(key, Location::Missing);
                }
                for (index, key) in available.enumerate() {
                    if let Some(slot) = slots.get_mut(key.as_ref()) {
                        slot.record(index);
                    }
                }
                return Self::Multiple(slots);
            }
            few.push((next, Location::Missing));
        }
        for (index, key) in available.enumerate() {
            if let Some((_, slot)) = few.iter_mut().find(|(k, _)| *k == key.as_ref()) {
                slot.record(index);
            }
        }
        Self::Few(few)
    }

    fn get(&self, key: &str) -> Location {
        match self {
            Self::Single(location) => *location,
            Self::Few(slots) => {
                slots
                    .iter()
                    .find(|(name, _)| *name == key)
                    .expect("requested key")
                    .1
            }
            Self::Multiple(slots) => slots[key],
        }
    }
}
