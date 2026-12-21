//! Live bindings for a retained NSH `DataTable`.

use std::rc::Rc;

use nsh_base::{
    DataTableColumnMove, DataTableElement, DataTableEvent, DataTablePress, DataTableSort,
    data_table,
};
use nsh_core::prelude::{Memo, Prop, ReadSignal, Signal, computed};
use nsh_table_core::{
    CheckState, EmptyKind, FacetMap, ProcessingMode, TableSchema, TableSnapshot, TableState,
    evaluate,
};

use crate::{
    apply_column_move, apply_column_resize, apply_row_press, apply_sort_change,
    bridge::{native_columns, native_count, native_rows, to_data_table_sort},
};

/// A lightweight handle for a table's toolbar, filters and selection controls.
/// Reads track the current result inside NSH bindings. The handle lives as long
/// as the component that created the [`ReactiveTable`].
#[derive(Clone, Copy)]
pub struct TableView {
    // A projection of the query only. Selection is read from the owner, never
    // from this memo: toggling an ID must not rerun the query or format cells.
    model: Memo<TableSnapshot>,
    state: Signal<TableState>,
}

impl TableView {
    /// Number of matches before client pagination, or the server's total.
    pub fn filtered_rows(self) -> usize {
        self.model.with(|m| m.filtered_rows)
    }

    /// Distinguishes a filtered result with no matches from an empty dataset.
    pub fn empty_kind(self) -> EmptyKind {
        self.model.with(|m| m.empty_kind)
    }

    /// Reads facet counts and bounds without copying the result set.
    pub fn with_facets<R>(self, read: impl FnOnce(&FacetMap) -> R) -> R {
        self.model.with(|m| read(&m.facets))
    }

    /// The stable ID at a native row coordinate, or `None` outside loaded data.
    pub fn row_id_at(self, row: u32) -> Option<String> {
        self.model
            .with(|m| m.row_id_at(row as usize).map(str::to_owned))
    }

    /// Checkbox state for just the loaded page, not off-page selections.
    pub fn select_all_state(self) -> CheckState {
        self.model.with(|m| {
            self.state
                .with(|s| s.selection.header_state(&m.visible_ids))
        })
    }

    /// Toggles selection on the loaded page without clearing off-page IDs.
    pub fn toggle_all_visible(self) {
        self.model.with_untracked(|m| {
            if !m.visible_ids.is_empty() {
                self.state
                    .update(|s| s.selection.toggle_all_visible(&m.visible_ids));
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
}

impl ReactiveTable {
    /// Connects the schema and signals in the current NSH owner. `mode` accepts
    /// a constant, signal or memo. For server windows, replace rows and mode in
    /// one `batch` so offsets always describe the loaded data.
    ///
    /// Native sort requests replace the entire sort; manual mode reports the
    /// intent through `state` but leaves the server's order intact. Drag widths
    /// and moves are recorded in `state.columns`. On NSH 0.10.1 the native grid
    /// owns mounted widths and order; saved preferences seed the next mount.
    pub fn new<T: 'static>(
        schema: impl Into<Rc<TableSchema<T>>>,
        rows: ReadSignal<Vec<T>>,
        state: Signal<TableState>,
        mode: impl Into<Prop<ProcessingMode>>,
    ) -> Self {
        let schema = schema.into();
        let mode = mode.into();
        let query = computed(move || {
            state.with(|s| TableState {
                sorting: s.sorting.clone(),
                filters: s.filters.clone(),
                pagination: s.pagination,
                ..TableState::default()
            })
        });
        let model = {
            let schema = Rc::clone(&schema);
            computed(move || {
                rows.with(|data| query.with(|q| evaluate(&schema, data, q, mode.get())))
            })
        };

        // NSH 0.10 cancels a drag whenever its columns prop changes. Do not
        // feed each resize back as a fresh column definition mid-gesture.
        let visibility = computed(move || state.with(|s| s.columns.visibility.clone()));
        let columns = {
            let schema = Rc::clone(&schema);
            move || {
                visibility.with(|_| ());
                state.with_untracked(|s| native_columns(&schema, &s.columns))
            }
        };
        let data = {
            let schema = Rc::clone(&schema);
            // Subscribe to the source too: a cell may change while all IDs,
            // indices and facets remain identical.
            move || rows.with(|data| model.with(|m| native_rows(&schema, data, &m.visible_indices)))
        };
        let element = data_table()
            .columns(columns)
            .data(data)
            .sort(move || state.with(to_data_table_sort))
            .row_count(move || Some(native_count(model.with(|m| m.row_count))))
            .data_start(move || native_count(model.with(|m| m.data_start)))
            .select_on_modifier_press(false)
            .on_sort_change(move |sort: &Option<DataTableSort>| {
                state.update(|s| apply_sort_change(s, sort.as_ref()));
            })
            .on_column_resize(move |event: &DataTableEvent| {
                if let DataTableEvent::ColumnResize(key, width) = event {
                    state.update(|s| apply_column_resize(s, key, *width));
                }
            });
        #[cfg(feature = "controlled-column-order")]
        let element = {
            let schema = Rc::clone(&schema);
            element.column_order(move || {
                let prefs = state.with(|s| schema.reconcile_preferences(&s.columns));
                Some(
                    prefs
                        .order
                        .into_iter()
                        .map(nsh_core::prelude::SharedString::from)
                        .collect(),
                )
            })
        };
        let element = element.on_column_move(move |event: &DataTableColumnMove| {
            state.update(|s| apply_column_move(s, &schema, event));
        });
        Self {
            element,
            view: TableView { model, state },
            activate: None,
        }
    }

    /// Returns a copyable handle to the result without re-evaluating the table.
    pub fn view(&self) -> TableView {
        self.view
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
        } = self;
        let on_press = activate.clone();
        let element = element.on_row_press(move |press: &DataTablePress| {
            if press.shift || press.control || press.platform {
                view.model.with_untracked(|model| {
                    if model.row_id_at(press.row as usize).is_some() {
                        view.state.update(|s| {
                            apply_row_press(s, model, press);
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
