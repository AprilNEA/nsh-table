//! Integration tests for the `nsh-base::DataTable` bridge and event sync helpers.

use nsh_base::{DataTableColumnMove, DataTablePress, DataTableSort, DataTableSortDirection};
use nsh_core::{Points, prelude::SharedString};
use nsh_table::*;

#[derive(Clone)]
struct Node {
    id: &'static str,
    name: &'static str,
    region: &'static str,
    cpu: f64,
    kernel: &'static str,
}

fn node_schema() -> TableSchema<Node> {
    TableSchema::builder(|n: &Node| n.id.to_owned())
        .column(col::mono("name", "Node", |n: &Node| n.name.to_owned()).pin_left())
        .column(col::text("region", "Region", |n: &Node| {
            n.region.to_owned()
        }))
        .column(col::mono("kernel", "Kernel", |n: &Node| n.kernel.to_owned()).hidden())
        .column(col::number(
            "cpu",
            "CPU",
            |n: &Node| Some(n.cpu),
            |v| format!("{v:.0}%"),
        ))
        .build()
}

fn sample_nodes() -> Vec<Node> {
    vec![
        Node {
            id: "n-10",
            name: "node-10",
            region: "us-east",
            cpu: 40.0,
            kernel: "6.8",
        },
        Node {
            id: "n-2",
            name: "node-2",
            region: "eu-west",
            cpu: 75.0,
            kernel: "6.8",
        },
        Node {
            id: "n-3",
            name: "node-3",
            region: "ap-sg",
            cpu: 15.0,
            kernel: "6.6",
        },
    ]
}

#[test]
fn bridge_produces_columns_order_rows_and_sort_for_nsh_base() {
    let schema = node_schema();
    let rows = sample_nodes();
    let mut state = TableState {
        columns: schema.default_preferences(),
        ..TableState::default()
    };
    assert!(state.columns.move_by(&schema.descriptors(), "cpu", -2));
    state.sorting.toggle("name", false);

    let snap = evaluate(&schema, &rows, &state, ProcessingMode::Client);
    let binding = bind_data_table(&schema, &rows, &state, &snap);

    assert_eq!(binding.columns.len(), 4);
    assert_eq!(
        binding
            .column_order
            .iter()
            .map(|s| s.as_str())
            .collect::<Vec<_>>(),
        vec!["name", "cpu", "region", "kernel"]
    );

    // Both feature modes encode order in the native definition key sequence.
    assert_eq!(binding.columns[0].key, "name");
    assert_eq!(binding.columns[1].key, "cpu");
    assert_eq!(binding.columns[2].key, "region");
    assert_eq!(binding.columns[3].key, "kernel");
    assert!(binding.columns[3].hidden);

    assert_eq!(binding.row_count, 3);
    assert_eq!(binding.data_start, 0);

    let sort = binding.sort.as_ref().expect("primary sort present");
    assert_eq!(sort.key, "name");
    assert_eq!(sort.direction, DataTableSortDirection::Ascending);
    assert_eq!(from_data_table_sort(sort), SortEntry::asc("name"));
    assert_eq!(binding.data.len(), 3);

    // Compile-time check that `DataTableBinding::into_element` targets `nsh_base::DataTableElement`.
    let _builder: fn(DataTableBinding) -> nsh_base::DataTableElement =
        DataTableBinding::into_element;
}

