//! Server coordinates and query intent are independent of the loaded identities.

mod common;

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering::Relaxed},
};

use nsh_core::prelude::*;
use nsh_table::{ProcessingMode, ReactiveTable, TableSchema, TableState, col};
use nsh_testing::Headless;

fn window(total_rows: usize, data_start: usize) -> ProcessingMode {
    ProcessingMode::Manual {
        total_rows,
        data_start,
    }
}

#[component]
fn Server() -> impl IntoElement {
    let mode = signal(window(9, 2));
    let rows = signal(vec![1, 2, 3]);
    let state = signal(TableState::default());
    let reads = Arc::new(AtomicUsize::new(0));
    let counter = reads.clone();
    let follow = signal(false);
    let prefix = signal("A");
    let schema = TableSchema::builder(move |row: &i32| {
        counter.fetch_add(1, Relaxed);
        let key = if follow.get() { prefix.get() } else { "A" };
        format!("{key}{row}")
    })
    .column(col::text("name", "Name", |row| format!("Node {row}")))
    .build();
    let opened = signal(String::new());
    let table = ReactiveTable::new(schema, rows.read_only(), state, mode)
        .on_activate(move |id| opened.set(id.into()));
    let result = table.view();
    on_key("f1", move |_| mode.set(window(12, 2)));
    on_key("f2", move |_| mode.set(window(12, 4)));
    on_key("f3", move |_| {
        state.update(|s| s.filters.set_search("Node 2"))
    });
    on_key("f4", move |_| mode.set(window(5, 4)));
    on_key("f5", move |_| mode.set(window(4, 4)));
    on_key("f6", move |_| mode.set(window(0, 4)));
    on_key("f7", move |_| state.update(|s| s.filters.clear()));
    on_key("f8", move |_| mode.set(ProcessingMode::Client));
    on_key("f9", move |_| follow.set(true));
    on_key("f10", move |_| prefix.set("B"));
    on_key("f11", move |_| result.toggle_all_visible());
    let count = signal(0);
    on_key("f12", move |_| count.set(reads.swap(0, Relaxed)));
    view()
        .flex_1()
        .child(table.into_element().test_id("grid").flex_1())
        .child(text(move || {
            format!(
                "Result {} {:?}",
                result.filtered_rows(),
                result.empty_kind()
            )
        }))
        .child(text(move || {
            let at = |i| {
                result
                    .with_row_at(i, |r| format!("{}:{}", r.id(), r.source_index()))
                    .unwrap_or_else(|| "-".into())
            };
            format!("Slots {} {} {} {}", at(0), at(2), at(4), at(5))
        }))
        .child(text(move || {
            format!(
                "Selected {} {:?}",
                state.with(|s| s.selection.len()),
                result.select_all_state()
            )
        }))
        .child(text(move || format!("Opened {}", opened.get())))
        .child(text(move || format!("IDs {}", count.get())))
}

fn reads(app: &mut Headless) -> Result<usize, String> {
    app.press_key("f12")?;
    app.screen()
        .texts()
        .iter()
        .find_map(|s| s.strip_prefix("IDs ")?.parse().ok())
        .ok_or("Missing ID sample".into())
}

#[test]
fn manual_changes_reuse_ids_but_observe_dependencies_of_the_extractor() -> Result<(), String> {
    let mut app = common::start::<Server>()?;
    let grid = app.screen().id("id:grid")?;
    app.wait_for("Slots - A1:0 A3:2 -")?;
    assert!(reads(&mut app)? > 0);
    app.press_key("f1")?;
    app.wait_for("Result 12 NonEmpty")?;
    app.press_key("f2")?;
    app.wait_for("Slots - - A1:0 A2:1")?;
    app.press_key("f3")?;
    app.press("Node 1")?;
    app.wait_for("Opened A1")?;
    assert_eq!(reads(&mut app)?, 0);
    app.press_key("f9")?; // Equal IDs, but read the prefix from a signal now.
    assert!(reads(&mut app)? > 0);
    app.press_key("f10")?;
    app.wait_for("Slots - - B1:0 B2:1")?;
    app.press("Node 1")?;
    app.wait_for("Opened B1")?;
    app.hold_keys("mod", true)?;
    app.press("Node 1")?;
    app.hold_keys("mod", false)?;
    app.hold_keys("shift", true)?;
    app.press("Node 3")?;
    app.hold_keys("shift", false)?;
    app.wait_for("Selected 3 Checked")?;
    assert_eq!(app.screen().id("id:grid")?, grid);
    Ok(())
}

#[test]
fn clipping_distinguishes_an_empty_window_from_an_empty_result() -> Result<(), String> {
    let mut app = common::start::<Server>()?;
    app.press_key("f4")?;
    app.wait_for("Slots - - A1:0 -")?;
    app.press_key("f11")?;
    app.wait_for("Selected 1 Checked")?;
    app.press_key("f5")?;
    app.wait_for("Result 4 NonEmpty")?;
    app.wait_for("Slots - - - -")?;
    app.press_key("f11")?;
    app.wait_for("Selected 1 Unchecked")?;
    app.press_key("f6")?;
    app.wait_for("Result 0 EmptyDataset")?;
    app.press_key("f3")?;
    app.wait_for("Result 0 FilteredEmpty")?;
    app.press_key("f7")?;
    app.wait_for("Result 0 EmptyDataset")?;
    Ok(())
}

#[test]
fn a_deferred_query_applies_on_switch_to_client_and_not_on_return() -> Result<(), String> {
    let mut app = common::start::<Server>()?;
    app.press_key("f3")?;
    app.wait_for("Result 9 NonEmpty")?;
    app.press_key("f8")?;
    app.wait_for("Result 1 NonEmpty")?;
    app.wait_for("Slots A2:1 - - -")?;
    app.press("Node 2")?;
    app.wait_for("Opened A2")?;
    app.press_key("f2")?;
    app.wait_for("Slots - - A1:0 A2:1")?;
    app.press("Node 3")?;
    app.wait_for("Opened A3")?;
    Ok(())
}
