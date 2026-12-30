//! Read-only row and cell projections for an app-owned presentation layer.

use std::{cell::Cell, rc::Rc};

use nsh_base::DataTableCell;
use nsh_core::prelude::{AnyElement, IntoElement, ReadSignal, Signal, Styled, text};
use nsh_table_core::{CellContent, DisplayPreset, TableSchema, TableState};

use crate::TableView;

/// One loaded row. Its ID is stable; the index only describes this input slice.
#[derive(Clone, Copy)]
pub struct RowInfo<'a> {
    pub(crate) id: &'a str,
    pub(crate) source_index: usize,
    pub(crate) state: Signal<TableState>,
}

impl<'a> RowInfo<'a> {
    /// Domain identity. Copy this, not the index, into delayed actions.
    pub fn id(self) -> &'a str {
        self.id
    }

    /// Index in the app's current `rows` signal, not the logical row position.
    pub fn source_index(self) -> usize {
        self.source_index
    }

    /// Application multi-selection, independent of native keyboard navigation.
    /// Reading just the ID or index does not subscribe to selection changes.
    pub fn is_selected(self) -> bool {
        self.state
            .with(|state| state.selection.is_selected(self.id))
    }
}

/// Unstyled inputs for a custom cell. Look up columns by key, never display index.
pub struct CellInfo<'a> {
    row: RowInfo<'a>,
    key: &'a str,
    display: DisplayPreset,
    content: CellContent,
}

impl<'a> CellInfo<'a> {
    /// Loaded row corresponding to this cell.
    pub fn row(&self) -> RowInfo<'a> {
        self.row
    }

    /// Stable column key from the schema.
    pub fn key(&self) -> &'a str {
        self.key
    }

    /// Presentation intent declared by the column.
    pub fn display(&self) -> &DisplayPreset {
        &self.display
    }

    /// Current structured value including tone, secondary text and raw number.
    pub fn content(&self) -> &CellContent {
        &self.content
    }
}

// Erase only the accessor, not the app's row type. No row is cloned or retained.
type ReadCell = dyn Fn(usize, &str, &Cell<usize>) -> Option<(DisplayPreset, CellContent)>;

#[derive(Clone)]
pub(crate) struct CellSource(Rc<ReadCell>);

impl CellSource {
    pub(crate) fn new<T: 'static>(schema: Rc<TableSchema<T>>, rows: ReadSignal<Vec<T>>) -> Self {
        Self(Rc::new(move |index, key, hint| {
            // A renderer often sees the same key on successive rows. The
            // hint is a schema position, never a native or display index.
            let columns = schema.columns();
            let column = columns
                .get(hint.get())
                .filter(|c| c.key == key)
                .or_else(|| {
                    let (position, column) =
                        columns.iter().enumerate().find(|(_, c)| c.key == key)?;
                    hint.set(position);
                    Some(column)
                })?;
            // Track the data directly: equal formatted text can mask a tone change.
            rows.with(|rows| Some((column.display.clone(), column.cell_of(rows.get(index)?))))
        }))
    }

    pub(crate) fn renderer<E: IntoElement>(
        self,
        view: TableView,
        render: impl Fn(CellInfo<'_>) -> Option<E> + 'static,
    ) -> impl Fn(&DataTableCell) -> AnyElement + 'static {
        // Keep one checked position per callback, not a registry or cell cache.
        let hint = Cell::new(0);
        move |cell: &DataTableCell| {
            let key = cell.key.as_str();
            let custom = view.with_row_at(cell.row, |row| {
                let (display, content) = (self.0)(row.source_index(), key, &hint)?;
                render(CellInfo {
                    row,
                    key,
                    display,
                    content,
                })
            });
            match custom {
                Some(Some(element)) => element.into_element(),
                Some(None) => text(cell.text.clone()).number_of_lines(1).into_element(),
                None => text("").into_element(),
            }
        }
    }
}
