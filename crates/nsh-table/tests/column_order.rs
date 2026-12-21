//! Live-order regressions for the columns-key-sequence contract in NSH #7140.
//! These tests compile on 0.10.1 but need an NSH build containing #7140 to run.

#![cfg(feature = "controlled-column-order")]

mod common;

use common::start;
use nsh_core::prelude::*;
use nsh_table::{ProcessingMode, ReactiveTable, TableSchema, TableState, col};
use nsh_testing::Headless;

#[component]
fn Layout() -> impl IntoElement {
    let schema = TableSchema::builder(|row: &u32| row.to_string())
        .column(col::text("name", "Name", |row: &u32| format!("Item {row}")).width(150.0))
        .column(
            col::text("code", "Code", |row: &u32| row.to_string())
                .hidden()
                .width(100.0),
        )
        .column(col::text("team", "Team", |_: &u32| "North".to_owned()).width(120.0))
        .build();
    let defaults = schema.default_preferences();
    let state = signal(TableState {
        columns: defaults.clone(),
        ..TableState::default()
    });
    let rows = signal(vec![1_u32]);
    let table = ReactiveTable::new(schema, rows.read_only(), state, ProcessingMode::Client);
    on_key("f1", move |_| {
        state.update(|s| s.columns = defaults.clone())
    });
    on_key("f2", move |_| {
        state.update(|s| {
            s.columns.toggle_visibility("code");
        })
    });
    on_key("f3", move |_| {
        state.update(|s| {
            s.columns.order = vec!["team".into(), "code".into(), "name".into()];
        })
    });
    view()
        .flex_1()
        .child(table.into_element().test_id("grid").flex_1())
        .child(text(move || {
            state.with(|s| format!("Order {}", s.columns.order.join("/")))
        }))
        .child(text(move || {
            state.with(|s| {
                format!(
                    "Width {:.0}",
                    s.columns.widths.get("name").copied().unwrap_or(150.0)
                )
            })
        }))
}

fn x(app: &Headless, label: &str) -> f32 {
    app.screen()
        .layout(label)
        .unwrap()
        .unwrap()
        .bounds
        .origin
        .x
        .0
}

#[test]
#[ignore = "requires NSH with longbridge/nsh#7140, not published 0.10.1"]
fn drag_writeback_then_repeated_reset_changes_the_mounted_key_sequence() -> Result<(), String> {
    let mut app = start::<Layout>()?;
    let grid = app.screen().id("id:grid")?;
    for _ in 0..2 {
        assert!(x(&app, "Name") < x(&app, "Team"));
        app.drag("text:Team", point(px(-240.0), px(0.0)), Default::default())?;
        // The full order places the hidden Code after Name, not at its old slot.
        app.wait_for("Order team/name/code")?;
        assert!(x(&app, "Team") < x(&app, "Name"));
        app.press_key("f2")?;
        app.wait_for("Code")?;
        assert!(x(&app, "Name") < x(&app, "Code"));
        app.press_key("f1")?;
        app.wait_for("Order name/code/team")?;
        assert!(!app.shows("Code"));
        assert!(x(&app, "Name") < x(&app, "Team"));
        assert_eq!(app.screen().id("id:grid")?, grid);
    }
    Ok(())
}

#[test]
#[ignore = "requires NSH with longbridge/nsh#7140, not published 0.10.1"]
fn external_order_and_visibility_keep_dragged_widths_by_key() -> Result<(), String> {
    let mut app = start::<Layout>()?;
    let grid = app.screen().id("id:grid")?;
    app.drag(
        "id:resize:name",
        point(px(60.0), px(0.0)),
        Default::default(),
    )?;
    app.wait_for("Width 210")?;
    app.press_key("f3")?;
    app.wait_for("Order team/code/name")?;
    assert!(x(&app, "Team") < x(&app, "Name"));
    app.press_key("f2")?;
    app.wait_for("Code")?;
    assert!(x(&app, "Team") < x(&app, "Code"));
    assert!(x(&app, "Code") < x(&app, "Name"));
    app.wait_for("Width 210")?;
    // A second native drag must write back the complete restored order.
    app.drag("text:Name", point(px(-300.0), px(0.0)), Default::default())?;
    app.wait_for("Order name/team/code")?;
    assert!(x(&app, "Name") < x(&app, "Team"));
    assert_eq!(app.screen().id("id:grid")?, grid);
    Ok(())
}
