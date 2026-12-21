//! Fleet application policies: preserve focus, drop only a hidden sort key,
//! and reuse the same untruncated values across desktop and compact layouts.

mod common;

use std::rc::Rc;

use common::start;
use nsh_base::{checkbox, tooltip};
use nsh_core::prelude::*;
use nsh_table::{
    CellContent, ProcessingMode, ReactiveTable, SortEntry, SortValue, StatusTone, TableSchema,
    TableState, bind_data_table, col, evaluate,
};

#[derive(PartialEq)]
struct Host {
    name: &'static str,
    online: bool,
    version: String,
}

fn hosts() -> Vec<Host> {
    // Only the last three characters distinguish the two 128-character versions.
    let prefix = "x".repeat(125);
    vec![
        Host {
            name: "alpha",
            online: false,
            version: format!("{prefix}v10"),
        },
        Host {
            name: "beta",
            online: true,
            version: format!("{prefix}v02"),
        },
    ]
}

fn schema() -> TableSchema<Host> {
    TableSchema::builder(|h: &Host| h.name.into())
        .column(col::text("host", "Host", |h: &Host| h.name.into()).width(120.0))
        .column(
            col::status("agent", "状态", |h: &Host| {
                if h.online {
                    CellContent::badge("在线", StatusTone::Success)
                } else {
                    CellContent::badge("离线", StatusTone::Warning)
                }
            })
            .min_width(104.0)
            .width(128.0)
            .sortable_by(|h| SortValue::Bool(h.online)),
        )
        .column(
            col::mono("agent_version", "Version", |h: &Host| h.version.clone())
                .hidden()
                .width(160.0),
        )
        .column(col::text("private", "Hidden", |_: &Host| "internal".into()).hidden())
        .build()
}

fn initial(schema: &TableSchema<Host>) -> TableState {
    let mut state = TableState {
        columns: schema.default_preferences(),
        ..TableState::default()
    };
    state.columns.set_visible("agent_version", true);
    state.sorting.entries = vec![
        SortEntry::asc("agent_version"),
        SortEntry::asc("host"),
        SortEntry::desc("agent"),
    ];
    state
}

#[component]
fn FleetColumns() -> impl IntoElement {
    let schema = Rc::new(schema());
    let state = signal(initial(&schema));
    let rows = signal(hosts());
    let opened = signal(String::new());
    let table = ReactiveTable::new(
        Rc::clone(&schema),
        rows.read_only(),
        state,
        ProcessingMode::Client,
    )
    .on_activate(move |id| opened.set(id.into()))
    .render_cell(|cell| {
        let id = cell.row().id();
        match cell.key() {
            "agent_version" => {
                let full = cell.content().text.clone();
                Some(
                    view()
                        .size_full()
                        .test_id(&format!("version-{id}"))
                        .tooltip(
                            tooltip()
                                .delay(0.0)
                                .child(text(full.clone()).test_id(&format!("tip-{id}"))),
                        )
                        .child(text(full).number_of_lines(1)),
                )
            }
            "agent" => {
                let value = cell.content();
                let lamp = match value.tone {
                    Some(StatusTone::Success) => "OK",
                    _ => "!",
                };
                Some(view().child(text(format!("{lamp} {}", value.text))))
            }
            _ => None,
        }
    });
    let result = table.view();
    let requests = signal(0_u32);
    effect(move || {
        result.query().with(|_| ());
        requests.update(|n| *n += 1);
    });
    let descriptors = schema.descriptors();
    on_key("f1", move |_| {
        state.update(|s| {
            s.columns.move_by(&descriptors, "agent", -1);
        })
    });
    on_key("f2", move |_| {
        state.update(|s| {
            s.sorting.set_single(Some(SortEntry::desc("agent_version")));
        })
    });
    view()
        .flex_1()
        .child(
            checkbox()
                .accessibility_label("Show version")
                .checked(move || state.with(|s| s.columns.is_visible("agent_version")))
                .on_change(move |visible: &bool| {
                    state.update(|s| {
                        // This policy belongs to the host. A rejected hide never clears sorting.
                        if s.columns.set_visible("agent_version", *visible) && !visible {
                            s.sorting.entries.retain(|e| e.key != "agent_version");
                        }
                    })
                })
                .child(text("Show version")),
        )
        .child(table.into_element().test_id("fleet").flex_1())
        .child(text(move || {
            state.with(|s| {
                let keys = s
                    .sorting
                    .entries
                    .iter()
                    .map(|e| format!("{}-{:?}", e.key, e.direction))
                    .collect::<Vec<_>>();
                format!(
                    "Visible {} sorted [{}] requests {}",
                    s.columns.is_visible("agent_version"),
                    keys.join(","),
                    requests.get()
                )
            })
        }))
        .child(text(move || {
            format!("First {}", result.row_id_at(0).unwrap_or_default())
        }))
        .child(
            text(move || {
                // Enter opens the same labelled values a compact list can wrap.
                let opened = opened.get();
                let columns = state.with(|s| schema.visible_columns(&s.columns));
                rows.with(|data| {
                    let Some(host) = data.iter().find(|h| h.name == opened) else {
                        return String::new();
                    };
                    columns
                        .iter()
                        .map(|col| format!("{}: {}", col.title, col.cell_of(host).text))
                        .collect::<Vec<_>>()
                        .join("\n")
                })
            })
            .w(px(250.0)),
        )
}

