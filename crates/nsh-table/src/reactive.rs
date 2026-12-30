//! Live bindings for a retained NSH `DataTable`.

mod layout;
mod projection;

use std::{collections::HashMap, rc::Rc};

use nsh_base::{
    DataTableCell, DataTableColumnMove, DataTableElement, DataTableEvent, DataTablePress,
    DataTableSort, data_table,
};
use nsh_core::prelude::{Memo, Prop, ReadSignal, Renderer, Signal, computed};
use nsh_table_core::{
    CheckState, EmptyKind, FacetMap, ProcessingMode, TableQuery, TableSchema, TableState,
};

use crate::{
    apply_column_move, apply_column_resize, apply_sort_change,
    bridge::{native_columns, native_count, native_rows, to_data_table_sort},
    events::select_row,
    render::{CellInfo, CellSource, RowInfo},
};

use projection::{Loaded, Positions};

/// A lightweight handle for a table's toolbar, filters and selection controls.
/// Reads track the current result inside NSH bindings. The handle lives as long
/// as the component that created the [`ReactiveTable`].
#[derive(Clone, Copy)]
pub struct TableView {
    query: Memo<TableQuery>,
    // Selection and absolute coordinates are independent of the loaded data.
    model: Memo<Loaded>,
    row_count: Memo<usize>,
    start: Memo<usize>,
    state: Signal<TableState>,
}

impl TableView {
    /// Query intent for a server request or a URL binding. Read this memo with
    /// `.get()` or `.with(...)` in a reactive scope. Selection, column layout,
    /// and receiving a new batch of rows do not change the query.
    pub fn query(self) -> Memo<TableQuery> {
        self.query
    }

    /// Number of matches before client pagination, or the server's total.
    pub fn filtered_rows(self) -> usize {
        self.model.with(|m| match m {
            Loaded::Client(page) => page.filtered_rows,
            Loaded::Manual(_) => self.row_count.get(),
        })
    }

    /// Distinguishes a filtered result with no matches from an empty dataset.
    pub fn empty_kind(self) -> EmptyKind {
        self.model.with(|m| match m {
            Loaded::Client(page) => page.empty_kind,
            // An empty batch need not mean the entire server result is empty.
            Loaded::Manual(_) if self.row_count.get() > 0 => EmptyKind::NonEmpty,
            Loaded::Manual(_) if self.query.with(|q| q.filters.is_active()) => {
                EmptyKind::FilteredEmpty
            }
            Loaded::Manual(_) => EmptyKind::EmptyDataset,
        })
    }

    /// Reads facet counts and bounds without copying the result set.
    pub fn with_facets<R>(self, read: impl FnOnce(&FacetMap) -> R) -> R {
        self.model.with(|m| match m {
            Loaded::Client(page) => read(&page.facets),
            Loaded::Manual(_) => read(&FacetMap::new()),
        })
    }

    /// The stable ID at a native row coordinate, or `None` outside loaded data.
    pub fn row_id_at(self, row: u32) -> Option<String> {
        let local = (row as usize).checked_sub(self.start.get())?;
        self.model.with(|m| m.ids().get(local).cloned())
    }

