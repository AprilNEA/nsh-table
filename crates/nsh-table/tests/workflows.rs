//! Exercise semantic cell rendering and query subscriptions through NSH input.

mod common;

use common::start;
use nsh_core::prelude::*;
use nsh_table::{
    CellContent, DisplayPreset, PaginationState, ProcessingMode, ReactiveTable, StatusTone,
    TableSchema, TableState, col,
};

// Rendering, filtering and selection must not require Clone on business rows.
#[derive(PartialEq)]
struct Record(&'static str, &'static str, StatusTone);

fn records(tone: StatusTone) -> Vec<Record> {
    vec![
        Record("a", "Node 10", StatusTone::Info),
        Record("b", "Node 2", tone),
    ]
}

#[component]
fn Grid() -> impl IntoElement {
    let schema = TableSchema::builder(|r: &Record| r.0.to_owned())
        .column(col::text("name", "Name", |r: &Record| r.1.to_owned()).width(160.0))
        .column(
            col::status("health", "Health", |r: &Record| {
                CellContent::badge("Ready", r.2).with_secondary("live")
            })
            .width(240.0),
        )
        .build();
    let state = signal(TableState::default());
    let mode = signal(ProcessingMode::Client);
    let rows = signal(records(StatusTone::Success));
    let opened = signal(String::from("none"));
    let action = signal(String::from("none"));
    let table = ReactiveTable::new(schema, rows.read_only(), state, mode)
        .on_activate(move |id| opened.set(id.to_owned()))
        .render_cell(move |cell| {
            if cell.key() != "health" {
                return None;
            }
            assert_eq!(cell.display(), &DisplayPreset::StatusWithSecondary);
            assert_eq!(cell.content().secondary.as_deref(), Some("live"));
            let row = cell.row();
            let id = row.id().to_owned();
            let label = format!(
                "{} {} {:?} {}",
                id,
                row.source_index(),
                cell.content().tone.unwrap(),
                row.is_selected()
            );
            Some(
                view()
                    .test_id(&format!("act-{id}"))
                    .size_full()
                    .on_press(move || action.set(id.clone()))
                    .child(text(label)),
            )
        });
    let result = table.view();
    let query = result.query();
    let requests = signal(0_u32);
    effect(move || {
        query.with(|_| ());
        requests.update(|n| *n += 1);
    });
    on_key("f1", move |_| rows.set(records(StatusTone::Warning)));
    on_key("f2", move |_| {
        batch(|| {
            rows.set(vec![
                Record("x", "Node 9", StatusTone::Danger),
                Record("stale", "Gone", StatusTone::Info),
            ]);
            mode.set(ProcessingMode::Manual {
                total_rows: 4,
                data_start: 3,
            });
        })
    });
    on_key("f3", move |_| result.toggle_all_visible());
    on_key("f4", move |_| {
        state.update(|s| s.pagination = Some(PaginationState::new(1)))
    });
    on_key("f5", move |_| {
        state.update(|s| s.pagination.as_mut().unwrap().page_index = 1)
    });
    on_key("f6", move |_| {
        state.update(|s| s.filters.set_search("Node 2"))
    });
    on_key("f7", move |_| state.update(|s| s.filters.set_search("")));
    on_key("f8", move |_| state.update(|s| s.selection.clear()));
    view()
        .flex_1()
        .child(table.into_element().test_id("grid").flex_1())
        .child(text(move || {
            format!("Opened {} action {}", opened.get(), action.get())
        }))
        .child(text(move || format!("Requests {}", requests.get())))
        .child(text(move || {
            let loaded = result.map_loaded_rows(|r| {
                format!("{}-{}-{}", r.id(), r.source_index(), r.is_selected())
            });
            format!("Loaded {}", loaded.join("/"))
        }))
        .child(text(move || {
            let at = |i| {
                result
                    .with_row_at(i, |r| r.id().to_owned())
                    .unwrap_or_else(|| "-".into())
            };
            format!("Positions {} {} {} {}", at(0), at(2), at(3), at(4))
        }))
}

#[test]
fn custom_cells_follow_business_identity_and_capture_their_own_presses() -> Result<(), String> {
    let mut app = start::<Grid>()?;
    let grid = app.screen().id("id:grid")?;
    app.wait_for("Node 2")?; // plain text fallback
    app.wait_for("b 1 Success false")?;
    app.press("id:sort:name")?;
    app.wait_for("Loaded b-1-false/a-0-false")?;
    app.press("id:act-b")?;
    app.wait_for("Opened none action b")?;
    app.hold_keys("mod", true)?;
    app.press("Node 2")?;
    app.hold_keys("mod", false)?;
    app.wait_for("b 1 Success true")?;
    app.press_key("f1")?; // same text, ID and indices; only the tone changed
    app.wait_for("b 1 Warning true")?;
    app.press_key("f4")?;
    app.wait_for("Loaded b-1-true")?;
    app.press_key("f5")?;
    app.wait_for("Loaded a-0-false")?;
    app.press_key("f3")?;
    app.press_key("f4")?;
    app.wait_for("Loaded b-1-true")?;
    app.press("Node 2")?;
    app.wait_for("Opened b action b")?;
    assert_eq!(app.screen().id("id:grid")?, grid);
    Ok(())
}

#[test]
fn keyboard_focus_and_filtering_never_replace_business_selection() -> Result<(), String> {
    let mut app = start::<Grid>()?;
    app.hold_keys("mod", true)?;
    app.press("Node 10")?;
    app.hold_keys("mod", false)?;
    app.press("id:sort:name")?;
    app.wait_for("Loaded b-1-false/a-0-true")?;
    app.press_key("f6")?;
    app.wait_for("Loaded b-1-false")?;
    app.press_key("f7")?;
    app.press("Node 10")?;
    app.press_key("up")?;
    app.press_key("enter")?;
    app.wait_for("Opened b action none")?;
    app.wait_for("Loaded b-1-false/a-0-true")?;
    app.press_key("f8")?;
    app.wait_for("Loaded b-1-false/a-0-false")?;
    app.wait_for("a 0 Info false")?;
    Ok(())
}

#[test]
fn only_query_changes_trigger_requests_not_selection_layout_or_data() -> Result<(), String> {
    let mut app = start::<Grid>()?;
    app.wait_for("Requests 1")?;
    app.press_key("f3")?;
    app.wait_for("Loaded a-0-true/b-1-true")?;
    app.drag(
        "id:resize:name",
        point(px(40.0), px(0.0)),
        Default::default(),
    )?;
    app.press_key("f1")?;
    app.wait_for("b 1 Warning true")?;
    app.wait_for("Requests 1")?;
    app.press("id:sort:name")?;
    app.wait_for("Requests 2")?;
    app.press_key("f4")?;
    app.wait_for("Requests 3")?;
    app.press_key("f6")?;
    app.wait_for("Requests 4")?;
    Ok(())
}

#[test]
fn server_cells_resolve_absolute_rows_and_ignore_out_of_window_data() -> Result<(), String> {
    let mut app = start::<Grid>()?;
    app.press_key("f2")?;
    app.wait_for("Positions - - x -")?;
    app.wait_for("Loaded x-0-false")?;
    app.wait_for("x 0 Danger false")?;
    assert!(!app.shows("Gone"));
    app.press_key("f3")?;
    app.wait_for("x 0 Danger true")?;
    app.press("Node 9")?;
    app.wait_for("Opened x action none")?;
    app.wait_for("Requests 1")?;
    Ok(())
}