#[test]
fn event_helpers_sync_sort_resize_move_and_modifier_row_press() {
    let schema = node_schema();
    let rows = sample_nodes();
    let mut state = TableState {
        columns: schema.default_preferences(),
        ..TableState::default()
    };

    // 1. Sort change from DataTable.
    let mut dt_sort = DataTableSort::default();
    dt_sort.key = SharedString::from("cpu");
    dt_sort.direction = DataTableSortDirection::Descending;
    apply_sort_change(&mut state, Some(&dt_sort));
    assert_eq!(state.sorting.primary(), Some(&SortEntry::desc("cpu")));

    // 2. Column resize from DataTable.
    apply_column_resize(&mut state, &SharedString::from("cpu"), Points(144.0));
    assert_eq!(state.columns.widths.get("cpu"), Some(&144.0));

    // 3. Column move preserves hidden `kernel` anchor.
    let mut move_ev = DataTableColumnMove::default();
    move_ev.key = SharedString::from("cpu");
    move_ev.order = vec![
        SharedString::from("name"),
        SharedString::from("cpu"),
        SharedString::from("region"),
    ];
    apply_column_move(&mut state, &schema, &move_ev);
    assert_eq!(state.columns.order, vec!["name", "cpu", "kernel", "region"]);

    // 4. Modifier row presses map to domain IDs (sorted by CPU desc: n-2, n-10, n-3).
    let snap = evaluate(&schema, &rows, &state, ProcessingMode::Client);
    assert_eq!(snap.visible_ids, vec!["n-2", "n-10", "n-3"]);

    let mut cmd_press = DataTablePress::default();
    cmd_press.row = 0;
    cmd_press.platform = true;
    let out1 = apply_row_press(&mut state, &snap, &cmd_press).unwrap();
    assert_eq!(out1.row_id, "n-2");
    assert!(out1.selection_changed);

    let mut shift_press = DataTablePress::default();
    shift_press.row = 2;
    shift_press.shift = true;
    let out2 = apply_row_press(&mut state, &snap, &shift_press).unwrap();
    assert_eq!(out2.row_id, "n-3");
    assert!(out2.selection_changed);
    assert_eq!(state.selection.len(), 3);

    // Plain click returns row_id without mutating multi-row selection.
    let mut plain_press = DataTablePress::default();
    plain_press.row = 1;
    let out3 = apply_row_press(&mut state, &snap, &plain_press).unwrap();
    assert_eq!(out3.row_id, "n-10");
    assert!(!out3.selection_changed);
    assert_eq!(state.selection.len(), 3);
}

#[test]
fn client_pages_only_advertise_the_rows_on_that_page() {
    let schema = node_schema();
    let rows = sample_nodes();
    for (page_index, count) in [(0, 2), (1, 1), (usize::MAX, 1)] {
        let state = TableState {
            pagination: Some(PaginationState {
                page_index,
                page_size: 2,
            }),
            ..TableState::default()
        };
        let snapshot = evaluate(&schema, &rows, &state, ProcessingMode::Client);
        let binding = bind_data_table(&schema, &rows, &state, &snapshot);
        assert_eq!(snapshot.filtered_rows, 3);
        assert_eq!(binding.data_start, 0);
        assert_eq!(binding.row_count, count);
        assert_eq!(binding.data.len(), count as usize);
    }
}

#[test]
fn manual_windows_keep_the_server_total_and_ignore_presses_on_unloaded_rows() {
    let schema = node_schema();
    let rows = sample_nodes();
    let mut state = TableState {
        pagination: Some(PaginationState::new(1)),
        ..TableState::default()
    };
    for data_start in [0, 240] {
        let mode = ProcessingMode::Manual {
            total_rows: 1000,
            data_start,
        };
        let snapshot = evaluate(&schema, &rows, &state, mode);
        let binding = bind_data_table(&schema, &rows, &state, &snapshot);
        assert_eq!(binding.row_count, 1000);
        assert_eq!(binding.data_start as usize, data_start);
        let mut press = DataTablePress::default();
        press.control = true;
        press.row = binding.data_start + 1;
        assert_eq!(
            apply_row_press(&mut state, &snapshot, &press)
                .unwrap()
                .row_id,
            "n-2"
        );
        for row in [binding.data_start.wrapping_sub(1), binding.data_start + 3] {
            press.row = row;
            let before = state.clone();
            assert!(apply_row_press(&mut state, &snapshot, &press).is_none());
            assert_eq!(state, before);
        }
    }
}

#[test]
fn full_move_order_preserves_the_native_hidden_position_and_widths() {
    let schema = node_schema();
    let mut state = TableState {
        columns: schema.default_preferences(),
        ..TableState::default()
    };
    state.columns.set_width("kernel", 180.0);
    let mut event = DataTableColumnMove::default();
    event.key = SharedString::from("cpu");
    // Unlike a visible-only move, the hidden column now precedes CPU.
    event.order = ["name", "kernel", "cpu", "region"]
        .into_iter()
        .map(SharedString::from)
        .collect();
    apply_column_move(&mut state, &schema, &event);
    assert_eq!(state.columns.order, ["name", "kernel", "cpu", "region"]);
    assert_eq!(state.columns.widths.get("kernel"), Some(&180.0));
    assert!(!state.columns.is_visible("kernel"));
    let before = state.clone();
    apply_column_move(&mut state, &schema, &event);
    assert_eq!(state, before, "writeback is idempotent");
    state.columns.set_visible("kernel", true);
    assert_eq!(
        state.columns.visible_order(),
        ["name", "kernel", "cpu", "region"]
    );
}