    /// Reads one row at a native position. Returns `None` outside the loaded
    /// page or server window. Perform writes after this callback returns.
    pub fn with_row_at<R>(self, row: u32, read: impl FnOnce(RowInfo<'_>) -> R) -> Option<R> {
        let local = (row as usize).checked_sub(self.start.get())?;
        self.model.with(|model| {
            Some(read(RowInfo {
                id: model.ids().get(local)?,
                source_index: model.source_index(local),
                state: self.state,
            }))
        })
    }

    /// Projects the loaded batch in display order, for example for `row_classes`.
    /// This is the current page/window, not the viewport or all matching rows.
    /// The callback should only read data, not write to signals.
    pub fn map_loaded_rows<R>(self, mut map: impl FnMut(RowInfo<'_>) -> R) -> Vec<R> {
        self.model.with(|model| {
            model
                .ids()
                .iter()
                .enumerate()
                .map(|(slot, id)| {
                    map(RowInfo {
                        id,
                        source_index: model.source_index(slot),
                        state: self.state,
                    })
                })
                .collect()
        })
    }

    /// Checkbox state for just the loaded page, not off-page selections.
    pub fn select_all_state(self) -> CheckState {
        self.model
            .with(|m| self.state.with(|s| s.selection.header_state(m.ids())))
    }

    /// Toggles selection on the loaded page without clearing off-page IDs.
    pub fn toggle_all_visible(self) {
        self.model.with_untracked(|m| {
            if !m.ids().is_empty() {
                self.state
                    .update(|s| s.selection.toggle_all_visible(m.ids()));
            }
        });
    }
}

type Activate = Rc<dyn Fn(&str)>;

/// Binds an app-owned row signal and [`TableState`] to one native table.
/// Create it once in a component, not inside `dynamic`. The app owns the
/// visual presentation and any network or persistence work.
///
/// ```no_run
/// use nsh_core::prelude::*;
/// use nsh_table::{col, ProcessingMode, ReactiveTable, TableSchema, TableState};
///
/// fn cities() -> impl IntoElement {
///     type City = (u32, &'static str);
///     let rows = signal(vec![(42_u32, "Oslo"), (7, "Seoul")]);
///     let schema = TableSchema::builder(|city: &City| city.0.to_string())
///         .column(col::text("city", "City", |city: &City| city.1.to_owned()))
///         .build();
///     let state = signal(TableState {
///         columns: schema.default_preferences(),
///         ..TableState::default()
///     });
///     let table = ReactiveTable::new(schema, rows.read_only(), state, ProcessingMode::Client);
///     let result = table.view();
///     view().flex_1()
///         .child(text(move || format!("Matches: {}", result.filtered_rows())))
///         .child(table.into_element().flex_1())
/// }
/// ```
#[must_use = "mount the table with into_element()"]
pub struct ReactiveTable {
    element: DataTableElement,
    view: TableView,
    activate: Option<Activate>,
    cells: CellSource,
    columns: Box<dyn Fn() -> Vec<nsh_base::DataTableColumn>>,
    renderers: HashMap<String, Renderer<DataTableCell>>,
}

impl ReactiveTable {
    /// Connects the schema and signals in the current NSH owner. `mode` accepts
    /// a constant, signal or memo. For server windows, replace rows and mode in
    /// one `batch` so offsets always describe the loaded data.
    ///
    /// Native sort requests replace the entire sort; manual mode reports the
    /// intent through `state` but leaves the server's order intact. Drag widths
    /// and moves are recorded in `state.columns`. A new key sequence reorders
    /// the mounted grid; width events alone do not interrupt the current drag.
    pub fn new<T: 'static>(
        schema: impl Into<Rc<TableSchema<T>>>,
        rows: ReadSignal<Vec<T>>,
        state: Signal<TableState>,
        mode: impl Into<Prop<ProcessingMode>>,
    ) -> Self {
        let schema = schema.into();
        let mode = mode.into();
        let start = computed(move || match mode.get() {
            ProcessingMode::Client => 0,
            ProcessingMode::Manual { data_start, .. } => data_start,
        });
        let query = computed(move || state.with(TableState::query));
        let model = Loaded::bind(Rc::clone(&schema), rows, state, query, mode);
        let row_count = computed(move || match mode.get() {
            ProcessingMode::Client => model.with(|m| m.ids().len()),
            ProcessingMode::Manual { total_rows, .. } => total_rows,
        });

        // A columns update cancels active native gestures. Track only layout
        // intent, not widths (reported on every resize step) or query state.
        let visibility = layout::layout_field(state, |columns| &columns.visibility);
        let order = layout::layout_field(state, |columns| &columns.order);
        let columns = {
            let schema = Rc::clone(&schema);
            move || {
                visibility.with(|_| ());
                // Sync drag writeback too: the native definition key sequence
                // must match the last drag before a later external reset.
                order.with(|_| ());
                state.with_untracked(|s| native_columns(&schema, &s.columns))
            }
        };
        let data = {
            let schema = Rc::clone(&schema);
            // Keep content and accessor signals live, even when IDs, positions
            // and formatted values did not change. Counts, offsets and facets
            // alone do not determine the native text.
            let positions = computed(move || model.with(Loaded::positions));
            move || {
                rows.with(|data| {
                    positions.with(|positions| match positions {
                        Positions::Window(range) => native_rows(&schema, data, range.clone()),
                        Positions::Gather(indices) => {
                            native_rows(&schema, data, indices.iter().copied())
                        }
                    })
                })
            }
        };
        let element = data_table()
            .data(data)
            .sort(move || state.with(to_data_table_sort))
            .row_count(move || Some(native_count(row_count.get())))
            .data_start(move || native_count(start.get()))
            .select_on_modifier_press(false)
            .on_sort_change(move |sort: &Option<DataTableSort>| {
                state.update(|s| apply_sort_change(s, sort.as_ref()));
            })
            .on_column_resize(move |event: &DataTableEvent| {
                if let DataTableEvent::ColumnResize(key, width) = event {
                    state.update(|s| apply_column_resize(s, key, *width));
                }
            });
        let cells = CellSource::new(Rc::clone(&schema), rows);
        let element = element.on_column_move(move |event: &DataTableColumnMove| {
            state.update(|s| apply_column_move(s, &schema, event));
        });
        Self {
            element,
            columns: Box::new(columns),
            view: TableView {
                query,
                model,
                row_count,
                start,
                state,
            },
            activate: None,
            cells,
            renderers: HashMap::new(),
        }
    }

    /// Returns a copyable handle to the result without re-evaluating the table.
    pub fn view(&self) -> TableView {
        self.view
    }

    /// Opts into NSH's table-wide custom rendering path for visible cells.
    /// Columns with their own renderer take precedence. Return `None` for a
    /// single-line text element. Render purely: cells are recycled.
    pub fn render_cell<E: nsh_core::prelude::IntoElement>(
        mut self,
        render: impl Fn(CellInfo<'_>) -> Option<E> + 'static,
    ) -> Self {
        let renderer = self.cells.clone().renderer(self.view, render);
        self.element = self.element.render_cell(renderer);
        self
    }

    /// Draws visible cells of one schema key. Other columns keep native text
    /// unless you also set [`Self::render_cell`]. `None` produces a single-line
    /// text element, not a call to the table renderer. The last binding for a
    /// key wins. Unknown keys have no effect.
    pub fn render_column<E: nsh_core::prelude::IntoElement>(
        mut self,
        key: impl Into<String>,
        render: impl Fn(CellInfo<'_>) -> Option<E> + 'static,
    ) -> Self {
        // NSH compares renderers by identity. Reuse this one across layout edits.
        let renderer = Renderer::new(self.cells.clone().renderer(self.view, render));
        self.renderers.insert(key.into(), renderer);
        self
    }

    /// Runs on a plain row press or keyboard activation (Enter/Return). Shift
    /// and Cmd/Ctrl presses change multi-selection instead. Unloaded rows are
    /// ignored. The callback may replace the rows or update the owner state.
    pub fn on_activate(mut self, activate: impl Fn(&str) + 'static) -> Self {
        self.activate = Some(Rc::new(activate));
        self
    }

    /// Returns the native builder for layout, styling, slots and other events.
    /// The binding owns sort, resize, move, row press and row activation.
    pub fn into_element(self) -> DataTableElement {
        let Self {
            element,
            view,
            activate,
            columns,
            renderers,
            ..
        } = self;
        let element = element.columns(move || {
            let mut definitions = columns();
            if !renderers.is_empty() {
                for column in &mut definitions {
                    column.render_cell = renderers.get(column.key.as_str()).cloned();
                }
            }
            definitions
        });
        let on_press = activate.clone();
        let element = element.on_row_press(move |press: &DataTablePress| {
            if press.shift || press.control || press.platform {
                let Some(local) = (press.row as usize).checked_sub(view.start.get_untracked())
                else {
                    return;
                };
                view.model.with_untracked(|model| {
                    if let Some(id) = model.ids().get(local) {
                        view.state.update(|s| {
                            select_row(s, model.ids(), id, press);
                        });
                    }
                });
            } else if let Some(activate) = &on_press
                && let Some(id) = view.row_id_at(press.row)
            {
                activate(&id);
            }
        });
        if let Some(activate) = activate {
            element.on_row_activate(move |row: &u32| {
                if let Some(id) = view.row_id_at(*row) {
                    activate(&id);
                }
            })
        } else {
            element
        }
    }
}
