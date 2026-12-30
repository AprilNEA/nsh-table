//! Native row projection tracks loaded source positions, not result metadata.

mod common;

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering::Relaxed},
};

use common::start;
use nsh_core::prelude::*;
use nsh_table::{
    PaginationState, ProcessingMode, ReactiveTable, SortEntry, SortValue, TableSchema, TableState,
    col,
};
use nsh_testing::Headless;

#[derive(PartialEq)]
struct Record(usize, &'static str);

fn records(label: &'static str) -> Vec<Record> {
    (0..128).map(|i| Record(i, label)).collect()
}

fn fixture(client: bool) -> impl IntoElement {
    let reads = Arc::new(AtomicUsize::new(0));
    let name = reads.clone();
    let code = reads.clone();
    let right_active = signal(false);
    let left = signal("A");
    let right = signal("A");
    let schema = TableSchema::builder(|r: &Record| format!("r{}", r.0))
        .column(
            col::text("name", "Name", move |r: &Record| {
                name.fetch_add(1, Relaxed);
                let source = if right_active.get() {
                    right.get()
                } else {
                    left.get()
                };
                format!("{} {} {source}", r.1, r.0)
            })
            .width(160.0),
        )
        .column(
            col::text("code", "Code", move |r: &Record| {
                code.fetch_add(1, Relaxed);
                format!("Code {}", r.0)
            })
            .filter_enum(vec![], |r| if r.0 < 64 { "A" } else { "B" }.into())
            .sortable_by(|r| {
                SortValue::Int(match r.0 {
                    1 => 3,
                    3 => 1,
                    i => i as i64,
                })
            })
            .hidden(),
        )
        .build();
    let state = signal(TableState {
        columns: schema.default_preferences(),
        pagination: client.then(|| PaginationState::new(5)),
        ..TableState::default()
    });
    let rows = signal(records("Node"));
    let mode = signal(if client {
        ProcessingMode::Client
    } else {
        ProcessingMode::Manual {
            total_rows: 256,
            data_start: 0,
        }
    });
    let opened = signal(String::new());
    let table = ReactiveTable::new(schema, rows.read_only(), state, mode)
        .on_activate(move |id| opened.set(id.into()));
    let result = table.view();
    on_key("f1", move |_| {
        if client {
            state.update(|s| s.filters.toggle_enum("code", "A"));
        } else {
            mode.set(ProcessingMode::Manual {
                total_rows: 512,
                data_start: 0,
            });
        }
    });
    on_key("f2", move |_| {
        mode.set(ProcessingMode::Manual {
            total_rows: 512,
            data_start: 3,
        })
    });
    on_key("f3", move |_| {
        mode.set(ProcessingMode::Manual {
            total_rows: 4,
            data_start: 3,
        })
    });
    on_key("f4", move |_| {
        state.update(|s| s.sorting.set_single(Some(SortEntry::asc("code"))))
    });
    on_key("f5", move |_| right_active.set(true));
    on_key("f6", move |_| right.set("B"));
    on_key("f7", move |_| left.set("Z"));
    on_key("f8", move |_| rows.set(records("Revised")));
    on_key("f9", move |_| {
        batch(|| {
            rows.set(vec![Record(7, "New")]);
            mode.set(ProcessingMode::Manual {
                total_rows: 1,
                data_start: 0,
            });
        })
    });
    on_key("f10", move |_| {
        if client {
            state.update(|s| s.pagination.as_mut().unwrap().page_index = 2);
        } else {
            mode.set(ProcessingMode::Manual {
                total_rows: 0,
                data_start: 3,
            });
        }
    });
    let sampled = signal(0_usize);
    on_key("f12", move |_| sampled.set(reads.swap(0, Relaxed)));
    view()
        .flex_1()
        .child(
            table
                .into_element()
                .test_id("grid")
                .row_height(px(28.0))
                .header_height(px(28.0))
                .flex_1(),
        )
        .child(text(move || format!("Matches {}", result.filtered_rows())))
        .child(text(move || {
            format!("At3 {}", result.row_id_at(3).unwrap_or_default())
        }))
        .child(text(move || format!("Opened {}", opened.get())))
        .child(text(move || format!("Reads {}", sampled.get())))
}

#[component]
fn Window() -> impl IntoElement {
    fixture(false)
}
#[component]
fn Client() -> impl IntoElement {
    fixture(true)
}

fn changed(app: &mut Headless, expected: bool) -> Result<(), String> {
    app.press_key("f12")?;
    let count = app
        .screen()
        .texts()
        .into_iter()
        .find_map(|text| text.strip_prefix("Reads ")?.parse::<usize>().ok())
        .ok_or("Missing accessor count")?;
    assert_eq!(count > 0, expected, "Observed {count} accessor calls");
    Ok(())
}

#[test]
fn manual_metadata_updates_coordinates_without_rebuilding_the_same_batch() -> Result<(), String> {
    let mut app = start::<Window>()?;
    let grid = app.screen().id("id:grid")?;
    app.wait_for("Node 0 A")?;
    changed(&mut app, true)?;
    app.press_key("f1")?;
    app.wait_for("Matches 512")?;
    changed(&mut app, false)?;
    app.press_key("f2")?;
    app.wait_for("At3 r0")?;
    app.press("Node 0 A")?;
    app.wait_for("Opened r0")?;
    changed(&mut app, false)?;
    app.press_key("f3")?;
    app.wait_for("Matches 4")?;
    assert!(app.shows("Node 0 A") && !app.shows("Node 1 A"));
    changed(&mut app, true)?;
    app.press_key("f10")?;
    app.wait_for("Matches 0")?;
    assert!(!app.shows("Node 0 A"));
    app.press_key("f2")?;
    app.wait_for("Node 1 A")?;
    changed(&mut app, true)?;
    app.press_key("f9")?;
    app.wait_for("New 7 A")?;
    app.press("New 7 A")?;
    app.wait_for("Opened r7")?;
    assert_eq!(app.screen().id("id:grid")?, grid);
    Ok(())
}

#[test]
fn filters_skip_identical_pages_but_sorting_compares_the_whole_order() -> Result<(), String> {
    let mut app = start::<Client>()?;
    app.wait_for("Node 4 A")?;
    changed(&mut app, true)?;
    app.press_key("f1")?;
    app.wait_for("Matches 64")?;
    changed(&mut app, false)?;
    // [0, 1, 2, 3, 4] -> [0, 3, 2, 1, 4]: same length, ends and middle.
    app.press_key("f4")?;
    app.wait_for("At3 r1")?;
    changed(&mut app, true)?;
    app.press("Node 1 A")?;
    app.wait_for("Opened r1")?;
    app.press_key("f1")?;
    app.wait_for("Matches 128")?;
    changed(&mut app, false)?;
    assert!(app.shows("Node 4 A") && !app.shows("Node 5 A"));
    app.press_key("f9")?; // Replace a reordered client page with a shorter server window.
    app.wait_for("New 7 A")?;
    assert!(!app.shows("Node 4 A"));
    Ok(())
}

#[test]
fn same_length_page_at_a_different_source_offset_refreshes_text() -> Result<(), String> {
    let mut app = start::<Client>()?;
    app.wait_for("Node 4 A")?;
    changed(&mut app, true)?;
    app.press_key("f10")?;
    app.wait_for("Node 14 A")?;
    assert!(!app.shows("Node 4 A"));
    changed(&mut app, true)?;
    app.press_key("f1")?;
    app.wait_for("Matches 64")?;
    app.press("Node 13 A")?;
    app.wait_for("Opened r13")?;
    changed(&mut app, false)?;
    Ok(())
}

#[test]
fn equal_text_still_switches_dynamic_dependencies_and_same_ids_can_refresh() -> Result<(), String> {
    let mut app = start::<Window>()?;
    app.wait_for("Node 0 A")?;
    app.press_key("f1")?;
    changed(&mut app, true)?;
    app.press_key("f5")?; // A -> A from a different signal
    changed(&mut app, true)?;
    app.press_key("f6")?;
    app.wait_for("Node 0 B")?;
    changed(&mut app, true)?;
    app.press_key("f7")?;
    assert!(!app.shows("Node 0 Z"));
    changed(&mut app, false)?;
    app.press_key("f8")?;
    app.wait_for("Revised 0 B")?;
    assert!(!app.shows("Node 0 B"));
    app.press_key("f9")?; // 128 -> 1: no stale indices during a batched refresh
    app.wait_for("New 7 B")?;
    assert!(!app.shows("Revised 1 B"));
    Ok(())
}

#[component]
fn Tone() -> impl IntoElement {
    use nsh_table::{CellContent, StatusTone};
    let rows = signal(vec![StatusTone::Warning]);
    let schema = TableSchema::builder(|_: &StatusTone| "host".to_owned())
        .column(
            col::status("status", "Status", |tone: &StatusTone| {
                CellContent::badge("Health", *tone)
            })
            .width(200.0),
        )
        .build();
    let state = signal(TableState::default());
    let table = ReactiveTable::new(schema, rows.read_only(), state, ProcessingMode::Client)
        .render_column("status", |cell| {
            Some(text(format!(
                "{} {:?}",
                cell.content().text,
                cell.content().tone.unwrap()
            )))
        });
    on_key("f1", move |_| rows.set(vec![StatusTone::Success]));
    table.into_element().test_id("grid").flex_1()
}

#[test]
fn custom_cells_keep_tracking_tone_when_native_text_is_unchanged() -> Result<(), String> {
    let mut app = start::<Tone>()?;
    let grid = app.screen().id("id:grid")?;
    app.wait_for("Health Warning")?;
    app.press_key("f1")?;
    app.wait_for("Health Success")?;
    assert!(!app.shows("Health Warning"));
    assert_eq!(app.screen().id("id:grid")?, grid);
    Ok(())
}
