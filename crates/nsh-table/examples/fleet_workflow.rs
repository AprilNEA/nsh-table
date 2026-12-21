//! `cargo run -p nsh-table --example fleet_workflow`
//!
//! A real NSH desktop component driven by Headless. Function keys stand in for
//! application controls; the library owns neither persistence nor network I/O.

use std::rc::Rc;

use nsh_core::{
    Size,
    platform::{Environment, Idiom, Os},
    prelude::*,
};
use nsh_engine::EngineConfig;
use nsh_table::{
    CellEdit, GroupedSnapshot, ProcessingMode, ReactiveTable, SavedView, TableSchema, TableState,
    col, commit_edits, evaluate,
};
use nsh_testing::{Headless, windowed_root};

#[derive(Clone, PartialEq)]
struct Host {
    name: &'static str,
    region: &'static str,
    cores: u16,
}

fn schema() -> TableSchema<Host> {
    TableSchema::builder(|host: &Host| host.name.into())
        .column(col::text("host", "Host", |h: &Host| h.name.into()).width(160.0))
        .column(col::text("region", "Region", |h: &Host| h.region.into()).width(120.0))
        .column(
            col::number(
                "cores",
                "Cores",
                |h: &Host| Some(f64::from(h.cores)),
                |n| n.to_string(),
            )
            .width(180.0)
            .editable_with(|host, value| {
                host.cores = value
                    .parse::<u16>()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or("expected a positive core count")?;
                Ok(())
            }),
        )
        .build()
}

// A separate report over the entire local inventory, irrespective of the UI filter.
fn totals(schema: &TableSchema<Host>, rows: &[Host]) -> String {
    let all = evaluate(schema, rows, &TableState::default(), ProcessingMode::Client);
    let report = GroupedSnapshot::new(rows, &all, |h| h.region).expect("fresh snapshot");
    report
        .groups()
        .iter()
        .map(|group| {
            let cores = group.fold(0_u64, |sum, member| sum + u64::from(member.row.cores));
            format!("{}: {cores}", group.key())
        })
        .collect::<Vec<_>>()
        .join(", ")
}

#[component]
fn Fleet() -> impl IntoElement {
    let schema = Rc::new(schema());
    let rows = signal(vec![
        Host {
            name: "worker-10",
            region: "west",
            cores: 8,
        },
        Host {
            name: "worker-2",
            region: "east",
            cores: 2,
        },
        Host {
            name: "worker-3",
            region: "east",
            cores: 4,
        },
    ]);
    let state = signal(TableState {
        columns: schema.default_preferences(),
        ..TableState::default()
    });
    let mode = signal(ProcessingMode::Client);
    let saved = signal(SavedView::default());
    let opened = signal(String::from("none"));
    let message = signal(String::new());
    let table = ReactiveTable::new(Rc::clone(&schema), rows.read_only(), state, mode)
        .render_cell(|cell| {
            (cell.key() == "cores").then(|| {
                let mark = if cell.row().is_selected() {
                    "Selected"
                } else {
                    "Available"
                };
                text(format!("{mark} · {} cores", cell.content().text))
            })
        })
        .on_activate(move |id| opened.set(id.to_owned()));
    let result = table.view();
    on_key("f1", move |_| saved.set(state.with(SavedView::from_state)));
    on_key("f2", move |_| {
        state.update(|s| s.filters.set_search("west"))
    });
    on_key("f3", move |_| result.toggle_all_visible());
    let restore_schema = Rc::clone(&schema);
    on_key("f4", move |_| {
        state.update(|s| {
            let report = saved.with(|view| view.restore_into(&restore_schema, s));
            assert!(report.issues.is_empty());
        })
    });
    for (key, input) in [("f5", "0"), ("f6", "6")] {
        let schema = Rc::clone(&schema);
        on_key(key, move |_| {
            // Keep the stable IDs, not the positions, when changing a sort key.
            let (Some(first), Some(second)) = (result.row_id_at(0), result.row_id_at(1)) else {
                return;
            };
            let edits = [
                CellEdit::new(first, "cores", "12"),
                CellEdit::new(second, "cores", input),
            ];
            rows.update(|hosts| {
                let outcome = match commit_edits(&schema, hosts, &edits) {
                    Ok(()) => "Saved",
                    Err(_) => "Rejected",
                };
                message.set(format!("{outcome} · {}", totals(&schema, hosts)));
            });
        });
    }
    on_key("f7", move |_| {
        batch(|| {
            // The application publishes the received window and its offset together.
            rows.set(vec![Host {
                name: "worker-9",
                region: "north",
                cores: 16,
            }]);
            mode.set(ProcessingMode::Manual {
                total_rows: 3,
                data_start: 2,
            });
            message.set("Server window".into());
        })
    });
    view()
        .flex_1()
        .child(table.into_element().test_id("fleet").flex_1())
        .child(text(move || {
            format!(
                "Selected {} · matches {}",
                state.with(|s| s.selection.len()),
                result.filtered_rows()
            )
        }))
        .child(text(move || format!("Details {}", opened.get())))
        .child(text(move || message.get()))
}

fn main() -> Result<(), String> {
    let viewport = Size::new(px(640.0), px(400.0));
    let mut app = Headless::start(EngineConfig {
        viewport,
        environment: Environment {
            idiom: Idiom::Desktop,
            os: Os::MacOs,
            window: viewport,
            ..Environment::default()
        },
        ..EngineConfig::new(windowed_root::<Fleet>())
    })
    .map_err(|e| e.to_string())?;
    app.first_render()?;
    let grid = app.screen().id("id:fleet")?;
    app.press("id:sort:cores")?;
    app.hold_keys("mod", true)?;
    app.press("worker-2")?;
    app.hold_keys("mod", false)?;
    app.wait_for("Selected · 2 cores")?;
    app.press_key("f1")?; // Save the sorted view, not its selection.
    app.press_key("f2")?;
    app.press_key("f3")?; // Select the west region only.
    app.wait_for("Selected 2 · matches 1")?;
    app.press_key("f4")?;
    app.wait_for("Selected 2 · matches 3")?;
    app.press_key("f5")?; // Invalid second edit: neither change takes effect.
    app.wait_for("Rejected · west: 8, east: 6")?;
    app.wait_for("Selected · 2 cores")?;
    app.press_key("f6")?;
    app.wait_for("Saved · west: 8, east: 18")?;
    app.wait_for("Selected · 12 cores")?;
    app.press("worker-3")?;
    app.press_key("down")?;
    app.press_key("enter")?;
    app.wait_for("Details worker-10")?;
    println!(
        "Restored the sorted view; kept two selected IDs. Invalid batch rolled back, valid batch saved."
    );
    app.press_key("f7")?;
    app.press("worker-9")?;
    app.wait_for("Details worker-9")?;
    app.press_key("f3")?;
    app.wait_for("Selected 3 · matches 3")?;
    app.wait_for("Selected · 16 cores")?;
    assert_eq!(app.screen().id("id:fleet")?, grid);
    println!("Opened the server row at offset 2 without remounting the table.");
    Ok(())
}