#[test]
fn keyboard_visibility_updates_all_sort_keys_in_one_query_and_keeps_focus() -> Result<(), String> {
    let mut app = start::<FleetColumns>()?;
    let checkbox = app.screen().id("label:Show version")?;
    app.wait_for("First beta")?;
    app.press_key("tab")?;
    app.press_key("space")?;
    app.wait_for("Visible false sorted [host-Asc,agent-Desc] requests 2")?;
    app.wait_for("First alpha")?;
    assert!(!app.shows("id:version-alpha"));
    // A second Space, without Tab or a pointer press, must hit that same checkbox.
    app.press_key("space")?;
    app.wait_for("Visible true sorted [host-Asc,agent-Desc] requests 2")?;
    app.wait_for("id:version-alpha")?;
    app.press_key("f1")?;
    app.wait_for("Visible true sorted [host-Asc,agent-Desc] requests 2")?;
    app.press_key("f2")?;
    app.wait_for("Visible true sorted [agent_version-Desc] requests 3")?;
    app.press_key("space")?;
    app.wait_for("Visible false sorted [] requests 4")?;
    assert_eq!(app.screen().id("label:Show version")?, checkbox);
    Ok(())
}

#[test]
fn desktop_and_compact_fields_share_full_values_not_the_rendered_label() -> Result<(), String> {
    let schema = schema();
    let mut state = initial(&schema);
    let data = hosts();
    let snapshot = evaluate(&schema, &data, &state, ProcessingMode::Client);
    let binding = bind_data_table(&schema, &data, &state, &snapshot);
    let status = binding
        .columns
        .iter()
        .find(|c| c.key.as_str() == "agent")
        .unwrap();
    assert_eq!(status.min_width, Some(px(104.0)));
    assert_eq!(snapshot.row_id_at(0), Some("beta"));
    assert_eq!(data[1].version.chars().count(), 128);
    assert!(state.columns.move_by(&schema.descriptors(), "agent", -1));
    let columns = schema.visible_columns(&state.columns);
    assert_eq!(
        columns.iter().map(|c| c.key.as_str()).collect::<Vec<_>>(),
        ["agent", "host", "agent_version"]
    );
    assert_eq!(columns[2].cell_of(&data[1]).text, data[1].version);
    let mut app = start::<FleetColumns>()?;
    app.wait_for("OK 在线")?;
    app.hover("id:version-beta")?;
    app.wait_for("id:tip-beta")?;
    app.hover("label:Show version")?;
    app.press_key("f1")?;
    app.press("alpha")?;
    app.press_key("up")?;
    app.press_key("enter")?;
    app.wait_for(&format!(
        "text:状态: 在线\nHost: beta\nVersion: {}",
        data[1].version
    ))?;
    app.wait_for("First beta")?;
    Ok(())
}
