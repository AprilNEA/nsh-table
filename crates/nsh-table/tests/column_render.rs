//! Exercise NSH #7225 through the retained adapter, not just a column snapshot.

mod common;

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use common::start;
use nsh_core::prelude::*;
use nsh_table::{ProcessingMode, ReactiveTable, TableSchema, TableState, col};

fn grid(custom: bool) -> impl IntoElement {
    let reads = Arc::new(AtomicUsize::new(0));
    let names = Arc::clone(&reads);
    let schema = TableSchema::builder(|row: &u32| row.to_string())
        .column(
            col::text("name", "Name", move |row: &u32| {
                names.fetch_add(1, Ordering::Relaxed);
                format!("Node {row}")
            })
            .width(160.0),
        )
        .column(col::text("code", "Code", |row: &u32| format!("C{row}")).width(180.0))
        .build();
    let rows = signal(vec![7_u32]);
    let state = signal(TableState {
        columns: schema.default_preferences(),
        ..TableState::default()
    });
    let table = ReactiveTable::new(schema, rows.read_only(), state, ProcessingMode::Client);
    let table = if custom {
        table.render_column("code", |cell| {
            assert_eq!(cell.key(), "code");
            Some(text(format!(
                "{}:{}:{}",
                cell.row().id(),
                cell.content().text,
                cell.row().is_selected()
            )))
        })
    } else {
        table
    };
    let count = signal(0_usize);
    on_key("f1", move |_| count.set(reads.swap(0, Ordering::Relaxed)));
    on_key("f2", move |_| {
        state.update(|s| {
            s.columns.toggle_visibility("code");
        })
    });
    on_key("f3", move |_| state.update(|s| s.columns.order.reverse()));
    view()
        .flex_1()
        .child(table.into_element().test_id("grid").flex_1())
        .child(text(move || format!("Names {}", count.get())))
}

#[component]
fn Native() -> impl IntoElement {
    grid(false)
}

#[component]
fn Mixed() -> impl IntoElement {
    grid(true)
}

#[test]
fn unbound_columns_do_not_pay_for_a_custom_accessor_pass() -> Result<(), String> {
    let mut native = start::<Native>()?;
    native.wait_for("Node 7")?;
    native.press_key("f1")?;
    let baseline = native
        .screen()
        .texts()
        .into_iter()
        .find(|s| s.starts_with("Names "))
        .unwrap()
        .to_owned();
    assert_ne!(baseline, "Names 0");
    drop(native);

    let mut app = start::<Mixed>()?;
    app.wait_for("Node 7")?;
    app.wait_for("7:C7:false")?;
    app.press_key("f1")?;
    app.wait_for(&baseline)?;
    app.hold_keys("mod", true)?;
    app.press("Node 7")?;
    app.hold_keys("mod", false)?;
    app.wait_for("7:C7:true")?;
    app.press_key("f2")?;
    assert!(!app.shows("7:C7:true"));
    app.press_key("f2")?;
    app.wait_for("7:C7:true")?;
    app.press_key("f1")?;
    app.wait_for("Names 0")?;
    Ok(())
}

#[test]
fn renderer_moves_with_its_key_across_hide_and_restore() -> Result<(), String> {
    let mut app = start::<Mixed>()?;
    let id = app.screen().id("id:grid")?;
    let x = |app: &nsh_testing::Headless, label: &str| {
        app.screen()
            .layout(label)
            .unwrap()
            .unwrap()
            .bounds
            .origin
            .x
            .0
    };
    app.wait_for("7:C7:false")?;
    assert!(x(&app, "Node 7") < x(&app, "7:C7:false"));
    app.press_key("f2")?;
    assert!(!app.shows("Code"));
    app.press_key("f3")?;
    app.press_key("f2")?;
    app.wait_for("7:C7:false")?;
    assert!(x(&app, "7:C7:false") < x(&app, "Node 7"));
    app.press_key("f3")?;
    assert!(x(&app, "Node 7") < x(&app, "7:C7:false"));
    assert_eq!(app.screen().id("id:grid")?, id);
    Ok(())
}

#[component]
fn Fallback() -> impl IntoElement {
    let schema = TableSchema::builder(|row: &u32| row.to_string())
        .column(col::text("name", "Name", |_: &u32| "Node".into()))
        .column(col::text("code", "Code", |_: &u32| "C7".into()))
        .column(col::text("role", "Role", |_: &u32| "Worker".into()))
        .build();
    let rows = signal(vec![7_u32]);
    ReactiveTable::new(
        schema,
        rows.read_only(),
        signal(TableState::default()),
        ProcessingMode::Client,
    )
    .render_column("code", |_| Some(text("Old")))
    .render_column("code", |cell| {
        Some(text(format!("Own {}", cell.content().text)))
    })
    .render_cell(|cell| {
        assert_eq!(cell.key(), "name");
        Some(text(format!("Table {}", cell.content().text)))
    })
    .render_column("role", |_| None::<AnyElement>)
    .into_element()
    .flex_1()
}

#[test]
fn column_wins_over_table_and_none_uses_text_not_the_table_callback() -> Result<(), String> {
    let mut app = start::<Fallback>()?;
    app.wait_for("Own C7")?;
    app.wait_for("Table Node")?;
    app.wait_for("Worker")?;
    assert!(!app.shows("Old"));
    Ok(())
}

#[component]
fn Alternating() -> impl IntoElement {
    let schema =
        TableSchema::builder(u32::to_string)
            .columns(["left", "last", "list"].map(|key| {
                col::text(key, key, move |row: &u32| format!("{key}:{row}")).width(140.0)
            }))
            .build();
    let state = signal(TableState {
        columns: schema.default_preferences(),
        ..TableState::default()
    });
    let rows = signal(vec![1_u32, 2]);
    on_key("f1", move |_| {
        state.update(|s| {
            s.columns.order.reverse();
            s.columns.toggle_visibility("last");
        });
    });
    on_key("f2", move |_| rows.set(vec![3, 4]));
    ReactiveTable::new(schema, rows.read_only(), state, ProcessingMode::Client)
        .render_cell(|cell| {
            let key = cell.key();
            let id = cell.row().id();
            assert_eq!(cell.content().text, format!("{key}:{id}"));
            Some(text(format!("{key}/{id}")))
        })
        .into_element()
        .test_id("grid")
        .flex_1()
}

#[test]
fn table_renderer_rechecks_each_key_across_layout_and_data_changes() -> Result<(), String> {
    let mut app = start::<Alternating>()?;
    let grid = app.screen().id("id:grid")?;
    for key in ["left", "last", "list"] {
        for id in [1, 2] {
            app.wait_for(&format!("{key}/{id}"))?;
        }
    }
    app.press_key("f1")?;
    app.press_key("f2")?;
    app.wait_for("list/3")?;
    app.wait_for("left/4")?;
    assert!(!app.shows("last/3"));
    app.press_key("f1")?;
    for key in ["left", "last", "list"] {
        for id in [3, 4] {
            app.wait_for(&format!("{key}/{id}"))?;
        }
    }
    assert_eq!(app.screen().id("id:grid")?, grid);
    Ok(())
}