#[test]
fn full_move_order_reconciles_stale_duplicate_keys_and_pin_zones() {
    let schema = node_schema();
    let mut state = TableState::default();
    let mut event = DataTableColumnMove::default();
    event.order = ["kernel", "deleted", "cpu", "cpu", "name"]
        .into_iter()
        .map(SharedString::from)
        .collect();
    apply_column_move(&mut state, &schema, &event);
    assert_eq!(state.columns.order, ["name", "kernel", "cpu", "region"]);
}

#[test]
fn native_data_flattens_both_fields_in_page_order_including_hidden_columns() {
    type Row = (&'static str, &'static str, &'static str);
    let schema = TableSchema::builder(|r: &Row| r.0.to_string())
        .column(col::text("host", "Host", |r: &Row| r.0.to_owned()))
        .column(
            col::status("status", "Status", |r: &Row| {
                CellContent::badge(r.1, StatusTone::Info).with_secondary(r.2)
            })
            .hidden(),
        )
        .build();
    let rows = [
        ("host-3", "idle", "\t "),
        ("host-2", "\u{2028}", " healthy \n"),
        ("host-1", "primary\u{2028}label", "a\u{a0}\u{a0}b"),
    ];
    let mut state = TableState {
        columns: schema.default_preferences(),
        pagination: Some(PaginationState::new(2)),
        ..TableState::default()
    };
    state.sorting.toggle("host", false);
    let page = evaluate(&schema, &rows, &state, ProcessingMode::Client);
    let binding = bind_data_table(&schema, &rows, &state, &page);
    let expected = nsh_base::DataTableRows::new(2)
        .texts("host", ["host-1", "host-2"])
        .texts("status", ["primary label · a b", "healthy"]);
    assert!(binding.columns[1].hidden);
    assert_eq!(binding.data, expected);
    assert_eq!(schema.columns()[1].cell_of(&rows[2]).text, rows[2].1);
}

#[test]
fn native_strings_outlive_dynamic_specs_and_sort_changes() {
    let key = format!("host-{}-e\u{301}", "地域".repeat(64));
    let title = format!("{} / {}", "München", "容量".repeat(128));
    let (column, sort) = {
        let schema = TableSchema::builder(u32::to_string)
            .column(col::text(key.clone(), title.clone(), u32::to_string).width(150.0))
            .build();
        let mut specs = schema.ordered_columns(&schema.default_preferences());
        let mut state = TableState::default();
        state.sorting.entries = vec![SortEntry::desc(key.clone())];
        let column = to_data_table_column(&specs[0]);
        let sort = to_data_table_sort(&state).unwrap();
        specs[0].key.clear();
        specs[0].title.clear();
        state.sorting.entries[0].key.clear();
        (column, sort)
    };
    assert_eq!(column.key.as_str(), key.as_str());
    assert_eq!(column.title.as_ref().unwrap().as_str(), title.as_str());
    assert_eq!(column.width, Some(Points(150.0)));
    assert_eq!(from_data_table_sort(&sort), SortEntry::desc(key));
}

#[test]
fn hidden_and_reordered_native_columns_keep_exact_unicode_keys() {
    let keys = ["café", "cafe\u{301}", "東京"];
    let schema = TableSchema::builder(u32::to_string)
        .columns(keys.map(|key| col::text(key, format!("{key} · Header"), u32::to_string)))
        .build();
    let mut state = TableState {
        columns: schema.default_preferences(),
        ..Default::default()
    };
    state.columns.order.reverse();
    assert!(state.columns.toggle_visibility(keys[1]));
    let rows = [7];
    let page = evaluate(&schema, &rows, &state, ProcessingMode::Client);
    let binding = bind_data_table(&schema, &rows, &state, &page);
    assert_eq!(binding.columns.len(), keys.len());
    for (position, key) in keys.into_iter().rev().enumerate() {
        let column = &binding.columns[position];
        assert_eq!(column.key.as_str(), key);
        assert_eq!(binding.column_order[position], column.key);
        assert_eq!(
            column.title.as_ref().unwrap().as_str(),
            format!("{key} · Header")
        );
        assert_eq!(column.hidden, key == keys[1]);
    }
}
